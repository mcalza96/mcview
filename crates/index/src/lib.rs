//! `mcview-index`: the live in-memory index over a project's facts
//! (T-RUST-10B, API shape from M-227).
//!
//! This crate owns the union that used to sit in `crates/cli/src/main.rs`
//! — collect facts from disk, convert the config for the views, resolve
//! the graph and convert it to the views graph, read the runtime census
//! — so a consumer embeds the index instead of re-implementing that
//! plumbing. The CLI and its MCP server are thin shells over it:
//!
//! ```text
//! let mut index = Index::open(Path::new("mcview.toml"))?;
//! let brief  = index.orient("symbol")?;  // orientation brief
//! let dups   = index.duplicates();       // clone-report (cached)
//! let census = index.census();           // levels + runtime proof
//! ```
//!
//! Queries take `&mut self` because derivations are cached behind the
//! index; an embedder that serves concurrent requests wraps the index
//! in a `Mutex` (the unit of coherence is one project). No transport,
//! no framework: this crate is plain library code.
//!
//! Caching, two layers, both keyed by the *facts hash* (see
//! [`Index::facts_hash`]) plus the index version and a fingerprint of
//! the config:
//!
//! - **In memory**: the views graph, PageRank and —
//!   once asked — the duplicates report are rebuilt only when the
//!   facts hash changes. A repeated query with no change is a hit.
//! - **On disk**: per-file facts through the T-RUST-10A cache
//!   (`mcview_extract::cache`, shared byte shape), and the derived
//!   views graph + PageRank (+ duplicates, once computed) as further
//!   entries in the same packed file (T-RUST-19E), written
//!   rename-atomically via the same `DiskCache`. A fresh CLI process
//!   over an unchanged tree therefore re-uses derivations instead of
//!   rebuilding them. `MCVIEW_EXTRACT_NO_CACHE=1` disables both disk
//!   layers (in-memory caching still applies); every disk failure is a
//!   miss, never an error.

mod blob;
pub mod collect;
mod mentions;
pub mod derived;
mod seams;
#[cfg(test)]
mod test_env;
#[cfg(test)]
mod tmp_test;
pub mod timings;

use collect::Collected;
use mcview_extract::cache::{cache_disabled, DiskCache, Value};
use mcview_facts::generated::AttrSource;
use mcview_facts::{Config, DecoratorEntry, FileFacts};
use mcview_views::config::ProjectConfig;
use mcview_views::duplicates::DuplicatesReport;
use mcview_views::graph::{CallSite as ViewsCallSite, Graph as ViewsGraph};
use rayon::prelude::*;
pub use seams::WorkspaceSeams;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

/// Index-cache format version. Bump whenever the derived blob's meaning
/// changes (graph conversion, PageRank inputs): older entries are
/// invisible by construction (the version is in the key).
pub const INDEX_CACHE_VERSION: &str = "3";

/// T-RUST-19CK: sha256 over the sources of `crates/index`, `crates/graph`,
/// `crates/views` and `crates/facts` (computed by `build.rs`). It is part
/// of [`Index::facts_hash`], so a change in how edges resolve or views
/// derive invalidates the derived cache without a manual version bump.
pub const INDEX_CODE_HASH: &str = env!("INDEX_CODE_HASH");

/// Stamp of the fast-path snapshot's meaning (T-RUST-19CS): its own
/// format plus every hash the snapshot's content depends on. A different
/// extractor, index format or index code makes the stored snapshot
/// invisible instead of trusted.
fn fast_code_stamp() -> String {
    format!(
        "fast2|{}|{}|{}",
        INDEX_CACHE_VERSION,
        INDEX_CODE_HASH,
        mcview_extract::cache::EXTRACTOR_CODE_HASH
    )
}

/// Census answer: counts, liveness levels and the runtime proof —
/// everything the summary view prints, computed once here so the CLI
/// only formats.
#[derive(Clone, Debug, PartialEq)]
pub struct Census {
    pub name: String,
    pub symbols: usize,
    pub files: usize,
    pub reasons: BTreeMap<String, i64>,
    pub levels: BTreeMap<String, BTreeSet<String>>,
    /// Symbol ids observed in the runtime census.
    pub proven: BTreeSet<String>,
    /// `max(t) - min(t)` over the observations, 0 when there are none.
    pub window: i64,
    /// Symbol id → earliest observed time (the raw census).
    pub observed: BTreeMap<String, i64>,
}

/// `--reindex` answer: indexed symbols and files, and files re-extracted
/// this run (see [`Index::reindex`]).
#[derive(Clone, Debug, PartialEq)]
pub struct ReindexReport {
    pub symbols: usize,
    pub files: usize,
    pub reparsed: usize,
}

/// `(per-service file counts, shared files, files in the brief)` — the
/// services attachment of a flow query, present only when `[services]`
/// is declared (the CLI's flow presentation formats it).
pub type FlowServices = (Vec<(String, usize)>, usize, usize);

/// A flow query answer (`--orient --flow`): the trace outcome, the
/// neighbour modules by line of work, and the services attachment —
/// everything derived, nothing presented (formatting stays in the CLI).
#[derive(Clone, Debug, PartialEq)]
pub struct FlowData {
    pub outcome: mcview_views::flow::FlowOutcome,
    pub usan: Vec<mcview_views::flow::NeighborModule>,
    pub depende: Vec<mcview_views::flow::NeighborModule>,
    pub services: Option<FlowServices>,
}

/// Derived state for one facts hash.
struct Derived {
    hash: String,
    views: ViewsGraph,
    rank: BTreeMap<String, f64>,
    duplicates: Option<DuplicatesReport>,
    /// Whether `views.call_sites` holds the real (whole) rows.
    /// Disk-loaded derived state starts unloaded (the main blob no
    /// longer carries them); only `--calls`/`mcview_calls`, a symbol
    /// `--orient`, and an `--impact` that shows doubtful uses load
    /// the sibling entry, so ordinary commands never read it. The
    /// latter two load only their targets' rows
    /// ([`Index::load_call_sites_to`]) and leave this false, so the
    /// next whole read still loads the entry entire.
    call_sites_loaded: bool,
}

/// Lazy facts of a fast-path open (T-RUST-19CS): the pack as loaded and
/// the key of each file's facts in it. Deserialized on the first
/// [`Index::facts`] call, never before.
struct PendingFacts {
    pack: BTreeMap<String, Value>,
    keys: BTreeMap<String, String>,
}

/// A projection of one file's stored facts (T-OPT-08): a command declares
/// the fields it reads and only those are built, both from the stored text
/// and from already-materialized facts. `from_json` receives the compact
/// canonical JSON of one file; unknown fields are skipped by serde, so the
/// projection struct only names what it needs.
pub trait FactsSubset {
    /// What one file contributes. A command that consumes partial
    /// [`FileFacts`] uses that type, so its readers stay unchanged.
    type Out: Send;
    /// Top-level fields this projection reads. On a fast-path open only
    /// these chunks of the stored value are inflated.
    const FIELDS: &'static [&'static str];
    /// Projection of an in-memory file.
    fn from_facts(f: &FileFacts) -> Self::Out;
    /// Projection of the stored JSON text; `None` when it does not parse
    /// (a damaged entry is a miss, never partial facts).
    fn from_json(text: &str) -> Option<Self::Out>;
}

/// One stored facts value as the projection `S` (T-OPT-08): inflate only the
/// chunks `S::FIELDS` names, assemble them into one small JSON object and
/// parse that. `None` when a named chunk cannot be inflated: a damaged entry
/// is a miss, never partial facts.
pub(crate) fn subset_from_stored<S: FactsSubset>(stored: &[u8]) -> Option<S::Out> {
    let mut field_json = String::from("{");
    let mut first = true;
    for name in S::FIELDS {
        if let Some(text) = mcview_extract::cache::facts_field(stored, name)? {
            if !first {
                field_json.push(',');
            }
            first = false;
            field_json.push('"');
            field_json.push_str(name);
            field_json.push_str("\":");
            field_json.push_str(&text);
        }
    }
    field_json.push('}');
    S::from_json(&field_json)
}

/// The index. See the crate docs for the consumption pattern.
pub struct Index {
    cfg: Config,
    pcfg: ProjectConfig,
    /// Partitions the disk cache: file bytes when opened from a path,
    /// the config's `Debug` otherwise. Deterministic for the same
    /// input either way; a mismatch can only miss, never hit wrong.
    config_fingerprint: String,
    /// `os.walk` position per relpath at open time (see
    /// `collect::walk`): the first-appearance order the
    /// duplicates derivation breaks ties with, like Python's insertion
    /// order.
    walk_pos: BTreeMap<String, usize>,
    /// The facts, deserialized on first use (T-RUST-19CS): a fast-path
    /// open leaves this empty and `pending` describes where each file's
    /// facts live in the already-loaded pack. Always in sync with
    /// `file_hashes` (same relpaths).
    facts: OnceLock<BTreeMap<String, FileFacts>>,
    /// Fast path only: the loaded pack plus the key of each file's facts,
    /// so [`Index::facts`] can deserialize exactly what it is asked for.
    pending: Option<PendingFacts>,
    file_hashes: BTreeMap<String, String>,
    /// Content hashes of the tree's `package.json` files (T-RUST-19FA),
    /// plus —T-RUST-19FH, TypeScript only— every `.json` of the tree and
    /// the `.json` above the root up to the toml folder (`../` keys):
    /// mixed into [`Index::facts_hash`] because the TS graph reads them;
    /// an edit there must not serve a stale derived graph.
    manifests: BTreeMap<String, String>,
    disk: DiskCache,
    derived: Option<Derived>,
    /// (facts hash at read time, observations) — runtime files are
    /// re-read when the facts move under them or on `refresh_runtime`.
    runtime: Option<(String, BTreeMap<String, i64>)>,
    /// Archivos generados (T-RUST-18K, área `generated`; rutas conocidas
    /// T-RUST-18U): ruta conocida (`[generated]` + defectos), cabecera
    /// `@generated`/`DO NOT EDIT`/`Code generated` o `linguist-generated`
    /// en `.gitattributes`. Se calcula una vez sobre las claves de hechos.
    generated: Option<BTreeSet<String>>,
    /// T-RUST-19FS (punto 3): JavaScript files the walk left unread for
    /// exceeding 256 KB, counted at walk time (also on the fast path,
    /// which always walks first).
    js_omitted: usize,
    /// Opened from the last complete index without comparing it with the
    /// tree ([`Index::with_saved`]): answers only from what is stored and
    /// writes nothing.
    saved: bool,
    /// A stored entry of a `saved` index could not be read: its answer is
    /// not complete and [`Index::with_saved`] discards it.
    damaged: AtomicBool,
}

/// How the stored index compares with the tree (see [`freshness`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freshness {
    /// Nothing changed since it was built.
    Current,
    /// Files, config or mcview changed since then.
    Stale,
    /// There is no way to tell without reading every file: no stored index,
    /// the cache is off, or this system gives no stamp to trust.
    Unknown,
}

/// Whether the stored index still describes the tree: one walk and no file
/// read, the same comparison [`Index::open`] starts with. Writes nothing.
pub fn freshness(config_path: &Path) -> Freshness {
    let compare = || {
        if cache_disabled() {
            return None;
        }
        let (cfg, text) = Config::load_with_text(config_path).ok()?;
        let excluded = compile_excluded(&cfg).ok()?;
        let meta = collect::read_fast_meta(&cfg.root)?;
        let walk = collect::walk(&cfg.root, &cfg, &excluded, false);
        walk.stamp.as_ref()?;
        Some(meta_current(
            &meta,
            &collect::sha256_hex(text.as_bytes()),
            &walk,
            &AttrSource::read(&cfg.root),
            &collect::hashes_arriba(&cfg),
        ))
    };
    match compare() {
        Some(true) => Freshness::Current,
        Some(false) => Freshness::Stale,
        None => Freshness::Unknown,
    }
}

/// Whether the snapshot was written by this build with this config, and is
/// whole: its own hash covers every file it lists.
fn meta_usable(meta: &collect::FastMeta, config_fingerprint: &str) -> bool {
    meta.code == fast_code_stamp()
        && meta.config == config_fingerprint
        && meta.facts_hash
            == Index::facts_hash_of(config_fingerprint, &meta_hashes(meta), &meta.manifests)
}

/// Whether the snapshot describes the tree just walked.
fn meta_current(
    meta: &collect::FastMeta,
    config_fingerprint: &str,
    walk: &collect::Walk,
    attrs: &Option<AttrSource>,
    arriba: &BTreeMap<String, String>,
) -> bool {
    let arriba_coherente = arriba.iter().all(|(k, h)| meta.manifests.get(k) == Some(h))
        && meta
            .manifests
            .iter()
            .filter(|(k, _)| k.starts_with("../"))
            .all(|(k, h)| arriba.get(k) == Some(h));
    walk.stamp.as_deref() == Some(meta.tree.as_str())
        && meta.attrs == *attrs
        && arriba_coherente
        && meta_usable(meta, config_fingerprint)
}

/// The facts hash of each file of the snapshot.
fn meta_hashes(meta: &collect::FastMeta) -> BTreeMap<String, String> {
    meta.files
        .iter()
        .map(|(rel, f)| (rel.clone(), f.facts_hash.clone()))
        .collect()
}

/// The files of the project with a part the grammar could not read, each with
/// the first line of it. Reads the tree directly: it opens and writes no cache.
pub fn unread_parts(cfg: &Config) -> Result<Vec<(String, usize)>, String> {
    let excluded = compile_excluded(cfg)?;
    let files = collect::walk(&cfg.root, cfg, &excluded, false).files;
    Ok(files
        .par_iter()
        .filter_map(|(rel, path)| {
            let src = std::fs::read_to_string(path).ok()?;
            Some((rel.clone(), mcview_extract::unread_line(rel, &src)?))
        })
        .collect())
}

/// The config's exclude patterns, compiled (shared by [`Index::open`] and
/// [`Index::exists_from_config`] so both fail with the same message).
fn compile_excluded(cfg: &Config) -> Result<Vec<regex::Regex>, String> {
    cfg.excluded_patterns
        .iter()
        .map(|p| regex::Regex::new(p).map_err(|e| format!("invalid exclude pattern {p:?}: {e}")))
        .collect()
}

