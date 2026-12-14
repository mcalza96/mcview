//! Per-file facts cache on disk (T-RUST-10A (c)).
//!
//! One entry per source file, under `<root>/.mcview/cache/`, named by the
//! key `<sha256(content)>-v<EXTRACTOR_VERSION>-<sha256(relpath)[..16]>.json`.
//! The relpath discriminator is not optional: the Rust extractor is
//! path-aware (T-RUST-04Q resolves `super::`/`crate::` against the file's
//! path, so identical bytes at two paths yield different `module` fields)
//! — keyed by content alone, one path's facts would be served at another.
//! Invalidation is unchanged: a content change or a version bump misses.
//! The content is the
//! file's facts in the driver's pretty-JSON shape (or empty when the
//! extractor emitted no facts for the file — a cached omission, so a
//! no-change run does not re-extract those either). A hit needs no parse:
//! the text is spliced into the output verbatim (see the driver's
//! assembly), which keeps cached and uncached output byte-identical.
//!
//! Invariants:
//! - The key covers the exact bytes and the extractor version, so a hit is
//!   valid by construction; a changed file or a bumped version simply
//!   misses and re-extracts.
//! - Writes are rename-atomic (temp file + rename in the same directory),
//!   so a concurrent or killed run never leaves a torn entry behind; a
//!   torn entry would only ever be a miss anyway, never wrong facts.
//! - Every failure is a miss: unreadable cache, unwritable dir, corrupt
//!   entry — the driver falls back to extracting. The cache can only make
//!   a run slower, never wrong.
//! - `MCVIEW_EXTRACT_NO_CACHE=1` disables it entirely (the parity oracle
//!   the bench and tests compare against).

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Bump whenever `extract_for_path`'s output (shape or semantics) changes:
/// cached entries under older versions are ignored by construction.
/// (T-RUST-18F va en 7: main trae 4 del #75/18B, el #78/18J lleva 4 y el
/// #81/18M lleva 5, ambos en cola; la regla del PO pide un número distinto
/// al de main y al de cualquier forma pendiente. El 7 no colisiona en
/// ningún orden de merge; si otro PR toma el 7 antes, avisar y se reajusta.)
pub const EXTRACTOR_VERSION: &str = "7";

/// Environment variable that turns the cache off (`=1`).
pub const NO_CACHE_ENV: &str = "MCVIEW_EXTRACT_NO_CACHE";

/// The cache key for one file: `<sha256(content)>-v<version>-<path tag>`,
/// where the path tag is the first 16 hex chars of `sha256(relpath)`
/// (see the module doc: the extractor is path-aware).
pub fn cache_key(content: &[u8], rel: &str) -> String {
    let mut h = Sha256::new();
    h.update(content);
    let mut p = Sha256::new();
    p.update(rel.as_bytes());
    format!(
        "{}-v{}-{}",
        hex(&h.finalize()),
        EXTRACTOR_VERSION,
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

/// The on-disk cache rooted at one project's `<root>/.mcview/cache`.
pub struct DiskCache {
    dir: PathBuf,
}

impl DiskCache {
    pub fn new(root: &Path) -> Self {
        DiskCache {
            dir: cache_dir(root),
        }
    }

    fn entry_path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.json"))
    }

    /// `Some(text)` on a hit — the empty string is a cached omission
    /// (the extractor emitted nothing for that content). `None` on any
    /// miss or problem.
    pub fn get(&self, key: &str) -> Option<String> {
        std::fs::read_to_string(self.entry_path(key)).ok()
    }

    /// Store one entry (facts text, or `""` for an omission). Best-effort:
    /// any failure is dropped — the next run just re-extracts.
    pub fn put(&self, key: &str, text: &str) {
        if std::fs::create_dir_all(&self.dir).is_err() {
            return;
        }
        // Unique temp name per process+key, then an atomic rename over the
        // entry: readers only ever see a whole old or whole new entry.
        let tmp = self
            .dir
            .join(format!(".tmp-{}-{key}", std::process::id()));
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, self.entry_path(key));
        } else {
            let _ = std::fs::remove_file(&tmp);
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
    fn key_is_sha256_of_content_plus_version_and_path() {
        // Known vectors (FIPS 180-4 examples) pin the hash itself; the
        // version comes from the constant so a bump (T-RUST-17B: `strings`
        // changes the facts shape) does not rewrite this lock.
        let empty = cache_key(b"", "src/lib.rs");
        assert!(
            empty.starts_with(&format!(
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855-v{EXTRACTOR_VERSION}-"
            )),
            "content hash + version lead the key: {empty}"
        );
        let abc = cache_key(b"abc", "src/lib.rs");
        assert!(
            abc.starts_with(&format!(
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad-v{EXTRACTOR_VERSION}-"
            )),
            "content hash + version lead the key: {abc}"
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
        // Entries live under <root>/.mcview/cache.
        assert!(root
            .join(".mcview/cache")
            .join(format!("{key}.json"))
            .is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_entry_from_another_version_is_invisible() {
        let root = temp_root("version");
        let cache = DiskCache::new(&root);
        let key = cache_key(b"fn main() {}", "src/lib.rs");
        cache.put(&key, "{}");
        // Same content, older extractor version: a different file name,
        // so the lookup for today's key never sees it.
        let old = key.replace(&format!("-v{EXTRACTOR_VERSION}"), "-v0");
        let dir = cache_dir(&root);
        std::fs::rename(dir.join(format!("{key}.json")), dir.join(format!("{old}.json")))
            .expect("rename to old-version name");
        assert_eq!(cache.get(&key), None, "old-version entry must miss");
        let _ = std::fs::remove_dir_all(&root);
    }
}
