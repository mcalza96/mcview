//! Fact collection: the walk + per-file extraction the CLI used to do
//! inline (T-RUST-10B moves it here verbatim, plus the 10A disk cache and
//! parallel extraction).
//!
//! Semantics preserved from the old `collect_facts` in `crates/cli`:
//! ignored dirs prune the walk, `wanted` filters by extension per language,
//! excluded regexes drop paths, unreadable/non-UTF-8 files are skipped, and
//! a file enters the map iff the extractor produced facts for it (`Some`,
//! including empty facts for an unparseable registered file).
//!
//! What is new is *where the facts come from*: through the 10A per-file
//! disk cache (`mcview_extract::cache`, keyed by content hash + extractor
//! version + path tag, packed into one file since T-RUST-19E), written in the canonical JSON shape
//! (`mcview_extract::facts_json`). `MCVIEW_EXTRACT_NO_CACHE=1` disables
//! the disk layer (the parity oracle).

use mcview_extract::cache::{
    cache_disabled, facts_hash_hex, facts_identity_hash, facts_text, DiskCache, Value,
};
use mcview_extract::{extract_for_path, facts_json};
use mcview_facts::generated::AttrSource;
use mcview_facts::{is_git_tree, Config, FileFacts};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// T-RUST-19FS (punto 3): un archivo JavaScript de más de 256 KB no se lee
/// (código empaquetado): la caminata lo cuenta y lo deja fuera.
pub(crate) const JS_MAX_BYTES: u64 = 256 * 1024;

/// T-RUST-19FS (punto 3): `true` si `rel` es un `.js` mayor del tope.
pub(crate) fn js_grande(rel: &str, len: u64) -> bool {
    mcview_extract::is_javascript_path(rel) && len > JS_MAX_BYTES
}

/// Extensiones leídas por lenguaje, espejo de `core.Project._files` (solo
/// `.py`), `ts.TSProject._files` (EXTENSIONS menos `.d.ts`) y el registro
/// de `mcview-extract` para el resto. Verbatim from the old CLI `wanted`.
/// T-RUST-19FS (punto 1): la fila TypeScript también lee `.js`, `.jsx`,
/// `.mjs` y `.cjs`; `.d.ts` sigue fuera.
pub(crate) fn wanted(rel: &str, language: &str) -> bool {
    match language {
        "python" => rel.ends_with(".py"),
        "typescript" => {
            (rel.ends_with(".ts")
                || rel.ends_with(".tsx")
                || rel.ends_with(".mts")
                || rel.ends_with(".cts")
                || rel.ends_with(".js")
                || rel.ends_with(".jsx")
                || rel.ends_with(".mjs")
                || rel.ends_with(".cjs")
                || rel.ends_with(".astro"))
                && !rel.ends_with(".d.ts")
        }
        _ => extract_for_path(rel, "").is_some(),
    }
}

/// The single tree walk (T-RUST-19CS): the wanted files to collect, the
/// `os.walk` position of every file, and a stamp of the tree.
///
/// The walk order is `os.walk`'s (directory order, files of a directory
/// before descending) because it is the order in which Python inserts the
/// symbols and, therefore, the first-appearance order that breaks ties
/// between groups and pairs in `analyze` and the `--exists` matches. The
/// collected file list is sorted later, so this order only feeds
/// [`Walk::walk_order`].
///
/// The stamp is a sha256 over `(relpath, len, mtime, ctime, inode, device)`
/// of every wanted file, sorted by relpath. On unix `ctime` cannot be set
/// by a user (unlike `mtime`, `touch -r` included), so an edited file with
/// its mtime forced back still changes the stamp; a symlink also mixes in
/// the stamp of its target. Windows has no such field through std (no
/// change time; the file index and creation time survive an edit), so there
/// is no stamp to trust and the fast path is never served there
/// (T-RUST-19CZ): every run takes the full path. `None` when any file could
/// not be stat'ed: the fast path is never served from a tree we could not
/// describe.
pub(crate) struct Walk {
    pub files: Vec<(String, PathBuf)>,
    pub walk_order: BTreeMap<String, usize>,
    pub stamp: Option<String>,
    /// `package.json` files of the tree (relpaths), not collected as
    /// facts but stamped and content-hashed by the index (T-RUST-19FA):
    /// the TS graph reads them to decide certainly-external packages,
    /// so an edit there must move both caches, never serve stale.
    /// T-RUST-19FH: in TypeScript every `.json` of the tree joins them
    /// (tsconfig/jsconfig and their `extends` bases included), because
    /// the graph reads those too; the content hashes below move the
    /// derived key the same way.
    pub manifests: Vec<String>,
    /// T-RUST-19FS (punto 3): archivos JavaScript que quedaron fuera por
    /// pasar de [`JS_MAX_BYTES`]; el alcance medido (`impact_scope`) los
    /// cuenta junto a los archivos por lenguaje.
    pub js_omitted: usize,
}

