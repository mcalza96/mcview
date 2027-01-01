//! Per-file facts cache on disk (T-RUST-10A (c); key derived from the
//! extractor's code since T-RUST-18R).
//!
//! One entry per source file, under `<root>/.mcview/cache/`, packed into a
//! single file `pack.frm` (T-RUST-19E, uncompressed since retorno-2): a binary frame
//! (`magic + count + (klen, key, vlen, value)*`, T-RUST-19E-retorno-2)
//! of `key → value`, not compressed as a whole. The key is
//! `<sha256(content)>-<EXTRACTOR_CODE_HASH>-<sha256(relpath)[..16]>`; the
//! value is the file's facts in canonical JSON, minified on the write path
//! and then stored per top-level field (T-OPT-08: `MCF3` + canonical hash +
//! one deflated chunk per field, see [`facts_bytes`]; a reader inflates only
//! the fields it asks for. The canonical hash is sha256 of a prefix plus the
//! compact text itself, no identity compression pass (T-OPT-16): each file's
//! facts are deflated exactly once, when stored). The readers expand it
//! back to the same text, which `collect` parses to facts exactly as
//! before. A pack that is not this frame is a miss.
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
//! ignored by construction. A hit needs no re-extract: `collect` parses
//! the (minified) text to facts — cached and uncached facts stay identical.
//!
//! Every run ends with a sweep (`flush`): only the keys this run actually
//! saw (hits + fresh puts) are written back. Entries from another
//! extractor build, files that no longer exist, and keys for changed
//! content are dropped — they are guaranteed misses, so keeping them only
//! costs bytes. The sweep never leaves the cache worse than a miss: the
//! pack is written to a temp file and renamed over the old one in the same
//! directory (readers only ever see a whole old or whole new pack), and
//! every failure anywhere is a miss — `collect` falls back to extracting.
//!
//! Invariants:
//! - The key covers the exact bytes and the extractor's code hash, so a
//!   hit is valid by construction; a changed file or a changed extractor
//!   simply misses and re-extracts.
//! - Writes are rename-atomic (temp file + rename in the same directory),
//!   so a concurrent or killed run never leaves a torn entry behind; a
//!   torn pack would only ever be a miss anyway, never wrong facts.
//! - Every failure is a miss: unreadable cache, unwritable dir, corrupt
//!   entry — `collect` falls back to extracting. The cache can only make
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
//!
//! Seeding (T-OPT-14): a linked git worktree with no pack of its own reads
//! the main checkout's pack as a seed instead of starting empty. The key is
//! content + extractor + relpath, so an entry for an identical file is a hit
//! by construction; the main checkout is only ever read (never written,
//! locked or deleted), the seed passes through the same filters as a local
//! pack, and the closing sweep still writes only this tree's own pack.
//! `MCVIEW_EXTRACT_NO_CACHE=1` and `--reindex` (which builds this tree's own
//! cache) do not seed.

use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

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

/// Magic + version of the T-RUST-19E-retorno-2 binary frame. The pack is
/// this framing as is: decoding is `memcpy`-speed (no escape processing of
/// ~20 MB of embedded JSON strings) and every truncation fails a bounds
/// check — a miss, never wrong facts. So is a pack without the magic.
const PACK_MAGIC: &[u8; 8] = b"MCVPACK1";

/// Magic + version of one stored facts value (T-OPT-08; bumped by
/// T-OPT-16; `MCF4` by T-RUST-19EY, whose per-file cost tables an
/// `MCF3` value cannot carry): `MCF4`, then the canonical hash (32 bytes), a chunk count and
/// one deflated chunk per top-level field. A reader asks for the fields it
/// needs and inflates only those: the saved facts are dominated by one
/// field (`ref_sites` is ~86 % of a real repo), so decoding everything to
/// use a fraction is the cost this format removes. The header hash changed
/// rule with the bump (see [`FACTS_IDENTITY_PREFIX`]), so an `MCF2` value —
/// whose hash was computed over a deflated copy of the text — is never
/// served as if it were `MCF3`: it is a miss and gets re-extracted, exactly
/// like an `MCF1` value.
const FACTS_MAGIC: &[u8; 4] = b"MCF4";

/// Domain-separating prefix of the canonical hash ([`facts_hash`]): the
/// hash of a file's facts is sha256(prefix + compact JSON text), computed
/// straight from the text with no compression pass (T-OPT-16). The trailing
/// NUL makes the prefix/text split unambiguous. One place computes it, so
/// cold, warm and cache-disabled runs all name a file identically.
const FACTS_IDENTITY_PREFIX: &[u8] = b"mcview-facts-v3\0";

/// Deflate level for stored facts. rscode's 140 MB of facts: level 1 →
/// 17,8 MB compressing in 0,40 s and expanding in 0,33 s; level 6 →
/// 12,1 MB in 1,80 s and 0,24 s. Compression happens once per miss (in the
/// parallel extract loop), expansion on every warm hit: the slower write
/// buys the faster read.
const FACTS_LEVEL: u32 = 6;

/// The stored form of one file's facts: [`FACTS_MAGIC`], the canonical hash,
/// and one deflated chunk per top-level JSON field (see [`facts_bytes`]).
/// Deterministic for the same text, which is what lets the per-file hash be
/// [`facts_hash_hex`] of the text both cold (just encoded) and warm (read
/// back from the header). The text is deflated once per field here; the
/// hash needs no compressed copy of it (T-OPT-16).
pub fn facts_bytes(compacted: &str) -> Vec<u8> {
    let hash = facts_hash(compacted);
    // One chunk per top-level field, raw text preserved and in the original
    // order (a canonical value round-trips byte-identical). Anything that is
    // not a JSON object is stored as one unnamed chunk, so `facts_text`
    // still returns it as-is.
    let chunks: Vec<(String, Vec<u8>)> = match split_object(compacted) {
        Some(members) => members
            .into_iter()
            .map(|(k, v)| (k.to_owned(), deflate_text(v)))
            .collect(),
        None => vec![(String::new(), deflate_text(compacted))],
    };
    let payload: usize = chunks.iter().map(|(k, c)| k.len() + c.len()).sum();
    let mut out = Vec::with_capacity(4 + 32 + 2 + chunks.len() * 6 + payload);
    out.extend_from_slice(FACTS_MAGIC);
    out.extend_from_slice(&hash);
    out.extend_from_slice(&(chunks.len() as u16).to_le_bytes());
    for (k, c) in &chunks {
        out.extend_from_slice(&(k.len() as u16).to_le_bytes());
        out.extend_from_slice(k.as_bytes());
        out.extend_from_slice(&(c.len() as u32).to_le_bytes());
    }
    for (_, c) in &chunks {
        out.extend_from_slice(c);
    }
    out
}

fn deflate_text(text: &str) -> Vec<u8> {
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::new(FACTS_LEVEL));
    enc.write_all(text.as_bytes())
        .expect("facts encode into memory");
    enc.finish().expect("facts encode into memory")
}

/// The members of a JSON object as `(raw key, raw value)` slices, in the
/// original order and with the original bytes: reassembling them reproduces
/// the text exactly. `None` when `text` is not one whole JSON object.
fn split_object(text: &str) -> Option<Vec<(&str, &str)>> {
    let bytes = text.as_bytes();
    let mut i = 0;
    let skip_ws = |i: &mut usize| {
        while matches!(bytes.get(*i), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            *i += 1;
        }
    };
    skip_ws(&mut i);
    if bytes.get(i) != Some(&b'{') {
        return None;
    }
    i += 1;
    let mut out = Vec::new();
    loop {
        skip_ws(&mut i);
        match bytes.get(i) {
            Some(b'}') => {
                i += 1;
                break;
            }
            Some(b'"') => {}
            _ => return None,
        }
        let key_start = i + 1;
        i += 1;
        while let Some(&b) = bytes.get(i) {
            match b {
                b'\\' => i += 2,
                b'"' => break,
                _ => i += 1,
            }
        }
        if bytes.get(i) != Some(&b'"') {
            return None;
        }
        let key = &text[key_start..i];
        i += 1;
        skip_ws(&mut i);
        if bytes.get(i) != Some(&b':') {
            return None;
        }
        i += 1;
        skip_ws(&mut i);
        let val_start = i;
        let mut depth = 0usize;
        let mut in_str = false;
        while let Some(&b) = bytes.get(i) {
            if in_str {
                match b {
                    b'\\' => i += 1,
                    b'"' => in_str = false,
                    _ => {}
                }
            } else {
                match b {
                    b'"' => in_str = true,
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        if depth == 0 {
                            break;
                        }
                        depth -= 1;
                    }
                    b',' if depth == 0 => break,
                    _ => {}
                }
            }
            i += 1;
        }
        if i == val_start {
            return None;
        }
        out.push((key, &text[val_start..i]));
        skip_ws(&mut i);
        match bytes.get(i) {
            Some(b',') => i += 1,
            Some(b'}') => {
                i += 1;
                break;
            }
            _ => return None,
        }
    }
    skip_ws(&mut i);
    (i == bytes.len()).then_some(out)
}