/// `true` si los hechos del archivo marcan `(line, name)` con el decorador
/// `test` (bajo `#[test]`/`#[cfg(test)]`).
fn has_test_decorator(
    decorators: Option<&[DecoratorEntry]>,
    line: u32,
    name: &str,
) -> bool {
    decorators.is_some_and(|ds| {
        ds.iter().any(|d| {
            d.line == line && d.name == name && d.decorators.iter().any(|x| x == "test")
        })
    })
}

/// Respuesta perezosa a «¿este símbolo está bajo `#[test]`/`#[cfg(test)]`?».
/// En el camino rápido decodifica solo los archivos preguntados, así un
/// `--orient` tibio no materializa todos los hechos (T-RUST-19CS).
pub struct TestScope<'a> {
    index: &'a Index,
    decoded: RefCell<BTreeMap<String, Vec<DecoratorEntry>>>,
    noted: Cell<bool>,
}

impl TestScope<'_> {
    pub fn is_test(&self, file: &str, line: u32, name: &str) -> bool {
        if let Some(facts) = self.index.facts.get() {
            return has_test_decorator(
                facts.get(file).map(|f| f.decorators.as_slice()),
                line,
                name,
            );
        }
        let Some(pending) = &self.index.pending else {
            return false;
        };
        let mut decoded = self.decoded.borrow_mut();
        if !decoded.contains_key(file) {
            let Some(key) = pending.keys.get(file) else {
                return false;
            };
            if !self.noted.replace(true) {
                self.index.disk.note_live(pending.keys.values().cloned());
            }
            if let Some(d) = self.index.decode_pending_decorators(pending, file, key) {
                decoded.insert(file.to_owned(), d);
            }
        }
        has_test_decorator(decoded.get(file).map(|d| d.as_slice()), line, name)
    }
}

/// A git ref as the user wrote it: git must never read it as one of its
/// options. Every command that takes a ref checks it here. `-` alone is not
/// an option: git reads it as the previous branch.
pub fn check_ref(reference: &str) -> Result<(), String> {
    if reference.starts_with('-') && reference != "-" {
        return Err(format!(
            "{}: a ref must not start with '-'",
            mcview_views::display::display_message(reference)
        ));
    }
    Ok(())
}

/// An index just built and what is still to be written of it.
struct Unsaved {
    index: Index,
    /// Every file was read: the cache holds new facts and knows the stale.
    collected: bool,
    meta: Option<collect::FastMeta>,
}

impl Unsaved {
    /// First the facts, then the snapshot that names them.
    fn save(&self) {
        // T-RUST-19E: closing sweep — only this run's live keys stay packed;
        // other builds, deleted files and changed-content keys are dropped.
        // Skipped while disabled (the oracle must not touch the cache).
        if self.collected && !cache_disabled() {
            self.index.disk.flush();
        }
        if let Some(meta) = &self.meta {
            collect::write_fast_meta(&self.index.cfg.root, meta);
        }
    }
}

impl Index {
    /// Open from a `mcview.toml` path: load the config, collect every
    /// file's facts (disk-cached + parallel). Derivations stay lazy
    /// until the first query.
    pub fn open(config_path: &Path) -> Result<Index, String> {
        Index::open_tree(config_path, true, true)
    }

    /// Like [`Index::open`] but the `[exclude].dirs` warning stays quiet:
    /// for a copy mcview made itself (the base of `--diff`), where an entry
    /// may not match only because the copy lacks git-ignored folders. The
    /// warning speaks about the user's working tree.
    fn open_quiet(config_path: &Path) -> Result<Index, String> {
        Index::open_tree(config_path, false, true)
    }

    /// `--reindex`: like [`Index::open`] but never seeds the cache from
    /// another checkout, so the maintenance run builds this tree's own.
    fn open_unseeded(config_path: &Path) -> Result<Index, String> {
        Index::open_tree(config_path, true, false)
    }

    fn open_tree(
        config_path: &Path,
        announce_excludes: bool,
        use_seed: bool,
    ) -> Result<Index, String> {
        // One read for both: if the file changed between two reads, the
        // cache would keep the old config's answers under the new one.
        let (cfg, text) = Config::load_with_text(config_path)?;
        let fingerprint = collect::sha256_hex(text.as_bytes());
        Index::build(cfg, fingerprint, announce_excludes, use_seed, Some(config_path))
    }

    /// Open from an already-loaded config (collects from disk).
    pub fn from_config(cfg: Config) -> Result<Index, String> {
        let fingerprint = collect::sha256_hex(format!("{:?}", cfg).as_bytes());
        Index::build(cfg, fingerprint, true, true, None)
    }

    fn build(
        cfg: Config,
        config_fingerprint: String,
        announce_excludes: bool,
        use_seed: bool,
        config_path: Option<&Path>,
    ) -> Result<Index, String> {
        let unsaved =
            Index::build_unsaved(cfg, config_fingerprint, announce_excludes, use_seed, config_path)?;
        unsaved.save();
        Ok(unsaved.index)
    }

    /// [`build`](Self::build) without writing: what a full run has to leave
    /// on disk is in the answer.
    fn build_unsaved(
        cfg: Config,
        config_fingerprint: String,
        announce_excludes: bool,
        use_seed: bool,
        config_path: Option<&Path>,
    ) -> Result<Unsaved, String> {
        let excluded = compile_excluded(&cfg)?;
        // One disk-cache instance per process (T-RUST-19E-retorno-2):
        // `collect` loads the pack once through it, and the derived
        // blobs below merge over that same loaded pack — a second
        // instance would gunzip + parse the whole pack all over again.
        let disk = if use_seed {
            DiskCache::new(&cfg.root)
        } else {
            DiskCache::without_seed(&cfg.root)
        };
        // One walk: wanted files (to collect), `os.walk` order and the
        // tree stamp the fast path compares (T-RUST-19CS).
        let walk = collect::walk(&cfg.root, &cfg, &excluded, announce_excludes);
        let mut pcfg = derived::to_project_config(&cfg);
        // T-ONB-04: the toml's directory is the project root the user
        // types paths from (it may sit above the walked root, e.g.
        // `root = "src"`); the shared resolver translates against it.
        if let Some(p) = config_path {
            pcfg.project_root = mcview_facts::absolute(p)
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default();
        }
        // Fast path (T-RUST-19CS): the tree stamp, the config and the code
        // stamp match the last full run, so nothing is read or hashed and
        // the facts stay in the pack until someone asks for them.
        // T-OPT-04: the `.gitattributes` source enters the validation too —
        // it can live above the walked tree, so the stamp does not cover it.
        let attrs = if cache_disabled() {
            None
        } else {
            AttrSource::read(&cfg.root)
        };
        // T-RUST-19FH: hashes of the `.json` above the measured root
        // (up to the toml folder). Cheap (one listing per ancestor) and
        // recomputed here so an edit there breaks the fast path below
        // instead of serving a stale derived graph.
        let arriba = collect::hashes_arriba(&cfg);
        if !cache_disabled() {
            if let Some(meta) = collect::read_fast_meta(&cfg.root) {
                if meta_current(&meta, &config_fingerprint, &walk, &attrs, &arriba) {
                    let file_hashes = meta_hashes(&meta);
                    let pack = disk.snapshot();
                    // Every facts value must still be there: the pack is the
                    // only source the lazy path can read.
                    if meta.files.values().all(|f| pack.contains_key(&f.cache_key)) {
                        disk.note_live(meta.files.values().map(|f| f.cache_key.clone()));
                        let index = Index {
                            cfg,
                            pcfg,
                            config_fingerprint,
                            walk_pos: walk.walk_order,
                            facts: OnceLock::new(),
                            pending: Some(PendingFacts {
                                pack,
                                keys: meta
                                    .files
                                    .into_iter()
                                    .map(|(rel, f)| (rel, f.cache_key))
                                    .collect(),
                            }),
                            file_hashes,
                            manifests: meta.manifests.clone(),
                            disk,
                            derived: None,
                            runtime: None,
                            generated: meta.generated,
                            js_omitted: walk.js_omitted,
                            saved: false,
                            damaged: AtomicBool::new(false),
                        };
                        return Ok(Unsaved { index, collected: false, meta: None });
                    }
                }
            }
        }
        let _t = timings::Stage::new("collect");
        let collected: Collected = collect::collect(&walk.files, &disk);
        _t.end();
        let mut fs = BTreeMap::new();
        let mut hs = BTreeMap::new();
        let mut meta_files = BTreeMap::new();
        for (rel, c) in collected {
            hs.insert(rel.clone(), c.facts_hash.clone());
            if let Some(key) = c.cache_key {
                meta_files.insert(
                    rel.clone(),
                    collect::FastFile {
                        facts_hash: c.facts_hash,
                        cache_key: key,
                    },
                );
            }
            fs.insert(rel, c.facts);
        }
        // T-RUST-19FA: content hashes of the tree's `package.json`
        // files, mixed into the facts hash below: the TS graph reads
        // them, so an edit must move the derived key instead of serving
        // a stale graph. (The tree stamp above already covers them for
        // the fast path.)
        let mut manifests: BTreeMap<String, String> = BTreeMap::new();
        for rel in &walk.manifests {
            if let Ok(bytes) = std::fs::read(cfg.root.join(rel)) {
                manifests.insert(rel.clone(), collect::sha256_hex(&bytes));
            }
        }
        // T-RUST-19FH: los `.json` sobre la raíz (hasta el toml) mezclan
        // igual: editar el tsconfig/package.json de arriba mueve la
        // clave derivada, como editar el de dentro.
        manifests.extend(arriba.iter().map(|(k, h)| (k.clone(), h.clone())));
        // The snapshot for the next process (never when the cache is off:
        // the oracle must not read or write it, and an incomplete walk has
        // no stamp to trust).
        let meta = walk.stamp.as_ref().filter(|_| !cache_disabled()).map(|tree| {
            collect::FastMeta {
                code: fast_code_stamp(),
                config: config_fingerprint.clone(),
                tree: tree.clone(),
                facts_hash: Index::facts_hash_of(&config_fingerprint, &hs, &manifests),
                attrs,
                files: meta_files,
                generated: None,
                manifests: manifests.clone(),
            }
        });
        let index = Index {
            cfg,
            pcfg,
            config_fingerprint,
            walk_pos: walk.walk_order,
            facts: OnceLock::from(fs),
            pending: None,
            file_hashes: hs,
            manifests,
            disk,
            derived: None,
            runtime: None,
            generated: None,
            js_omitted: walk.js_omitted,
            saved: false,
            damaged: AtomicBool::new(false),
        };
        Ok(Unsaved { index, collected: true, meta })
    }

    /// What `ask` answers over the last complete index (facts and graph) as
    /// it was stored, without comparing it with the tree: it may describe
    /// the code before the latest edits, and the caller must say so. `None`
    /// when there is none to use: a part is missing or damaged, the config
    /// changed, or another mcview wrote it. Writes nothing.
    pub fn with_saved<T>(config_path: &Path, ask: impl FnOnce(&mut Index) -> T) -> Option<T> {
        let mut index = Index::open_saved(config_path)?;
        let answer = ask(&mut index);
        (!index.damaged.load(Ordering::Relaxed)).then_some(answer)
    }