/// `announce_excludes`: si el aviso de `[exclude].dirs` habla. Es `false`
/// cuando `root` es una copia que mcview armó (la base de `--diff`): una
/// entrada puede no calzar ahí solo porque la copia no trae las carpetas
/// ignoradas por git, y el aviso habla del árbol del usuario.
pub(crate) fn walk(
    root: &Path,
    cfg: &Config,
    excluded: &[regex::Regex],
    announce_excludes: bool,
) -> Walk {
    /// One stamp row: relpath, whether it is the symlink target's, fields.
    type Row = (String, bool, (u64, i128, i128, u64, u64));

    #[cfg(unix)]
    fn fields(m: &std::fs::Metadata) -> (u64, i128, i128, u64, u64) {
        use std::os::unix::fs::MetadataExt;
        (
            m.len(),
            m.mtime() as i128 * 1_000_000_000 + m.mtime_nsec() as i128,
            m.ctime() as i128 * 1_000_000_000 + m.ctime_nsec() as i128,
            m.ino(),
            m.dev(),
        )
    }
    #[cfg(not(unix))]
    fn fields(m: &std::fs::Metadata) -> (u64, i128, i128, u64, u64) {
        // No ctime/inode through std elsewhere; these fields only keep the
        // row shape uniform (the stamp is not trusted here: see
        // `stamp_trusted`).
        let ns = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as i128)
            .unwrap_or(0);
        (m.len(), ns, 0, 0, 0)
    }

    /// Whether the stamp can be trusted to notice an in-place edit whose
    /// mtime was put back. On unix `ctime` (which a user cannot set) changes;
    /// Windows has no equivalent through std, so the fast path is never
    /// served there (T-RUST-19CZ) and every run takes the full path.
    const fn stamp_trusted() -> bool {
        cfg!(unix)
    }

    #[allow(clippy::too_many_arguments)]
    fn rec(
        dir: &Path,
        root: &Path,
        root_canon: Option<&Path>,
        cfg: &Config,
        excluded: &[regex::Regex],
        excludes: &mut mcview_facts::DirExcludes,
        seq: &mut Vec<String>,
        files: &mut Vec<(String, PathBuf)>,
        manifests: &mut Vec<String>,
        rows: &mut Vec<Row>,
        complete: &mut bool,
        omitted_outside_links: &mut usize,
        omitted_js: &mut usize,
    ) {
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        let mut names: Vec<PathBuf> = Vec::new();
        let mut dirs: Vec<PathBuf> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                let rel = mcview_facts::relative_dir(root, &path);
                if !excludes.is_excluded(&rel) && !is_git_tree(&path) {
                    dirs.push(path);
                }
            } else {
                names.push(path);
            }
        }
        for path in names {
            let Ok(r) = path.strip_prefix(root) else {
                continue;
            };
            let rel = r.to_string_lossy().replace('\\', "/");
            // T-RUST-19FP: dentro de una carpeta condicional rescatada
            // solo entra lo seguido por git; lo demás ni siquiera cuenta
            // en el orden ni en la huella.
            if !excludes.allows_file(&rel) {
                continue;
            }
            seq.push(rel.clone());
            // T-RUST-19FA: un `package.json` no se recoge como hechos,
            // pero sí entra en la huella del árbol y en los manifiestos
            // del índice (su contenido decide paquetes externos).
            // T-RUST-19FH: en TypeScript todo `.json` entra igual —el
            // grafo lee `tsconfig`/`jsconfig` y sus `extends`—, para que
            // editarlos mueva la huella y la clave derivada, adentro de
            // la raíz igual que arriba de ella.
            let es_manifiesto = rel == "package.json" || rel.ends_with("/package.json");
            // T-RUST-19FR: con `go` o `rust` declarado la resolución
            // TypeScript también lee estos `.json` (archivos por lenguaje),
            // así que entran en la huella igual que con `typescript`.
            let es_manifiesto = es_manifiesto
                || (matches!(cfg.language.as_str(), "typescript" | "go" | "rust")
                    && rel.ends_with(".json"));
            let es_wanted = wanted(&rel, &cfg.language);
            if !es_wanted && !es_manifiesto {
                continue;
            }
            if excluded.iter().any(|rx| rx.is_match(&rel)) {
                continue;
            }
            // T-SEG-05: el `symlink_metadata` de la huella sirve también
            // para la regla del enlace, así un archivo común no paga nada
            // extra y solo un enlace paga el `canonicalize` de su destino.
            let meta = match std::fs::symlink_metadata(&path) {
                Ok(m) => m,
                Err(_) => {
                    *complete = false;
                    continue;
                }
            };
            if meta.file_type().is_symlink()
                && !mcview_facts::enlace_archivo_dentro(root_canon, &path, true)
            {
                *omitted_outside_links += 1;
                continue;
            }
            // T-RUST-19FS (punto 3): un `.js` de más de 256 KB no se lee;
            // cuenta como omitido y su fila de huella sí entra, para que
            // encogerlo bajo el tope mueva la huella igual que cualquier
            // archivo.
            let largo = if meta.file_type().is_symlink() {
                std::fs::metadata(&path).map(|m| m.len()).unwrap_or_else(|_| meta.len())
            } else {
                meta.len()
            };
            if es_wanted && js_grande(&rel, largo) {
                *omitted_js += 1;
            } else if es_manifiesto && !es_wanted {
                manifests.push(rel.clone());
            } else {
                files.push((rel.clone(), path.clone()));
            }
            rows.push((rel.clone(), false, fields(&meta)));
            if meta.file_type().is_symlink() {
                match std::fs::metadata(&path) {
                    Ok(target) => rows.push((rel, true, fields(&target))),
                    Err(_) => *complete = false,
                }
            }
        }
        for d in dirs {
            rec(
                &d,
                root,
                root_canon,
                cfg,
                excluded,
                excludes,
                seq,
                files,
                manifests,
                rows,
                complete,
                omitted_outside_links,
                omitted_js,
            );
        }
    }

    let mut seq = Vec::new();
    let mut files = Vec::new();
    let mut manifests: Vec<String> = Vec::new();
    let mut rows = Vec::new();
    let mut complete = true;
    let mut omitted_outside_links = 0usize;
    let mut omitted_js = 0usize;
    // T-SEG-05: la raíz real se calcula una vez por caminata; solo los
    // enlaces pagan comparar su destino contra ella.
    let root_canon = mcview_facts::worktree::canon(root);
    let mut excludes = cfg.dir_excludes();
    if !announce_excludes {
        excludes = excludes.quiet();
    }
    rec(
        root,
        root,
        root_canon.as_deref(),
        cfg,
        excluded,
        &mut excludes,
        &mut seq,
        &mut files,
        &mut manifests,
        &mut rows,
        &mut complete,
        &mut omitted_outside_links,
        &mut omitted_js,
    );
    excludes.warn_unmatched();
    if announce_excludes {
        mcview_facts::avisar_enlaces_omitidos(omitted_outside_links);
    }
    let walk_order = seq.into_iter().enumerate().map(|(i, rel)| (rel, i)).collect();
    let stamp = (complete && stamp_trusted()).then(|| {
        use sha2::{Digest, Sha256};
        rows.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut h = Sha256::new();
        h.update(b"mcview-tree-v1\0");
        h.update((rows.len() as u64).to_le_bytes());
        for (rel, target, (len, mtime, ctime, ino, dev)) in &rows {
            h.update((rel.len() as u64).to_le_bytes());
            h.update(rel.as_bytes());
            h.update([*target as u8]);
            h.update(len.to_le_bytes());
            h.update(mtime.to_le_bytes());
            h.update(ctime.to_le_bytes());
            h.update(ino.to_le_bytes());
            h.update(dev.to_le_bytes());
        }
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    });
    Walk {
        files,
        walk_order,
        stamp,
        manifests,
        js_omitted: omitted_js,
    }
}

