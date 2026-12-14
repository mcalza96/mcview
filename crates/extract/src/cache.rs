//! Per-file facts cache on disk (T-RUST-10A (c); key derived from the
//! extractor's code since T-RUST-18R).
//!
//! One entry per source file, under `<root>/.mcview/cache/`, packed into a
//! single gzip file `pack.json.gz` (T-RUST-19E): a JSON object
//! `key → facts text`, gzipped. The key is still
//! `<sha256(content)>-<EXTRACTOR_CODE_HASH>-<sha256(relpath)[..16]>`; the
//! value is still the file's facts in the driver's pretty-JSON shape (or
//! empty for a cached omission). Packing only changes the container:
//! ~16× fewer bytes and one file instead of thousands on real repos.
//! Per-file `<key>.json` entries from older builds are never read again
//! (old format: ignored, like any miss) and are deleted at flush.
//!
//! The relpath discriminator is not optional: the Rust extractor is
//! path-aware (T-RUST-04Q resolves `super::`/`crate::` against the file's
//! path, so identical bytes at two paths yield different `module` fields)
//! — keyed by content alone, one path's facts would be served at another.
//! Invalidation is automatic: a content change misses, and any change to the
//! extractor's own sources (`crates/extract/src/**`, `crates/facts/src/**`)
//! changes `EXTRACTOR_CODE_HASH` (computed by `build.rs` at compile time),
//! so old entries miss without any manual version bump. Entries written
//! under the old manual `-vN-` scheme never match the new key shape and are
//! ignored by construction. A hit needs no parse:
//! the text is spliced into the output verbatim (see the driver's
//! assembly), which keeps cached and uncached output byte-identical.
//!
//! Every run ends with a sweep (`flush`): only the keys this run actually
//! saw (hits + fresh puts) are written back. Entries from another
//! extractor build, files that no longer exist, and keys for changed
//! content are dropped — they are guaranteed misses, so keeping them only
//! costs bytes. The sweep never leaves the cache worse than a miss: the
//! pack is written to a temp file and renamed over the old one in the same
//! directory (readers only ever see a whole old or whole new pack), and
//! every failure anywhere is a miss — the driver falls back to extracting.
//!
//! Invariants:
//! - The key covers the exact bytes and the extractor's code hash, so a
//!   hit is valid by construction; a changed file or a changed extractor
//!   simply misses and re-extracts.
//! - Writes are rename-atomic (temp file + rename in the same directory),
//!   so a concurrent or killed run never leaves a torn entry behind; a
//!   torn pack would only ever be a miss anyway, never wrong facts.
//! - Every failure is a miss: unreadable cache, unwritable dir, corrupt
//!   entry — the driver falls back to extracting. The cache can only make
//!   a run slower, never wrong.
//! - `MCVIEW_EXTRACT_NO_CACHE=1` disables it entirely (the parity oracle
//!   the bench and tests compare against). While disabled nothing is
//!   loaded, stored, swept, or deleted.
//!
//! Concurrency: `get`/`put` share one in-memory map behind a mutex, so
//! concurrent threads (MCP+CLI in one process) never observe a torn value.
//! Two processes racing a flush each write a whole pack under a unique temp
//! name and rename it over: last writer wins whole, the loser is just a
//! miss on the next run — the pack is always legible, never garbage.

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// `EXTRACTOR_CODE_HASH`: sha256 over the contents of
/// `crates/extract/src/**` + `crates/facts/src/**` in fixed path order,
/// computed by `crates/extract/build.rs` at compile time (T-RUST-18R).
/// Replaces the old manual `EXTRACTOR_VERSION`: no PR ever bumps this —
/// any extractor change yields a new hash by construction.
pub const EXTRACTOR_CODE_HASH: &str = env!("EXTRACTOR_CODE_HASH");

/// Environment variable that turns the cache off (`=1`).
pub const NO_CACHE_ENV: &str = "MCVIEW_EXTRACT_NO_CACHE";

