//! Fact collection: the walk + per-file extraction the CLI used to do
//! inline (T-RUST-10B moves it here verbatim, plus the 10A disk cache and
//! parallel extraction the `mcview-extract` driver already had).
//!
//! Semantics preserved from the old `collect_facts` in `crates/cli`:
//! ignored dirs prune the walk, `wanted` filters by extension per language,
//! excluded regexes drop paths, unreadable/non-UTF-8 files are skipped, and
//! a file enters the map iff the extractor produced facts for it (`Some`,
//! including empty facts for an unparseable registered file).
//!
//! What is new is *where the facts come from*: through the 10A per-file
//! disk cache (`mcview_extract::cache`, keyed by content hash + extractor
//! version + path tag, packed into one gzip file since T-RUST-19E), written in the driver's canonical JSON shape
//! (`mcview_extract::facts_json`) so an entry written here is byte-identical
//! to one written by `mcview-extract`. `MCVIEW_EXTRACT_NO_CACHE=1` disables
//! the disk layer (the parity oracle), exactly as in the driver.

use mcview_extract::cache::{cache_disabled, facts_bytes, facts_text, DiskCache, Value};
use mcview_extract::{extract_for_path, facts_json};
use mcview_facts::{is_git_tree, Config, FileFacts};
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Extensiones leídas por lenguaje, espejo de `core.Project._files` (solo
/// `.py`), `ts.TSProject._files` (EXTENSIONS menos `.d.ts`) y el registro
/// de `mcview-extract` para el resto. Verbatim from the old CLI `wanted`.
pub(crate) fn wanted(rel: &str, language: &str) -> bool {
    match language {
        "python" => rel.ends_with(".py"),
        "typescript" => {
            (rel.ends_with(".ts")
                || rel.ends_with(".tsx")
                || rel.ends_with(".mts")
                || rel.ends_with(".cts")
                || rel.ends_with(".astro"))
                && !rel.ends_with(".d.ts")
        }
        _ => extract_for_path(rel, "").is_some(),
    }
}

/// Orden de archivos de `os.walk` (orden del directorio, sin ordenar):
/// el orden en que Python inserta los símbolos y, por tanto, el orden de
/// primera aparición que desempata grupos y pares en `analyze` y las
/// coincidencias de `--exists`. Es el `walk_order` que el viejo CLI de
/// T-RUST-07B calculaba inline, ahora junto a la caminata de colección.
pub(crate) fn walk_order(root: &Path, cfg: &Config) -> BTreeMap<String, usize> {
    fn rec(dir: &Path, root: &Path, cfg: &Config, out: &mut Vec<String>) {
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        let mut files: Vec<PathBuf> = Vec::new();
        let mut dirs: Vec<PathBuf> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !cfg.ignored_dirs.contains(&name) && !is_git_tree(&path) {
                    dirs.push(path);
                }
            } else {
                files.push(path);
            }
        }
        for path in files {
            if let Ok(r) = path.strip_prefix(root) {
                out.push(r.to_string_lossy().replace('\\', "/"));
            }
        }
        for d in dirs {
            rec(&d, root, cfg, out);
        }
    }
    let mut seq = Vec::new();
    rec(root, root, cfg, &mut seq);
    seq.into_iter()
        .enumerate()
        .map(|(i, rel)| (rel, i))
        .collect()
}

/// One collected file: its facts plus the hash of their canonical JSON
/// text (feeds the index-level facts hash; see `Index::facts_hash`).
pub(crate) type Collected = BTreeMap<String, (FileFacts, String)>;

/// Discover every wanted file under `root` and extract it (parallel;
/// the map is `BTreeMap`, so completion order cannot leak).
/// Discover every wanted file under `root` and extract it (parallel;
/// the map is `BTreeMap`, so completion order cannot leak). Uses the
/// caller's [`DiskCache`]: one instance per process, so the pack is
/// loaded (gunzip + parse) once no matter how many phases (collect,
/// derived blobs) touch it afterwards.
pub(crate) fn collect(
    root: &Path,
    cfg: &Config,
    excluded: &[regex::Regex],
    disk: &DiskCache,
) -> Collected {
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let mut names: Vec<(PathBuf, bool)> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            names.push((path, is_dir));
        }
        names.sort_by(|a, b| a.0.cmp(&b.0));
        for (path, is_dir) in names {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if is_dir {
                if !cfg.ignored_dirs.contains(&name) && !is_git_tree(&path) {
                    stack.push(path);
                }
                continue;
            }
            let rel = match path.strip_prefix(root) {
                Ok(r) => r.to_string_lossy().replace('\\', "/"),
                Err(_) => continue,
            };
            if !wanted(&rel, &cfg.language) {
                continue;
            }
            if excluded.iter().any(|rx| rx.is_match(&rel)) {
                continue;
            }
            files.push((rel, path));
        }
    }
    files.sort();

    let use_cache = !cache_disabled();
    // One lock for the whole warm run: the snapshot shares the pack bytes
    // (`Arc`, no ~13 MB copy) and the parallel loop below never touches
    // the mutex — per-file locks convoyed 4× under load. Puts on a miss
    // still go through `disk` (they mark live themselves); snapshot hits
    // are bulk-marked with one `note_live` before the closing `flush`,
    // which sweeps `base − live`.
    let snap = if use_cache {
        disk.snapshot()
    } else {
        BTreeMap::new()
    };
    let found: Vec<(String, (FileFacts, String), Option<String>)> = files
        .par_iter()
        .filter_map(|(rel, path)| {
            extract_one_snapped(rel, path, disk, use_cache, &snap)
                .map(|(pair, live)| (rel.clone(), pair, live))
        })
        .collect();
    if use_cache {
        disk.note_live(found.iter().filter_map(|(_, _, live)| live.clone()));
    }
    let out: Collected = found
        .into_iter()
        .map(|(rel, pair, _)| (rel, pair))
        .collect();
    // T-RUST-19E: closing sweep — only this run's live keys stay packed;
    // other builds, deleted files and changed-content keys are dropped.
    // Skipped while disabled (the oracle must not touch the cache).
    // `disk` is the process's single instance (see `Index::build`): the
    // derived blobs saved later merge over this same loaded pack.
    if use_cache {
        disk.flush();
    }
    out
}