/// T-RUST-19FH: content hashes of the `.json` files the TS graph can
/// read *above* the measured root — every `.json` in each ancestor
/// directory from the root's parent up to the `mcview.toml` folder
/// (inclusive), never beyond it. Keys are paths relative to the root
/// (`"../package.json"`, `"../../tsconfig.json"`), so they never collide
/// with the tree's own relpaths in the manifests map. Empty unless the
/// config came from a toml above/at the root and the language reads
/// TypeScript configs (`typescript`, or `go`/`rust` in a mixed repo,
/// T-RUST-19FR). Cheap by construction: one `read_dir` per ancestor.
pub(crate) fn hashes_arriba(cfg: &Config) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if !matches!(cfg.language.as_str(), "typescript" | "go" | "rust") {
        return out;
    }
    let Some(tope) = &cfg.config_dir else {
        return out;
    };
    if cfg.root.strip_prefix(tope).is_err() || cfg.root == *tope {
        return out;
    }
    let mut dir = cfg.root.parent().map(Path::to_path_buf);
    while let Some(d) = dir {
        if let Ok(entries) = std::fs::read_dir(&d) {
            for entry in entries.flatten() {
                let nombre = entry.file_name().to_string_lossy().into_owned();
                if !nombre.ends_with(".json") {
                    continue;
                }
                if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    continue;
                }
                let ruta = entry.path();
                if let Ok(bytes) = std::fs::read(&ruta) {
                    out.insert(rel_desde(&cfg.root, &ruta), sha256_hex(&bytes));
                }
            }
        }
        if d == *tope {
            break;
        }
        dir = d.parent().map(Path::to_path_buf);
    }
    out
}