    fn open_saved(config_path: &Path) -> Option<Index> {
        // The graph and the snapshot are two files, replaced one right after
        // the other: a read that falls in between is tried once more.
        Index::read_saved(config_path).or_else(|| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            Index::read_saved(config_path)
        })
    }

    fn read_saved(config_path: &Path) -> Option<Index> {
        if cache_disabled() {
            return None;
        }
        let (cfg, text) = Config::load_with_text(config_path).ok()?;
        let config_fingerprint = collect::sha256_hex(text.as_bytes());
        let meta = collect::read_fast_meta(&cfg.root)?;
        if !meta_usable(&meta, &config_fingerprint) {
            return None;
        }
        let disk = DiskCache::read_only(&cfg.root);
        let pack = disk.snapshot();
        if !meta.files.values().all(|f| pack.contains_key(&f.cache_key)) {
            return None;
        }
        let mut pcfg = derived::to_project_config(&cfg);
        pcfg.project_root = mcview_facts::absolute(config_path)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let mut index = Index {
            cfg,
            pcfg,
            config_fingerprint,
            walk_pos: BTreeMap::new(),
            facts: OnceLock::new(),
            file_hashes: meta_hashes(&meta),
            pending: Some(PendingFacts {
                pack,
                keys: meta
                    .files
                    .into_iter()
                    .map(|(rel, f)| (rel, f.cache_key))
                    .collect(),
            }),
            manifests: meta.manifests,
            disk,
            derived: None,
            runtime: None,
            generated: meta.generated,
            js_omitted: 0,
            saved: true,
            damaged: AtomicBool::new(false),
        };
        // Without its graph it is not complete, and building one here is
        // the slow part this way of opening exists to skip.
        index.load_derived(&meta.facts_hash).then_some(index)
    }

    // ------------------------------------------------------------- access

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    pub fn project_config(&self) -> &ProjectConfig {
        &self.pcfg
    }

    /// The indexed facts, deserialized on first use (T-RUST-19CS): a
    /// fast-path open leaves them in the already-loaded pack, so this only
    /// pays when the caller really reads facts.
    pub fn facts(&self) -> &BTreeMap<String, FileFacts> {
        self.facts.get_or_init(|| self.materialize_facts())
    }

    /// The relpath of every collected file — the keys [`Index::facts`]
    /// would return (same set `file_hashes` carries) — without
    /// deserializing any facts. `--debt`'s long-file count reads the
    /// files themselves and must not pay a full facts decode for the
    /// list (T-RUST-19BV).
    pub fn collected_files(&self) -> Vec<String> {
        self.file_hashes.keys().cloned().collect()
    }

    /// The indexed facts projected to the fields of `S` (T-OPT-08): on a
    /// fast-path open only the stored chunks `S::FIELDS` names are inflated
    /// per file, so the fields nobody asked for are never decoded. Once
    /// facts are materialized this clones only the projected fields. Same
    /// keys, same live-marking and same damaged-entry recovery as
    /// [`Index::facts`].
    pub fn facts_subset<S: FactsSubset + Sync>(&self) -> BTreeMap<String, S::Out> {
        if let Some(facts) = self.facts.get() {
            return facts
                .iter()
                .map(|(rel, f)| (rel.clone(), S::from_facts(f)))
                .collect();
        }
        let Some(pending) = &self.pending else {
            return BTreeMap::new();
        };
        self.disk.note_live(pending.keys.values().cloned());
        pending
            .keys
            .par_iter()
            .filter_map(|(rel, key)| {
                self.decode_pending_subset::<S>(pending, rel, key)
                    .map(|f| (rel.clone(), f))
            })
            .collect()
    }

    /// One pending file as the projection `S`: inflate only the stored chunks
    /// `S::FIELDS` names, assemble them into one small JSON object and parse
    /// that. An absent or damaged value re-extracts the file (same recovery
    /// as [`Index::decode_pending`]).
    fn decode_pending_subset<S: FactsSubset>(
        &self,
        pending: &PendingFacts,
        rel: &str,
        key: &str,
    ) -> Option<S::Out> {
        let parsed = pending
            .pack
            .get(key)
            .and_then(|value| subset_from_stored::<S>(value.as_bytes()));
        parsed.or_else(|| self.reextract(pending, rel).map(|f| S::from_facts(&f)))
    }

    /// Lazy test scope over the facts: on the fast path it decodes only the
    /// files the caller asks about (see [`TestScope`]).
    pub fn test_scope(&self) -> TestScope<'_> {
        TestScope {
            index: self,
            decoded: RefCell::new(BTreeMap::new()),
            noted: Cell::new(false),
        }
    }

    /// Deserialize the facts of a fast-path open from the loaded pack.
    /// Parallel like the full collect path (main decoded at open): the
    /// fast path must not be slower just because it decodes later.
    fn materialize_facts(&self) -> BTreeMap<String, FileFacts> {
        let Some(pending) = &self.pending else {
            return BTreeMap::new();
        };
        // This run observed these keys: keep them through any sweep.
        self.disk.note_live(pending.keys.values().cloned());
        pending
            .keys
            .par_iter()
            .filter_map(|(rel, key)| {
                self.decode_pending(pending, rel, key)
                    .map(|f| (rel.clone(), f))
            })
            .collect()
    }

    /// The facts of a file whose stored entry is absent or damaged, read
    /// again from the file. A `saved` index may not describe the file as it
    /// is now, so it gives up instead of mixing both.
    fn reextract(&self, pending: &PendingFacts, rel: &str) -> Option<FileFacts> {
        if self.saved {
            self.damaged.store(true, Ordering::Relaxed);
            return None;
        }
        collect::extract_one_snapped(
            rel,
            &self.cfg.root.join(rel),
            &self.disk,
            !cache_disabled(),
            &pending.pack,
        )
        .map(|((f, _), _, _)| f)
    }

    /// One pending file: parse its facts from the loaded pack; a value
    /// that is absent or no longer parses is re-extracted from its file
    /// (the tree stamp says its content did not change), so a damaged
    /// cache entry costs one file, never a wrong answer.
    fn decode_pending(
        &self,
        pending: &PendingFacts,
        rel: &str,
        key: &str,
    ) -> Option<FileFacts> {
        let parsed = pending.pack.get(key).and_then(|value| {
            let text = mcview_extract::cache::facts_text(value.as_bytes())?;
            serde_json::from_str::<FileFacts>(&text).ok()
        });
        parsed.or_else(|| self.reextract(pending, rel))
    }

    /// One pending file's `decorators`, inflating only that MCF3 chunk: the
    /// single field [`TestScope`] reads. An absent or damaged value
    /// re-extracts the file (same recovery as [`Index::decode_pending`]).
    fn decode_pending_decorators(
        &self,
        pending: &PendingFacts,
        rel: &str,
        key: &str,
    ) -> Option<Vec<DecoratorEntry>> {
        let parsed = pending.pack.get(key).and_then(|value| {
            let text = mcview_extract::cache::facts_field(value.as_bytes(), "decorators")??;
            serde_json::from_str::<Vec<DecoratorEntry>>(&text).ok()
        });
        parsed.or_else(|| self.reextract(pending, rel).map(|f| f.decorators))
    }

    /// The homonym and cross-type entries of `files`. Once facts are
    /// materialized they come from all of them. On a fast-path open it
    /// decodes only the files that can hold an entry named like one of
    /// `files`' own function symbols: the views graph indexes every symbol
    /// by name, and a group or copy touching `files` only contains entries
    /// with one of those names, so it is reconstructed complete.
    fn homonym_entries(
        &self,
        files: &BTreeSet<String>,
    ) -> Vec<mcview_views::homonyms::HomonymEntry> {
        let of_all = || derived::homonym_entries(self.facts(), &self.cfg);
        if self.facts.get().is_some() {
            return of_all();
        }
        let Some(pending) = &self.pending else {
            return of_all();
        };
        // The name index must describe these facts: a stale views graph
        // cannot bound the decode, so fall back to everything.
        let Some(d) = self
            .derived
            .as_ref()
            .filter(|d| d.hash == self.facts_hash())
        else {
            return of_all();
        };
        let names: BTreeSet<&str> = d
            .views
            .symbols
            .iter()
            .filter(|s| files.contains(&s.file) && s.kind == "function")
            .map(|s| s.name.as_str())
            .collect();
        let mut wanted: BTreeSet<&str> = files.iter().map(String::as_str).collect();
        for s in &d.views.symbols {
            if names.contains(s.name.as_str()) {
                wanted.insert(s.file.as_str());
            }
        }
        // Same live-marking as `materialize_facts`: a partial decode must
        // not let the sweep drop the files it did not read.
        self.disk.note_live(pending.keys.values().cloned());
        // Per file and in path order (`keys` is sorted): each file's facts
        // are released as soon as its entries are built.
        let per_file: Vec<Vec<_>> = pending
            .keys
            .par_iter()
            .filter(|(rel, _)| wanted.contains(rel.as_str()))
            .filter_map(|(rel, key)| {
                self.decode_pending(pending, rel, key)
                    .map(|f| derived::homonym_entries_of(rel, &f, &self.cfg))
            })
            .collect();
        per_file.into_iter().flatten().collect()
    }

    /// Archivos generados del proyecto (T-RUST-18K, área `generated`,
    /// decisión M-417 opción B; rutas conocidas T-RUST-18U): se detectan
    /// por ruta conocida (`[generated]` + defectos), por cabecera o por
    /// `.gitattributes`, y se cachean. El grafo NO los excluye — sus
    /// llamadas mantienen vivo el código a mano —; solo la presentación
    /// los aparta (`--status` los cuenta aparte, duplicados al final).
    ///
    /// T-OPT-04: sobre una huella válida el conjunto viene de la
    /// instantánea (`FastMeta`), no de releer cada cabecera; sin él, las
    /// cabeceras se leen en paralelo y el resultado completa la
    /// instantánea para el próximo comando.
    pub fn generated_files(&mut self) -> &BTreeSet<String> {
        if self.generated.is_none() {
            let set = self.generated_set();
            if !cache_disabled() && !self.saved {
                collect::note_generated(
                    &self.cfg.root,
                    &self.config_fingerprint,
                    &self.facts_hash(),
                    &set,
                );
            }
            self.generated = Some(set);
        }
        self.generated.as_ref().expect("generated just ensured")
    }

    /// The files of the index that are generated, by their path or header.
    fn generated_set(&self) -> BTreeSet<String> {
        let attrs = mcview_facts::generated::load_gitattributes(&self.cfg.root);
        let root = &self.cfg.root;
        let dirs = &self.cfg.generated_dirs;
        let files = &self.cfg.generated_files;
        let rels: Vec<&String> = self.file_hashes.keys().collect();
        rels.par_iter()
            .filter(|rel| {
                mcview_facts::generated::is_generated_with(root, rel.as_str(), &attrs, dirs, files)
            })
            .map(|rel| (*rel).clone())
            .collect()
    }

    /// Content key of the whole index: config fingerprint + version +
    /// every file's facts hash, in relpath order. Equal iff the
    /// derivations (graph, PageRank, duplicates over the same config)
    /// are equal — that is what both cache layers key on.
    pub fn facts_hash(&self) -> String {
        Self::facts_hash_of(&self.config_fingerprint, &self.file_hashes, &self.manifests)
    }

    /// [`facts_hash`](Self::facts_hash) over explicit inputs: the
    /// fast-path snapshot stores it and checks it against its own file
    /// hashes before serving them. `manifests` (package.json content
    /// hashes, T-RUST-19FA) mixes after the file hashes; empty mixes
    /// nothing, so pre-19FA snapshots hash as before.
    fn facts_hash_of(
        config_fingerprint: &str,
        file_hashes: &BTreeMap<String, String>,
        manifests: &BTreeMap<String, String>,
    ) -> String {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(config_fingerprint.as_bytes());
        h.update(b"\0");
        h.update(INDEX_CACHE_VERSION.as_bytes());
        h.update(b"\0");
        h.update(INDEX_CODE_HASH.as_bytes());
        h.update(b"\0");
        for (rel, fh) in file_hashes {
            h.update(rel.as_bytes());
            h.update(b"\0");
            h.update(fh.as_bytes());
            h.update(b"\n");
        }
        for (rel, mh) in manifests {
            h.update(rel.as_bytes());
            h.update(b"\0");
            h.update(mh.as_bytes());
            h.update(b"\n");
        }
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }

    fn derived_key(&self, hash: &str) -> String {
        format!("index-v{INDEX_CACHE_VERSION}-{hash}")
    }

    /// Sibling entry holding only `call_sites` (blob v6): read solely by
    /// [`Index::call_sites`], never by the ordinary derived load.
    fn call_sites_key(&self, hash: &str) -> String {
        format!("index-calls{INDEX_CACHE_VERSION}-{hash}")
    }

    // --------------------------------------------------------- derivations

    fn ensure_derived(&mut self) {
        let hash = self.facts_hash();
        if self.derived.as_ref().is_some_and(|d| d.hash == hash) {
            return;
        }
        // Disk layer: a previous process may have derived exactly this.
        if !cache_disabled() && self.load_derived(&hash) {
            return;
        }
        let _tb = timings::Stage::new("graph_build");
        let resolved = mcview_graph::build(self.facts(), &self.cfg);
        _tb.end();
        let _tv = timings::Stage::new("to_views_graph");
        // El grafo resuelto se consume al armar las vistas: no se guarda una
        // segunda copia completa.
        let views = derived::to_views_graph(resolved);
        _tv.end();
        let _tp = timings::Stage::new("pagerank");
        let rank = mcview_views::heatmap::pagerank(&views, &self.pcfg);
        _tp.end();
        self.derived = Some(Derived {
            hash,
            views,
            rank,
            duplicates: None,
            call_sites_loaded: true,
        });
        let _ts = timings::Stage::new("save_derived");
        self.save_derived();
        _ts.end();
    }

    /// Load the derived state stored for `hash`; `false` when it is absent,
    /// unparseable or of another version: a miss, never a wrong hit.
    fn load_derived(&mut self, hash: &str) -> bool {
        // `get_bytes`: read the stored blob in place, without copying it
        // first (binary since v3).
        let Some((views, rank, duplicates)) = self
            .disk
            .get_bytes(&self.derived_key(hash))
            .and_then(|bytes| blob::decode(&bytes))
        else {
            return false;
        };
        self.derived = Some(Derived {
            hash: hash.to_owned(),
            views,
            rank,
            duplicates,
            call_sites_loaded: false,
        });
        true
    }

    fn save_derived(&self) {
        if cache_disabled() {
            return;
        }
        let Some(d) = &self.derived else { return };
        let bytes = blob::encode(&d.views, &d.rank, &d.duplicates);
        // The new blob supersedes any older derived blob in the pack
        // (same facts, new hash; or an older index version): keep only
        // it, so the pack stays bounded.
        self.disk
            .put_unique_by_prefix_bytes("index-v", &self.derived_key(&d.hash), &bytes);
    }

    /// Persist the disk cache before an exit that skips destructors (the
    /// CLI's common exit): the same save `DiskCache`'s `Drop` would do.
    pub fn save_cache(&self) {
        self.disk.save();
    }

    /// A pure result of the views graph and the config (`--hierarchy`,
    /// `--islands`, `--k`, the groups of `--modules`), kept in the pack next
    /// to the derived blob. The key is the facts hash (config, code and every
    /// file) plus `nombre` and `params`, so a hit is exactly what `calcula`
    /// would return now. The key keeps the derived shape (`index-x-hash`),
    /// so the pack's sweep keeps it; one entry per `nombre`/`params`.
    pub fn memo<T, F>(&mut self, nombre: &str, params: &str, calcula: F) -> T
    where
        T: serde::Serialize + serde::de::DeserializeOwned,
        F: FnOnce(&mut Index) -> T,
    {
        if cache_disabled() {
            return calcula(self);
        }
        let tag = &collect::sha256_hex(format!("{nombre}\0{params}").as_bytes())[..16];
        let prefijo = format!("index-memo{tag}-");
        let key = format!("{prefijo}{}", self.facts_hash());
        if let Some(v) = self
            .disk
            .get_bytes(&key)
            .and_then(|b| serde_json::from_slice::<T>(&b).ok())
        {
            return v;
        }
        let v = calcula(self);
        if let Ok(bytes) = serde_json::to_vec(&v) {
            self.disk.put_unique_by_prefix_bytes(&prefijo, &key, &bytes);
        }
        v
    }

    /// T-RUST-19GR: analyzed files that write `name` as an identifier,
    /// `(file, line, line text)`, the lines that assign it first.
    pub fn files_writing_name(&self, name: &str) -> Vec<(String, u32, String)> {
        let analyzed: Vec<String> = self.file_hashes.keys().cloned().collect();
        mentions::donde_se_escribe(&self.cfg.root, &analyzed, name)
    }

    /// The views graph (deriving on first use / after any facts change).
    /// After a disk load its `call_sites` is empty until [`Self::call_sites`]
    /// is asked for: ordinary commands never read that entry.
    pub fn views_graph(&mut self) -> &ViewsGraph {
        self.ensure_derived();
        &self.derived.as_ref().expect("derived ensured").views
    }

    /// The recorded call sites, loaded on first ask from the sibling
    /// disk entry (or rebuilt from the graph when that entry is missing
    /// or damaged — a miss, never partial rows). Only `--calls`, the
    /// `mcview_calls` MCP tool, a symbol `--orient` (for each use's
    /// `why`, T-RUST-19GB) and an `--impact` that shows doubtful
    /// uses (for each shown doubt's real line, T-RUST-19GM; the
    /// latter two go through `load_call_sites_to`'s subset first)
    /// call this, and only here is that entry written: ordinary
    /// commands neither read it nor grow the pack.
    pub fn call_sites(&mut self) -> &BTreeMap<String, Vec<ViewsCallSite>> {
        self.ensure_derived();
        let d = self.derived.as_ref().expect("derived ensured");
        let key = self.call_sites_key(&d.hash);
        let cargados = d.call_sites_loaded;
        let en_disco = if cache_disabled() {
            None
        } else {
            self.disk
                .get_bytes(&key)
                .and_then(|b| blob::decode_call_sites(&b))
        };
        let falta = en_disco.is_none() && !cache_disabled();
        if !cargados {
            let sitios = en_disco.unwrap_or_else(|| {
                derived::to_views_graph(mcview_graph::build(self.facts(), &self.cfg)).call_sites
            });
            let d = self.derived.as_mut().expect("derived ensured");
            d.views.call_sites = sitios;
            d.call_sites_loaded = true;
        }
        if falta {
            let d = self.derived.as_ref().expect("derived ensured");
            let bytes = blob::encode_call_sites(&d.views.call_sites);
            self.disk
                .put_unique_by_prefix_bytes("index-calls", &key, &bytes);
        }
        &self
            .derived
            .as_ref()
            .expect("derived ensured")
            .views
            .call_sites
    }

    /// The rows of [`Self::call_sites`] that reach `ids`, for a symbol
    /// `--orient`: from disk only those are owned, and the entry stays
    /// marked as not loaded so `--calls` still reads it whole.
    fn load_call_sites_to(&mut self, ids: &BTreeSet<String>) {
        self.ensure_derived();
        let d = self.derived.as_ref().expect("derived ensured");
        if !d.call_sites_loaded && !cache_disabled() {
            let filas = self
                .disk
                .get_bytes(&self.call_sites_key(&d.hash))
                .and_then(|b| blob::decode_call_sites_to(&b, ids));
            if let Some(filas) = filas {
                self.derived.as_mut().expect("derived ensured").views.call_sites = filas;
                return;
            }
        }
        let _ = self.call_sites();
    }

    /// Personalised PageRank over the views graph (cached like the graph).
    pub fn pagerank(&mut self) -> &BTreeMap<String, f64> {
        self.ensure_derived();
        &self.derived.as_ref().expect("derived ensured").rank
    }

    /// Structural-duplicates report over the indexed facts (cached;
    /// persisted to disk with the derived blob once computed).
    pub fn duplicates(&mut self) -> &DuplicatesReport {
        self.ensure_derived();
        if self
            .derived
            .as_ref()
            .expect("derived ensured")
            .duplicates
            .is_none()
        {
            let entries = derived::duplicate_entries(self.facts(), &self.cfg, &self.walk_pos);
            let _td = timings::Stage::new("duplicates");
            let report = mcview_views::duplicates::analyze(
                &entries,
                self.cfg.jaccard_threshold,
                self.cfg.min_statements.max(0) as usize,
                true,
            );
            _td.end();
            self.derived.as_mut().expect("derived ensured").duplicates = Some(report);
            self.save_derived();
        }
        self.derived
            .as_ref()
            .expect("derived ensured")
            .duplicates
            .as_ref()
            .expect("duplicates just ensured")
    }

    /// Desvíos de primitiva sobre los hechos indexados (T-RUST-17B):
    /// funciones que usan un marcador crudo fuera del canónico. El
    /// resultado es puro de los hechos y la config, así que se guarda con
    /// [`Index::memo`] (T-OPT-08): la clave es el hash de hechos, que ya
    /// incluye la config, y repetir el comando no recorre ni decodifica
    /// nada.
    pub fn primitives(&mut self) -> mcview_views::primitives::PrimitivesReport {
        self.memo("primitives", "", |idx| {
            let entries = derived::primitive_entries(idx.facts());
            let decls = derived::primitive_decls(&idx.cfg);
            mcview_views::primitives::analyze(&entries, &decls)
        })
    }

    // -------------------------------------------------------------- queries

    /// Runtime census observations (symbol id → earliest time), read
    /// from `.mcview/*liveness*.jsonl` / `.salud/*liveness*.jsonl`.
    /// Cached against the facts hash; call `refresh_runtime` after new
    /// liveness files land without any source change.
    pub fn runtime(&mut self) -> &BTreeMap<String, i64> {
        self.ensure_derived();
        let hash = self.facts_hash();
        let fresh = self.runtime.as_ref().is_some_and(|(h, _)| *h == hash);
        if !fresh {
            let obs = {
                let d = self.derived.as_ref().expect("derived ensured");
                derived::read_runtime(&self.cfg.root.clone(), &d.views.symbols)
            };
            self.runtime = Some((hash, obs));
        }
        &self.runtime.as_ref().expect("runtime just set").1
    }

    pub fn refresh_runtime(&mut self) {
        self.runtime = None;
    }

    /// Census + levels + runtime proof (the summary view's inputs).
    pub fn census(&mut self) -> Census {
        // Clone the small pieces out from under the borrows.
        let (symbols, reasons, levels) = {
            let v = self.views_graph();
            let levels = v
                .levels
                .iter()
                .map(|(k, ids)| (k.clone(), ids.iter().cloned().collect()))
                .collect::<BTreeMap<String, BTreeSet<String>>>();
            (v.symbols.len(), v.reasons.clone(), levels)
        };
        let observed = self.runtime().clone();
        let proven: BTreeSet<String> = observed.keys().cloned().collect();
        let window = if observed.is_empty() {
            0
        } else {
            observed.values().max().unwrap_or(&0) - observed.values().min().unwrap_or(&0)
        };
        Census {
            name: self.pcfg.name.clone(),
            symbols,
            files: self.file_hashes.len(),
            reasons,
            levels,
            proven,
            window,
            observed,
        }
    }

    /// Homonym groups touching `files` (T-RUST-18N): same function
    /// name in 2+ files, grouped by body shape, divergent ones
    /// flagged. Computed on demand from facts (no derived cache:
    /// one walk per `--orient` call); test-excluded files never
    /// enter and identical trivial 1-statement groups are dropped
    /// by `homonyms::analyze`.
    pub fn homonyms_for(
        &self,
        files: &BTreeSet<String>,
    ) -> Vec<mcview_views::homonyms::HomonymGroup> {
        homonyms_in(&self.homonym_entries(files), files)
    }

    /// Almost-identical same-named methods of different owner types
    /// touching `files` (T-RUST-19AI, `copias entre tipos`): same
    /// shape similarity as the groups, reported apart, only above
    /// the high general bar. `impl Trait` and platform-conditioned
    /// copies never enter.
    pub fn cross_type_for(
        &self,
        files: &BTreeSet<String>,
    ) -> Vec<mcview_views::homonyms::CrossTypeCopy> {
        cross_type_in(&self.homonym_entries(files), files)
    }

    /// Orientation brief for one target (the `--orient` query, without
    /// twins: the duplicates section stays empty here — ask
    /// [`Index::duplicates`] for the report itself, as the CLI's
    /// `--no-twins` parity target does).
    pub fn orient(
        &mut self,
        target: &str,
    ) -> Result<mcview_views::orient::OrientBrief, mcview_views::orient::OrientError> {
        self.orient_with(target, false)
    }

    /// Orientation brief for one target, with twins when `with_twins`
    /// (the CLI's default `--orient`; `--no-twins` passes false). The
    /// duplicates report comes from [`Index::duplicates`] — cached, so
    /// asking twice costs one derivation — reshaped to the form
    /// `orient` consumes.
    pub fn orient_with(
        &mut self,
        target: &str,
        with_twins: bool,
    ) -> Result<mcview_views::orient::OrientBrief, mcview_views::orient::OrientError> {
        let dups = if with_twins {
            let report = self.duplicates().clone();
            Some(derived::orient_duplicates(&report))
        } else {
            None
        };
        // Conjunto generado (T-RUST-18K) antes de tomar la derivación:
        // el grafo lo conserva, la presentación lo aparta.
        let generated = self.generated_files().clone();
        self.ensure_derived();
        // T-RUST-19GB: a symbol target's uses carry `text`/`why`, which
        // need the recorded call sites; a file or module target (and a
        // seam, which this peek does not resolve) never loads them.
        let ids = {
            let d = self.derived.as_ref().expect("derived ensured");
            match mcview_views::orient::resolve(&d.views, &self.pcfg, target) {
                mcview_views::orient::ResolveOutcome::Target(t) => {
                    t.symbols(&d.views).unwrap_or_default()
                }
                mcview_views::orient::ResolveOutcome::Error(_) => BTreeSet::new(),
            }
        };
        if !ids.is_empty() {
            // T-RUST-19GK: the rows of its namesakes too, which tell the
            // files that use a different function of that name.
            // T-RUST-19GY devolución 4: también las filas que llegan a
            // las versiones superiores de los métodos contenedores de
            // la cadena de cada destino (los `super().m()` que busca
            // la vista); sin ellas la respuesta en caliente cortaba
            // llamadas que la fría mantenía. La decodificación sigue
            // trayendo solo ese subconjunto, nunca el archivo entero.
            let d = self.derived.as_ref().expect("derived ensured");
            let mut ids_carga = mentions::con_homonimos(&d.views, ids.clone());
            ids_carga.extend(mcview_views::orient::candidatos_contenedores(&d.views, &ids));
            self.load_call_sites_to(&ids_carga);
        }
        // The same proof-line reader `--impact` uses (one read per file).
        let line_text = self.line_text_reader();
        let d = self.derived.as_ref().expect("derived ensured");
        let test_scope = self.test_scope();
        let is_test = |file: &str, line, name: &str| test_scope.is_test(file, line, name);
        let mut brief = mcview_views::orient::orient_with_lines(
            &d.views,
            &self.pcfg,
            &d.rank,
            &d.views.levels,
            dups.as_ref(),
            &generated,
            &is_test,
            target,
            mcview_views::orient::DEFAULT_TOP,
            &line_text,
        )
        .or_else(|e| {
            // Only a target nothing in the graph answers to costs the scan.
            let seams = self.seams_named(target);
            if seams.is_empty() {
                return Err(e);
            }
            mcview_views::orient::orient_with_seams_lines(
                &d.views,
                &self.pcfg,
                &d.rank,
                &d.views.levels,
                dups.as_ref(),
                &generated,
                &is_test,
                target,
                mcview_views::orient::DEFAULT_TOP,
                &seams,
                &line_text,
            )
        })?;
        let files: BTreeSet<String> = brief.files.iter().cloned().collect();
        // Both sections read the same entries: build them once.
        let entries = self.homonym_entries(&files);
        brief.homonyms = homonyms_in(&entries, &files);
        brief.cross_type = cross_type_in(&entries, &files);
        // T-RUST-19CD: a module or file target lists its functions with
        // their firm callers from outside; a symbol target does not.
        if brief.kind == "module" || brief.kind == "path" {
            let d = self.derived.as_ref().expect("derived ensured");
            let mut fns = mcview_views::orient::public_functions(&d.views, &files);
            // The graph does not keep visibility: in Rust, the definition
            // line says it (`pub fn`, `pub(crate) fn`); a private `fn`
            // is not part of the module's surface.
            let mut lines: BTreeMap<String, Vec<String>> = BTreeMap::new();
            fns.retain(|f| {
                let Some((file, line)) = f.loc.rsplit_once(':') else {
                    return true;
                };
                if !file.ends_with(".rs") {
                    return true;
                }
                let src = lines.entry(file.to_owned()).or_insert_with(|| {
                    std::fs::read_to_string(self.cfg.root.join(file))
                        .map(|t| t.lines().map(str::to_owned).collect())
                        .unwrap_or_default()
                });
                let n: usize = line.parse().unwrap_or(0);
                match src.get(n.wrapping_sub(1)) {
                    Some(l) => l.trim_start().starts_with("pub"),
                    None => true,
                }
            });
            brief.public_functions = fns;
        }
        // T-RUST-19GI: a function/method target also says whether
        // files that write its name without being confirmed as users
        // may exist. A file, module or seam brief carries no
        // `symbol_targets` and is left exactly as it was; `--impact`
        // has its own path above and never pays this scan.
        if !brief.symbol_targets.is_empty() {
            let analyzed: Vec<String> = self.file_hashes.keys().cloned().collect();
            let root = self.cfg.root.clone();
            let d = self.derived.as_ref().expect("derived ensured");
            let js_omitted = self.js_omitted;
            mentions::rellenar_menciones(
                &mut brief,
                &d.views,
                &self.pcfg,
                &root,
                &analyzed,
                js_omitted,
            );
        }
        Ok(brief)
    }

    /// The proof-line reader shared by `--impact` and a symbol
    /// `--orient` (T-RUST-19FC/19GB): the raw text of a line under the
    /// indexed root, each file read once per answer however many rows
    /// it carries; a file that vanished or shrank since indexing
    /// yields no text (never a panic, never a misaligned line).
    fn line_text_reader(&self) -> impl Fn(&str, u32) -> String {
        let root = self.cfg.root.clone();
        let cache: RefCell<BTreeMap<String, Option<Vec<String>>>> =
            RefCell::new(BTreeMap::new());
        move |file: &str, line: u32| -> String {
            let mut cache = cache.borrow_mut();
            let lines = cache.entry(file.to_owned()).or_insert_with(|| {
                std::fs::read_to_string(root.join(file))
                    .ok()
                    .map(|t| t.lines().map(str::to_owned).collect())
            });
            match line.checked_sub(1).and_then(|n| {
                lines.as_ref().and_then(|v| v.get(n as usize))
            }) {
                Some(l) => l.clone(),
                None => String::new(),
            }
        }
    }

    /// Impact chain for one symbol target (T-RUST-19EZ, since 0.7.0):
    /// every file that reaches it directly or indirectly. One entry
    /// per resolved symbol; a file or module target is an error from
    /// the view, naming the symbol form to ask with.
    pub fn impact(
        &mut self,
        target: &str,
    ) -> Result<Vec<mcview_views::orient::SymbolImpact>, mcview_views::orient::OrientError> {
        self.impact_inner(target, false)
    }

    /// [`Self::impact`] with every doubtful file named
    /// (T-RUST-19GM): the asked-for full list (`--full` /
    /// `full: true`), not the default cap.
    pub fn impact_full(
        &mut self,
        target: &str,
    ) -> Result<Vec<mcview_views::orient::SymbolImpact>, mcview_views::orient::OrientError> {
        self.impact_inner(target, true)
    }

    fn impact_inner(
        &mut self,
        target: &str,
        completa: bool,
    ) -> Result<Vec<mcview_views::orient::SymbolImpact>, mcview_views::orient::OrientError> {
        self.ensure_derived();
        // T-RUST-19GM (second round): the answer is computed
        // first, with no site load at all. A freshly built graph
        // already carries the sites in memory and the view fills
        // the shown doubts from them; a disk-loaded one starts
        // without the rows (or with a subset a previous query in
        // this process loaded), so only when doubts are actually
        // shown are their destinations' sites loaded — by
        // `load_call_sites_to`, which keeps just those rows and
        // leaves the entry marked unloaded, so a later `--calls`
        // or another impact still reads what it needs whole — and
        // the shown lines completed from them. No shown doubt:
        // nothing is read.
        let sitios_en_memoria = self
            .derived
            .as_ref()
            .expect("derived ensured")
            .call_sites_loaded;
        let test_scope = self.test_scope();
        let is_test = |file: &str, line, name: &str| test_scope.is_test(file, line, name);
        // T-RUST-19FC (since 0.7.0): proof lines for the product
        // rows, through the shared reader above.
        let line_text = self.line_text_reader();
        let mut resultado = {
            let d = self.derived.as_ref().expect("derived ensured");
            if completa {
                mcview_views::orient::impact_with_lines_full(
                    &d.views,
                    &self.pcfg,
                    &d.views.levels,
                    &is_test,
                    &line_text,
                    target,
                )?
            } else {
                mcview_views::orient::impact_with_lines(
                    &d.views,
                    &self.pcfg,
                    &d.views.levels,
                    &is_test,
                    &line_text,
                    target,
                )?
            }
        };
        if !sitios_en_memoria {
            let destinos: BTreeSet<String> = resultado
                .iter()
                .flat_map(|imp| imp.destinos_de_dudas_mostradas())
                .collect();
            if !destinos.is_empty() {
                self.load_call_sites_to(&destinos);
                self.ensure_derived();
                let d = self.derived.as_ref().expect("derived ensured");
                mcview_views::orient::completar_lineas_de_dudas(&d.views, &mut resultado);
            }
        }
        Ok(resultado)
    }

    /// The measured scope of an impact answer (T-RUST-19FB, since
    /// 0.7.0): the indexed root, files indexed per language (from
    /// the already-collected relpaths, never a new disk walk), and
    /// whether a test area is declared (`[areas] test`, non-empty).
    /// Without the declaration the note says tests may appear as
    /// product.
    pub fn impact_scope(&self) -> mcview_views::orient::ImpactScope {
        let mut files_by_language: BTreeMap<String, usize> = BTreeMap::new();
        for rel in self.file_hashes.keys() {
            if let Some(entry) = mcview_extract::entry_for_path(rel) {
                *files_by_language.entry(entry.id.to_owned()).or_default() += 1;
            }
        }
        let tests_declared = self
            .cfg
            .areas
            .get("test")
            .is_some_and(|v| !v.is_empty())
            || self.pcfg.areas.get("test").is_some_and(|v| !v.is_empty());
        mcview_views::orient::ImpactScope {
            root: self.cfg.root.to_string_lossy().replace('\\', "/"),
            files_by_language,
            js_omitted: self.js_omitted,
            tests_declared,
            note: if tests_declared {
                String::new()
            } else {
                "no test area declared: tests may appear as product".to_owned()
            },
        }
    }

    /// The seams whose literal is exactly `target`, or one of the targets of
    /// the surface it names. Exactly: a misspelled symbol that happens to be
    /// a piece of some route must stay unresolved.
    fn seams_named(&self, target: &str) -> mcview_views::orient::SeamCatalog {
        let mut wanted = vec![target.trim()];
        if let Some(targets) = self.pcfg.surfaces.get(target.trim()) {
            wanted.extend(targets.iter().map(|t| t.trim()));
        }
        let cat = self.seams_catalog();
        [("exports", cat.exports), ("touches", cat.touches), ("consumes", cat.consumes)]
            .into_iter()
            .filter_map(|(side, mut kinds)| {
                for literals in kinds.values_mut() {
                    literals.retain(|l, _| wanted.contains(&l.as_str()));
                }
                kinds.retain(|_, literals| !literals.is_empty());
                (!kinds.is_empty()).then(|| (side.to_owned(), kinds))
            })
            .collect()
    }

    /// Flow query over an already-resolved brief (`--orient --flow`):
    /// the route trace for the brief's files, neighbour modules by line
    /// of work and the `[services]` attachment, exactly as the
    /// T-RUST-07B CLI wired it inline. Presentation (text rows, JSON,
    /// Mermaid, HTML) stays in the caller.
    pub fn flow_for(&mut self, brief: &mcview_views::orient::OrientBrief) -> FlowData {
        self.ensure_derived();
        let d = self.derived.as_ref().expect("derived ensured");
        let files_set: BTreeSet<String> = brief.files.iter().cloned().collect();
        let inside: BTreeSet<String> = d
            .views
            .symbols
            .iter()
            .filter(|s| files_set.contains(&s.file))
            .map(|s| s.id.clone())
            .collect();
        let outcome = mcview_views::flow::trace(&d.views, &self.pcfg, &inside, &d.rank);
        let (usan, depende) =
            mcview_views::flow::neighbors_by_module(&d.views, &self.pcfg, &inside, &files_set);
        let declared = derived::services_declared(&self.cfg);
        let reach = mcview_views::services::reach(&d.views, &declared);
        let services = if reach.is_empty() {
            None
        } else {
            let shared = mcview_views::services::shared(&reach);
            let compartidos = files_set.intersection(&shared).count();
            Some((
                mcview_views::services::from_files(&reach, &files_set),
                compartidos,
                brief.files.len(),
            ))
        };
        FlowData {
            outcome,
            usan,
            depende,
            services,
        }
    }

    // ------------------------------------------------- T-RUST-07C queries

    /// `[services]` in declaration order (name, entrypoint file).
    pub fn services(&self) -> Vec<(String, String)> {
        derived::services_declared(&self.cfg)
    }

    /// The project's seam catalog, read from its sources on every call;
    /// empty and undeclared without `[seams]`.
    pub fn seams_catalog(&self) -> mcview_views::seams::Catalog {
        seams::catalog(self)
    }

    /// Snapshot for `--diff` (`views/diff.py:Snapshot`) over this
    /// index's current facts.
    pub fn snapshot(&mut self) -> mcview_views::diff::Snapshot {
        self.ensure_derived();
        // T-OPT-08: only the fields the snapshot reads are decoded.
        let facts = self.facts_subset::<derived::DiffSubset>();
        let d = self.derived.as_ref().expect("derived ensured");
        derived::snapshot_from(&facts, &self.cfg, &d.views, &d.rank)
    }

    /// Run `f` over the index of a git ref (or of the working tree when
    /// `ref_` is None): the ref is checked out in a detached temporary
    /// worktree that is always removed afterwards, even when opening the
    /// index fails — the mechanism `--diff`'s snapshot and `--debt
    /// --since`'s before-panel share, so neither leaves worktrees
    /// behind. A ref git cannot check out fails before `f` runs, naming
    /// git's own stderr. The current toml is copied into the worktree
    /// when the ref predates it, exactly as Python does.
    pub fn with_ref_index<R>(
        repo: &Path,
        ref_: Option<&str>,
        toml_path: &Path,
        f: impl FnOnce(&mut Index) -> R,
    ) -> Result<R, String> {
        let Some(r) = ref_ else {
            let mut idx = Index::open(toml_path)?;
            return Ok(f(&mut idx));
        };
        check_ref(r)?;
        let unique = format!(
            "mcview-wt-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        let tmp = std::env::temp_dir().join(unique);
        let run = |args: &[&str]| -> Result<std::process::Output, String> {
            mcview_facts::git_in(repo)
                .args(args)
                .output()
                .map_err(|e| format!("git: {e}"))
        };
        let add = run(&["worktree", "add", "--detach", "-q", tmp.to_str().unwrap_or(""), r])?;
        if !add.status.success() {
            return Err(format!(
                "git worktree add failed: {}",
                String::from_utf8_lossy(&add.stderr).trim()
            ));
        }
        let cleanup = |tmp: &Path| {
            let _ = mcview_facts::git_in(repo)
                .args(["worktree", "remove", "--force"])
                .arg(tmp)
                .output();
            let _ = std::fs::remove_dir_all(tmp);
        };
        let result = (|| -> Result<R, String> {
            let toml_abs = if toml_path.is_absolute() {
                toml_path.to_path_buf()
            } else {
                std::env::current_dir()
                    .map_err(|e| format!("{e}"))?
                    .join(toml_path)
            };
            // Canonicalize both sides: on macOS `/tmp` is a symlink to
            // `/private/tmp` and git reports the physical toplevel —
            // a lexical strip would miss the worktree-relative path.
            let toml_abs = std::fs::canonicalize(&toml_abs).unwrap_or(toml_abs);
            let repo_canonical = std::fs::canonicalize(repo).unwrap_or_else(|_| repo.to_path_buf());
            let rel = toml_abs
                .strip_prefix(&repo_canonical)
                .map_err(|_| format!("{} is outside {}", toml_abs.display(), repo.display()))?
                .to_path_buf();
            let toml_tmp = tmp.join(&rel);
            if !toml_tmp.exists() {
                if let Some(parent) = toml_tmp.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| format!("{e}"))?;
                }
                std::fs::copy(&toml_abs, &toml_tmp).map_err(|e| format!("{e}"))?;
            }
            // Seed the base checkout with a copy of the project's cache: the
            // pack is keyed by content and path, so every file the two
            // versions share is a hit instead of a full re-extraction. A
            // copy, so the base run's own sweep never touches the original.
            if !mcview_extract::cache::cache_disabled() {
                if let (Ok(cur), Ok(base)) = (Config::load(&toml_abs), Config::load(&toml_tmp)) {
                    let from = mcview_extract::cache::cache_dir(&cur.root)
                        .join(mcview_extract::cache::PACK_NAME);
                    let to_dir = mcview_extract::cache::cache_dir(&base.root);
                    let dest = to_dir.join(mcview_extract::cache::PACK_NAME);
                    if from.is_file()
                        && mcview_facts::state_path_ok(&from)
                        && mcview_facts::create_state_dir(&to_dir).is_ok()
                        && mcview_facts::state_path_ok(&dest)
                    {
                        let _ = std::fs::copy(&from, &dest);
                    }
                }
            }
            let mut idx = Index::open_quiet(&toml_tmp)?;
            Ok(f(&mut idx))
        })();
        cleanup(&tmp);
        result
    }

    /// `views/diff.py:snapshot_of`: the snapshot at `ref` (a detached
    /// git worktree, removed afterwards) or of the working tree when
    /// `ref` is None, via [`Index::with_ref_index`].
    pub fn snapshot_of(
        repo: &Path,
        ref_: Option<&str>,
        toml_path: &Path,
    ) -> Result<mcview_views::diff::Snapshot, String> {
        let Some(r) = ref_ else {
            let mut idx = Index::open(toml_path)?;
            return Ok(idx.snapshot());
        };
        // The base of a diff is a commit: its snapshot never changes for the
        // same code and config, so a repeated `--diff <ref>` reads it back
        // instead of checking the whole tree out again.
        let memo = base_snapshot_memo(repo, r, toml_path);
        if let Some(p) = &memo {
            if mcview_facts::state_path_ok(p) {
                if let Some(snap) = std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
                    return Ok(snap);
                }
            }
        }
        let result = Self::with_ref_index(repo, Some(r), toml_path, |idx| idx.snapshot());
        if let (Ok(snap), Some(p)) = (&result, &memo) {
            save_base_snapshot(p, snap);
        }
        result
    }

    /// Build the workspace weave from the `mcview*.toml` files in
    /// `config_dir` (T-RUST-07C): each project is indexed on its own
    /// and woven with its seam catalog. The
    /// principal index is not reused — the weave is its own union.
    pub fn weave_for(config_dir: &Path) -> Result<mcview_graph::weave::Weave, String> {
        let configs = mcview_graph::weave::workspace_configs(config_dir);
        let mut projects: BTreeMap<String, mcview_graph::weave::ProjectInput> =
            BTreeMap::new();
        for (label, path) in &configs {
            let idx = Index::open(path)?;
            let graph = mcview_graph::build(idx.facts(), idx.config());
            let cat = idx.seams_catalog();
            projects.insert(
                label.clone(),
                mcview_graph::weave::ProjectInput {
                    graph,
                    cfg: idx.config().clone(),
                    catalog: mcview_graph::weave::SeamCatalog {
                        exports: cat.exports.clone(),
                        touches: cat.touches.clone(),
                        consumes: cat.consumes.clone(),
                        declarado: cat.declarado,
                    },
                },
            );
        }
        Ok(mcview_graph::weave::build(&projects))
    }

    /// The weave as views inputs: exported graph + composed
    /// `ProjectConfig` (`derived::weave_project_config`).
    pub fn weave_views(
        weave: &mcview_graph::weave::Weave,
    ) -> (ViewsGraph, ProjectConfig) {
        (
            derived::to_views_graph(weave.graph.clone()),
            derived::weave_project_config(weave),
        )
    }

    /// The weave as `decisions::WeaveInput` (T-RUST-05I API): exported
    /// prefixed graph, one `ProjectConfig` per label, and the weave's
    /// applied seams as `RouteSeam`s. The per-label configs are the
    /// same conversion `weave_views` composes, without prefixing.
    pub fn weave_input(
        weave: &mcview_graph::weave::Weave,
    ) -> mcview_views::decisions::WeaveInput {
        let cfgs = weave
            .projects()
            .iter()
            .map(|(label, p)| (label.clone(), derived::to_project_config(&p.cfg)))
            .collect();
        mcview_views::decisions::WeaveInput {
            graph: derived::to_views_graph(weave.graph.clone()),
            cfgs,
            applied_seams: weave
                .applied_seams
                .iter()
                .map(|c| mcview_views::route::RouteSeam {
                    kind: c.kind.clone(),
                    literal: c.literal.clone(),
                    from: c.from.clone(),
                    to: c.to.clone(),
                })
                .collect(),
        }
    }

    /// Catalogs of every workspace project declaring `[seams]`, by
    /// project name (`mcview.py --bridges` / `--cross` inputs;
    /// `views/seams.py:workspace_catalogs`), and which ones do not declare it.
    pub fn bridges_catalogs(config_dir: &Path) -> seams::WorkspaceSeams {
        let mut out = seams::WorkspaceSeams::default();
        for path in mcview_graph::weave::workspace_config_paths(config_dir) {
            let Ok(cfg) = Config::load(&path) else {
                continue;
            };
            if !seams::declared(&cfg) {
                out.undeclared.push(cfg.name);
                continue;
            }
            let Ok(idx) = Index::open(&path) else {
                continue;
            };
            out.catalogs.insert(cfg.name.clone(), idx.seams_catalog());
            out.languages.insert(cfg.name, cfg.language);
        }
        out
    }

    /// Where this brief's flow crosses into the workspace's other
    /// projects (`--orient --flow --cross`).
    pub fn crossings_for(
        &mut self,
        files: &BTreeSet<String>,
        config_dir: &Path,
    ) -> mcview_views::seams::Crossings {
        let own_name = self.cfg.name.clone();
        let own = self.seams_catalog();
        let mut otros = Self::bridges_catalogs(config_dir).catalogs;
        otros.remove(&own_name);
        mcview_views::seams::crossings(&own, files, &otros)
    }

    /// The workshop model (`--atlas --workshop`): every workspace
    /// project's module level and their seams, combined by
    /// `mcview_views::workshop::combine`.
    pub fn workshop_for(
        config_dir: &Path,
    ) -> Result<serde_json::Value, String> {
        let configs = mcview_graph::weave::workspace_configs(config_dir);
        let mut inputs: BTreeMap<String, mcview_views::workshop::WorkshopProject> =
            BTreeMap::new();
        for (label, path) in &configs {
            let mut idx = Index::open(path)?;
            let graph = idx.views_graph().clone();
            let pcfg = idx.pcfg.clone();
            let rank = idx.pagerank().clone();
            // Python dict order (later level wins on overlap: the
            // level sets are not disjoint) — not `BTreeMap` order.
            let mut statuses: BTreeMap<String, String> = BTreeMap::new();
            for level in [
                "ALIVE_PRODUCT",
                "ALIVE_PRODUCT_WEAK",
                "ALIVE_NOT_PRODUCT",
                "ALIVE_BY_NESTING",
                "DEAD_CANDIDATE",
            ] {
                if let Some(ids) = graph.levels.get(level) {
                    for id in ids {
                        statuses.insert(id.clone(), level.to_owned());
                    }
                }
            }
            let by_id: BTreeMap<&str, &mcview_views::graph::Symbol> = graph
                .symbols
                .iter()
                .map(|s| (s.id.as_str(), s))
                .collect();
            let roots: BTreeSet<String> = graph
                .product_roots
                .iter()
                .filter(|r| {
                    by_id
                        .get(r.as_str())
                        .map(|s| pcfg.is_product(&s.file))
                        .unwrap_or(false)
                })
                .cloned()
                .collect();
            // `views/workshop.py:combine` per project: the atlas at its
            // default axis ("layer"), module level only — the combine
            // (T-RUST-05I API) takes that level as exported input.
            let modelo = mcview_views::atlas::build(
                &graph,
                &pcfg,
                &rank,
                &statuses,
                &roots,
                None,
                None,
                "layer",
            );
            inputs.insert(
                label.clone(),
                mcview_views::workshop::WorkshopProject {
                    root: idx.cfg.root.to_string_lossy().into_owned(),
                    cfg: pcfg,
                    module: modelo.levels.module_,
                    catalog: idx.seams_catalog(),
                },
            );
        }
        let mut modelo =
            serde_json::to_value(mcview_views::workshop::combine(&inputs))
                .map_err(|e| e.to_string())?;
        // Python's node dicts carry `project` LAST (workshop.py appends
        // it after the atlas built the node); the Rust struct serializes
        // it after `level`. The canvas page embeds this JSON verbatim,
        // so restore the insertion order here, at the presentation seam.
        const NODE_ORDER: [&str; 16] = [
            "id", "symbols", "statuses", "depth", "sueltos", "parent", "level", "name",
            "status", "via_despacho", "dispatch", "hidden", "pct", "layer", "col", "project",
        ];
        if let Some(nodes) = modelo
            .get_mut("levels")
            .and_then(|l| l.get_mut("module"))
            .and_then(|m| m.get_mut("nodes"))
            .and_then(serde_json::Value::as_array_mut)
        {
            for node in nodes.iter_mut() {
                if let serde_json::Value::Object(map) = node {
                    let mut reordered = serde_json::Map::new();
                    for key in NODE_ORDER {
                        if let Some(v) = map.shift_remove(key) {
                            reordered.insert(key.to_owned(), v);
                        }
                    }
                    let rest: Vec<String> = map.keys().cloned().collect();
                    for key in rest {
                        if let Some(v) = map.shift_remove(&key) {
                            reordered.insert(key, v);
                        }
                    }
                    *map = reordered;
                }
            }
        }
        Ok(modelo)
    }

    /// `--reindex`: build/update the caches and report the same symbol
    /// and file counts as the summary. `reparsed` counts the files whose
    /// extract-cache entry was missing before this run (all of them when
    /// the cache is disabled).
    pub fn reindex(config_path: &Path) -> Result<ReindexReport, String> {
        let cfg = Config::load(config_path)?;
        let excluded = compile_excluded(&cfg)?;
        let files = collect::walk(&cfg.root, &cfg, &excluded, true).files;
        let disk = DiskCache::without_seed(&cfg.root);
        let disabled = cache_disabled();
        let reparsed = files
            .par_iter()
            .filter(|(rel, path)| {
                std::fs::read(path).is_ok_and(|bytes| {
                    disabled || disk.get(&mcview_extract::cache::cache_key(&bytes, rel)).is_none()
                })
            })
            .count();
        // Los memos de `--exists` de archivos borrados o renombrados no se
        // limpian solos: la mantención barre el directorio; la consulta
        // normal no paga ese listado.
        derived::exists_memo_gc(&cfg.root);
        let mut idx = Index::open_unseeded(config_path)?;
        idx.pagerank();
        Ok(ReindexReport {
            symbols: idx.views_graph().symbols.len(),
            files: idx.file_hashes.len(),
            reparsed,
        })
    }

    /// Bring the stored index up to date in one step: what
    /// [`with_saved`](Self::with_saved) answers from stays whole until the
    /// new facts and graph are both ready.
    pub fn renew(config_path: &Path) -> Result<(), String> {
        let (cfg, text) = Config::load_with_text(config_path)?;
        let fingerprint = collect::sha256_hex(text.as_bytes());
        derived::exists_memo_gc(&cfg.root);
        let mut unsaved = Index::build_unsaved(cfg, fingerprint, false, false, Some(config_path))?;
        unsaved.index.ensure_derived();
        if let Some(meta) = unsaved.meta.as_mut() {
            meta.generated = Some(unsaved.index.generated_set());
        }
        unsaved.save();
        Ok(())
    }

    /// The language `--exists` reads a candidate in (T-RUST-19CJ): `lang`
    /// when given (a language id such as `rust`), else the row claiming
    /// `rel`'s extension. A candidate without extension (stdin) stays
    /// Python, as before. An extension no row reads, or an unknown id, is an
    /// error: answering «nothing similar among 0 symbols» would read as «it
    /// does not exist».
    pub fn exists_language(rel: &str, lang: Option<&str>) -> Result<&'static str, String> {
        let known = || {
            mcview_extract::LANGUAGES
                .iter()
                .map(|l| l.id)
                .collect::<Vec<_>>()
                .join(", ")
        };
        if let Some(id) = lang {
            return mcview_extract::entry_for_language(id)
                .map(|l| l.id)
                .ok_or_else(|| format!("unknown language «{id}»; known: {}", known()));
        }
        if let Some(l) = mcview_extract::entry_for_path(rel) {
            return Ok(l.id);
        }
        match Path::new(rel).extension() {
            None => Ok("python"),
            Some(ext) => Err(format!(
                "{rel}: no language reads «.{}» files (known: {}); pass --lang",
                ext.to_string_lossy(),
                known()
            )),
        }
    }

    /// Does this candidate source already exist? (the `--exists` query),
    /// without opening the index: it reads the config, the files on disk
    /// and its own memo, and loads the facts pack only when some file
    /// misses the memo. Same config and exclude-pattern errors as
    /// [`open`](Self::open).
    pub fn exists_from_config(
        config_path: &Path,
        src: &str,
        rel: &str,
        lang: &str,
    ) -> Result<mcview_views::exists::ExistsResult, String> {
        let cfg = Config::load(config_path)?;
        let excluded = compile_excluded(&cfg)?;
        let rel = index_name(config_path, &cfg.root, rel);
        Ok(derived::exists_query(&cfg.root, &cfg, &excluded, src, &rel, lang))
    }
}