/// Whether a raw JSON key text names `name` (unescaping only when needed).
fn key_is(raw: &str, name: &str) -> bool {
    if raw == name {
        return true;
    }
    if !raw.contains('\\') {
        return false;
    }
    serde_json::from_str::<String>(&format!("\"{raw}\"")).is_ok_and(|k| k == name)
}

/// The canonical hash of one file's facts: sha256 of
/// [`FACTS_IDENTITY_PREFIX`] plus the compact JSON text, uncompressed
/// (T-OPT-16). This is the one place the identity is computed: storing
/// ([`facts_bytes`]), the warm header read and the cache-disabled path all
/// derive the same value from the same text.
pub fn facts_hash(compacted: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(FACTS_IDENTITY_PREFIX);
    h.update(compacted.as_bytes());
    h.finalize().into()
}

/// [`facts_hash`] in hex, the per-file hash `collect` reports.
pub fn facts_hash_hex(compacted: &str) -> String {
    hex(&facts_hash(compacted))
}

/// Header and chunks of one stored value: the canonical hash plus
/// `(field name, deflated text)` in stored order.
struct FactsFrame<'a> {
    hash: [u8; 32],
    chunks: Vec<(&'a str, &'a [u8])>,
}

fn facts_frame(stored: &[u8]) -> Option<FactsFrame<'_>> {
    if stored.get(..4) != Some(FACTS_MAGIC.as_slice()) {
        return None;
    }
    let hash: [u8; 32] = stored.get(4..36)?.try_into().ok()?;
    let n = u16::from_le_bytes(stored.get(36..38)?.try_into().ok()?) as usize;
    let mut pos = 38;
    let mut lens: Vec<(&str, usize)> = Vec::with_capacity(n);
    for _ in 0..n {
        let klen = u16::from_le_bytes(stored.get(pos..pos + 2)?.try_into().ok()?) as usize;
        pos += 2;
        let k = std::str::from_utf8(stored.get(pos..pos + klen)?).ok()?;
        pos += klen;
        let vlen = u32::from_le_bytes(stored.get(pos..pos + 4)?.try_into().ok()?) as usize;
        pos += 4;
        lens.push((k, vlen));
    }
    let mut chunks = Vec::with_capacity(n);
    for (k, vlen) in lens {
        let v = stored.get(pos..pos + vlen)?;
        pos += vlen;
        chunks.push((k, v));
    }
    if pos != stored.len() {
        return None;
    }
    Some(FactsFrame { hash, chunks })
}

fn inflate_chunk(bytes: &[u8]) -> Option<String> {
    let mut out = String::new();
    DeflateDecoder::new(bytes).read_to_string(&mut out).ok()?;
    Some(out)
}

/// Inverse of [`facts_bytes`]: the compact JSON text, reassembled from its
/// chunks in stored order. `None` when the value carries another
/// magic, an old format, or a corrupt stream — the caller treats it as a
/// miss and re-extracts, never as wrong facts.
pub fn facts_text(stored: &[u8]) -> Option<String> {
    let frame = facts_frame(stored)?;
    if let [(name, bytes)] = frame.chunks.as_slice() {
        if name.is_empty() {
            return inflate_chunk(bytes);
        }
    }
    let mut out = String::from("{");
    for (i, (k, v)) in frame.chunks.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        out.push_str(k);
        out.push_str("\":");
        out.push_str(&inflate_chunk(v)?);
    }
    out.push('}');
    Some(out)
}

/// One top-level field of a stored value, inflated on demand: `Some(Some(text))`
/// when present, `Some(None)` when absent, `None` when the value is corrupt or
/// not this format. A subset reader pays only for the fields it asks for.
pub fn facts_field(stored: &[u8], name: &str) -> Option<Option<String>> {
    let frame = facts_frame(stored)?;
    match frame.chunks.iter().find(|(k, _)| key_is(k, name)) {
        Some((_, bytes)) => inflate_chunk(bytes).map(Some),
        None => Some(None),
    }
}

/// The canonical hash carried in the header ([`facts_hash_hex`] of the
/// compact text): the per-file hash the warm run reports without decoding
/// anything.
pub fn facts_identity_hash(stored: &[u8]) -> Option<String> {
    let frame = facts_frame(stored)?;
    Some(frame.hash.iter().map(|b| format!("{b:02x}")).collect())
}

/// One stored value, classified by format:
/// - empty: a cached omission (the extractor emitted nothing);
/// - [`FACTS_MAGIC`]: this build's facts, kept as opaque bytes;
/// - anything else under a live key: the old facts format (plain JSON
///   text) — dropped, so it re-extracts instead of serving stale bytes;
/// - anything else under a derived key: an opaque blob (a v2 JSON text or
///   the v3 binary), carried for its own reader to validate.
fn classify_value(key: &str, v: &[u8]) -> Option<Value> {
    if v.is_empty() {
        return Some(Value::Text(Arc::from("")));
    }
    if v.starts_with(FACTS_MAGIC) {
        return Some(Value::Bytes(Arc::from(v)));
    }
    if key_is_live(key) {
        return None;
    }
    Some(match std::str::from_utf8(v) {
        Ok(s) => Value::Text(Arc::from(s)),
        Err(_) => Value::Bytes(Arc::from(v)),
    })
}

/// One stored value: facts as opaque bytes ([`facts_bytes`]: magic, hash
/// and one deflated chunk per field), other text as UTF-8 (`Arc<str>`, so a
/// hit only bumps a counter), derived blobs as opaque bytes too. The frame
/// layout is unchanged (a value is just bytes); the magic tells facts from
/// the binary `index-v3` blob, and plain UTF-8 is the legacy text format.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Text(Arc<str>),
    Bytes(Arc<[u8]>),
}

impl Value {
    /// The stored bytes, whatever the variant.
    pub fn as_bytes(&self) -> &[u8] {
        match self {
            Value::Text(s) => s.as_bytes(),
            Value::Bytes(b) => b,
        }
    }
}

/// Canonical compact form of one stored value, applied in [`put`](DiskCache::put):
/// the pack carries minified JSON (fewer bytes on disk, and faster inner
/// parses on warm runs — the reader parses the same bytes the per-file
/// format made it parse anyway). `""` (cached omission) passes through;
/// an unparseable value is stored as-is — the write path never loses data.
///
/// Also the normalization behind per-file hashes: `collect` hashes the
/// compacted text, so a cold run (fresh pretty text) and a warm run (the
/// same text read back minified) hash identically and the derived blob
/// keeps hitting across the cold/warm boundary.
pub fn compact_value(v: &str) -> String {
    if v.is_empty() {
        return String::new();
    }
    match serde_json::from_str::<serde_json::Value>(v) {
        Ok(val) => serde_json::to_string(&val).unwrap_or_else(|_| v.to_owned()),
        Err(_) => v.to_owned(),
    }
}

/// `magic + u32 LE count + per entry (u32 LE klen, key, u32 LE vlen,
/// value)`. Values arrive already normalized ([`DiskCache::put`]). The frame
/// carries a value as raw bytes: text for file facts, binary for the
/// derived blob.
fn encode_frame(map: &BTreeMap<String, Value>) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + 4 + map.len() * 64);
    out.extend_from_slice(PACK_MAGIC);
    out.extend_from_slice(&(map.len() as u32).to_le_bytes());
    for (k, v) in map {
        out.extend_from_slice(&(k.len() as u32).to_le_bytes());
        out.extend_from_slice(k.as_bytes());
        let v = v.as_bytes();
        out.extend_from_slice(&(v.len() as u32).to_le_bytes());
        out.extend_from_slice(v);
    }
    out
}