/// `target` relative to `base` with `../` segments (both absolute path
/// styles in practice; lexical on components, `/` separators).
fn rel_desde(base: &Path, target: &Path) -> String {
    let b: Vec<_> = base.components().collect();
    let t: Vec<_> = target.components().collect();
    let mut comun = 0;
    while comun < b.len() && comun < t.len() && b[comun] == t[comun] {
        comun += 1;
    }
    let mut partes: Vec<String> = vec!["..".to_owned(); b.len() - comun];
    partes.extend(
        t[comun..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    partes.join("/")
}

/// One collected file: its facts, the hash of their canonical JSON text
/// (feeds the index-level facts hash; see `Index::facts_hash`) and the
/// pack key it lives under (absent when the disk cache is disabled).
pub(crate) struct CollectedFile {
    pub facts: FileFacts,
    pub facts_hash: String,
    pub cache_key: Option<String>,
}

pub(crate) type Collected = BTreeMap<String, CollectedFile>;

/// Extract every file of the walk (parallel; the map is `BTreeMap`, so
/// completion order cannot leak). Uses the caller's [`DiskCache`]: one
/// instance per process, so the pack is loaded once no matter how many
/// phases (collect, derived blobs) touch it afterwards.
pub(crate) fn collect(files: &[(String, PathBuf)], disk: &DiskCache) -> Collected {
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
    let found: Vec<(String, (FileFacts, String), Option<String>, Option<String>)> = files
        .par_iter()
        .filter_map(|(rel, path)| {
            extract_one_snapped(rel, path, disk, use_cache, &snap)
                .map(|(pair, key, live)| (rel.clone(), pair, key, live))
        })
        .collect();
    if use_cache {
        disk.note_live(found.iter().filter_map(|(_, _, _, live)| live.clone()));
    }
    let out: Collected = found
        .into_iter()
        .map(|(rel, (facts, facts_hash), cache_key, _)| {
            (
                rel,
                CollectedFile {
                    facts,
                    facts_hash,
                    cache_key,
                },
            )
        })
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
/// store, hash. Returns `None` exactly where the serial collect
/// inserted nothing: unreadable, non-UTF-8, or extractor `None`
/// (a cached omission). A cache entry that fails to parse (shape drift)
/// is treated as a miss and overwritten — the cache can only ever cost
/// time, never correctness.
///
/// The cache lookup hits the caller-held
/// [`snapshot`](DiskCache::snapshot) with zero locks — the parallel warm
/// loop never touches the mutex. Returns the pair, the pack key it lives
/// under (`None` when the disk cache is disabled) and the observed key
/// for the caller's batched [`note_live`](DiskCache::note_live) (`None`
/// on misses: `put` marks live itself; `None` pairs carry no key).
#[allow(clippy::type_complexity)]
pub(crate) fn extract_one_snapped(
    rel: &str,
    path: &Path,
    disk: &DiskCache,
    use_cache: bool,
    snap: &BTreeMap<String, Value>,
) -> Option<((FileFacts, String), Option<String>, Option<String>)> {
    let bytes = std::fs::read(path).ok()?;
    let key = use_cache.then(|| mcview_extract::cache::cache_key(&bytes, rel));
    if let Some(k) = &key {
        if let Some(hit) = snap.get(k).map(Value::as_bytes) {
            if hit.is_empty() {
                return None; // cached omission: the extractor emitted nothing
            }
            if let Some(text) = facts_text(hit) {
                if let Ok(facts) = serde_json::from_slice::<FileFacts>(text.as_bytes()) {
                    if let Some(hash) = facts_identity_hash(hit) {
                        return Some(((facts, hash), Some(k.clone()), Some(k.clone())));
                    }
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
                Some(k) => {
                    let stored_bytes = disk.put_precompacted(k, &stored);
                    // The stored header carries the canonical hash: no need
                    // to decode the value again to name it.
                    facts_identity_hash(&stored_bytes)
                        .unwrap_or_else(|| facts_hash_hex(&stored))
                }
                None => facts_hash_hex(&stored),
            };
            Some(((facts, hash), key, None))
        }
        None => {
            if let Some(k) = &key {
                disk.put(k, "");
            }
            None
        }
    }
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

// ---------------------------------------------------------- fast path meta
//
// T-RUST-19CS: a full run leaves, under `.mcview/`, the tree stamp it
// walked, the config fingerprint, the code stamp, the `facts_hash` and the
// per-file `(facts_hash, pack key)` of that run. The next process walks the
// tree (stat only) and, when the stamp matches, serves the derivations from
// the pack without reading or hashing any file and without deserializing
// the facts (they are materialized on demand from the pack). Any doubt —
// absent, unreadable, another code version, `MCVIEW_EXTRACT_NO_CACHE=1` —
// is a miss and the old full path runs.

/// Name of the fast-path snapshot inside `<root>/.mcview/`.
pub(crate) const FAST_META_NAME: &str = "tree.meta";

const FAST_META_MAGIC: &[u8; 8] = b"MCVTRM2\0";

/// Refuse absurd counts before allocating (a corrupt file is a miss).
const FAST_META_MAX_FILES: u32 = 10_000_000;

/// One file in the fast-path snapshot: the hash of its facts (the index
/// hash input) and the pack key they are stored under.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FastFile {
    pub facts_hash: String,
    pub cache_key: String,
}

/// Everything a full run leaves for the next one. `code` is the build's
/// version stamp: a different extractor, index format or fast-path format
/// makes the snapshot invisible (never a wrong hit).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FastMeta {
    pub code: String,
    pub config: String,
    pub tree: String,
    pub facts_hash: String,
    /// Fuente de `.gitattributes` (directorio y contenido, o ausencia) con
    /// la que se calculó `generated` (T-OPT-04): puede vivir fuera del
    /// árbol recorrido, así que la huella del árbol no la cubre.
    pub attrs: Option<AttrSource>,
    pub files: BTreeMap<String, FastFile>,
    /// Conjunto de archivos generados de esta instantánea (T-OPT-04).
    /// `None` cuando ningún comando de la corrida que la escribió lo pidió:
    /// el próximo que lo necesite lo calcula y completa la instantánea.
    pub generated: Option<BTreeSet<String>>,
    /// Hashes de contenido de los `package.json` del árbol (rel → sha256),
    /// con los que se calculó `facts_hash` (T-RUST-19FA): el grafo TS los
    /// lee para decidir paquetes externos, así que un cambio ahí invalida
    /// la instantánea y la clave derivada. Vacío en instantáneas viejas.
    pub manifests: BTreeMap<String, String>,
}

fn put_text(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn take_text(bytes: &[u8], pos: &mut usize) -> Option<String> {
    let len = u32::from_le_bytes(bytes.get(*pos..*pos + 4)?.try_into().ok()?) as usize;
    *pos += 4;
    let text = std::str::from_utf8(bytes.get(*pos..*pos + len)?).ok()?;
    *pos += len;
    Some(text.to_owned())
}

impl FastMeta {
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64 + self.files.len() * 160);
        out.extend_from_slice(FAST_META_MAGIC);
        put_text(&mut out, &self.code);
        put_text(&mut out, &self.config);
        put_text(&mut out, &self.tree);
        put_text(&mut out, &self.facts_hash);
        match &self.attrs {
            Some(a) => {
                out.push(1);
                put_text(&mut out, &a.dir);
                put_text(&mut out, &a.text);
            }
            None => out.push(0),
        }
        out.extend_from_slice(&(self.files.len() as u32).to_le_bytes());
        for (rel, f) in &self.files {
            put_text(&mut out, rel);
            put_text(&mut out, &f.facts_hash);
            put_text(&mut out, &f.cache_key);
        }
        match &self.generated {
            Some(set) => {
                out.push(1);
                out.extend_from_slice(&(set.len() as u32).to_le_bytes());
                for rel in set {
                    put_text(&mut out, rel);
                }
            }
            None => out.push(0),
        }
        out.extend_from_slice(&(self.manifests.len() as u32).to_le_bytes());
        for (rel, hash) in &self.manifests {
            put_text(&mut out, rel);
            put_text(&mut out, hash);
        }
        out
    }

    /// Strict: magic, every length inside the buffer, UTF-8, no trailing
    /// bytes. Anything else is `None` (a miss, never wrong facts).
    fn decode(bytes: &[u8]) -> Option<FastMeta> {
        if bytes.get(..8) != Some(FAST_META_MAGIC.as_slice()) {
            return None;
        }
        let mut pos = 8;
        let code = take_text(bytes, &mut pos)?;
        let config = take_text(bytes, &mut pos)?;
        let tree = take_text(bytes, &mut pos)?;
        let facts_hash = take_text(bytes, &mut pos)?;
        let attrs = match *bytes.get(pos)? {
            0 => {
                pos += 1;
                None
            }
            1 => {
                pos += 1;
                let dir = take_text(bytes, &mut pos)?;
                let text = take_text(bytes, &mut pos)?;
                Some(AttrSource { dir, text })
            }
            _ => return None,
        };
        let n = u32::from_le_bytes(bytes.get(pos..pos + 4)?.try_into().ok()?);
        pos += 4;
        if n > FAST_META_MAX_FILES {
            return None;
        }
        let mut files = BTreeMap::new();
        for _ in 0..n {
            let rel = take_text(bytes, &mut pos)?;
            let facts_hash = take_text(bytes, &mut pos)?;
            let cache_key = take_text(bytes, &mut pos)?;
            files.insert(rel, FastFile { facts_hash, cache_key });
        }
        let generated = match *bytes.get(pos)? {
            0 => {
                pos += 1;
                None
            }
            1 => {
                pos += 1;
                let n = u32::from_le_bytes(bytes.get(pos..pos + 4)?.try_into().ok()?);
                pos += 4;
                if n > FAST_META_MAX_FILES {
                    return None;
                }
                let mut set = BTreeSet::new();
                for _ in 0..n {
                    set.insert(take_text(bytes, &mut pos)?);
                }
                Some(set)
            }
            _ => return None,
        };
        // Instantáneas viejas terminan tras `generated`: sin manifiestos.
        let mut manifests: BTreeMap<String, String> = BTreeMap::new();
        if pos != bytes.len() {
            let n = u32::from_le_bytes(bytes.get(pos..pos + 4)?.try_into().ok()?);
            pos += 4;
            if n > FAST_META_MAX_FILES {
                return None;
            }
            for _ in 0..n {
                let rel = take_text(bytes, &mut pos)?;
                let hash = take_text(bytes, &mut pos)?;
                manifests.insert(rel, hash);
            }
        }
        if pos != bytes.len() {
            return None;
        }
        // Un generado que no es archivo de la instantánea es corrupción.
        if let Some(set) = &generated {
            if !set.iter().all(|rel| files.contains_key(rel)) {
                return None;
            }
        }
        Some(FastMeta {
            code,
            config,
            tree,
            facts_hash,
            attrs,
            files,
            generated,
            manifests,
        })
    }
}

pub(crate) fn fast_meta_path(root: &Path) -> PathBuf {
    root.join(".mcview").join(FAST_META_NAME)
}

/// The snapshot of the last full run, or `None` on any doubt (absent,
/// unreadable, corrupt).
pub(crate) fn read_fast_meta(root: &Path) -> Option<FastMeta> {
    let path = fast_meta_path(root);
    if !mcview_facts::state_path_ok(&path) {
        return None;
    }
    FastMeta::decode(&std::fs::read(path).ok()?)
}

/// Write the snapshot atomically (temp + rename). Best effort: a failure
/// only costs the next run the full path.
pub(crate) fn write_fast_meta(root: &Path, meta: &FastMeta) {
    let dir = root.join(".mcview");
    if mcview_facts::create_state_dir(&dir).is_err() {
        return;
    }
    if !mcview_facts::state_path_ok(&fast_meta_path(root)) {
        return;
    }
    let tmp = dir.join(format!(".tmp-tree-{}", std::process::id()));
    if !mcview_facts::state_path_ok(&tmp) {
        return;
    }
    if std::fs::write(&tmp, meta.encode()).is_ok() {
        if std::fs::rename(&tmp, fast_meta_path(root)).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Complete the snapshot with the generated set once a command asks for
/// it (T-OPT-04), so the next one is a hit instead of another header pass.
/// Only when the stored snapshot still describes this index (config and
/// facts hash) and the attributes source is still the same; otherwise the
/// old snapshot is left alone (a stale tree is a miss anyway).
pub(crate) fn note_generated(
    root: &Path,
    config: &str,
    facts_hash: &str,
    generated: &BTreeSet<String>,
) {
    let Some(mut meta) = read_fast_meta(root) else {
        return;
    };
    if meta.config != config || meta.facts_hash != facts_hash {
        return;
    }
    if meta.attrs != AttrSource::read(root) {
        return;
    }
    if meta.generated.as_ref() == Some(generated) {
        return;
    }
    meta.generated = Some(generated.clone());
    write_fast_meta(root, &meta);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> crate::tmp_test::Dir {
        let dir = crate::tmp_test::fixture(tag);
        std::fs::create_dir_all(&dir).expect("temp root");
        dir
    }

    fn cfg(root: &Path) -> Config {
        Config {
            root: root.to_path_buf(),
            language: "rust".to_owned(),
            ..Config::default()
        }
    }

    #[test]
    fn fast_meta_roundtrip_and_strict_decode() {
        let mut files = BTreeMap::new();
        files.insert(
            "src/a.rs".to_owned(),
            FastFile {
                facts_hash: "f".repeat(64),
                cache_key: format!("{}-{}-{}", "c".repeat(64), "e".repeat(64), "0123456789abcdef"),
            },
        );
        let meta = FastMeta {
            code: "fast2|3|x|y".to_owned(),
            config: "cfg".to_owned(),
            tree: "t".repeat(64),
            facts_hash: "h".repeat(64),
            attrs: Some(AttrSource {
                dir: "/repo".to_owned(),
                text: "gen/** linguist-generated\n".to_owned(),
            }),
            files,
            generated: Some(BTreeSet::from(["src/a.rs".to_owned()])),
            manifests: BTreeMap::from([("package.json".to_owned(), "m".repeat(64))]),
        };
        let bytes = meta.encode();
        assert_eq!(FastMeta::decode(&bytes), Some(meta.clone()));
        // Trailing garbage, a truncated value and a foreign magic are all
        // a miss (the caller falls back to the full path).
        let mut tail = bytes.clone();
        tail.push(0);
        assert_eq!(FastMeta::decode(&tail), None);
        assert_eq!(FastMeta::decode(&bytes[..bytes.len() - 1]), None);
        assert_eq!(FastMeta::decode(b"not a fast path"), None);
        assert_eq!(FastMeta::decode(&[]), None);
        // Una instantánea del formato viejo (sin atributos ni generados)
        // cae al camino completo por su magic.
        let mut viejo = Vec::new();
        viejo.extend_from_slice(b"MCVTRM1\0");
        assert_eq!(FastMeta::decode(&viejo), None);
        // Un generado que no es archivo de la instantánea es corrupción.
        let mut roto = meta;
        roto.generated = Some(BTreeSet::from(["src/fantasma.rs".to_owned()]));
        assert_eq!(FastMeta::decode(&roto.encode()), None);
    }

    /// Candado (a) en el mapa: una edición del mismo tamaño con el mtime
    /// repuesto a mano no puede dejar la huella igual (ctime/inodo en
    /// unix la delatan). En Windows no hay huella que confiar: el camino
    /// rápido no se sirve (T-RUST-19CZ).
    #[test]
    fn tree_stamp_changes_when_content_changes_with_mtime_restored() {
        let root = temp_root("stamp");
        std::fs::write(root.join("a.rs"), "pub fn alfa() {}\n").expect("a.rs");
        let cfg = cfg(&root);
        let antes = walk(&root, &cfg, &[], true);
        #[cfg(unix)]
        assert!(antes.stamp.is_some(), "un árbol legible tiene huella");
        let path = root.join("a.rs");
        let mtime = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .expect("mtime");
        std::fs::write(&path, "pub fn beta() {}\n").expect("edición");
        let f = std::fs::File::options()
            .write(true)
            .open(&path)
            .expect("abre a.rs");
        f.set_times(std::fs::FileTimes::new().set_modified(mtime))
            .expect("repone mtime");
        drop(f);
        let despues = walk(&root, &cfg, &[], true);
        #[cfg(unix)]
        assert_ne!(antes.stamp, despues.stamp, "mismo tamaño y mtime, otro contenido");
        #[cfg(not(unix))]
        assert_eq!(
            (antes.stamp, despues.stamp),
            (None, None),
            "sin metadato fiable no hay huella: el camino rápido no se sirve"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// T-RUST-19FR: con `go` declarado el `tsconfig.json` entra en los
    /// manifiestos (y en la huella): editarlo solo a él mueve la clave.
    #[test]
    fn walk_go_declara_tsconfig_en_manifiestos_y_la_huella_lo_sigue() {
        let root = temp_root("19fr-go-json");
        std::fs::write(root.join("main.go"), "package main\n\nfunc main() {}\n").expect("main.go");
        std::fs::write(root.join("tsconfig.json"), "{\n  \"paths\": {\"@/x\": [\"a\"]}\n}\n")
            .expect("tsconfig.json");
        let mut cfg = cfg(&root);
        cfg.language = "go".to_owned();
        let antes = walk(&root, &cfg, &[], true);
        assert!(
            antes.manifests.iter().any(|m| m == "tsconfig.json"),
            "con `go` el tsconfig es manifiesto: {:?}",
            antes.manifests
        );
        std::fs::write(root.join("tsconfig.json"), "{\n  \"paths\": {\"@/x\": [\"b\"]}\n}\n")
            .expect("edita tsconfig");
        let despues = walk(&root, &cfg, &[], true);
        #[cfg(unix)]
        assert_ne!(
            antes.stamp, despues.stamp,
            "editar solo el tsconfig.json mueve la huella del árbol"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// T-RUST-19FR: la huella de arriba también vale con `go` declarado.
    #[test]
    fn hashes_arriba_go_incluye_el_json_del_padre() {
        let tope = temp_root("19fr-arriba");
        let root = tope.join("sub");
        std::fs::create_dir_all(&root).expect("sub");
        std::fs::write(tope.join("tsconfig.json"), "{}\n").expect("tsconfig.json");
        let mut cfg = cfg(&root);
        cfg.language = "go".to_owned();
        cfg.config_dir = Some(tope.to_path_buf());
        let hashes = hashes_arriba(&cfg);
        assert!(
            hashes.contains_key("../tsconfig.json"),
            "con `go` el json de arriba entra en la clave: {hashes:?}"
        );
        let _ = std::fs::remove_dir_all(&tope);
    }

    /// T-SEG-05: un enlace a un archivo fuera de la raíz no entra a la
    /// caminata y queda contado; uno hacia adentro y un archivo común sí.
    #[cfg(unix)]
    #[test]
    fn walk_omite_el_enlace_hacia_fuera_y_indexa_el_de_adentro() {
        let root = temp_root("seg05-enlace");
        let fuera = crate::tmp_test::fixture("seg05-enlace-fuera");
        std::fs::create_dir_all(root.join("src")).expect("src");
        std::fs::create_dir_all(&fuera).expect("fuera");
        std::fs::write(fuera.join("secreta.rs"), "pub fn secreta() {}\n").expect("secreta.rs");
        std::fs::write(root.join("src/real.rs"), "pub fn real() {}\n").expect("real.rs");
        std::fs::write(root.join("src/comun.rs"), "pub fn comun() {}\n").expect("comun.rs");
        std::os::unix::fs::symlink(fuera.join("secreta.rs"), root.join("src/de_fuera.rs"))
            .expect("enlace hacia fuera");
        std::os::unix::fs::symlink("../src/real.rs", root.join("src/de_adentro.rs"))
            .expect("enlace hacia adentro");
        let cfg = cfg(&root);
        let w = walk(&root, &cfg, &[], true);
        let rels: Vec<&str> = w.files.iter().map(|(rel, _)| rel.as_str()).collect();
        assert!(!rels.contains(&"src/de_fuera.rs"), "fuera no se indexa: {rels:?}");
        assert!(rels.contains(&"src/de_adentro.rs"), "adentro sí se indexa: {rels:?}");
        assert!(rels.contains(&"src/real.rs") && rels.contains(&"src/comun.rs"), "{rels:?}");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&fuera);
    }

    #[test]
    fn tree_stamp_survives_a_touch_and_follows_the_file_set() {
        let root = temp_root("stamp-set");
        std::fs::write(root.join("a.rs"), "pub fn alfa() {}\n").expect("a.rs");
        let cfg = cfg(&root);
        let uno = walk(&root, &cfg, &[], true);
        // touch: mtime nuevo, mismo contenido ⇒ la huella cambia (el
        // camino completo responde igual; el candado vive en el CLI).
        let f = std::fs::File::options()
            .write(true)
            .open(root.join("a.rs"))
            .expect("abre a.rs");
        f.set_times(
            std::fs::FileTimes::new()
                .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5)),
        )
        .expect("touch");
        drop(f);
        let dos = walk(&root, &cfg, &[], true);
        // Borrar + agregar: el conjunto de rutas cambia.
        std::fs::remove_file(root.join("a.rs")).expect("borra");
        std::fs::write(root.join("b.rs"), "pub fn beta() {}\n").expect("b.rs");
        let tres = walk(&root, &cfg, &[], true);
        #[cfg(unix)]
        {
            assert_ne!(uno.stamp, dos.stamp, "el mtime entra en la huella");
            assert_ne!(dos.stamp, tres.stamp, "otro conjunto de archivos, otra huella");
        }
        #[cfg(not(unix))]
        assert!(
            [&uno, &dos, &tres].iter().all(|w| w.stamp.is_none()),
            "sin metadato fiable no hay huella: el camino rápido no se sirve"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