/// One file: disk-cache hit → parse its stored text; miss → extract,
/// store, hash. Returns `None` exactly where the old serial collect
/// inserted nothing: unreadable, non-UTF-8, or extractor `None`
/// (a cached omission). A cache entry that fails to parse (shape drift)
/// is treated as a miss and overwritten — the cache can only ever cost
/// time, never correctness.
pub(crate) fn extract_one(
    rel: &str,
    path: &Path,
    disk: &DiskCache,
    use_cache: bool,
) -> Option<(FileFacts, String)> {
    let bytes = std::fs::read(path).ok()?;
    let key = use_cache.then(|| mcview_extract::cache::cache_key(&bytes, rel));
    if let Some(k) = &key {
        // Raw stored bytes (no copy under the lock): the per-file hash is
        // the sha256 of what the pack holds, so a warm hit hashes ~12 MB
        // of compressed facts instead of ~140 MB of text, and the text is
        // expanded outside the lock only to parse it.
        if let Some(hit) = disk.get_bytes(k) {
            if hit.is_empty() {
                return None; // cached omission: the extractor emitted nothing
            }
            if let Some(text) = facts_text(&hit) {
                if let Ok(facts) = serde_json::from_str::<FileFacts>(&text) {
                    return Some((facts, sha256_hex(&hit)));
                }
            }
            // Corrupt/drifted entry: fall through and re-extract over it.
        }
    }
    let src = std::str::from_utf8(&bytes).ok()?;
    match extract_for_path(rel, src) {
        Some(facts) => {
            // Compact directly: `to_string` of the same Value yields exactly
            // the bytes `compact_value(to_string_pretty(..))` produced, with
            // no pretty print and no re-parse in between.
            let stored = serde_json::to_string(&facts_json(&facts))
                .unwrap_or_else(|e| panic!("facts always serialize: {e}"));
            let hash = match &key {
                Some(k) => sha256_hex(&disk.put_precompacted(k, &stored)),
                None => sha256_hex(&facts_bytes(&stored)),
            };
            Some((facts, hash))
        }
        None => {
            if let Some(k) = &key {
                disk.put(k, "");
            }
            None
        }
    }
}

/// Bulk-loop variant of [`extract_one`]: the cache lookup hits the
/// caller-held [`snapshot`](DiskCache::snapshot) with zero locks — the
/// parallel warm loop never touches the mutex. Returns the pair plus the
/// observed key for the caller's batched [`note_live`](DiskCache::note_live)
/// (`None` on misses: `put` marks live itself; `None` pairs carry no key).
/// Single-file callers ([`update_file`](crate::Index::update_file)) keep
/// using [`extract_one`].
#[allow(clippy::type_complexity)]
fn extract_one_snapped(
    rel: &str,
    path: &Path,
    disk: &DiskCache,
    use_cache: bool,
    snap: &BTreeMap<String, Value>,
) -> Option<((FileFacts, String), Option<String>)> {
    let bytes = std::fs::read(path).ok()?;
    let key = use_cache.then(|| mcview_extract::cache::cache_key(&bytes, rel));
    if let Some(k) = &key {
        if let Some(hit) = snap.get(k).map(Value::as_bytes) {
            if hit.is_empty() {
                return None; // cached omission: the extractor emitted nothing
            }
            if let Some(text) = facts_text(hit) {
                if let Ok(facts) = serde_json::from_slice::<FileFacts>(text.as_bytes()) {
                    return Some(((facts, sha256_hex(hit)), Some(k.clone())));
                }
            }
            // Corrupt/drifted entry: fall through and re-extract over it.
        }
    }
    let src = std::str::from_utf8(&bytes).ok()?;
    match extract_for_path(rel, src) {
        Some(facts) => {
            let stored = serde_json::to_string(&facts_json(&facts))
                .unwrap_or_else(|e| panic!("facts always serialize: {e}"));
            let hash = match &key {
                Some(k) => sha256_hex(&disk.put_precompacted(k, &stored)),
                None => sha256_hex(&facts_bytes(&stored)),
            };
            Some(((facts, hash), None))
        }
        None => {
            if let Some(k) = &key {
                disk.put(k, "");
            }
            None
        }
    }
}

/// Hash of one file's facts in canonical (driver) JSON shape, compacted and
/// then compressed exactly as the pack stores it (T-RUST-19BC): the hash is
/// the sha256 of the stored bytes, so pushed facts hash like collected ones
/// (cold: just encoded; warm: read back from the pack).
pub(crate) fn facts_hash(facts: &FileFacts) -> String {
    let text = serde_json::to_string(&facts_json(facts))
        .unwrap_or_else(|e| panic!("facts always serialize: {e}"));
    sha256_hex(&facts_bytes(&text))
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}