/// Strict decode of [`encode_frame`]: any truncation, bad UTF-8 key,
/// unknown magic or trailing garbage yields `None` — the caller treats it
/// as a miss. A foreign key is skipped. A value that is not UTF-8 is kept as binary, never dropped.
fn decode_frame(bytes: &[u8]) -> Option<BTreeMap<String, Value>> {
    if bytes.get(..8) != Some(PACK_MAGIC.as_slice()) {
        return None;
    }
    let mut pos = 8;
    let read_u32 = |pos: &mut usize| -> Option<u32> {
        let b: [u8; 4] = bytes.get(*pos..*pos + 4)?.try_into().ok()?;
        *pos += 4;
        Some(u32::from_le_bytes(b))
    };
    let n = read_u32(&mut pos)? as usize;
    if n > 1_000_000 {
        return None;
    }
    let mut map = BTreeMap::new();
    for _ in 0..n {
        let klen = read_u32(&mut pos)? as usize;
        let k = bytes.get(pos..pos + klen)?;
        pos += klen;
        let vlen = read_u32(&mut pos)? as usize;
        let v = bytes.get(pos..pos + vlen)?;
        pos += vlen;
        let k = std::str::from_utf8(k).ok()?;
        if key_is_kept(k) {
            if let Some(v) = classify_value(k, v) {
                map.insert(k.to_owned(), v);
            }
        }
    }
    if pos != bytes.len() {
        return None;
    }
    Some(map)
}