/// `path` as the index names it: relative to the configured root when it is
/// a file under it, else its full path (a draft elsewhere is not the
/// project's file of that name). A path that is no file stays as written.
/// `--exists` leaves the candidate's own file out by this name, so `./a.py`,
/// an absolute path or one written from another folder must not turn the
/// file into a copy of itself.
///
/// `path` is read from the working directory, then from the config's folder,
/// then from the root; the first that exists decides.
fn index_name(config_path: &Path, root: &Path, path: &str) -> String {
    let config_dir = config_path.parent().unwrap_or(Path::new(""));
    let found = [PathBuf::from(path), config_dir.join(path), root.join(path)]
        .into_iter()
        .find(|p| p.is_file());
    // Only the folder is resolved: the index names a link by its own name.
    let full = found.and_then(|f| {
        let dir = f.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
        Some(dir.canonicalize().ok()?.join(f.file_name()?))
    });
    let Some(full) = full else {
        return path.to_owned();
    };
    let root = root.canonicalize();
    let rel = root.ok().and_then(|r| full.strip_prefix(r).ok()).unwrap_or(&full);
    rel.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/")
}

fn homonyms_in(
    entries: &[mcview_views::homonyms::HomonymEntry],
    files: &BTreeSet<String>,
) -> Vec<mcview_views::homonyms::HomonymGroup> {
    let groups = mcview_views::homonyms::analyze(entries);
    mcview_views::homonyms::homonyms_of_target(&groups, files)
}