/// The cache key for one file: `<sha256(content)>-<code hash>-<path tag>`,
/// where the code hash is [`EXTRACTOR_CODE_HASH`] (derived from the
/// extractor's sources, so two different extractors never share a key)
/// and the path tag is the first 16 hex chars of `sha256(relpath)`
/// (see the module doc: the extractor is path-aware).
pub fn cache_key(content: &[u8], rel: &str) -> String {
    let mut h = Sha256::new();
    h.update(content);
    let mut p = Sha256::new();
    p.update(rel.as_bytes());
    format!(
        "{}-{}-{}",
        hex(&h.finalize()),
        EXTRACTOR_CODE_HASH,
        &hex(&p.finalize())[..16]
    )
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// `<root>/.mcview/cache` — the ticket's declared location.
pub fn cache_dir(root: &Path) -> PathBuf {
    root.join(".mcview").join("cache")
}

/// Whether the environment asks for no cache.
pub fn cache_disabled() -> bool {
    std::env::var_os(NO_CACHE_ENV).is_some_and(|v| v != "0")
}

/// Name of the single packed-cache file inside [`cache_dir`].
pub const PACK_NAME: &str = "pack.json.gz";

/// A key this build may serve: `<content>-<code>-<tag>` where the middle
/// segment is today's [`EXTRACTOR_CODE_HASH`]. Anything else (another
/// extractor build, the old manual `-vN-` scheme) is invisible.
fn key_is_live(key: &str) -> bool {
    let mut parts = key.split('-');
    matches!((parts.next(), parts.next(), parts.next(), parts.next()), (
        Some(_),
        Some(mid),
        Some(_),
        None,
    ) if mid == EXTRACTOR_CODE_HASH)
}

/// In-memory state: the pack as loaded (`map`), plus which keys this run
/// actually saw (`live`). The sweep writes back only `live`.
#[derive(Default)]
struct State {
    loaded: bool,
    map: BTreeMap<String, String>,
    live: BTreeSet<String>,
    /// Set by `put` only: this instance added entries that no explicit
    /// `flush` has persisted yet. `get`-only instances (e.g. `reindex`,
    /// disabled runs) never write on drop — they added nothing, so there
    /// is nothing to persist.
    dirty: bool,
}

/// The on-disk cache rooted at one project's `<root>/.mcview/cache`.
pub struct DiskCache {
    dir: PathBuf,
    state: Mutex<State>,
}

impl DiskCache {
    pub fn new(root: &Path) -> Self {
        DiskCache {
            dir: cache_dir(root),
            state: Mutex::new(State::default()),
        }
    }

    fn pack_path(&self) -> PathBuf {
        self.dir.join(PACK_NAME)
    }

    /// Load the pack once (under the caller's lock). Garbage bytes, a
    /// foreign shape, or entries from another extractor build all end up
    /// as an empty map — a miss, never wrong facts.
    fn ensure_loaded_locked(state: &mut State, pack: &Path) {
        if state.loaded {
            return;
        }
        state.loaded = true;
        let bytes = match std::fs::read(pack) {
            Ok(b) => b,
            Err(_) => return,
        };
        let mut gz = GzDecoder::new(&bytes[..]);
        let mut text = String::new();
        if gz.read_to_string(&mut text).is_err() {
            return;
        }
        let map: BTreeMap<String, String> = match serde_json::from_str(&text) {
            Ok(m) => m,
            Err(_) => return,
        };
        state.map = map.into_iter().filter(|(k, _)| key_is_live(k)).collect();
    }

    /// `Some(text)` on a hit — the empty string is a cached omission
    /// (the extractor emitted nothing for that content). `None` on any
    /// miss or problem. A hit marks the key live for the closing sweep.
    pub fn get(&self, key: &str) -> Option<String> {
        let mut state = self.state.lock().ok()?;
        Self::ensure_loaded_locked(&mut state, &self.pack_path());
        let hit = state.map.get(key).cloned();
        if hit.is_some() {
            state.live.insert(key.to_owned());
        }
        hit
    }

    /// Store one entry (facts text, or `""` for an omission). In-memory
    /// only; `flush` persists. Best-effort: a poisoned lock just drops —
    /// the next run re-extracts.
    pub fn put(&self, key: &str, text: &str) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        Self::ensure_loaded_locked(&mut state, &self.pack_path());
        state.map.insert(key.to_owned(), text.to_owned());
        state.live.insert(key.to_owned());
        state.dirty = true;
    }

    /// End-of-run sweep (T-RUST-19E T0): write back only the keys this run
    /// saw, gzip-packed, rename-atomic; then delete the old per-file
    /// `<key>.json` entries (previous format, never read anymore) and temp
    /// leftovers. Keys from another extractor build, deleted files, and
    /// changed-content keys were never marked live, so they vanish here.
    /// Only valid for instances that observed the whole wanted set this
    /// run (the driver, `collect`): a partial instance must never sweep.
    /// Every failure is swallowed — the cache only ever costs time.
    pub fn flush(&self) {
        match self.state.lock() {
            Ok(mut state) => {
                Self::ensure_loaded_locked(&mut state, &self.pack_path());
                let live = std::mem::take(&mut state.live);
                state.map.retain(|k, _| live.contains(k));
                state.live = live;
                state.dirty = false;
            }
            Err(_) => return,
        };
        self.write_pack();
        self.sweep_legacy();
    }

    /// Serialize the live map (sorted → deterministic bytes), gzip it,
    /// and rename it over the pack. Readers only ever see a whole old or
    /// whole new pack.
    fn write_pack(&self) {
        let text = match self.state.lock() {
            Ok(state) => match serde_json::to_string(&state.map) {
                Ok(t) => t,
                Err(_) => return,
            },
            Err(_) => return,
        };
        if std::fs::create_dir_all(&self.dir).is_err() {
            return;
        }
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        use std::io::Write as _;
        if enc.write_all(text.as_bytes()).is_err() {
            return;
        }
        let bytes = match enc.finish() {
            Ok(b) => b,
            Err(_) => return,
        };
        let tmp = self.dir.join(format!(".tmp-pack-{}", std::process::id()));
        if std::fs::write(&tmp, &bytes).is_ok() {
            let _ = std::fs::rename(&tmp, self.pack_path());
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    /// Union-write without sweeping: load the pack, keep everything in it
    /// plus this instance's puts, write back. No key is dropped and no
    /// legacy file is deleted — safe for instances that saw only a subset
    /// (a concurrent sweep may have removed stale keys meanwhile; they
    /// come back here and die at the next sweep — misses, never wrong).
    fn persist_union(&self) {
        match self.state.lock() {
            Ok(mut state) => {
                Self::ensure_loaded_locked(&mut state, &self.pack_path());
                state.dirty = false;
            }
            Err(_) => return,
        };
        self.write_pack();
    }

    /// Delete the previous per-file format and temp leftovers. A
    /// concurrent writer's entry deleted here is just a miss there —
    /// never wrong facts.
    fn sweep_legacy(&self) {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == PACK_NAME {
                continue;
            }
            if name.ends_with(".json") || name.starts_with(".tmp-") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

/// Best-effort persistence for writers that never call [`DiskCache::flush`]
/// explicitly (e.g. derived blobs saved during queries, after `collect`
/// already flushed): the in-memory puts are unioned over the pack and
/// written back, WITHOUT sweeping — this instance only saw a subset, so a
/// sweep here would wipe entries it never observed. A missing pack write
/// only costs re-extraction. Get-only instances never write at all.
impl Drop for DiskCache {
    fn drop(&mut self) {
        let dirty = self
            .state
            .lock()
            .map(|state| state.dirty)
            .unwrap_or(false);
        if dirty {
            self.persist_union();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mcview-cache-test-{}-{tag}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("temp root");
        dir
    }

    #[test]
    fn key_is_sha256_of_content_plus_code_hash_and_path() {
        // Known vectors (FIPS 180-4 examples) pin the content hash itself;
        // the middle segment comes from the code-derived constant, so no
        // extractor change rewrites this lock — it changes the key.
        let empty = cache_key(b"", "src/lib.rs");
        assert!(
            empty.starts_with(&format!(
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855-{EXTRACTOR_CODE_HASH}-"
            )),
            "content hash + code hash lead the key: {empty}"
        );
        let abc = cache_key(b"abc", "src/lib.rs");
        assert!(
            abc.starts_with(&format!(
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad-{EXTRACTOR_CODE_HASH}-"
            )),
            "content hash + code hash lead the key: {abc}"
        );
        assert_ne!(cache_key(b"abc", "a.rs"), cache_key(b"abd", "a.rs"), "one byte changes the key");
        assert_ne!(
            cache_key(b"abc", "a/m.rs"),
            cache_key(b"abc", "b/m.rs"),
            "the path-aware extractor forbids sharing one entry across paths"
        );
        assert_eq!(cache_key(b"abc", "m.rs"), cache_key(b"abc", "m.rs"), "same file, same key");
    }

    #[test]
    fn roundtrip_hit_miss_and_omission() {
        let root = temp_root("roundtrip");
        let cache = DiskCache::new(&root);
        let key = cache_key(b"fn main() {}", "src/lib.rs");
        assert_eq!(cache.get(&key), None, "cold cache misses");
        cache.put(&key, "{\"symbols\": []}");
        assert_eq!(cache.get(&key).as_deref(), Some("{\"symbols\": []}"));
        // A cached omission round-trips as Some("") — distinct from a miss.
        let key2 = cache_key(b"not rust at all", "src/lib.rs");
        cache.put(&key2, "");
        assert_eq!(cache.get(&key2).as_deref(), Some(""));
        cache.flush();
        // One packed file under <root>/.mcview/cache, no per-file entries.
        let dir = cache_dir(&root);
        assert!(dir.join(PACK_NAME).is_file(), "flush writes the pack");
        let per_file = std::fs::read_dir(&dir)
            .expect("cache dir")
            .filter(|e| {
                e.as_ref().is_ok_and(|e| {
                    e.file_name().to_string_lossy().ends_with(".json")
                })
            })
            .count();
        assert_eq!(per_file, 0, "no per-file entries remain");
        // Persistence: a fresh instance serves both entries from the pack.
        let cache2 = DiskCache::new(&root);
        assert_eq!(cache2.get(&key).as_deref(), Some("{\"symbols\": []}"));
        assert_eq!(cache2.get(&key2).as_deref(), Some(""));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_entry_from_another_extractor_is_invisible() {
        let root = temp_root("version");
        let key = cache_key(b"fn main() {}", "src/lib.rs");
        // Same content, another extractor build: hand-pack a foreign key
        // next to today's entry (packs are gzip JSON anyone can write).
        let old = key.replace(EXTRACTOR_CODE_HASH, &"0".repeat(64));
        let dir = cache_dir(&root);
        std::fs::create_dir_all(&dir).expect("cache dir");
        let mut raw: BTreeMap<String, String> = BTreeMap::new();
        raw.insert(key.clone(), "{}".to_owned());
        raw.insert(old.clone(), "{}".to_owned());
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        use std::io::Write as _;
        enc.write_all(serde_json::to_string(&raw).expect("pack serializes").as_bytes())
            .expect("gzip");
        std::fs::write(dir.join(PACK_NAME), enc.finish().expect("gzip finish"))
            .expect("plant mixed pack");
        let cache = DiskCache::new(&root);
        assert_eq!(cache.get(&key).as_deref(), Some("{}"));
        assert_eq!(cache.get(&old), None, "old-extractor entry must miss");
        // The sweep drops the foreign key: it is gone after the flush.
        cache.flush();
        let cache2 = DiskCache::new(&root);
        assert_eq!(cache2.get(&old), None, "sweep drops foreign keys");
        assert_eq!(cache2.get(&key).as_deref(), Some("{}"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