/// `(mtime_ns, len)` of `path`: the cheap half of a pack signature. A
/// rename-atomic writer always lands with a fresh mtime, so matching
/// mtime+len means the bytes we read are still the bytes on disk — and a
/// match lets `flush` skip the re-read + re-parse of the whole pack.
fn stat_sig(path: &Path) -> Option<(u128, u64)> {
    if !mcview_facts::state_path_ok(path) {
        return None;
    }
    let m = std::fs::metadata(path).ok()?;
    let ns = m
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((ns, m.len()))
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
/// Uncompressed frame on purpose (T-RUST-19E-retorno-2): warm runs are
/// inflate-bound with gzip (miniz decodes ~200 MB/s; 13 MB of facts cost
/// ~65 ms every run), while a straight read + `memcpy`-speed decode
/// costs ~15 ms. ~13 MB on this repo is inside the ticket's slack, and
/// still one file and fewer bytes than the per-file format it replaces.
pub const PACK_NAME: &str = "pack.frm";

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

/// Derived blobs (`index-v<N>-<hash>`, owned by `crates/index`) share the
/// pack. They are opaque here: the reader validates version and content,
/// so carrying them is at worst a miss. The sweep never drops them — no
/// file walk observes them, so they are never in any `live` set; dropping
/// "unseen" keys would delete them on every run and force a rebuild of
/// the derivations each time (the warm-run cost of T-RUST-19E).
fn key_is_derived(key: &str) -> bool {
    let mut parts = key.split('-');
    matches!(
        (parts.next(), parts.next(), parts.next(), parts.next()),
        (Some("index"), Some(_), Some(_), None)
    )
}

/// What the pack may hold: today's file keys plus derived blobs. Anything
/// else is filtered at load and dies at the next write.
fn key_is_kept(key: &str) -> bool {
    key_is_live(key) || key_is_derived(key)
}

/// In-memory state: the pack as loaded (`map`, whose values are
/// reference-counted so a warm `get` only bumps a counter under the
/// lock and copies outside it — a 70 KB `String` clone under a global
/// mutex convoys under load), which of its keys were already there
/// (`base`: the merge/sweep snapshot), which keys this run actually saw
/// (`live`: the closing sweep only drops `base` keys outside it, so a
/// concurrent writer's newcomers are carried, never deleted).
#[derive(Default)]
struct State {
    loaded: bool,
    map: BTreeMap<String, Value>,
    base: BTreeSet<String>,
    live: BTreeSet<String>,
    /// Filesystem identity of the pack around our load (`mtime_ns`, len,
    /// verified with a stat before AND after the read): when it still
    /// matches at write time, the disk holds exactly the bytes we parsed
    /// and the write paths merge over memory — no re-read, no re-parse.
    /// `None` whenever the pack was absent or moved under our read: the
    /// slow path (re-read) always applies then.
    loaded_stat: Option<(u128, u64)>,
    /// Set by any `get`/`put`: the instance actually observed keys. A
    /// `flush` from an instance that observed nothing (empty walk: a
    /// language filter matching nothing) writes nothing — it saw a subset it cannot judge, and
    /// sweeping would wipe another view's keys.
    touched: bool,
    /// Set by `put`/`put_unique_by_prefix_bytes` only: this instance added
    /// entries that no explicit [`DiskCache::flush`] has persisted yet.
    /// `get`-only instances (e.g. `reindex`, disabled runs) never write
    /// on drop — they added nothing, so there is nothing to persist.
    dirty: bool,
    /// Prefix → the one key this instance wrote for it through
    /// [`DiskCache::put_unique_by_prefix_bytes`]. The slow paths
    /// merge over a fresh read of the pack, which still carries the
    /// siblings already dropped from memory; re-applying the retention
    /// there keeps exactly one blob per prefix (T-RUST-19AU).
    unique: BTreeMap<String, String>,
}

/// The on-disk cache rooted at one project's `<root>/.mcview/cache`.
pub struct DiskCache {
    dir: PathBuf,
    /// The main checkout's pack to read as a seed, resolved at most once:
    /// only for a linked git worktree that has no pack of its own (so the
    /// `git` call never runs on the warm path), and never when the cache is
    /// off or the instance was built without seeding (`--reindex`).
    seed: OnceLock<Option<PathBuf>>,
    /// Whether this instance may seed from the main checkout at all.
    use_seed: bool,
    /// Nothing this instance holds ever reaches the disk.
    read_only: bool,
    state: Mutex<State>,
}

impl DiskCache {
    pub fn new(root: &Path) -> Self {
        Self::with_seed(root, true)
    }

    /// For maintenance runs (`--reindex`): never reads another checkout's
    /// pack, so the cache it reports on is this tree's own.
    pub fn without_seed(root: &Path) -> Self {
        Self::with_seed(root, false)
    }

    /// The pack exactly as it is: no seed, and no write, sweep or temp
    /// cleanup, whatever is put in this instance.
    pub fn read_only(root: &Path) -> Self {
        let mut cache = Self::with_seed(root, false);
        cache.read_only = true;
        cache
    }

    fn with_seed(root: &Path, use_seed: bool) -> Self {
        DiskCache {
            dir: cache_dir(root),
            seed: OnceLock::new(),
            use_seed,
            read_only: false,
            state: Mutex::new(State::default()),
        }
    }

    /// In tests: pin the seed path so the loading and sweeping rules can be
    /// exercised without a git worktree (the real resolution is covered by
    /// the CLI's worktree tests).
    #[cfg(test)]
    fn seeded(root: &Path, seed: PathBuf) -> Self {
        let cache = Self::new(root);
        let _ = cache.seed.set(Some(seed));
        cache
    }

    fn pack_path(&self) -> PathBuf {
        self.dir.join(PACK_NAME)
    }

    /// The main checkout's pack, when this tree is a linked git worktree
    /// with no pack of its own. Read-only: the worktree never writes,
    /// locks or deletes anything there.
    fn seed_pack(&self) -> Option<&Path> {
        if !self.use_seed
            || cache_disabled()
            || !mcview_facts::state_path_ok(&self.pack_path())
            || self.pack_path().is_file()
        {
            return None;
        }
        self.seed.get_or_init(|| self.find_seed_pack()).as_deref()
    }

    fn find_seed_pack(&self) -> Option<PathBuf> {
        // `<dir>` is `<root>/.mcview/cache`.
        let root = self.dir.parent()?.parent()?;
        let (top, main_top) = mcview_facts::worktree::worktree_tops(root)?;
        let root = mcview_facts::worktree::canon(root)?;
        let rel = root.strip_prefix(&top).ok()?;
        let pack = cache_dir(&main_top.join(rel)).join(PACK_NAME);
        (mcview_facts::state_path_ok(&pack) && pack.is_file()).then_some(pack)
    }

    /// Load the pack once (under the caller's lock). Garbage bytes, a
    /// foreign shape, and entries from another extractor build all end up
    /// as an empty map — a miss, never wrong facts. Derived blobs
    /// (`index-v<N>-<hash>`) are carried opaquely; their reader checks
    /// version and content before trusting them.
    ///
    /// With no pack of its own, a linked worktree reads the main
    /// checkout's as a seed (see [`seed_pack`](Self::seed_pack)): same key
    /// space (content + extractor + relpath), same filters as a local pack,
    /// and the closing sweep still writes only this tree's own pack.
    fn ensure_loaded_locked(&self, state: &mut State) {
        if state.loaded {
            return;
        }
        state.loaded = true;
        let pack = self.pack_path();
        // A write landing between our read and our stat would leave a
        // `loaded_stat` newer than the bytes we parsed — and a later fast
        // path would then merge over stale memory while dropping the
        // writer's keys. Two stats (before + after) close that window: a
        // match means nothing moved under the read. Reading a seed leaves
        // both `None` (no local pack), so the sweep takes its slow path.
        let before = stat_sig(&pack);
        let source = match before {
            Some(_) => pack.as_path(),
            None => self.seed_pack().unwrap_or(pack.as_path()),
        };
        let map = Self::read_pack_filtered(source);
        let after = stat_sig(&pack);
        state.loaded_stat = if before == after { before } else { None };
        state.base = map.keys().cloned().collect();
        state.map = map;
    }

    /// The pack as it is on disk RIGHT NOW, filtered. The merge source for
    /// every write, so a concurrent writer's keys are never lost to an
    /// instance holding a stale snapshot. Unreadable or not a frame
    /// ([`encode_frame`]): empty, like any miss.
    fn read_pack_filtered(pack: &Path) -> BTreeMap<String, Value> {
        if !mcview_facts::state_path_ok(pack) {
            return BTreeMap::new();
        }
        std::fs::read(pack)
            .ok()
            .and_then(|bytes| decode_frame(&bytes))
            .unwrap_or_default()
    }

    /// The entry for `key`, shared not copied, marking it live. One choke
    /// point for the readers below: exactly one lock and one
    /// reference-count bump, never a copy of the value.
    fn lookup(&self, key: &str) -> Option<Value> {
        let mut state = self.state.lock().ok()?;
        self.ensure_loaded_locked(&mut state);
        state.touched = true;
        let hit = state.map.get(key).cloned();
        if hit.is_some() {
            state.live.insert(key.to_owned());
        }
        hit
    }

    /// `Some(text)` on a hit — the empty string is a cached omission
    /// (the extractor emitted nothing for that content), otherwise the
    /// facts are expanded from their stored form. `None` on any miss or
    /// problem. A hit marks the key live for the closing sweep.
    /// Only a reference-count bump happens under the lock; the expansion
    /// happens outside it, so parallel warm gets never convoy.
    pub fn get(&self, key: &str) -> Option<String> {
        match self.lookup(key)? {
            Value::Text(s) => Some(s.to_string()),
            Value::Bytes(b) => facts_text(&b),
        }
    }

    /// Zero-copy read for a derived blob: the `Arc` keeps the bytes alive
    /// while the caller decodes outside the lock. Binary entries come back as
    /// stored; a text entry (a v2 blob written by an older build) is
    /// returned as its UTF-8 bytes. Marks live exactly like [`get`](Self::get).
    pub fn get_bytes(&self, key: &str) -> Option<Arc<[u8]>> {
        match self.lookup(key)? {
            Value::Bytes(b) => Some(b),
            Value::Text(s) => Some(Arc::from(s.as_bytes())),
        }
    }

    /// Point-in-time view of the loaded pack for hot loops: one lock,
    /// then the caller works lock-free (no per-file mutex, so parallel
    /// warm gets never convoy — that cost 4× under load). Values are
    /// reference-counted: the snapshot shares the bytes, no ~13 MB copy.
    /// Marks the instance touched but no key live — pair with
    /// [`note_live`](Self::note_live) before [`flush`](Self::flush).
    pub fn snapshot(&self) -> BTreeMap<String, Value> {
        let mut state = match self.state.lock() {
            Ok(s) => s,
            Err(_) => return BTreeMap::new(),
        };
        self.ensure_loaded_locked(&mut state);
        state.touched = true;
        state.map.clone()
    }

    /// Bulk live-marking for snapshot readers: the keys this run actually
    /// observed (hits; puts mark themselves). One lock for the whole run
    /// instead of one per file. The closing [`flush`](Self::flush) sweeps
    /// `base − live`, so report every observed key or the sweep eats it.
    pub fn note_live(&self, keys: impl IntoIterator<Item = String>) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        state.touched = true;
        state.live.extend(keys);
    }

    /// Store one entry (facts text, or `""` for an omission). The value
    /// is normalized ([`compact_value`]) and compressed to its stored form
    /// before the lock: one choke point, so the pack, the hashes and every
    /// reader agree on the stored bytes no matter who puts, and the
    /// compression never runs under the global mutex.
    /// In-memory only; `flush` persists.
    /// Best-effort: a poisoned lock just drops — the next run re-extracts.
    pub fn put(&self, key: &str, text: &str) {
        let normalized = compact_value(text);
        let value = if normalized.is_empty() {
            Value::Text(Arc::from(""))
        } else {
            Value::Bytes(Arc::from(facts_bytes(&normalized)))
        };
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        self.ensure_loaded_locked(&mut state);
        state.map.insert(key.to_owned(), value);
        state.live.insert(key.to_owned());
        state.touched = true;
        state.dirty = true;
    }

    /// Store an already-compacted facts value without re-normalizing: the
    /// caller guarantees `text == compact_value(pretty)`. Hot bulk writers
    /// (`collect`) compact once and store here — routing through [`put`]
    /// would parse + serialize the ~70 KB value a second time on every
    /// cold miss. Returns the bytes the pack now holds for `key` (the
    /// caller hashes them: the per-file hash is [`facts_hash_hex`] of the
    /// compacted text, identical cold and warm). All other callers keep using
    /// [`put`].
    pub fn put_precompacted(&self, key: &str, compacted: &str) -> Arc<[u8]> {
        let value: Arc<[u8]> = if compacted.is_empty() {
            Arc::from(&[][..])
        } else {
            Arc::from(facts_bytes(compacted))
        };
        let Ok(mut state) = self.state.lock() else {
            return value;
        };
        self.ensure_loaded_locked(&mut state);
        state.map.insert(
            key.to_owned(),
            if value.is_empty() {
                Value::Text(Arc::from(""))
            } else {
                Value::Bytes(value.clone())
            },
        );
        state.live.insert(key.to_owned());
        state.touched = true;
        state.dirty = true;
        value
    }

    /// Same uniqueness rule for a raw binary value (the `index-v3` derived
    /// blob): stored byte for byte, never normalized.
    pub fn put_unique_by_prefix_bytes(&self, prefix: &str, key: &str, value: &[u8]) {
        self.put_unique(prefix, key, Value::Bytes(Arc::from(value)));
    }

    /// One entry under `prefix`, dropping every sibling: the new blob
    /// supersedes them, so the pack stays bounded instead of keeping one
    /// blob per facts-hash ever seen.
    fn put_unique(&self, prefix: &str, key: &str, value: Value) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        self.ensure_loaded_locked(&mut state);
        state.map.insert(key.to_owned(), value);
        state.map.retain(|k, _| k == key || !k.starts_with(prefix));
        state.unique.insert(prefix.to_owned(), key.to_owned());
        state.live.insert(key.to_owned());
        state.touched = true;
        state.dirty = true;
    }

    /// Keep only the key this instance wrote for each unique prefix:
    /// a fresh read of the pack still carries the siblings dropped in
    /// memory, and the slow paths write that read back. Prefixes this
    /// instance never wrote are left alone — another process may own
    /// them. Returns whether anything was dropped.
    fn retain_unique_prefixes(state: &State, map: &mut BTreeMap<String, Value>) -> bool {
        let mut removed = false;
        for (prefix, key) in &state.unique {
            let before = map.len();
            map.retain(|k, _| k == key || !k.starts_with(prefix));
            removed |= map.len() != before;
        }
        removed
    }

    /// The pack file still carries exactly the bytes we loaded (same
    /// mtime+len verified around our read, still same now): no concurrent
    /// writer landed, so the fresh disk map equals our load snapshot and
    /// merging over memory is exact — no re-read, no re-parse.
    fn pack_unchanged_since_load(&self, state: &State) -> bool {
        match state.loaded_stat {
            Some(sig) => stat_sig(&self.pack_path()).is_some_and(|s| s == sig),
            None => false,
        }
    }

    /// End-of-run sweep (T-RUST-19E T0, fixed T-RUST-19E-retorno): merge
    /// this run's puts over whatever the pack holds on disk NOW (a
    /// concurrent writer's newcomers are carried, never deleted), then
    /// drop only what THIS instance saw go stale — keys in its load
    /// snapshot that it never observed live this run (another extractor
    /// build is already gone: filtered at load; deleted files and
    /// changed-content keys die here). Derived blobs are never dropped:
    /// no walk observes them. An instance that observed nothing (empty
    /// walk, no puts) with no stale keys and no concurrent change writes
    /// nothing at all — a warm run leaves the pack byte-identical.
    /// Only valid for instances that observed the whole wanted set this
    /// run (`collect`): a partial instance must never sweep.
    /// Every failure is swallowed — the cache only ever costs time.
    pub fn flush(&self) {
        if self.read_only {
            return;
        }
        let merged = match self.state.lock() {
            Ok(mut state) => {
                self.ensure_loaded_locked(&mut state);
                // Observed nothing (empty walk): not ours to judge — leave
                // the pack alone, only sweep temp leftovers below.
                if !state.touched {
                    state.dirty = false;
                    None
                } else if self.pack_unchanged_since_load(&state) {
                    // Fast path (warm runs): the disk still holds what we
                    // loaded, so the fresh map equals our snapshot and the
                    // merge is our in-memory map minus our own stale keys.
                    // Same result as the slow path below, with no second
                    // read + parse of the whole pack — and no
                    // ~20 MB map clone: the sweep drops keys in place and
                    // only a real write clones.
                    let stale: Vec<String> = state
                        .base
                        .difference(&state.live)
                        .filter(|k| !key_is_derived(k))
                        .cloned()
                        .collect();
                    let mut swept = false;
                    for k in &stale {
                        swept |= state.map.remove(k).is_some();
                    }
                    let skip = !state.dirty && !swept;
                    state.base = state.map.keys().cloned().collect();
                    state.dirty = false;
                    state.unique.clear();
                    if skip {
                        None
                    } else {
                        Some(state.map.clone())
                    }
                } else {
                let fresh = Self::read_pack_filtered(&self.pack_path());
                // Merge over the fresh pack; our puts win (same key always
                // carries the same value — both sides derive it from the
                // same bytes — so there is no real conflict to resolve).
                let mut merged = fresh;
                for (k, v) in state.map.iter() {
                    merged.insert(k.clone(), v.clone());
                }
                // Sweep only our own stale keys; derived blobs are carried.
                let stale: Vec<String> = state
                    .base
                    .difference(&state.live)
                    .filter(|k| !key_is_derived(k))
                    .cloned()
                    .collect();
                let mut swept = false;
                for k in &stale {
                    swept |= merged.remove(k).is_some();
                }
                // The fresh read still holds the siblings this instance
                // dropped from memory when it wrote its unique blob:
                // keep one per prefix here too, or the slow path revives
                // them (T-RUST-19AU, candado (a)).
                let pruned = Self::retain_unique_prefixes(&state, &mut merged);
                // Skip the rewrite when nothing changed: no puts and
                // nothing swept. The slow path already runs on a fresh
                // read, so there is nothing else to persist — a warm run
                // leaves the pack — mtime included — untouched.
                let skip = !state.dirty && !swept && !pruned;
                state.map = merged.clone();
                state.base = merged.keys().cloned().collect();
                state.dirty = false;
                state.unique.clear();
                if skip {
                    None
                } else {
                    Some(merged)
                }
                }
            }
            Err(_) => return,
        };
        if let Some(merged) = merged {
            self.write_pack_map(&merged);
        }
        self.sweep_temp();
    }

    /// Same as the flush write below, for an already-merged map.
    /// Values leave normalized ([`put`](Self::put)); the frame goes to
    /// disk raw — warm runs are inflate-bound with gzip, and the frame
    /// decodes at `memcpy` speed. Atomic rename, same as before.
    fn write_pack_map(&self, map: &BTreeMap<String, Value>) {
        let raw = encode_frame(map);
        if mcview_facts::create_state_dir(&self.dir).is_err() {
            return;
        }
        if !mcview_facts::state_path_ok(&self.pack_path()) {
            return;
        }
        let tmp = self.dir.join(format!(".tmp-pack-{}", std::process::id()));
        if !mcview_facts::state_path_ok(&tmp) {
            return;
        }
        if std::fs::write(&tmp, &raw).is_ok() {
            let _ = std::fs::rename(&tmp, self.pack_path());
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    /// Union-write without sweeping: merge this instance's puts over the
    /// pack as it stands on disk NOW and write back. No key this instance
    /// saw is dropped, and keys a concurrent sweep deliberately removed
    /// (in our snapshot, gone from disk, never observed live here) are not
    /// resurrected. Safe for instances that saw only a subset — a
    /// concurrent sweep may have removed stale keys meanwhile; they come
    /// back here and die at the next sweep — misses, never wrong.
    fn persist_union(&self) {
        let merged = match self.state.lock() {
            Ok(mut state) => {
                self.ensure_loaded_locked(&mut state);
                let fresh = Self::read_pack_filtered(&self.pack_path());
                let fresh_keys: BTreeSet<String> = fresh.keys().cloned().collect();
                // Keys the disk deliberately dropped after we loaded (a
                // concurrent sweep): not ours to bring back — unless we
                // observed them live this run.
                let dropped: BTreeSet<String> = state
                    .base
                    .difference(&fresh_keys)
                    .filter(|k| !state.live.contains(*k))
                    .cloned()
                    .collect();
                let mut merged = fresh;
                let mut changed = false;
                for (k, v) in state.map.iter() {
                    if dropped.contains(k) {
                        continue;
                    }
                    match merged.get(k) {
                        Some(ev) if ev == v => {}
                        _ => {
                            merged.insert(k.clone(), v.clone());
                            changed = true;
                        }
                    }
                }
                // Same as the slow flush path: a fresh read revives the
                // siblings of a unique blob this instance wrote.
                changed |= Self::retain_unique_prefixes(&state, &mut merged);
                state.base = merged.keys().cloned().collect();
                state.dirty = false;
                state.unique.clear();
                if !changed {
                    None
                } else {
                    Some(merged)
                }
            }
            Err(_) => return,
        };
        if let Some(merged) = merged {
            self.write_pack_map(&merged);
        }
    }

    /// Delete temp leftovers of a killed run. A concurrent writer's file
    /// deleted here is just a miss there — never wrong facts.
    fn sweep_temp(&self) {
        if !mcview_facts::state_path_ok(&self.dir) {
            return;
        }
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_symlink()) {
                continue;
            }
            if entry.file_name().to_string_lossy().starts_with(".tmp-") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    /// Persist this instance's puts that no explicit
    /// [`flush`](Self::flush) has saved yet: the same union-write [`Drop`]
    /// does, callable before an exit that skips destructors (the CLI's
    /// common exit). No-op when nothing was put.
    pub fn save(&self) {
        let dirty = self.state.lock().map(|state| state.dirty).unwrap_or(false);
        if dirty && !self.read_only {
            self.persist_union();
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
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> crate::tmp_test::Dir {
        let dir = crate::tmp_test::fixture(tag);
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
        cache.put(&key, "{\"symbols\":[]}");
        assert_eq!(cache.get(&key).as_deref(), Some("{\"symbols\":[]}"));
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
                e.as_ref()
                    .is_ok_and(|e| e.file_name().to_string_lossy().ends_with(".json"))
            })
            .count();
        assert_eq!(per_file, 0, "no per-file entries remain");
        // Persistence: a fresh instance serves both entries from the pack.
        let cache2 = DiskCache::new(&root);
        assert_eq!(cache2.get(&key).as_deref(), Some("{\"symbols\":[]}"));
        assert_eq!(cache2.get(&key2).as_deref(), Some(""));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_entry_from_another_extractor_is_invisible() {
        let root = temp_root("version");
        let key = cache_key(b"fn main() {}", "src/lib.rs");
        // Same content, another extractor build: hand-pack a foreign key
        // next to today's entry (the frame is just bytes).
        let old = key.replace(EXTRACTOR_CODE_HASH, &"0".repeat(64));
        let dir = cache_dir(&root);
        std::fs::create_dir_all(&dir).expect("cache dir");
        let stored = facts_bytes("{}");
        let mut raw: BTreeMap<String, Value> = BTreeMap::new();
        raw.insert(key.clone(), Value::Bytes(Arc::from(stored.clone())));
        raw.insert(old.clone(), Value::Bytes(Arc::from(stored)));
        std::fs::write(dir.join(PACK_NAME), encode_frame(&raw)).expect("plant mixed pack");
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

    #[test]
    fn flush_merges_instead_of_overwriting() {
        // T-RUST-19E-retorno hipótesis A: dos instancias en un proceso.
        // `b` vuelca primero (drop/union); el flush de `a` fusiona sobre
        // el pack que ya está en disco en vez de pisarlo.
        let root = temp_root("merge");
        let a = DiskCache::new(&root);
        let b = DiskCache::new(&root);
        let k1 = cache_key(b"uno", "src/a.rs");
        let k2 = cache_key(b"dos", "src/b.rs");
        a.put(&k1, "{\"a\":1}");
        b.put(&k2, "{\"b\":2}");
        drop(b);
        a.flush();
        drop(a);
        let c = DiskCache::new(&root);
        assert_eq!(c.get(&k1).as_deref(), Some("{\"a\":1}"));
        assert_eq!(c.get(&k2).as_deref(), Some("{\"b\":2}"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn warm_flush_skips_the_rewrite() {
        // Nada cambió ⇒ el pack ni siquiera se reescribe (mtime intacto).
        let root = temp_root("skip");
        let key = cache_key(b"fn main() {}", "src/lib.rs");
        let cache = DiskCache::new(&root);
        cache.put(&key, "{}");
        cache.flush();
        let pack = cache_dir(&root).join(PACK_NAME);
        let m1 = std::fs::metadata(&pack).expect("pack").modified().expect("mtime");
        let bytes1 = std::fs::read(&pack).expect("pack bytes");
        // Segunda "corrida": solo hits, sin puts.
        let warm = DiskCache::new(&root);
        assert_eq!(warm.get(&key).as_deref(), Some("{}"));
        warm.flush();
        let m2 = std::fs::metadata(&pack).expect("pack").modified().expect("mtime");
        assert_eq!(m1, m2, "warm flush rewrote an unchanged pack");
        assert_eq!(std::fs::read(&pack).expect("pack bytes"), bytes1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn drop_does_not_resurrect_a_deleted_root() {
        // T-RUST-19ER: datos sin guardar, la raíz se borra con el índice
        // abierto y al soltarlo (flush y Drop→save) no debe reaparecer
        // como carpeta fantasma con `.mcview/cache/pack.frm` adentro.
        let root = temp_root("deleted-root");
        let cache = DiskCache::new(&root);
        let key = cache_key(b"fn main() {}", "src/lib.rs");
        cache.put(&key, "{\"symbols\":[]}");
        std::fs::remove_dir_all(&root).expect("borrar la raíz");
        cache.flush();
        assert!(!root.exists(), "el flush no resucita la raíz borrada");
        drop(cache);
        assert!(!root.exists(), "el Drop no resucita la raíz borrada");
    }

    #[test]
    fn drop_saves_the_pack_when_the_root_exists_without_mcview() {
        // T-RUST-19ER: la raíz existe pero falta `.mcview` ⇒ el caché se
        // guarda igual, creando `.mcview/cache/pack.frm`.
        let root = temp_root("root-no-mcview");
        assert!(
            !root.join(".mcview").exists(),
            "la raíz parte sin `.mcview`"
        );
        let key = cache_key(b"fn main() {}", "src/lib.rs");
        {
            let cache = DiskCache::new(&root);
            cache.put(&key, "{\"symbols\":[]}");
        }
        let pack = cache_dir(&root).join(PACK_NAME);
        assert!(pack.is_file(), "el pack se guarda bajo la raíz presente");
        let again = DiskCache::new(&root);
        assert_eq!(again.get(&key).as_deref(), Some("{\"symbols\":[]}"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn save_persists_puts_without_running_drop() {
        // T-OPT-10: la salida común del CLI termina sin destructores;
        // `save` debe dejar en disco lo mismo que dejaría caer la instancia.
        let root = temp_root("save");
        let cache = DiskCache::new(&root);
        let key = cache_key(b"fn main() {}", "src/lib.rs");
        cache.put(&key, "{\"symbols\":[]}");
        cache.save();
        std::mem::forget(cache);
        let again = DiskCache::new(&root);
        assert_eq!(again.get(&key).as_deref(), Some("{\"symbols\":[]}"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn save_without_puts_leaves_the_pack_alone() {
        // Una instancia de solo lecturas no tiene nada que guardar: `save`
        // no reescribe el pack (misma garantía que el `Drop`).
        let root = temp_root("save-noop");
        let seed = DiskCache::new(&root);
        let key = cache_key(b"x", "src/x.rs");
        seed.put(&key, "{}");
        seed.flush();
        let pack = cache_dir(&root).join(PACK_NAME);
        let bytes = std::fs::read(&pack).expect("seed pack");
        let reads = DiskCache::new(&root);
        assert_eq!(reads.get(&key).as_deref(), Some("{}"));
        reads.save();
        std::mem::forget(reads);
        assert_eq!(
            std::fs::read(&pack).expect("pack bytes"),
            bytes,
            "una instancia de solo lecturas no reescribe el pack"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn derived_blobs_survive_the_sweep() {
        // El barrido nunca toca `index-v*`: ningún walk los observa, así
        // que nunca están en `live` y antes se perdían en cada corrida.
        let root = temp_root("derived");
        let key = cache_key(b"fn main() {}", "src/lib.rs");
        let cache = DiskCache::new(&root);
        cache.put(&key, "{}");
        cache.put("index-v1-abc", "{\"rank\":{}}");
        cache.flush();
        // Solo se observa la clave de archivo: el blob igual sobrevive.
        let run2 = DiskCache::new(&root);
        assert_eq!(run2.get(&key).as_deref(), Some("{}"));
        run2.flush();
        let run3 = DiskCache::new(&root);
        assert_eq!(run3.get(&key).as_deref(), Some("{}"));
        assert_eq!(
            run3.get("index-v1-abc").as_deref(),
            Some("{\"rank\":{}}"),
            "el blob derivado sobrevive al barrido"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn binary_frame_roundtrips() {
        // El marco binario hace roundtrip byte-exacto; lo ajeno se filtra
        // y lo truncado es miss, no pánico. Los hechos vivos viajan en su
        // formato (MCF3): un texto plano bajo clave viva es el
        // formato viejo y no se sirve.
        let k = cache_key(b"fn main() {}", "src/lib.rs");
        let mut map: BTreeMap<String, Value> = BTreeMap::new();
        map.insert(
            k.clone(),
            Value::Bytes(Arc::from(facts_bytes("{\"symbols\":[]}"))),
        );
        map.insert("index-v1-abc".to_owned(), Value::Text(Arc::from("{\"rank\":{}}")));
        let back = decode_frame(&encode_frame(&map)).expect("frame round-trips");
        assert_eq!(back, map);
        let mut foreign: BTreeMap<String, Value> = BTreeMap::new();
        foreign.insert("v1-de-otro-build".to_owned(), Value::Text(Arc::from("{}")));
        assert!(
            decode_frame(&encode_frame(&foreign)).expect("decodes").is_empty(),
            "foreign keys never survive the frame"
        );
        let mut old: BTreeMap<String, Value> = BTreeMap::new();
        old.insert(k, Value::Text(Arc::from("{\"symbols\":[]}")));
        assert!(
            decode_frame(&encode_frame(&old)).expect("decodes").is_empty(),
            "old facts text is never served"
        );
        let raw = encode_frame(&map);
        assert!(decode_frame(&raw[..raw.len() / 2]).is_none());
        assert!(decode_frame(b"MCVPACK1").is_none());
    }

    #[test]
    fn put_normalizes_values() {
        // `put` es el chokepoint: lo pretty entra y lo minificado queda,
        // así el pack, los hashes y los lectores siempre concuerdan.
        let root = temp_root("normalize");
        let cache = DiskCache::new(&root);
        let key = cache_key(b"fn main() {}", "src/lib.rs");
        cache.put(&key, "{\"symbols\": []}");
        assert_eq!(cache.get(&key).as_deref(), Some("{\"symbols\":[]}"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn old_text_facts_are_discarded_and_replaced() {
        // Candado (b) T-RUST-19BC: un pack con hechos en el formato viejo
        // (texto JSON plano) se lee sin error, no se sirve, se reextrae lo
        // necesario y queda una sola versión de cada archivo.
        let root = temp_root("legacy");
        let dir = cache_dir(&root);
        std::fs::create_dir_all(&dir).expect("cache dir");
        let key = cache_key(b"fn main() {}", "src/lib.rs");
        let mut raw: BTreeMap<String, Value> = BTreeMap::new();
        raw.insert(key.clone(), Value::Text(Arc::from("{\"symbols\": []}")));
        // Un blob derivado de texto viejo sí se conserva: su lector valida
        // versión y contenido (aquí no hay walk que lo observe).
        raw.insert("index-v1-abc".to_owned(), Value::Text(Arc::from("{\"rank\":{}}")));
        std::fs::write(dir.join(PACK_NAME), encode_frame(&raw)).expect("plant old pack");
        let cache = DiskCache::new(&root);
        assert_eq!(cache.get(&key), None, "el formato viejo no se sirve");
        assert_eq!(cache.get("index-v1-abc").as_deref(), Some("{\"rank\":{}}"));
        // La reextracción escribe el formato nuevo sobre la misma clave.
        cache.put_precompacted(&key, "{\"symbols\":[]}");
        cache.flush();
        let cache2 = DiskCache::new(&root);
        assert_eq!(cache2.get(&key).as_deref(), Some("{\"symbols\":[]}"));
        let snapshot = cache2.snapshot();
        assert_eq!(snapshot.len(), 2, "una versión por archivo + el blob");
        assert_eq!(
            snapshot.keys().filter(|k| *k == &key).count(),
            1,
            "una sola versión de cada archivo"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn empty_walk_flush_changes_nothing() {
        // Walk vacío (árbol sin archivos del lenguaje): la instancia no
        // observó nada y el flush no juzga nada — ni escribe ni barre.
        let root = temp_root("empty");
        let seed = DiskCache::new(&root);
        let key = cache_key(b"x", "src/x.rs");
        seed.put(&key, "{}");
        seed.flush();
        drop(seed);
        let pack = cache_dir(&root).join(PACK_NAME);
        let bytes = std::fs::read(&pack).expect("seed pack");
        let barren = DiskCache::new(&root);
        barren.flush();
        drop(barren);
        assert_eq!(std::fs::read(&pack).expect("pack bytes"), bytes);
        let run2 = DiskCache::new(&root);
        assert_eq!(run2.get(&key).as_deref(), Some("{}"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn facts_value_is_versioned_and_strict() {
        // El formato nuevo lleva magic + versión, es determinista y lo
        // ajeno/truncado es miss, nunca hechos a medias.
        let text = "{\"a\":[1,2]}";
        let packed = facts_bytes(text);
        assert_eq!(&packed[..4], FACTS_MAGIC);
        assert_eq!(facts_text(&packed).as_deref(), Some(text));
        assert_eq!(facts_bytes(text), packed, "codificación determinista");
        assert_eq!(
            facts_text(b"MCF0otra-version"),
            None,
            "otra versión no se sirve"
        );
        assert_eq!(
            facts_text(&packed[..packed.len() - 1]),
            None,
            "truncado es miss"
        );
        assert_eq!(
            facts_text(b"{\"texto\":\"plano\"}"),
            None,
            "texto viejo no se sirve"
        );
    }

    #[test]
    fn facts_fields_are_read_one_at_a_time_and_the_hash_is_canonical() {
        // T-OPT-08: cada campo se infla solo. T-OPT-16: el hash del
        // encabezado es el de la identidad canónica (prefijo + texto, sin
        // comprimir), no el de los bytes guardados.
        let text = r#"{"a":[1,2],"b":"x","c":{"d":true}}"#;
        let packed = facts_bytes(text);
        assert_eq!(
            facts_field(&packed, "a").flatten().as_deref(),
            Some("[1,2]")
        );
        assert_eq!(
            facts_field(&packed, "b").flatten().as_deref(),
            Some("\"x\"")
        );
        assert_eq!(
            facts_field(&packed, "c").flatten().as_deref(),
            Some("{\"d\":true}")
        );
        assert_eq!(facts_field(&packed, "z"), Some(None), "ausente no es daño");
        let want: String = Sha256::digest(format!("mcview-facts-v3\0{text}"))
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(facts_identity_hash(&packed).as_deref(), Some(want.as_str()));
        // Truncado: miss en el campo y en el texto completo.
        assert_eq!(facts_field(&packed[..packed.len() - 1], "a"), None);
        assert_eq!(facts_text(&packed[..packed.len() - 1]), None);
    }

    #[test]
    fn old_facts_format_is_a_miss() {
        // Un pack del formato anterior (MCF1 o MCF2) se descarta: el
        // archivo se vuelve a extraer en vez de servir bytes viejos.
        let key = cache_key(b"fn main() {}", "src/lib.rs");
        assert_eq!(classify_value(&key, b"MCF1viejo"), None);
        assert_eq!(classify_value(&key, b"MCF2viejo"), None);
    }

    #[test]
    fn previous_format_pack_is_discarded_and_rebuilt_like_cold() {
        // T-OPT-16: un valor MCF2 estructuralmente válido (una marca
        // anterior, con el hash calculado sobre una copia deflate del
        // texto) no se sirve como MCF3: el pack se descarta, el archivo se
        // rehace y responde igual que en frío, con el hash nuevo.
        let text = "{\"symbols\":[]}";
        let chunk = deflate_text(text);
        let mut old = Vec::new();
        old.extend_from_slice(b"MCF2");
        old.extend_from_slice(&[0u8; 32]);
        old.extend_from_slice(&1u16.to_le_bytes());
        old.extend_from_slice(&0u16.to_le_bytes());
        old.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
        old.extend_from_slice(&chunk);
        assert_eq!(facts_text(&old), None, "la marca anterior no se sirve");
        assert_eq!(facts_identity_hash(&old), None);
        let root = temp_root("mcf2-pack");
        let dir = cache_dir(&root);
        std::fs::create_dir_all(&dir).expect("cache dir");
        let key = cache_key(b"fn main() {}", "src/lib.rs");
        let mut raw: BTreeMap<String, Value> = BTreeMap::new();
        raw.insert(key.clone(), Value::Bytes(Arc::from(old)));
        std::fs::write(dir.join(PACK_NAME), encode_frame(&raw)).expect("plant MCF2 pack");
        let cache = DiskCache::new(&root);
        assert_eq!(cache.get(&key), None, "marca anterior: miss, se rehace");
        let stored = cache.put_precompacted(&key, text);
        assert_eq!(
            facts_identity_hash(&stored).as_deref(),
            Some(facts_hash_hex(text).as_str()),
            "el valor rehecho lleva el hash nuevo"
        );
        assert_eq!(cache.get(&key).as_deref(), Some(text));
        cache.flush();
        let warm = DiskCache::new(&root);
        assert_eq!(warm.get(&key).as_deref(), Some(text), "igual que en frío");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn facts_hash_is_the_same_cold_and_warm() {
        // Candado (c): el hash de un archivo es igual en frío y en caliente.
        // Es el sha256 de los bytes guardados; acá se fija que el caliente
        // lee exactamente los bytes que el frío escribió.
        let root = temp_root("hash");
        let key = cache_key(b"fn main() {}", "src/lib.rs");
        let text = "{\"symbols\":[]}";
        let cold = DiskCache::new(&root);
        let stored = cold.put_precompacted(&key, text);
        assert_eq!(&*stored, facts_bytes(text).as_slice());
        cold.flush();
        drop(cold);
        let warm = DiskCache::new(&root);
        let again = warm.get_bytes(&key).expect("hit");
        assert_eq!(&*again, &*stored, "caliente lee los bytes que guardó el frío");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn every_test_fixture_roundtrips_through_the_stored_format() {
        // Candado (a): para cada fixture de `crates/*/tests`, los hechos
        // leídos del formato nuevo son iguales a los extraídos
        // (comparando `facts_json`).
        fn walk(dir: &Path, f: &mut dyn FnMut(&Path)) {
            let Ok(rd) = std::fs::read_dir(dir) else {
                return;
            };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, f);
                } else {
                    f(&p);
                }
            }
        }
        let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("crates/");
        let mut n = 0usize;
        for entry in std::fs::read_dir(crates).expect("crates dir").flatten() {
            let tests = entry.path().join("tests");
            walk(&tests, &mut |p: &Path| {
                let Ok(bytes) = std::fs::read(p) else {
                    return;
                };
                let Ok(src) = std::str::from_utf8(&bytes) else {
                    return;
                };
                let rel = p
                    .strip_prefix(&tests)
                    .expect("under tests")
                    .to_string_lossy()
                    .replace('\\', "/");
                let Some(facts) = crate::extract_for_path(&rel, src) else {
                    return;
                };
                let text = serde_json::to_string(&crate::facts_json(&facts))
                    .expect("facts serialize");
                let packed = facts_bytes(&text);
                let back = facts_text(&packed).expect("el formato nuevo decodifica");
                let read: mcview_facts::FileFacts =
                    serde_json::from_str(&back).expect("los hechos decodifican");
                assert_eq!(
                    crate::facts_json(&read),
                    crate::facts_json(&facts),
                    "ida y vuelta distinta en {rel} ({})",
                    p.display()
                );
                n += 1;
            });
        }
        assert!(n > 100, "se esperaban cientos de fixtures, se vieron {n}");
    }

    /// Main pack with two file facts and one derived blob, already flushed.
    /// Returns `(main_root, pack_path, pack_bytes)`.
    fn seeded_main(tag: &str) -> (crate::tmp_test::Dir, PathBuf, Vec<u8>) {
        let main = temp_root(&format!("seed-main-{tag}"));
        let a = cache_key(b"uno", "src/a.rs");
        let b = cache_key(b"dos", "src/b.rs");
        {
            let cache = DiskCache::new(&main);
            cache.put(&a, "{\"a\":1}");
            cache.put(&b, "{\"b\":2}");
            cache.put("index-v3-abc", "{\"rank\":{}}");
            cache.flush();
        }
        let pack = cache_dir(&main).join(PACK_NAME);
        let bytes = std::fs::read(&pack).expect("main pack");
        (main, pack, bytes)
    }

    #[test]
    fn a_seeded_instance_serves_the_main_pack_and_never_touches_it() {
        // T-OPT-14: sin paquete propio, el worktree parte de los hechos del
        // principal; el principal es de solo lectura, byte a byte.
        let (main, pack, bytes) = seeded_main("serve");
        let wt = temp_root("seed-wt-serve");
        let cache = DiskCache::seeded(&wt, pack.clone());
        assert_eq!(cache.get(&cache_key(b"uno", "src/a.rs")).as_deref(), Some("{\"a\":1}"));
        assert_eq!(
            cache.get("index-v3-abc").as_deref(),
            Some("{\"rank\":{}}"),
            "los valores derivados viajan en la semilla"
        );
        cache.flush();
        drop(cache);
        assert_eq!(std::fs::read(&pack).expect("main pack"), bytes, "el principal no se escribe");
        let _ = std::fs::remove_dir_all(&main);
        let _ = std::fs::remove_dir_all(&wt);
    }

    #[test]
    fn a_seeded_sweep_drops_the_entries_the_worktree_did_not_observe() {
        // Un archivo cambiado en el worktree: su hecho del principal no se
        // sirve y el barrido lo borra del paquete propio, nunca del principal.
        let (main, pack, bytes) = seeded_main("sweep");
        let wt = temp_root("seed-wt-sweep");
        let kept = cache_key(b"uno", "src/a.rs");
        let changed_old = cache_key(b"dos", "src/b.rs");
        let changed_new = cache_key(b"dos v2", "src/b.rs");
        let cache = DiskCache::seeded(&wt, pack.clone());
        assert_eq!(cache.get(&kept).as_deref(), Some("{\"a\":1}"));
        cache.put(&changed_new, "{\"b\":3}");
        cache.flush();
        drop(cache);
        assert_eq!(std::fs::read(&pack).expect("main pack"), bytes, "el principal no se escribe");
        let own = DiskCache::new(&wt);
        assert_eq!(own.get(&kept).as_deref(), Some("{\"a\":1}"));
        assert_eq!(own.get(&changed_new).as_deref(), Some("{\"b\":3}"));
        assert_eq!(own.get(&changed_old), None, "el hecho viejo no sobrevive al barrido propio");
        let _ = std::fs::remove_dir_all(&main);
        let _ = std::fs::remove_dir_all(&wt);
    }

    #[test]
    fn an_existing_pack_wins_over_the_seed() {
        // Con paquete propio la semilla no se consulta: es lo que permite
        // resolverla con un `git` solo cuando falta el paquete.
        let (main, pack, _) = seeded_main("own");
        let wt = temp_root("seed-wt-own");
        let own_key = cache_key(b"propio", "src/own.rs");
        {
            let own = DiskCache::new(&wt);
            own.put(&own_key, "{\"own\":1}");
            own.flush();
        }
        let cache = DiskCache::seeded(&wt, pack);
        assert_eq!(cache.get(&own_key).as_deref(), Some("{\"own\":1}"));
        assert_eq!(cache.get(&cache_key(b"uno", "src/a.rs")), None, "la semilla no se lee");
        let _ = std::fs::remove_dir_all(&main);
        let _ = std::fs::remove_dir_all(&wt);
    }

    #[test]
    fn a_damaged_seed_is_the_same_as_no_seed() {
        // Paquete del principal dañado o a medio escribir: miss, sin pánico.
        let (main, pack, _) = seeded_main("damaged");
        std::fs::write(&pack, b"MCVPACK1 medio escrito").expect("damage the seed");
        let damaged = std::fs::read(&pack).expect("damaged pack");
        let wt = temp_root("seed-wt-damaged");
        let cache = DiskCache::seeded(&wt, pack.clone());
        assert_eq!(cache.get(&cache_key(b"uno", "src/a.rs")), None);
        cache.flush();
        drop(cache);
        assert_eq!(std::fs::read(&pack).expect("main pack"), damaged, "el principal no se toca");
        let _ = std::fs::remove_dir_all(&main);
        let _ = std::fs::remove_dir_all(&wt);
    }

    #[test]
    fn a_without_seed_instance_ignores_the_main_pack() {
        // `--reindex`: mantención del paquete propio, sin semilla ajena.
        let (main, pack, _) = seeded_main("reindex");
        let wt = temp_root("seed-wt-reindex");
        let cache = DiskCache::without_seed(&wt);
        let _ = cache.seed.set(Some(pack));
        assert_eq!(cache.get(&cache_key(b"uno", "src/a.rs")), None);
        let _ = std::fs::remove_dir_all(&main);
        let _ = std::fs::remove_dir_all(&wt);
    }
}