fn cross_type_in(
    entries: &[mcview_views::homonyms::HomonymEntry],
    files: &BTreeSet<String>,
) -> Vec<mcview_views::homonyms::CrossTypeCopy> {
    mcview_views::homonyms::cross_type_copies(entries)
        .into_iter()
        .filter(|c| files.contains(&c.a.file) || files.contains(&c.b.file))
        .collect()
}

/// Where the snapshot of a diff base lives: `.mcview/diff-base/<key>.snap`,
/// keyed by the resolved commit, the code that derives it (extractor and
/// index hashes) and the config bytes. `None` when the cache is off or the
/// ref is not a commit (then the base is always built fresh).
fn base_snapshot_memo(repo: &Path, r: &str, toml_path: &Path) -> Option<std::path::PathBuf> {
    use sha2::{Digest, Sha256};
    if cache_disabled() {
        return None;
    }
    let out = mcview_facts::git_in(repo)
        .args(["rev-parse", "--verify", "--quiet", &format!("{r}^{{commit}}")])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let commit = String::from_utf8(out.stdout).ok()?;
    let toml = std::fs::read(toml_path).ok()?;
    let root = Config::load(toml_path).ok()?.root;
    let mut h = Sha256::new();
    for part in [
        commit.trim().as_bytes(),
        INDEX_CODE_HASH.as_bytes(),
        mcview_extract::cache::EXTRACTOR_CODE_HASH.as_bytes(),
        INDEX_CACHE_VERSION.as_bytes(),
        &toml,
    ] {
        h.update(part);
        h.update([0u8]);
    }
    let key: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Some(root.join(".mcview").join("diff-base").join(format!("{}.snap", &key[..32])))
}

/// Keep at most this many base snapshots; the oldest go first.
const DIFF_BASE_KEEP: usize = 8;

/// Best effort: a failed write only costs the next diff a fresh build.
fn save_base_snapshot(path: &Path, snap: &mcview_views::diff::Snapshot) {
    let Some(dir) = path.parent() else { return };
    if mcview_facts::create_state_dir(dir).is_err() {
        return;
    }
    if !mcview_facts::state_path_ok(path) {
        return;
    }
    let Ok(bytes) = serde_json::to_vec(snap) else {
        return;
    };
    let tmp = dir.join(format!(".tmp-{}", std::process::id()));
    if !mcview_facts::state_path_ok(&tmp) {
        return;
    }
    if std::fs::write(&tmp, bytes).is_err() || std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    let mut olds: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| !e.file_type().is_ok_and(|t| t.is_symlink()))
        .filter(|e| e.path().extension().is_some_and(|x| x == "snap"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if olds.len() > DIFF_BASE_KEEP {
        olds.sort();
        for (_, p) in &olds[..olds.len() - DIFF_BASE_KEEP] {
            let _ = std::fs::remove_file(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// T-RUST-19CK: the derived cache key carries a hash of the code that
    /// derives (graph, views, index, facts), so a resolver change is never
    /// served from an entry an older build wrote.
    #[test]
    fn derived_key_carries_the_derivation_code_hash() {
        assert_eq!(INDEX_CODE_HASH.len(), 64, "{INDEX_CODE_HASH}");
        assert!(INDEX_CODE_HASH.bytes().all(|b| b.is_ascii_hexdigit()));
        let build = include_str!("../build.rs");
        for root in ["\"src\"", "../graph/src", "../views/src", "../facts/src"] {
            assert!(build.contains(root), "build.rs must hash {root}");
        }
        // Windows checks out CRLF (`core.autocrlf`): compare on LF.
        let src = include_str!("lib.rs").replace("\r\n", "\n");
        // The hashing body lives in `facts_hash_of` (the public
        // `facts_hash` delegates to it); the code hash must be mixed there.
        let body = &src[src.find("fn facts_hash_of").unwrap()..];
        let body = &body[..body.find("\n    }\n").unwrap()];
        assert!(body.contains("INDEX_CODE_HASH"), "facts_hash must mix the code hash");
    }

    fn temp_root(tag: &str) -> crate::tmp_test::Dir {
        let dir = crate::tmp_test::fixture(tag);
        std::fs::create_dir_all(dir.join("src")).expect("temp root");
        dir
    }

    /// Two files, twins with 4-statement bodies + one small function.
    fn write_project(root: &Path) -> PathBuf {
        let body = "pub fn gemelo() -> i64 {\n\
                    let a = 1;\n\
                    let b = a + 1;\n\
                    let c = b + 1;\n\
                    c + 1\n\
                    }\n";
        std::fs::write(
            root.join("src/a.rs"),
            format!("{body}pub fn chico() -> i64 {{ 7 }}\n"),
        )
        .expect("write a.rs");
        std::fs::write(
            root.join("src/b.rs"),
            format!("{body}pub fn quien_usa() -> i64 {{ gemelo() + chico() }}\n"),
        )
        .expect("write b.rs");
        let toml = root.join("mcview.toml");
        std::fs::write(
            &toml,
            "[project]\nname = \"idx-test\"\nlanguage = \"rust\"\n\n\
             [roots]\ndirs = [\"src\"]\nproduct_dirs = [\"src\"]\n",
        )
        .expect("write toml");
        toml
    }

    #[test]
    fn open_queries() {
        let root = temp_root("open");
        let toml = write_project(&root);
        let mut idx = Index::open(&toml).expect("open");
        let census = idx.census();
        assert_eq!(census.files, 2);
        assert!(census.symbols >= 4, "symbols: {}", census.symbols);
        let brief = idx.orient("gemelo").expect("orient resolves");
        assert!(brief.symbols > 0 && !brief.files.is_empty());
        // The 4-statement twins form one Type-1/2 group; `chico` (1
        // statement) never enters the duplicates queue.
        {
            let dups = idx.duplicates();
            assert!(
                dups.type12
                    .iter()
                    .any(|g| g.symbols.iter().any(|s| s.name == "gemelo")),
                "twin group expected: {:?}",
                dups.type12
                    .iter()
                    .map(|g| &g.fingerprint)
                    .collect::<Vec<_>>()
            );
            assert!(
                !dups
                    .type12
                    .iter()
                    .flat_map(|g| &g.symbols)
                    .any(|s| s.name == "chico"),
                "below-minimum twin must not queue"
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A projection that keeps only one top-level field: the test's stand-in
    /// for a command that asks for what it uses.
    #[derive(serde::Deserialize)]
    struct SoloSimbolos {
        #[serde(default)]
        symbols: Vec<mcview_facts::SymbolFact>,
    }

    impl FactsSubset for SoloSimbolos {
        type Out = Vec<mcview_facts::SymbolFact>;
        const FIELDS: &'static [&'static str] = &["symbols"];
        fn from_facts(f: &FileFacts) -> Self::Out {
            f.symbols.clone()
        }
        fn from_json(text: &str) -> Option<Self::Out> {
            serde_json::from_str::<SoloSimbolos>(text)
                .ok()
                .map(|s| s.symbols)
        }
    }

    #[test]
    fn facts_subset_equals_the_projection_of_all_facts() {
        // The subset path (fast open, fields inflated on demand) must equal
        // projecting the fully materialized facts, file by file.
        let root = temp_root("subset");
        let toml = write_project(&root);
        let full: BTreeMap<String, FileFacts> = {
            let idx = Index::open(&toml).expect("open");
            idx.facts().clone()
        };
        let idx = Index::open(&toml).expect("fast open");
        let subset = idx.facts_subset::<SoloSimbolos>();
        assert_eq!(subset.len(), full.len());
        for (rel, symbols) in &subset {
            assert_eq!(symbols, &full[rel].symbols, "{rel}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A project with methods, an inline test module and attribute reads:
    /// the three shapes `DiffSubset` must carry (method owners for the
    /// product-use filter, `test` decorators and non-lexical ref sites).
    fn write_diff_project(root: &Path) -> PathBuf {
        std::fs::write(
            root.join("src/caja.rs"),
            "pub struct Caja {\n    pub valor: i64,\n}\n\n\
             impl Caja {\n    \
                 pub fn nuevo() -> Self {\n        Self { valor: 1 }\n    }\n\n    \
                 pub fn lee(&self) -> i64 {\n        self.valor\n    }\n\n    \
                 pub fn doble(&self) -> i64 {\n        self.lee() * 2\n    }\n}\n",
        )
        .expect("write caja.rs");
        std::fs::write(
            root.join("src/uso.rs"),
            "use crate::caja::Caja;\n\n\
             pub fn usa(c: &Caja) -> i64 {\n    c.doble() + c.valor\n}\n\n\
             #[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    \
             fn prueba() {\n        let c = Caja::nuevo();\n        let a = usa(&c);\n        \
             let b = c.doble();\n        let d = c.lee();\n        assert_eq!(a, 4);\n        \
             assert_eq!(b, 2);\n        assert_eq!(d, 1);\n    }\n}\n",
        )
        .expect("write uso.rs");
        std::fs::write(root.join("src/lib.rs"), "pub mod caja;\npub mod uso;\n")
            .expect("write lib.rs");
        let toml = root.join("mcview.toml");
        std::fs::write(
            &toml,
            "[project]\nname = \"idx-test\"\nlanguage = \"rust\"\n\n\
             [roots]\ndirs = [\"src\"]\nproduct_dirs = [\"src\"]\n",
        )
        .expect("write toml");
        toml
    }

    #[test]
    fn diff_snapshot_from_the_fast_path_equals_the_one_from_all_facts() {
        // T-OPT-08: the fast open inflates only DiffSubset's fields; the
        // snapshot built from them must be identical to the one built from
        // the fully materialized facts, `product_uses` included.
        // `MCVIEW_EXTRACT_NO_CACHE` is process-wide: hold the lock so no
        // parallel test disables the cache under these opens.
        let _env = crate::test_env::lock();
        let root = temp_root("diff-subset");
        let toml = write_diff_project(&root);
        let full = {
            let mut idx = Index::open(&toml).expect("open");
            let _ = idx.facts(); // materialized route: DiffSubset::from_facts
            idx.snapshot()
        };
        let fast = {
            let mut idx = Index::open(&toml).expect("fast open");
            let snap = idx.snapshot();
            #[cfg(unix)]
            assert!(
                idx.facts.get().is_none(),
                "el snapshot tibio no materializa todos los hechos"
            );
            snap
        };
        assert_eq!(fast, full);
        assert!(
            !full.product_uses.is_empty(),
            "el fixture debe producir usos de producto: {:?}",
            full.product_uses
        );
        assert!(
            full.grams.iter().any(|g| g.test),
            "el fixture debe tener un test en línea"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_scope_from_the_fast_path_equals_the_one_from_all_facts() {
        // T-RUST-19DF: TestScope answers per file. On the fast path it
        // decodes single files itself (`decode_pending`), so it must read
        // the MCF3 chunks exactly like the fully materialized facts do.
        // `MCVIEW_EXTRACT_NO_CACHE` is process-wide: hold the lock so no
        // parallel test disables the cache under these opens.
        let _env = crate::test_env::lock();
        let root = temp_root("test-scope");
        let toml = write_diff_project(&root);
        let (symbols, full): (Vec<(String, u32, String)>, Vec<bool>) = {
            let idx = Index::open(&toml).expect("open");
            let symbols: Vec<(String, u32, String)> = idx
                .facts()
                .iter()
                .flat_map(|(rel, f)| {
                    f.symbols
                        .iter()
                        .map(move |s| (rel.clone(), s.line, s.name.clone()))
                })
                .collect();
            let scope = idx.test_scope();
            let full = symbols
                .iter()
                .map(|(file, line, name)| scope.is_test(file, *line, name))
                .collect();
            (symbols, full)
        };
        assert!(
            symbols.len() > 3 && full.iter().any(|&t| t),
            "el fixture debe traer símbolos y un test en línea: {symbols:?}"
        );
        let fast = Index::open(&toml).expect("fast open");
        let scope = fast.test_scope();
        for ((file, line, name), want) in symbols.iter().zip(&full) {
            assert_eq!(scope.is_test(file, *line, name), *want, "{file}:{line} {name}");
        }
        #[cfg(unix)]
        assert!(
            fast.facts.get().is_none(),
            "test_scope tibio no materializa todos los hechos"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn primitives_memo_matches_the_current_facts_after_comment_and_literal_edits() {
        // The memo key is the facts hash: a comment-only edit changes the
        // file bytes but not the facts (hit), a literal edit changes the
        // facts (miss). Both must answer exactly like a direct run over the
        // current facts (no environment juggling: the comparison is the
        // un-memoized computation itself).
        let root = temp_root("memo");
        std::fs::write(
            root.join("src/a.rs"),
            "pub fn lanza() { let _ = std::process::Command::new(\"kill\"); }\n",
        )
        .expect("write a.rs");
        let toml = root.join("mcview.toml");
        std::fs::write(
            &toml,
            "[project]\nname = \"idx-test\"\nlanguage = \"rust\"\n\n\
             [roots]\ndirs = [\"src\"]\nproduct_dirs = [\"src\"]\n\n\
             [primitives.proceso]\ncanonical = \"std::process::Command::new\"\n\
             raw = [\"Command::new(\\\"kill\\\")\"]\n",
        )
        .expect("write toml");
        let memo_vs_direct = |toml: &Path| {
            let mut idx = Index::open(toml).expect("open");
            let memoizado = idx.primitives();
            let directo = {
                let entries = derived::primitive_entries(idx.facts());
                let decls = derived::primitive_decls(&idx.cfg);
                mcview_views::primitives::analyze(&entries, &decls)
            };
            assert_eq!(memoizado, directo);
            directo.deviations.len()
        };
        // Warm the memo: the raw marker with its literal is one deviation.
        assert_eq!(memo_vs_direct(&toml), 1);
        // Comment only: same facts, the memo still answers the same.
        let mut src = std::fs::read_to_string(root.join("src/a.rs")).expect("read");
        src.push_str("// solo un comentario\n");
        std::fs::write(root.join("src/a.rs"), &src).expect("write");
        assert_eq!(memo_vs_direct(&toml), 1);
        // Literal only: the facts move, so the memo must not serve the old
        // answer (the marker no longer matches).
        std::fs::write(
            root.join("src/a.rs"),
            src.replace("\"kill\"", "\"term\""),
        )
        .expect("write");
        assert_eq!(memo_vs_direct(&toml), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn disk_derived_cache_hit_is_stable_across_opens() {
        let root = temp_root("disk");
        let toml = write_project(&root);
        let (hash1, rank1, dups1) = {
            let mut idx = Index::open(&toml).expect("open 1");
            let rank = idx.pagerank().clone();
            let dups = idx.duplicates().clone();
            (idx.facts_hash(), rank, dups)
        };
        // Second open in a fresh Index: derivations come from disk and
        // must be bit-identical (values stood behind the CLI prints).
        let mut idx2 = Index::open(&toml).expect("open 2");
        assert_eq!(idx2.facts_hash(), hash1);
        assert_eq!(idx2.pagerank(), &rank1);
        assert_eq!(idx2.duplicates(), &dups1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn old_index_blob_is_discarded_and_v3_written() {
        // Candado (b): un pack con `index-v2-*` se lee sin error, el viejo
        // se descarta y queda `index-v3-*`.
        // El candado de entorno: otro test puede tener NO_CACHE puesto.
        let _env = crate::test_env::lock();
        let root = temp_root("old-blob");
        let toml = write_project(&root);
        let cache = DiskCache::new(&root);
        cache.put("index-v2-viejo", "{\"version\":2}");
        cache.flush();
        drop(cache);

        let mut idx = Index::open(&toml).expect("abre con el blob viejo");
        let _ = idx.views_graph(); // deriva: el v2 no es su clave, así que regenera
        drop(idx);

        let cache = DiskCache::new(&root);
        assert_eq!(cache.get("index-v2-viejo"), None, "el blob viejo se descarta");
        let blobs: Vec<String> = cache
            .snapshot()
            .keys()
            .filter(|k| k.starts_with("index-v"))
            .cloned()
            .collect();
        assert_eq!(blobs.len(), 1, "queda un solo blob: {blobs:?}");
        assert!(blobs[0].starts_with("index-v3-"), "el blob es v3: {blobs:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Everything a query can print, as one comparable string.
    fn fingerprint(idx: &mut Index) -> String {
        let mut out = serde_json::to_string(idx.views_graph()).expect("views json");
        out.push('\n');
        out.push_str(&format!("{:?}\n", idx.pagerank()));
        out.push_str(&format!("{:?}\n", idx.duplicates()));
        out.push_str(&format!("{:?}\n", idx.census()));
        out.push_str(&format!("{:?}\n", idx.orient("gemelo").expect("orient")));
        out
    }

    #[test]
    fn outputs_are_identical_cold_warm_and_without_cache() {
        // Candado (d) sobre el fixture multi-archivo (homónimos y pesos
        // fraccionarios incluidos): mismas salidas byte a byte.
        let root = temp_root("bytes");
        let toml = write_project(&root);
        let cold = {
            let mut idx = Index::open(&toml).expect("frío");
            fingerprint(&mut idx)
        };
        let warm = {
            let mut idx = Index::open(&toml).expect("tibio");
            let out = fingerprint(&mut idx);
            // T-RUST-19CS retorno: un `--orient` tibio no materializa los
            // hechos de todos los archivos; homónimos y copias entre tipos
            // decodifican solo los nombres que tocan el objetivo. Solo vale
            // donde hay camino rápido: en Windows la huella no se confía y
            // cada corrida va por el camino completo (T-RUST-19CZ).
            #[cfg(unix)]
            assert!(
                idx.facts.get().is_none(),
                "orient tibio no materializa todos los hechos"
            );
            out
        };
        assert_eq!(cold, warm, "tibio == frío");
        // `MCVIEW_EXTRACT_NO_CACHE` es del proceso entero: se toma y se
        // restaura bajo el candado de entorno para no pisar tests paralelos.
        let guard = crate::test_env::lock();
        std::env::set_var(mcview_extract::cache::NO_CACHE_ENV, "1");
        let no_cache = {
            let mut idx = Index::open(&toml).expect("sin caché");
            fingerprint(&mut idx)
        };
        std::env::remove_var(mcview_extract::cache::NO_CACHE_ENV);
        drop(guard);
        assert_eq!(cold, no_cache, "sin caché == frío");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// T-OPT-04: el conjunto de generados se guarda en la instantánea y se
    /// sirve de ella cuando la huella coincide; sin él se calcula y completa.
    #[test]
    fn generated_viaja_en_la_instantanea() {
        // El candado de entorno: otro test puede tener NO_CACHE puesto.
        let _env = crate::test_env::lock();
        let root = temp_root("generated-fast");
        std::fs::create_dir_all(root.join("src")).expect("src");
        std::fs::write(
            root.join("src/gen.rs"),
            "// @generated por un mock\npub fn gen() {}\n",
        )
        .expect("gen.rs");
        let toml = write_project(&root);
        let generado = {
            let mut idx = Index::open(&toml).expect("frío");
            idx.generated_files().clone()
        };
        assert!(generado.contains("src/gen.rs"), "la cabecera marca: {generado:?}");
        #[cfg(unix)]
        {
            let meta = collect::read_fast_meta(&root).expect("la corrida deja huella");
            assert_eq!(meta.generated, Some(generado.clone()), "el conjunto queda guardado");
            let mut idx = Index::open(&toml).expect("tibio");
            assert!(
                idx.generated.is_some(),
                "la instantánea trae el conjunto: no se releen las cabeceras"
            );
            assert_eq!(idx.generated_files(), &generado);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Candado T-RUST-19R: dos carpetas con un homónimo divergente
    /// entre ellas; visible con `--orient .` y con `--orient` de
    /// cada carpeta, sin recortar los lugares.
    #[test]
    fn orient_punto_cubre_homonimo_entre_carpetas() {
        let root = temp_root("punto");
        std::fs::create_dir_all(root.join("lado_a")).expect("lado_a");
        std::fs::create_dir_all(root.join("lado_b")).expect("lado_b");
        std::fs::write(
            root.join("lado_a/a.rs"),
            "pub fn fichaGemela() -> i64 {\n\
             let a = 1;\n\
             let b = a + 1;\n\
             if b > 1 {\n\
             b + 1\n\
             } else {\n\
             a + 2\n\
             }\n\
             }\n",
        )
        .expect("write a.rs");
        std::fs::write(
            root.join("lado_b/b.rs"),
            "pub fn fichaGemela() -> i64 {\n\
             let a = 1;\n\
             let b = a + 1;\n\
             let mut c = b;\n\
             while c > 1 {\n\
             c -= 1;\n\
             }\n\
             c + 3\n\
             }\n",
        )
        .expect("write b.rs");
        let toml = root.join("mcview.toml");
        std::fs::write(
            &toml,
            "[project]\nname = \"idx-punto\"\nlanguage = \"rust\"\n\n\
             [roots]\ndirs = [\"lado_a\", \"lado_b\"]\nproduct_dirs = [\"lado_a\", \"lado_b\"]\n",
        )
        .expect("write toml");
        let mut idx = Index::open(&toml).expect("open");
        assert_eq!(idx.census().files, 2);
        let punto = idx.orient(".").expect("orient . resuelve la raíz");
        assert_eq!(punto.files.len(), 2, "la raíz cubre ambas carpetas");
        let grupo = punto
            .homonyms
            .iter()
            .find(|g| g.name == "fichaGemela")
            .expect("el homónimo divergente sale con .");
        assert!(grupo.divergent, "las dos copias difieren, fue: {grupo:?}");
        assert_eq!(grupo.variants.len(), 2);
        for lado in ["lado_a", "lado_b"] {
            let brief = idx.orient(lado).expect("cada carpeta resuelve");
            let g = brief
                .homonyms
                .iter()
                .find(|g| g.name == "fichaGemela")
                .unwrap_or_else(|| panic!("el homónimo sale con {lado}"));
            assert!(g.divergent, "diverge también con {lado}, fue: {g:?}");
            assert_eq!(g.copies(), 2, "los lugares no se recortan con {lado}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Dos carpetas del worktree temporal con su toml mínimo.
    fn dos_lados(root: &std::path::Path, nombre: &str, lang: &str) {
        std::fs::create_dir_all(root.join("lado_a")).expect("lado_a");
        std::fs::create_dir_all(root.join("lado_b")).expect("lado_b");
        std::fs::write(
            root.join("mcview.toml"),
            format!(
                "[project]\nname = \"{nombre}\"\nlanguage = \"{lang}\"\n\n\
                 [roots]\ndirs = [\"lado_a\", \"lado_b\"]\nproduct_dirs = [\"lado_a\", \"lado_b\"]\n"
            ),
        )
        .expect("write toml");
    }

    /// Candados T-RUST-19AH (P-19, extremo a extremo): qué pares se
    /// comparan. Solo usan la API pública (`Index::open`, `orient`),
    /// así compilan en main y fallan allí por aserción (el grupo que
    /// sobra o la divergencia que falta), no por import.
    #[test]
    fn homonimo_metodos_tipos_distintos_no_agrupa() {
        let root = temp_root("ah-duenos");
        dos_lados(&root, "idx-ah-duenos", "rust");
        let metodo =
            |tipo: &str, cuerpo: &str| format!("pub struct {tipo};\nimpl {tipo} {{\n{cuerpo}}}\n");
        std::fs::write(
            root.join("lado_a/a.rs"),
            metodo(
                "Lexer",
                "pub fn next_is(&self) -> bool {\nlet a = 1;\nif a > 0 { true } else { false }\n}\n",
            ),
        )
        .expect("write a.rs");
        std::fs::write(
            root.join("lado_b/b.rs"),
            metodo(
                "Parser",
                "pub fn next_is(&self) -> bool {\nlet mut c = 2;\nwhile c > 0 { c -= 1; }\nc == 0\n}\n",
            ),
        )
        .expect("write b.rs");
        let mut idx = Index::open(&root.join("mcview.toml")).expect("open");
        assert_eq!(idx.census().files, 2);
        let brief = idx.orient(".").expect("orient .");
        assert!(
            brief.homonyms.iter().all(|g| g.name != "next_is"),
            "Lexer::next_is vs Parser::next_is no agrupa, fue: {:?}",
            brief.homonyms
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// T-RUST-19AH (b): `impl FromStr for A` y `for B` no forman grupo.
    #[test]
    fn homonimo_impl_trait_no_agrupa() {
        let root = temp_root("ah-trait");
        dos_lados(&root, "idx-ah-trait", "rust");
        let impl_trait = |tipo: &str, cuerpo: &str| {
            format!(
                "pub struct {tipo};\nimpl std::str::FromStr for {tipo} {{\ntype Err = String;\n{cuerpo}}}\n"
            )
        };
        std::fs::write(
            root.join("lado_a/a.rs"),
            impl_trait(
                "CajaA",
                "fn from_str(_s: &str) -> Result<Self, Self::Err> {\nlet a = 1;\nif a > 0 { Ok(CajaA) } else { Err(\"x\".to_owned()) }\n}\n",
            ),
        )
        .expect("write a.rs");
        std::fs::write(
            root.join("lado_b/b.rs"),
            impl_trait(
                "CajaB",
                "fn from_str(_s: &str) -> Result<Self, Self::Err> {\nlet mut c = 2;\nwhile c > 0 { c -= 1; }\nOk(CajaB)\n}\n",
            ),
        )
        .expect("write b.rs");
        let mut idx = Index::open(&root.join("mcview.toml")).expect("open");
        let brief = idx.orient(".").expect("orient .");
        assert!(
            brief.homonyms.iter().all(|g| g.name != "from_str"),
            "FromStr para A y para B no agrupa, fue: {:?}",
            brief.homonyms
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// T-RUST-19AH (c): `#[cfg(unix)]` frente a `#[cfg(windows)]` sale
    /// como `por plataforma`, no divergente.
    #[test]
    fn homonimo_cfg_unix_windows_es_plataforma() {
        let root = temp_root("ah-cfg");
        dos_lados(&root, "idx-ah-cfg", "rust");
        std::fs::write(
            root.join("lado_a/a.rs"),
            "#[cfg(unix)]\npub fn carga_cfg() -> i32 {\nlet a = 1;\nif a > 0 { a } else { 0 }\n}\n",
        )
        .expect("write a.rs");
        std::fs::write(
            root.join("lado_b/b.rs"),
            "#[cfg(windows)]\npub fn carga_cfg() -> i32 {\nlet mut c = 2;\nwhile c > 0 { c -= 1; }\nc\n}\n",
        )
        .expect("write b.rs");
        let mut idx = Index::open(&root.join("mcview.toml")).expect("open");
        let brief = idx.orient(".").expect("orient .");
        let grupo = brief
            .homonyms
            .iter()
            .find(|g| g.name == "carga_cfg")
            .expect("el grupo por plataforma sale");
        assert!(
            !grupo.divergent,
            "cfg excluyentes no divergen, fue: {grupo:?}"
        );
        let v = serde_json::to_value(grupo).expect("grupo serializa");
        assert_eq!(
            v.get("platform").and_then(serde_json::Value::as_str),
            Some("unix/windows"),
            "la condición viaja en platform, fue: {v}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// T-RUST-19AH: el mismo dueño en dos archivos sí se compara.
    #[test]
    fn homonimo_mismo_dueno_diverge() {
        let root = temp_root("ah-mismo");
        dos_lados(&root, "idx-ah-mismo", "rust");
        let metodo =
            |cuerpo: &str| format!("pub struct Lexer;\nimpl Lexer {{\n{cuerpo}}}\n");
        std::fs::write(
            root.join("lado_a/a.rs"),
            metodo("pub fn next_is(&self) -> bool {\nlet a = 1;\nif a > 0 { true } else { false }\n}\n"),
        )
        .expect("write a.rs");
        std::fs::write(
            root.join("lado_b/b.rs"),
            metodo("pub fn next_is(&self) -> bool {\nlet mut c = 2;\nwhile c > 0 { c -= 1; }\nc == 0\n}\n"),
        )
        .expect("write b.rs");
        let mut idx = Index::open(&root.join("mcview.toml")).expect("open");
        let brief = idx.orient(".").expect("orient .");
        let grupo = brief
            .homonyms
            .iter()
            .find(|g| g.name == "next_is")
            .expect("mismo dueño homonima");
        assert!(grupo.divergent, "fue: {grupo:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// T-RUST-19AH (d): libres con guardas distintas siguen divergentes.
    #[test]
    fn homonimo_libres_guardas_distintas_divergen() {
        let root = temp_root("ah-guardas");
        dos_lados(&root, "idx-ah-guardas", "rust");
        std::fs::write(
            root.join("lado_a/a.rs"),
            "pub fn formateaTiempo() -> i64 {\nlet a = 1;\nif a > 0 { a } else { 0 }\n}\n",
        )
        .expect("write a.rs");
        std::fs::write(
            root.join("lado_b/b.rs"),
            "pub fn formateaTiempo() -> i64 {\nlet mut c = 2;\nwhile c > 0 { c -= 1; }\nc\n}\n",
        )
        .expect("write b.rs");
        let mut idx = Index::open(&root.join("mcview.toml")).expect("open");
        let brief = idx.orient(".").expect("orient .");
        let grupo = brief
            .homonyms
            .iter()
            .find(|g| g.name == "formateaTiempo")
            .expect("libres con guardas homoniman");
        assert!(grupo.divergent, "fue: {grupo:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// T-RUST-19AH: ramas de `sys.platform` salen como `por plataforma`.
    #[test]
    fn homonimo_sys_platform_es_plataforma() {
        let root = temp_root("ah-py");
        dos_lados(&root, "idx-ah-py", "python");
        std::fs::write(
            root.join("lado_a/a.py"),
            "import sys\n\n\ndef f_impl():\n    if sys.platform == \"linux\":\n        return 1\n    return 2\n",
        )
        .expect("write a.py");
        std::fs::write(
            root.join("lado_b/b.py"),
            "import sys\n\n\ndef f_impl():\n    if sys.platform == \"win32\":\n        x = 1\n        return x\n    return 3\n",
        )
        .expect("write b.py");
        let mut idx = Index::open(&root.join("mcview.toml")).expect("open");
        let brief = idx.orient(".").expect("orient .");
        let grupo = brief
            .homonyms
            .iter()
            .find(|g| g.name == "f_impl")
            .expect("el grupo por plataforma sale");
        assert!(
            !grupo.divergent,
            "ramas de sys.platform no divergen, fue: {grupo:?}"
        );
        let v = serde_json::to_value(grupo).expect("grupo serializa");
        assert_eq!(
            v.get("platform").and_then(serde_json::Value::as_str),
            Some("sys.platform"),
            "fue: {v}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
