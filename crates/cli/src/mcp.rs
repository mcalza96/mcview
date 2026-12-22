//! `mcview --mcp` — stdio JSON-RPC 2.0 server (T-RUST-08).
//!
//! Hand-written protocol, mirror of `mcp_server.py` (no MCP framework crate):
//! newline-delimited JSON-RPC with `initialize`, `tools/list` and `tools/call`.
//! Tool payloads are assembled from the same computations the CLI uses
//! (`mcview-views`/`mcview-graph` over `mcview-facts`) plus the caveats and
//! wrapper errors of the Python server, so a client cannot tell the two
//! servers apart except for the deltas declared in the ticket report
//! (orient `flow`, Python-file twins, the cross-repo weave, and the tools
//! still listed as not ported: `mcview_init` and a found `mcview_route`).
//!
//! Cache: one project per config path. Its stamp is the path, mtime and length
//! of every file of a registered language and every `.toml` under the config
//! root (excluded folders skipped). The config is reloaded on every call; a
//! changed stamp rebuilds the project.

use mcview_facts::{discover, is_git_tree, Config as FactsConfig, DirExcludes};
use mcview_graph::contracts::{self, Kind as ContractKind};
use mcview_index::Index;
use mcview_views::graph::Graph as ViewsGraph;
use crate::cmd_common::{estados_validos, ORDEN};
use mcview_views::orient::{qualified_choices, SymbolChoice};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Instant, SystemTime};

const PROTOCOL: &str = "2024-11-05";
const VERSION: &str = "1.0.0";
const INSTRUCTIONS: &str = include_str!("mcp_instructions.txt");
const TOOLS_JSON: &str = include_str!("mcp_tools.json");

/// Where `mcp_instructions.txt` inserts the question→command card: the text
/// keeps the marker, never a copy of the card (T-RUST-19DE).
const CARD_MARKER: &str = "{{card}}";

/// The server instructions with the card filled in from its single source
/// (`crate::card::CARD`).
fn instructions() -> String {
    INSTRUCTIONS.replace(CARD_MARKER, crate::card::CARD)
}

const CAVEAT_MASS: &str = "mass is STRUCTURAL CENTRALITY, not importance and not real frequency. Measured against a runtime probe it does NOT predict execution (AUC 0.506). A file at the top is one that many paths from the roots cross — plumbing, usually.";
const CAVEAT_DEAD: &str = "DEAD_CANDIDATE is a HYPOTHESIS, not a deletion order: it means no static evidence of use. Names reached only through a string (a registry, mock.patch, config dispatch) are invisible to it. Confirm with runtime or by hand before deleting.";
const CAVEAT_ORDER: &str = "The order is the WRITTEN one, not the executed one. A call inside an `if` shows up even if it never runs; a dynamically dispatched one does not show up even if it always runs.";
const CAVEAT_REACH: &str = "A SET, not an order: this is every edge the flow CAN traverse, so nothing here is claimed to happen in this sequence or to happen at all. The weight is the absorbing chain from the door, NOT project centrality — a symbol can be the heart of the repo and take no part in this entry. Seams are out of the weight (a matched literal is not a call with a probability) and in the set.";
const CAVEAT_LOCKS: &str = "The verdict is exact —proven by removal, not sampled— but it only sees REACHING the sink without crossing the guard. It does NOT see 'crossed the guard and forgot the tenant filter': that is an argument, not an edge.";
const CAVEAT_SEAMS: &str = "Seams are declared, not inferred: if the literal does not match there is no bridge. A dynamically built literal is invisible. And a route match by suffix is a candidate to verify, not a proven edge.";
const CAVEAT_TWINS: &str = "Same shape is not the same responsibility. Two functions with one skeleton can be real duplication or two deliberately symmetric faces of an API — the tool proposes, the reader decides. Ask what would happen if ONE copy diverged.";
const CAVEAT_PRIMITIVES: &str = "A deviation is a REIMPLEMENTATION CANDIDATE, not a deletion order: sharing a raw marker (a call path, a call with its literal) means it reimplements the primitive, not that it is wrong. Without [primitives] in the .toml the answer is empty — nothing is declared.";
const CAVEAT_COHESION: &str = "Cohesion below 0.15 does not mean 'split it': it means it is not a unit, it is crosscutting infrastructure. It is computed over the complete graph; `--hierarchy` measures it without hubs and gives a different number.";
const ORIENT_ERROR_CAVEAT: &str = "The target did not resolve, and nothing was guessed: a silently mis-resolved target returns a brief about something else.";
const CAVEAT_LATENCY: &str = "Structure, not execution: there are no timings. A seam is a pattern declared in `[latency]` (a glob with `*`), not an observed call. An `await` inside an `if` shows up even if it never runs; a dynamically built seam is invisible. Edges are UNAMBIGUOUS (`strong_edges`) up to the depth cap: what is ambiguous never descends.";
const CAVEAT_DIFF: &str = "Typed signals, never a single score: a composite number is unfalsifiable. Only `net_symbols` is validated against history; change heat and concentration are NOT validated. A 0 can also mean 'not measured' if the change touches an excluded area.";
const ROUTE_LIST_CAVEAT: &str = "Pick one by name. Routes are declared because the junctions between repositories are strings, not calls.";

// ------------------------------------------------------------ python-flavoured args

/// A `tools/call` failure the Python server would surface as `isError`
/// (first line of `"{type}: {message}"`) or, for a missing config, as the
/// `{"error": …, "next": "mcview_init"}` result.
enum CallErr {
    Missing(String),
    Fail(String),
    /// A tool-level failure that keeps the tool's own JSON payload: the
    /// result carries `isError: true` and the payload as its text.
    Tool(Value),
}

fn fail<T>(msg: String) -> Result<T, CallErr> {
    Err(CallErr::Fail(msg))
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(n) => {
            if n.is_f64() && n.as_i64().is_none() && n.as_u64().is_none() {
                "float"
            } else {
                "int"
            }
        }
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

/// Python `str(value)` for the scalars that can show up in a name or a
/// `method not found:` message.
fn py_display(v: &Value) -> String {
    match v {
        Value::Null => "None".to_owned(),
        Value::Bool(b) => {
            if *b {
                "True".to_owned()
            } else {
                "False".to_owned()
            }
        }
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

fn key_error<T>(key: &str) -> Result<T, CallErr> {
    fail(format!("KeyError: '{key}'"))
}

/// `a[key]` where Python then calls `.strip()` on it (`orient.resolve`).
fn arg_string(args: &Map<String, Value>, key: &str) -> Result<String, CallErr> {
    match args.get(key) {
        None => key_error(key),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(other) => fail(format!(
            "AttributeError: '{}' object has no attribute 'strip'",
            type_name(other)
        )),
    }
}

/// Python `int(a.get(key, default))`.
fn py_int(args: &Map<String, Value>, key: &str, default: i64) -> Result<i64, CallErr> {
    let v = match args.get(key) {
        None => return Ok(default),
        Some(v) => v,
    };
    match v {
        Value::Bool(b) => Ok(i64::from(*b)),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(i)
            } else if let Some(u) = n.as_u64() {
                Ok(i64::try_from(u).unwrap_or(i64::MAX))
            } else if let Some(f) = n.as_f64() {
                Ok(f as i64)
            } else {
                Ok(default)
            }
        }
        Value::String(s) => {
            let cleaned: String = s.trim().chars().filter(|c| *c != '_').collect();
            match cleaned.parse::<i64>() {
                Ok(i) => Ok(i),
                Err(_) => {
                    let repr = s.replace('\\', "\\\\").replace('\'', "\\'");
                    fail(format!(
                        "ValueError: invalid literal for int() with base 10: '{repr}'"
                    ))
                }
            }
        }
        other => fail(format!(
            "TypeError: int() argument must be a string, a bytes-like object or a real number, not '{}'",
            type_name(other)
        )),
    }
}

/// `rows[:lim]` with Python's negative-index semantics.
fn py_slice<T>(items: &[T], lim: i64) -> &[T] {
    let n = items.len() as i64;
    let end = if lim >= 0 {
        lim.min(n)
    } else {
        (n + lim).max(0)
    };
    &items[..end as usize]
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round_ties_even() / 1000.0
}

// --------------------------------------------------------------------- project

struct Project {
    /// Config reloaded on the latest call (Python loads it fresh per call).
    fresh_cfg: FactsConfig,
    /// Live index from `mcview-index` (T-RUST-10B): owns the fact
    /// collection, the resolved/views graphs, PageRank and the runtime
    /// census — exactly what the thin CLI consumes. The config the
    /// index was built with is `index.config()` (`project.cfg` in
    /// Python); `fresh_cfg` above is the per-call reload.
    index: Index,
    /// Resolved graph rebuilt from the indexed facts ONLY when the
    /// index served its derivations from the disk cache (there
    /// `resolved_graph()` is `None`: the views graph was restored
    /// without it) and a locks path needs resolved ids/edges. One
    /// `mcview_graph::build` over `index.facts()` — the old inline
    /// union (collect + convert + rank) is not resurrected.
    resolved_fallback: Option<mcview_graph::Graph>,
}

fn build_project(cfg: FactsConfig) -> Result<Project, String> {
    let index = Index::from_config(cfg.clone())?;
    Ok(Project {
        fresh_cfg: cfg,
        index,
        resolved_fallback: None,
    })
}

impl Project {
    /// Owned snapshot of the derived views graph, PageRank and
    /// project config. The index derives lazily under `&mut self`;
    /// tools then work on the snapshot without holding a borrow of
    /// the index across several queries.
    fn snapshot(
        &mut self,
    ) -> (ViewsGraph, BTreeMap<String, f64>, mcview_views::config::ProjectConfig) {
        let vgraph = self.index.views_graph().clone();
        let rank = self.index.pagerank().clone();
        let pcfg = self.index.project_config().clone();
        (vgraph, rank, pcfg)
    }

    /// The resolved graph for the locks paths (strong edges, symbol
    /// locs by id): the index's own when it built it in this process,
    /// else the one-off rebuild from its facts (see the field doc).
    fn resolved(&mut self) -> mcview_graph::Graph {
        if let Some(g) = self.index.resolved_graph() {
            return g.clone();
        }
        if let Some(g) = &self.resolved_fallback {
            return g.clone();
        }
        let cfg = self.index.config().clone();
        let facts = self.index.facts().clone();
        let g = mcview_graph::build(&facts, &cfg);
        self.resolved_fallback = Some(g.clone());
        g
    }
}

/// Every file an answer depends on, with its mtime and length. Comparing the
/// whole map, and not only the newest mtime, is what notices a deleted, renamed
/// or restored file.
type Stamp = BTreeMap<PathBuf, (Option<SystemTime>, u64)>;

/// The stamp of the tree under `root`: the files of every registered language
/// plus the `.toml` ones, over the folders the index itself walks.
/// `metadata` follows symlinks, so an edit to a link's target counts.
fn tree_stamp(root: &Path, excludes: &mut DirExcludes) -> Stamp {
    let mut stamp = Stamp::new();
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if is_dir {
                let rel = mcview_facts::relative_dir(root, &path);
                if !excludes.is_excluded(&rel) && !is_git_tree(&path) {
                    stack.push(path);
                }
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.ends_with(".toml") || mcview_extract::entry_for_path(&name).is_some() {
                stamp_file(&mut stamp, path);
            }
        }
    }
    stamp
}

fn stamp_file(stamp: &mut Stamp, path: PathBuf) {
    if let Ok(meta) = std::fs::metadata(&path) {
        stamp.insert(path, (meta.modified().ok(), meta.len()));
    }
}

struct Server {
    cache: BTreeMap<String, (Stamp, Project)>,
    tools: Value,
}

impl Server {
    fn new() -> Server {
        let tools: Value = serde_json::from_str(TOOLS_JSON).expect("bundled tools list parses");
        Server {
            cache: BTreeMap::new(),
            tools,
        }
    }

    /// Python `_Cache.get`: reload the config, stamp-check, reuse or rebuild.
    fn project(&mut self, cfg_path: &str) -> Result<&mut Project, CallErr> {
        let cfg = FactsConfig::load(Path::new(cfg_path)).map_err(|e| CallErr::Fail(e))?;
        let mut excludes = cfg.dir_excludes();
        let mut stamp = tree_stamp(&cfg.root, &mut excludes);
        // The config can live outside the root it declares.
        stamp_file(&mut stamp, PathBuf::from(cfg_path));
        excludes.warn_unmatched();
        let hit = match self.cache.get_mut(cfg_path) {
            Some((hit_stamp, project)) if *hit_stamp == stamp => {
                project.fresh_cfg = cfg.clone();
                true
            }
            _ => false,
        };
        if !hit {
            let project = build_project(cfg).map_err(CallErr::Fail)?;
            self.cache.insert(cfg_path.to_owned(), (stamp, project));
        }
        Ok(&mut self.cache.get_mut(cfg_path).expect("just inserted").1)
    }
}

fn normalise_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

fn expanduser(s: &str) -> String {
    if s == "~" || s.starts_with("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return format!("{home}{}", &s[1..]);
        }
    }
    s.to_owned()
}

/// Python `_resolve_config`: discover walking up from `projectPath` (or the
/// cwd), else the `_Missing` error with its exact next step.
fn resolve_config(args: &Map<String, Value>) -> Result<String, CallErr> {
    let project_v = args.get("project");
    let project_name: Option<String> = match project_v {
        Some(v) if truthy(v) => Some(py_display(v)),
        _ => None,
    };
    let which = match &project_name {
        Some(p) => format!("mcview.{p}.toml"),
        None => "mcview.toml".to_owned(),
    };

    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut src_display: Option<String> = None;
    let mut src_path: Option<PathBuf> = None;
    if let Some(v) = args.get("projectPath") {
        if truthy(v) {
            let s = match v {
                Value::String(s) => s.clone(),
                other => {
                    return fail(format!(
                        "TypeError: expected str, bytes or os.PathLike object, not {}",
                        type_name(other)
                    ))
                }
            };
            let expanded = expanduser(&s);
            let p = Path::new(&expanded);
            let abs = if p.is_absolute() {
                normalise_lexical(p)
            } else {
                normalise_lexical(&cwd.join(p))
            };
            src_display = Some(abs.to_string_lossy().into_owned());
            src_path = Some(PathBuf::from(expanded));
        }
    }

    match discover(project_name.as_deref(), src_path.as_deref()) {
        Some(p) => Ok(p.to_string_lossy().into_owned()),
        None => {
            let from = src_display.unwrap_or_else(|| cwd.to_string_lossy().into_owned());
            Err(CallErr::Missing(format!(
                "No {which} found walking up from {from}. Declaring the roots is \
                 mandatory — without them reachability declares the whole project \
                 dead. Call `mcview_init` to derive a starter config from what this \
                 project already declares, then read what it wrote before believing \
                 any number."
            )))
        }
    }
}

// ------------------------------------------------------------------------ tools

fn obj(pairs: Vec<(&str, Value)>) -> Value {
    let mut m = Map::new();
    for (k, v) in pairs {
        m.insert(k.to_owned(), v);
    }
    Value::Object(m)
}

fn stub(name: &str) -> Value {
    obj(vec![(
        "error",
        Value::String(format!("{name} is not ported in the Rust MCP server")),
    )])
}

fn opt_string(args: &Map<String, Value>, key: &str) -> Option<String> {
    match args.get(key) {
        Some(Value::String(v)) if !v.is_empty() => Some(v.clone()),
        _ => None,
    }
}

/// `mcview_exists` (T-RUST-19CJ): `content` checked against the files of
/// its language, the language taken from `lang` or from `path`'s
/// extension; same object as `--exists --json`.
fn tool_exists(cfg_path: &str, args: &Map<String, Value>) -> Result<Value, CallErr> {
    let content = arg_string(args, "content")?;
    let rel = opt_string(args, "path").unwrap_or_else(|| "<stdin>".to_owned());
    let lang_arg = opt_string(args, "lang");
    let lang = Index::exists_language(&rel, lang_arg.as_deref()).map_err(CallErr::Fail)?;
    let r = Index::exists_from_config(Path::new(cfg_path), &content, &rel, lang)
        .map_err(CallErr::Fail)?;
    let mut v = serde_json::to_value(&r).map_err(|e| CallErr::Fail(e.to_string()))?;
    if let Value::Object(m) = &mut v {
        m.insert("language".to_owned(), Value::String(lang.to_owned()));
        if r.new == 0 {
            m.insert(
                "note".to_owned(),
                Value::String(format!(
                    "no {lang} functions or classes found in the content: nothing to compare"
                )),
            );
        }
    }
    Ok(v)
}

/// `mcview_diff` (T-RUST-19CJ): the repository holding the config against
/// `ref`; same object as `--diff REF --json`.
fn tool_diff(cfg_path: &str, args: &Map<String, Value>) -> Result<Value, CallErr> {
    let reference = arg_string(args, "ref")?;
    let dir = Path::new(cfg_path)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .map_err(|e| CallErr::Fail(format!("git rev-parse failed: {e}")))?;
    if !out.status.success() {
        return fail(format!("{}: not inside a git repository", dir.display()));
    }
    let repo = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let fan_in = match args.get("fan_in") {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(5) as usize,
        _ => mcview_views::diff::DEFAULT_FAN_IN,
    };
    let (d, v) = crate::cmd_diff::compute(Path::new(&repo), cfg_path, &reference, fan_in)
        .map_err(CallErr::Fail)?;
    let changed = crate::cmd_diff::changed_symbols(Path::new(&repo), cfg_path, &reference)
        .map_err(CallErr::Fail)?;
    let mut res = crate::cmd_diff::to_json(&d, &v);
    if let Value::Object(m) = &mut res {
        m.insert("changed_symbols".to_owned(), Value::Array(changed));
        m.insert("ref".to_owned(), Value::String(reference));
        m.insert("caveat".to_owned(), Value::String(CAVEAT_DIFF.to_owned()));
    }
    Ok(res)
}

fn tool_map(server: &mut Project, args: &Map<String, Value>) -> Result<Value, CallErr> {
    let (vgraph, rank, _pcfg) = server.snapshot();
    let rows = mcview_views::heatmap::by_file(&vgraph, &rank);
    let conc = mcview_views::heatmap::concentration(&rows);
    let lim = py_int(args, "limit", 25)?;
    let files: Vec<Value> = py_slice(&rows, lim)
        .iter()
        .map(|f| {
            obj(vec![
                ("file", Value::String(f.file.clone())),
                ("pct", serde_json::json!(f.pct)),
                ("symbols", serde_json::json!(f.symbols)),
                ("frios", serde_json::json!(f.frios)),
            ])
        })
        .collect();
    Ok(obj(vec![
        ("project", Value::String(server.fresh_cfg.name.clone())),
        (
            "concentration",
            obj(vec![
                (
                    "archivos_50pct",
                    conc.archivos_50pct
                        .map(|n| serde_json::json!(n))
                        .unwrap_or(Value::Null),
                ),
                (
                    "archivos_80pct",
                    conc.archivos_80pct
                        .map(|n| serde_json::json!(n))
                        .unwrap_or(Value::Null),
                ),
                ("total", serde_json::json!(conc.total)),
            ]),
        ),
        ("files", Value::Array(files)),
        ("caveat", Value::String(CAVEAT_MASS.to_owned())),
    ]))
}

fn tool_status(server: &mut Project, args: &Map<String, Value>) -> Result<Value, CallErr> {
    let level_v = args.get("level");
    let has_level = level_v.map(truthy).unwrap_or(false);
    let (vgraph, _rank, _pcfg) = server.snapshot();
    if !has_level {
        let mut levels = Map::new();
        for k in ORDEN {
            let n = vgraph.levels.get(k).map(|v| v.len()).unwrap_or(0);
            levels.insert(k.to_owned(), serde_json::json!(n));
        }
        // `vgraph.reasons` is the resolved graph's reasons, carried
        // verbatim by the conversion inside the index.
        let roots: Map<String, Value> = vgraph
            .reasons
            .iter()
            .map(|(k, v)| (k.clone(), serde_json::json!(v)))
            .collect();
        return Ok(obj(vec![
            ("project", Value::String(server.fresh_cfg.name.clone())),
            ("symbols", serde_json::json!(vgraph.symbols.len())),
            ("roots", Value::Object(roots)),
            ("levels", Value::Object(levels)),
            ("caveat", Value::String(CAVEAT_DEAD.to_owned())),
        ]));
    }
    let lim = py_int(args, "limit", 25)?;
    let level_name = level_v.and_then(Value::as_str).unwrap_or("");
    // T-RUST-19DS: un nivel que no existe no puede volver como
    // `total: 0` y parecer un nivel vacío; se nombran los válidos.
    if !ORDEN.contains(&level_name) {
        return fail(format!(
            "unknown level: '{level_name}'; valid levels: {}",
            estados_validos()
        ));
    }
    let mut chosen: Vec<&mcview_views::graph::Symbol> = match level_v.and_then(Value::as_str) {
        Some(level) => vgraph
            .levels
            .get(level)
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| vgraph.symbol(id))
                    .collect()
            })
            .unwrap_or_default(),
        None => Vec::new(),
    };
    // T-RUST-18K (área `generated`, M-417): los DEAD_CANDIDATE de código
    // generado no se listan; se cuentan aparte. El grafo los conserva,
    // así que lo que solo el generado usa sigue vivo.
    let mut omitidos_generado = 0usize;
    if level_name == "DEAD_CANDIDATE" {
        let generated = server.index.generated_files().clone();
        let mut fuera = Vec::new();
        let mut dentro = Vec::new();
        for s in chosen {
            if generated.contains(s.file.as_str()) {
                fuera.push(s);
            } else {
                dentro.push(s);
            }
        }
        omitidos_generado = fuera.len();
        chosen = dentro;
    }
    // Python sorts by file over a set (hash order breaks the ties); the sort
    // here is (file, name, id) so the answer is reproducible.
    chosen.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });
    let total = chosen.len();
    let symbols: Vec<Value> = py_slice(&chosen, lim)
        .iter()
        .map(|s| {
            obj(vec![
                ("name", Value::String(s.name.clone())),
                ("kind", Value::String(s.kind.clone())),
                ("loc", Value::String(s.loc())),
            ])
        })
        .collect();
    Ok(obj(vec![
        ("level", level_v.cloned().unwrap_or(Value::Null)),
        ("total", serde_json::json!(total)),
        ("symbols", Value::Array(symbols)),
        ("omitidos_generado", serde_json::json!(omitidos_generado)),
        ("caveat", Value::String(CAVEAT_DEAD.to_owned())),
    ]))
}

/// `mcview_views::duplicates::analyze` over the facts' skeletons, reshaped
/// to what `orient` consumes. Python-file skeletons are empty in the Rust
/// extract (the delta the CLI already declares), so this yields no twins
/// there; Rust-language files carry real skeletons.
fn duplicates_for(server: &mut Project) -> mcview_views::orient::Duplicates {
    let mut entries: Vec<mcview_views::duplicates::SkeletonEntry> = Vec::new();
    for (rel, facts) in server.index.facts() {
        if server.index.config().excluded_from_duplicates(rel) {
            continue;
        }
        for skel in &facts.skeletons {
            let kind = facts
                .symbols
                .iter()
                .find(|s| s.line == skel.line && s.name == skel.name)
                .map(|s| s.kind.clone())
                .unwrap_or_default();
            let blocks = facts
                .blocks
                .iter()
                .filter(|b| b.name == skel.name)
                .map(|b| mcview_views::duplicates::SkeletonBlock {
                    line: b.start,
                    label: b.label.clone(),
                    skeleton: b.skeleton.clone(),
                })
                .collect();
            entries.push(mcview_views::duplicates::SkeletonEntry {
                name: skel.name.clone(),
                file: rel.clone(),
                line: skel.line,
                kind,
                skeleton: skel.skeleton.clone(),
                blocks,
            });
        }
    }
    let report = mcview_views::duplicates::analyze(
        &entries,
        server.index.config().jaccard_threshold,
        true,
    );
    mcview_views::orient::Duplicates {
        type12: report
            .type12
            .into_iter()
            .map(|g| mcview_views::orient::DupType12 {
                symbols: g
                    .symbols
                    .into_iter()
                    .map(|s| mcview_views::orient::DupSymbol {
                        name: s.name,
                        file: s.file,
                        line: s.line,
                    })
                    .collect(),
            })
            .collect(),
        type3: report
            .type3
            .into_iter()
            .map(|p| mcview_views::orient::DupType3 {
                a: mcview_views::orient::DupSymbol {
                    name: p.a.name,
                    file: p.a.file,
                    line: p.a.line,
                },
                b: mcview_views::orient::DupSymbol {
                    name: p.b.name,
                    file: p.b.file,
                    line: p.b.line,
                },
                jaccard: p.jaccard,
            })
            .collect(),
    }
}

fn tool_orient(server: &mut Project, args: &Map<String, Value>) -> Result<Value, CallErr> {
    use mcview_views::orient::OrientError;
    let target = arg_string(args, "target")?;
    let want_twins = args.get("twins").map(truthy).unwrap_or(false);
    let dups = if want_twins {
        Some(duplicates_for(server))
    } else {
        None
    };
    let (vgraph, rank, pcfg) = server.snapshot();
    let generated = server.index.generated_files().clone();
    let test_scope = server.index.test_scope();
    let brief = mcview_views::orient::orient(
        &vgraph,
        &pcfg,
        &rank,
        &vgraph.levels,
        dups.as_ref(),
        &generated,
        &|file, line, name| test_scope.is_test(file, line, name),
        &target,
        8,
    );
    match brief {
        Err(OrientError::Resolve {
            error,
            modules,
            coincidencias,
        }) => Err(CallErr::Tool(obj(vec![
            ("error", Value::String(error)),
            ("modules", serde_json::json!(modules)),
            ("coincidencias", serde_json::json!(coincidencias)),
            ("caveat", Value::String(ORIENT_ERROR_CAVEAT.to_owned())),
        ]))),
        Err(OrientError::Message { error }) => Ok(obj(vec![
            ("error", Value::String(error)),
            ("caveat", Value::String(ORIENT_ERROR_CAVEAT.to_owned())),
        ])),
        Ok(mut brief) => {
            // Python's module/path resolution walks `project.by_file` —
            // every parsed file, including symbol-less ones (app/tool.py);
            // the views graph only knows files that carry symbols. The
            // brief's `files` is recomposed from the facts' file set; the
            // symbol counts inside the brief are unaffected (a symbol-less
            // file contributes none).
            if brief.kind == "module" || brief.kind == "path" {
                let mut files: Vec<String> = server
                    .index
                    .facts()
                    .keys()
                    .filter(|a| {
                        if brief.kind == "module" {
                            pcfg.module_of(a) == brief.target
                        } else {
                            *a == &brief.target || a.starts_with(&format!("{}/", brief.target))
                        }
                    })
                    .cloned()
                    .collect();
                files.sort();
                brief.files = files;
            }
            let mut v = serde_json::to_value(&brief).unwrap_or(Value::Null);
            if let Value::Object(m) = &mut v {
                m.insert(
                    "caveat".to_owned(),
                    Value::String(format!("{CAVEAT_MASS} {CAVEAT_COHESION}")),
                );
                if want_twins {
                    m.insert(
                        "twins_caveat".to_owned(),
                        Value::String(CAVEAT_TWINS.to_owned()),
                    );
                }
            }
            Ok(v)
        }
    }
}

/// T-RUST-17A: `mcview_duplicates` — TODOS los duplicados del proyecto
/// (o los que tocan `target`), sin preview ni tope 4+4. Reusa el reporte
/// cacheado del índice (`Index::duplicates`, el mismo del CLI `--duplicates`);
/// el filtro por target es `duplicates::for_files`.
fn tool_duplicates(server: &mut Project, args: &Map<String, Value>) -> Result<Value, CallErr> {
    let target: Option<String> = match args.get("target") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let t = s.trim().to_owned();
            if t.is_empty() {
                None
            } else {
                Some(t)
            }
        }
        Some(other) => {
            return fail(format!(
                "TypeError: argument of type '{}' is not iterable",
                type_name(other)
            ))
        }
    };
    let full = server.index.duplicates().clone();
    let (report, pcfg) = match &target {        None => {
            let pcfg = server.index.project_config().clone();
            (full, pcfg)
        }
        Some(t) => {
            let (vgraph, _rank, pcfg) = server.snapshot();
            match mcview_views::orient::resolve(&vgraph, &pcfg, t) {
                mcview_views::orient::ResolveOutcome::Target(resolved) => {
                    let files: BTreeSet<String> = resolved.files.iter().cloned().collect();
                    (mcview_views::duplicates::for_files(&full, &files), pcfg)
                }
                mcview_views::orient::ResolveOutcome::Error(e) => {
                    return Ok(obj(vec![
                        ("error", Value::String(e.error)),
                        ("modules", serde_json::json!(e.modules)),
                        ("coincidencias", serde_json::json!(e.coincidencias)),
                        ("caveat", Value::String(ORIENT_ERROR_CAVEAT.to_owned())),
                    ]));
                }
            }
        }
    };
    // T-RUST-18K (área `generated`, M-417): los grupos generados van al
    // final marcados, sin esconderse; mismo orden que el CLI `--duplicates`.
    let generated = server.index.generated_files().clone();
    let mut report = report;
    mcview_views::duplicates::sort_generated_last(&mut report, &generated);
    let type12: Vec<Value> = report
        .type12
        .iter()
        .map(|g| {
            serde_json::json!({
                "fingerprint": g.fingerprint,
                "symbols": g.symbols,
                "generado": mcview_views::duplicates::group_is_generated(&g.symbols, &generated),
            })
        })
        .collect();
    let type3: Vec<Value> = report
        .type3
        .iter()
        .map(|p| {
            serde_json::json!({
                "jaccard": p.jaccard,
                "a": p.a,
                "b": p.b,
                "tokens": p.tokens,
                "generado": mcview_views::duplicates::group_is_generated(
                    &[p.a.clone(), p.b.clone()],
                    &generated,
                ),
            })
        })
        .collect();
    Ok(obj(vec![
        ("project", Value::String(pcfg.name.clone())),
        (
            "target",
            target.map(Value::String).unwrap_or(Value::Null),
        ),
        ("analizadas", serde_json::json!(report.analizadas)),
        ("blocks", serde_json::json!(report.blocks)),
        ("total", serde_json::json!(report.total())),
        ("type12_grupos", serde_json::json!(report.type12.len())),
        ("type3_pares", serde_json::json!(report.type3.len())),
        ("grupos_identicos", serde_json::json!(report.type12.len())),
        (
            "pares_casi_identicos",
            serde_json::json!(report.type3.len()),
        ),
        ("type12", Value::Array(type12)),
        ("type3", Value::Array(type3)),
        ("caveat", Value::String(CAVEAT_TWINS.to_owned())),
    ]))
}

fn tool_process(server: &mut Project, args: &Map<String, Value>) -> Result<Value, CallErr> {
    use mcview_views::sequence::{
        collect_ids, reach_all, trace_with, TraceOptions, TraceOutcome, TOPE_POR_NIVEL,
    };
    use std::collections::BTreeSet;

    // `a["target"]`, then `"▸" in target`: a non-string scalar fails there.
    let target_v = match args.get("target") {
        None => return key_error("target"),
        Some(v) => v.clone(),
    };
    let target = match &target_v {
        Value::String(s) => s.clone(),
        Value::Array(_) | Value::Object(_) => {
            return fail(format!(
                "AttributeError: '{}' object has no attribute 'strip'",
                type_name(&target_v)
            ))
        }
        other => {
            return fail(format!(
                "TypeError: argument of type '{}' is not iterable",
                type_name(other)
            ))
        }
    };

    let want_runtime = args.get("runtime").map(truthy).unwrap_or(false);
    let obs_map = if want_runtime {
        // The index caches the census against its facts hash; the
        // Python server re-reads the liveness files on every call, so
        // refresh first. New files landing without a source change
        // are then seen, exactly as before.
        server.index.refresh_runtime();
        server.index.runtime().clone()
    } else {
        BTreeMap::new()
    };
    let (vgraph, rank, pcfg) = server.snapshot();
    let obs_set: Option<BTreeSet<String>> = if want_runtime {
        Some(obs_map.keys().cloned().collect())
    } else {
        None
    };
    let to_v = args.get("to").cloned().unwrap_or(Value::Null);
    let has_to = truthy(&to_v);

    // `all` branch. `all` and `to` do not compose, and that error is
    // returned before any depth is read, exactly as Python.
    if args.get("all").map(truthy).unwrap_or(false) {
        if has_to {
            return Ok(obj(vec![(
                "error",
                Value::String(
                    "`all` and `to` do not compose: `to` shapes a WALK toward a \
                     destination and `all` returns the SET reachable from the \
                     entry, which has no destination. Ask for one or the other."
                        .to_owned(),
                ),
            )]));
        }
        let depth = py_int(args, "depth", 4)?;
        let narr_opts = TraceOptions {
            depth,
            top: TOPE_POR_NIVEL,
            dst: None,
            obs: obs_set.as_ref(),
        };
        let narrated = match trace_with(&vgraph, &pcfg, &rank, &target, &narr_opts) {
            TraceOutcome::Traced(r) => {
                let mut vistos = BTreeSet::new();
                collect_ids(&r.tree, &mut vistos);
                Some(vistos)
            }
            TraceOutcome::Error(_) => Some(BTreeSet::new()),
        };
        let weak = args.get("weak").map(truthy).unwrap_or(false);
        let outcome = reach_all(
            &vgraph,
            &pcfg,
            &target,
            obs_set.as_ref(),
            narrated.as_ref(),
            !weak,
        );
        let mut v: Value =
            serde_json::from_str(&crate::cmd_sequence::reach_json(
            &outcome,
            args.get("full").map(truthy).unwrap_or(false),
        ))
        .unwrap_or(Value::Null);
        if let Value::Object(m) = &mut v {
            if !m.contains_key("error") {
                m.insert("caveat".to_owned(), Value::String(CAVEAT_REACH.to_owned()));
                if m.get("weighted") == Some(&Value::Bool(false)) {
                    m.insert(
                        "weight_caveat".to_owned(),
                        Value::String(
                            "The chain could not be built: the SET is complete, \
                             the weighting is what is missing. `symbols` is empty \
                             for that reason, not because nothing is reached."
                                .to_owned(),
                        ),
                    );
                }
            }
        }
        return Ok(v);
    }

    // Narrative branch. `to` shapes the walk inside this project
    // (T-RUST-19CB): the same `route_inside` the CLI uses. A truthy
    // non-string `to` is the AttributeError Python would raise on
    // `.strip()`.
    let depth = py_int(args, "depth", 4)?;
    let dst: Option<String> = if has_to {
        match &to_v {
            Value::String(s) => Some(s.clone()),
            other => {
                let mut m = Map::new();
                m.insert(
                    "error".to_owned(),
                    Value::String(format!(
                        "AttributeError: '{}' object has no attribute 'strip'",
                        type_name(other)
                    )),
                );
                m.insert("caveat".to_owned(), Value::String(CAVEAT_ORDER.to_owned()));
                if want_runtime {
                    m.insert(
                        "runtime_caveat".to_owned(),
                        Value::String(runtime_caveat_from(&obs_map)),
                    );
                }
                return Ok(Value::Object(m));
            }
        }
    } else {
        None
    };

    let opts = TraceOptions {
        depth,
        top: TOPE_POR_NIVEL,
        dst: dst.as_deref(),
        obs: obs_set.as_ref(),
    };
    let outcome = trace_with(&vgraph, &pcfg, &rank, &target, &opts);
    let mut v: Value = serde_json::from_str(&crate::cmd_sequence::trace_json(&outcome)).unwrap_or(Value::Null);
    if let Value::Object(m) = &mut v {
        m.insert("caveat".to_owned(), Value::String(CAVEAT_ORDER.to_owned()));
        if let TraceOutcome::Traced(r) = &outcome {
            if r.of_candidates > 1 {
                // The user named the start; what is open is WHICH of the
                // symbols it names. Say which one was taken and list the
                // others, never the product's doors (T-RUST-19BX).
                let mut cands: Vec<(f64, SymbolChoice)> =
                    mcview_views::sequence::resolve(&vgraph, &pcfg, &target)
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|id| {
                            let s = vgraph.symbol(&id)?;
                            let w = rank.get(&id).copied().unwrap_or(0.0);
                            Some((
                                w,
                                SymbolChoice {
                                    file: s.file.clone(),
                                    name: s.name.clone(),
                                    line: s.line,
                                    product: !pcfg.is_external(&s.file),
                                },
                            ))
                        })
                        .collect();
                cands.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
                let choices: Vec<SymbolChoice> = cands.into_iter().map(|(_, c)| c).collect();
                let names: Vec<String> = qualified_choices(&vgraph, &choices)
                    .into_iter()
                    .take(8)
                    .collect();
                m.insert(
                    "ask_the_user".to_owned(),
                    obj(vec![
                        (
                            "why",
                            Value::String(format!(
                                "«{target}» names {} symbols; this walk began at the heaviest \
                                 of them, {}. If the user meant another, the walk below is \
                                 not theirs.",
                                r.of_candidates, r.starts_at
                            )),
                        ),
                        (
                            "question",
                            Value::String(
                                "Ask which one the user means, unless the context already \
                                 says so; then call again with `path::symbol` (or `path:line`) \
                                 as the target."
                                    .to_owned(),
                            ),
                        ),
                        ("candidates", serde_json::json!(names)),
                    ]),
                );
            }
        }
        if want_runtime {
            m.insert(
                "runtime_caveat".to_owned(),
                Value::String(runtime_caveat_from(&obs_map)),
            );
        }
    }
    Ok(v)
}

fn runtime_caveat_from(obs: &BTreeMap<String, i64>) -> String {
    if obs.is_empty() {
        "No runtime census found — the steps carry no marks. That is 'not measured', \
         not 'did not run'."
            .to_owned()
    } else {
        "The probe CONFIRMS, it never rules out. A step with no mark may sit behind an \
         `if`, fall outside the measured window, or run in a process with no probe. \
         Absence of evidence is not evidence of absence."
            .to_owned()
    }
}

fn tool_blueprint(server: &mut Project) -> Result<Value, CallErr> {
    let (vgraph, rank, pcfg) = server.snapshot();
    let bp = mcview_views::blueprint::build(&vgraph, &pcfg, &rank, None);
    Ok(serde_json::to_value(&bp).unwrap_or(Value::Null))
}

fn tool_seams(server: &mut Project, args: &Map<String, Value>) -> Result<Value, CallErr> {
    if args.get("workspace").map(truthy).unwrap_or(false) {
        // The Python oracle unpacks the bridges list into the result dict
        // (`{**bridges}`) and dies with this TypeError on every call; the
        // measured behaviour is reproduced, traceback aside.
        return fail("TypeError: 'list' object is not a mapping".to_owned());
    }
    let built_cfg = server.index.config().clone();
    let declared = matches!(&built_cfg.seams, toml::Value::Table(t) if !t.is_empty());
    let input = crate::cmd_seams::seams_input(&built_cfg);
    let cat = mcview_views::seams::detect(&input);
    let catalog = if !declared || !cat.declarado {
        obj(vec![
            ("exports", Value::Object(Map::new())),
            ("touches", Value::Object(Map::new())),
            ("consumes", Value::Object(Map::new())),
            ("declarado", Value::Bool(false)),
        ])
    } else {
        obj(vec![
            (
                "exports",
                serde_json::to_value(&cat.exports).unwrap_or(Value::Null),
            ),
            (
                "touches",
                serde_json::to_value(&cat.touches).unwrap_or(Value::Null),
            ),
            (
                "consumes",
                serde_json::to_value(&cat.consumes).unwrap_or(Value::Null),
            ),
            ("declarado", Value::Bool(true)),
            (
                "in_product",
                serde_json::to_value(&cat.in_product).unwrap_or(Value::Null),
            ),
        ])
    };
    Ok(obj(vec![
        ("project", Value::String(server.fresh_cfg.name.clone())),
        ("catalog", catalog),
        ("caveat", Value::String(CAVEAT_SEAMS.to_owned())),
    ]))
}

// ------------------------------------------------------------------------- locks

fn toml_to_json(v: &toml::Value) -> Value {
    match v {
        toml::Value::String(s) => Value::String(s.clone()),
        toml::Value::Integer(i) => serde_json::json!(i),
        toml::Value::Float(f) => serde_json::json!(f),
        toml::Value::Boolean(b) => Value::Bool(*b),
        toml::Value::Datetime(d) => Value::String(d.to_string()),
        toml::Value::Array(items) => Value::Array(items.iter().map(toml_to_json).collect()),
        toml::Value::Table(t) => Value::Object(
            t.iter()
                .map(|(k, v)| (k.clone(), toml_to_json(v)))
                .collect(),
        ),
    }
}

fn toml_truthy(v: &toml::Value) -> bool {
    truthy(&toml_to_json(v))
}

/// `locks._resolve`: orient-resolve the target to symbol ids.
fn locks_resolve(server: &mut Project, target: &str) -> Result<BTreeSet<String>, String> {
    use mcview_views::orient::ResolveOutcome;
    let (vgraph, _rank, pcfg) = server.snapshot();
    match mcview_views::orient::resolve(&vgraph, &pcfg, target) {
        ResolveOutcome::Error(e) => Err(e.error),
        ResolveOutcome::Target(d) => {
            if let Some(ids) = &d.symbol_ids {
                if !ids.is_empty() {
                    return Ok(ids.iter().cloned().collect());
                }
            }
            let wanted: BTreeSet<&str> = d.files.iter().map(String::as_str).collect();
            let ids: BTreeSet<String> = vgraph
                .symbols
                .iter()
                .filter(|s| wanted.contains(s.file.as_str()))
                .map(|s| s.id.clone())
                .collect();
            if ids.is_empty() {
                // Python reads `d.get('class', '?')` over dicts that carry
                // `kind`: the '?' is the literal output.
                return Err(format!("«{target}» resolved to ? with no symbols"));
            }
            Ok(ids)
        }
    }
}

const LOCK_KINDS: [&str; 3] = ["requires", "crosses", "cannot_reach"];

/// Desvíos de primitiva (T-RUST-17B): las reimplementaciones de cada
/// primitiva declarada en `[primitives]`. Sin declaración, el mismo
/// reporte vacío que el CLI presenta como mensaje.
fn tool_primitives(server: &mut Project) -> Result<Value, CallErr> {
    let report = server.index.primitives();
    Ok(obj(vec![
        (
            "declared",
            serde_json::to_value(&report.declared).unwrap_or_default(),
        ),
        (
            "deviations",
            serde_json::to_value(&report.deviations).unwrap_or_default(),
        ),
        ("caveat", Value::String(CAVEAT_PRIMITIVES.to_owned())),
    ]))
}

/// Latencia de navegación Next.js (T-RUST-19J): la cadena que Next ejecuta
/// en una navegación (proxy/middleware, layouts, page o route) y, desde
/// cada eslabón por aristas INEQUÍVOCAS, las costuras de `[latency]` en
/// tres secciones (esperas en serie, costuras repetidas, antes del primer
/// límite). Misma tubería que el CLI (`cmd_latency::latency_payload`).
fn tool_latency(server: &mut Project, args: &Map<String, Value>) -> Result<Value, CallErr> {
    let target = arg_string(args, "target")?;
    let depth = py_int(args, "depth", 4)?.max(0) as usize;
    let (vgraph, _rank, _pcfg) = server.snapshot();
    let facts = server.index.facts().clone();
    let cfg = server.index.config().clone();
    match crate::cmd_latency::latency_payload(
        &cfg.root,
        &facts,
        &cfg.latency_sinks,
        &vgraph,
        &target,
        depth,
    ) {
        Err(e) => Ok(obj(vec![
            ("error", Value::String(e)),
            ("caveat", Value::String(CAVEAT_LATENCY.to_owned())),
        ])),
        Ok(informe) => {
            let mut m: Map<String, Value> =
                serde_json::from_value(serde_json::to_value(&informe).unwrap_or(Value::Null))
                    .unwrap_or_default();
            m.insert(
                "project".to_owned(),
                Value::String(server.index.config().name.clone()),
            );
            m.insert("caveat".to_owned(), Value::String(CAVEAT_LATENCY.to_owned()));
            Ok(Value::Object(m))
        }
    }
}

fn tool_locks(server: &mut Project, args: &Map<String, Value>) -> Result<Value, CallErr> {
    let from_v = args.get("from").cloned();
    let to_v = args.get("to").cloned();
    let has_from = from_v.as_ref().map(truthy).unwrap_or(false);
    let has_to = to_v.as_ref().map(truthy).unwrap_or(false);

    if has_from && has_to {
        return locks_propose(server, &from_v.unwrap(), &to_v.unwrap());
    }

    // verify: run the contracts declared in the .toml (`cfg.locks`, fresh).
    // The locks list is cloned first: resolving each target takes
    // `&mut Project` (the index derives lazily), which cannot borrow
    // `server` while the loop holds a reference into `fresh_cfg`.
    let locks = server.fresh_cfg.locks.clone();
    let graph = server.resolved();
    let mut rows: Vec<Value> = Vec::new();
    let mut count = Map::new();
    for (i, c) in locks.iter().enumerate() {
        let get = |k: &str| c.get(k).map(toml_to_json).unwrap_or(Value::Null);
        let mut d = Map::new();
        let name = c
            .get("name")
            .map(toml_to_json)
            .unwrap_or_else(|| Value::String(format!("lock {}", i + 1)));
        d.insert("name".to_owned(), name);
        d.insert("src".to_owned(), get("src"));
        d.insert("dst".to_owned(), get("dst"));

        let kinds: Vec<&str> = LOCK_KINDS
            .iter()
            .copied()
            .filter(|k| c.get(k).is_some())
            .collect();
        let src_s = c
            .get("src")
            .and_then(toml::Value::as_str)
            .map(str::to_owned);
        let dst_s = c
            .get("dst")
            .and_then(toml::Value::as_str)
            .map(str::to_owned);

        let declared_err: Option<String> = if kinds.len() != 1 {
            Some(format!(
                "must declare exactly one of {}; it has {}",
                LOCK_KINDS.join(", "),
                kinds.len()
            ))
        } else if !c.get("src").map(toml_truthy).unwrap_or(false)
            || !c.get("dst").map(toml_truthy).unwrap_or(false)
        {
            Some("missing `src` and/or `dst`".to_owned())
        } else {
            None
        };

        if let Some(err) = declared_err {
            d.insert("error".to_owned(), Value::String(err.clone()));
            d.insert(
                "verdict".to_owned(),
                Value::String(contracts::EMPTY.to_owned()),
            );
            d.insert("why".to_owned(), Value::String(err));
            bump(&mut count, contracts::EMPTY);
            rows.push(Value::Object(d));
            continue;
        }

        let kind_s = kinds[0];
        let kind =
            ContractKind::parse(kind_s).map_err(|e| CallErr::Fail(format!("ValueError: {e}")))?;
        d.insert("kind".to_owned(), Value::String(kind_s.to_owned()));
        let guarantee_v: Value = if kind_s == "cannot_reach" {
            Value::Null
        } else {
            get(kind_s)
        };
        d.insert("guarantee".to_owned(), guarantee_v);

        let mut resolve_one = |target: Option<&String>| -> Result<BTreeSet<String>, String> {
            match target {
                Some(t) => locks_resolve(server, t),
                None => Ok(BTreeSet::new()),
            }
        };
        let src_r = resolve_one(src_s.as_ref());
        let dst_r = resolve_one(dst_s.as_ref());
        let guarantee_s = c
            .get(kind_s)
            .and_then(toml::Value::as_str)
            .map(str::to_owned);
        let guarantee_r = if kind_s == "cannot_reach" {
            Ok(BTreeSet::new())
        } else {
            resolve_one(guarantee_s.as_ref())
        };
        let first_err = [src_r, dst_r, guarantee_r]
            .into_iter()
            .collect::<Result<Vec<_>, String>>();
        match first_err {
            Err(e) => {
                d.insert(
                    "verdict".to_owned(),
                    Value::String(contracts::EMPTY.to_owned()),
                );
                d.insert("why".to_owned(), Value::String(e));
                bump(&mut count, contracts::EMPTY);
                rows.push(Value::Object(d));
                continue;
            }
            Ok(parts) => {
                let (src_set, dst_set, guarantee_set) = (&parts[0], &parts[1], &parts[2]);
                let r = contracts::verify(&graph, src_set, dst_set, kind, guarantee_set);
                d.insert("verdict".to_owned(), Value::String(r.verdict.clone()));
                bump(&mut count, &r.verdict.clone());
                if let Some(path) = &r.path {
                    let locs: Vec<Value> = path
                        .iter()
                        .map(|id| {
                            Value::String(
                                graph
                                    .symbols
                                    .get(id)
                                    .map(|s| s.loc())
                                    .unwrap_or_else(|| id.clone()),
                            )
                        })
                        .collect();
                    d.insert("path".to_owned(), Value::Array(locs));
                }
                if let Some(ev) = &r.evidence {
                    d.insert("evidence".to_owned(), Value::String(ev.clone()));
                }
                if let Some(why) = &r.why {
                    d.insert("why".to_owned(), Value::String(why.clone()));
                }
                rows.push(Value::Object(d));
            }
        }
    }

    // T-RUST-19CA: el gate del CLI se expone como dato en el MCP.
    let broken = count
        .get(contracts::BROKEN)
        .and_then(Value::as_i64)
        .unwrap_or(0);
    Ok(obj(vec![
        ("project", Value::String(server.fresh_cfg.name.clone())),
        ("locks", Value::Array(rows)),
        ("count", Value::Object(count)),
        ("broken", serde_json::json!(broken)),
        ("caveat", Value::String(CAVEAT_LOCKS.to_owned())),
    ]))
}

fn bump(count: &mut Map<String, Value>, verdict: &str) {
    let e = count
        .entry(verdict.to_owned())
        .or_insert_with(|| serde_json::json!(0));
    if let Some(n) = e.as_i64() {
        *e = serde_json::json!(n + 1);
    }
}

fn reachable_from(
    edges: &BTreeMap<String, BTreeSet<String>>,
    src: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut seen: BTreeSet<String> = src.clone();
    let mut stack: Vec<String> = src.iter().cloned().collect();
    while let Some(n) = stack.pop() {
        if let Some(ds) = edges.get(&n) {
            for d in ds {
                if seen.insert(d.clone()) {
                    stack.push(d.clone());
                }
            }
        }
    }
    seen
}

fn locks_propose(server: &mut Project, from_v: &Value, to_v: &Value) -> Result<Value, CallErr> {
    let arg = |v: &Value| -> Result<String, CallErr> {
        match v {
            Value::String(s) => Ok(s.clone()),
            other => fail(format!(
                "AttributeError: '{}' object has no attribute 'strip'",
                type_name(other)
            )),
        }
    };
    let src = arg(from_v)?;
    let dst = arg(to_v)?;
    let caveat = format!(
        "{CAVEAT_LOCKS} An empty candidate list is NOT 'found nothing': \
         it is 'nothing is interposed'. The chokepoint to put a guarantee \
         on does not exist yet."
    );

    let origin = match locks_resolve(server, &src) {
        Ok(v) => v,
        Err(e) => {
            return Ok(obj(vec![
                ("error", Value::String(e)),
                ("caveat", Value::String(caveat)),
            ]))
        }
    };
    let sink = match locks_resolve(server, &dst) {
        Ok(v) => v,
        Err(e) => {
            return Ok(obj(vec![
                ("error", Value::String(e)),
                ("caveat", Value::String(caveat)),
            ]))
        }
    };
    let graph = server.resolved();
    let rank = server.index.pagerank().clone();
    let strong = &graph.strong_edges;
    if contracts::reaches(strong, &origin, &sink, &BTreeSet::new()).is_none() {
        return Ok(obj(vec![
            (
                "error",
                Value::String(format!(
                    "there is no unambiguous path from «{src}» to «{dst}» — \
                     there is no connection to lock"
                )),
            ),
            ("caveat", Value::String(caveat)),
        ]));
    }

    let forward = reachable_from(strong, &origin);
    let mut invert: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (o, ds) in strong {
        for d in ds {
            invert.entry(d.clone()).or_default().insert(o.clone());
        }
    }
    let backward = reachable_from(&invert, &sink);
    let mut middle: Vec<String> = forward
        .intersection(&backward)
        .filter(|s| !origin.contains(*s) && !sink.contains(*s))
        .cloned()
        .collect();
    middle.sort_by(|a, b| {
        rank.get(b)
            .copied()
            .unwrap_or(0.0)
            .partial_cmp(&rank.get(a).copied().unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.cmp(b))
    });
    middle.truncate(120);

    let mut out: Vec<Value> = Vec::new();
    for sid in &middle {
        for kind_s in ["crosses", "requires"] {
            let kind = ContractKind::parse(kind_s).expect("known kind");
            let guarantee: BTreeSet<String> = [sid.clone()].into_iter().collect();
            if contracts::evaluate(strong, &origin, &sink, kind, &guarantee).is_none() {
                let sym = graph.symbols.get(sid);
                out.push(obj(vec![
                    ("kind", Value::String(kind_s.to_owned())),
                    (
                        "guarantee",
                        Value::String(sym.map(|s| s.name.clone()).unwrap_or_default()),
                    ),
                    (
                        "loc",
                        Value::String(sym.map(|s| s.loc()).unwrap_or_default()),
                    ),
                    (
                        "mass_pct",
                        serde_json::json!(round3(rank.get(sid).copied().unwrap_or(0.0) * 100.0)),
                    ),
                ]));
                break;
            }
        }
        if out.len() >= 10 {
            break;
        }
    }

    if out.is_empty() {
        let direct =
            contracts::reaches(strong, &origin, &sink, &BTreeSet::new()).unwrap_or_default();
        let locs: Vec<Value> = direct
            .iter()
            .map(|id| {
                Value::String(
                    graph
                        .symbols
                        .get(id)
                        .map(|s| s.loc())
                        .unwrap_or_else(|| id.clone()),
                )
            })
            .collect();
        return Ok(obj(vec![
            ("src", Value::String(src)),
            ("dst", Value::String(dst)),
            ("candidates", Value::Array(Vec::new())),
            ("toml", Value::String(String::new())),
            (
                "no_candidates",
                Value::String(
                    "no node interposes today: the origin reaches the sink without any \
                     mandatory step to lock. It is not that the measurement is missing — \
                     there is no chokepoint. To have one, it has to be built."
                        .to_owned(),
                ),
            ),
            ("direct_path", Value::Array(locs)),
            ("caveat", Value::String(caveat)),
        ]));
    }

    let toml_block = out
        .iter()
        .map(|c| {
            let kind = c["kind"].as_str().unwrap_or("");
            let guarantee = c["guarantee"].as_str().unwrap_or("");
            format!(
                "[[locks]]\nname = \"{src} → {dst} {kind} {guarantee}\"\nsrc  = \"{src}\"\ndst  = \"{dst}\"\n{kind:<12} = \"{guarantee}\"\n"
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(obj(vec![
        ("src", Value::String(src)),
        ("dst", Value::String(dst)),
        ("candidates", Value::Array(out)),
        ("toml", Value::String(toml_block)),
        ("caveat", Value::String(caveat)),
    ]))
}

// ------------------------------------------------------------------------- route

fn tool_route(
    server: &mut Project,
    args: &Map<String, Value>,
    cfg_path: &str,
) -> Result<Value, CallErr> {
    let _ = server;
    let dir = Path::new(cfg_path)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let ws = dir.join("mcview.workspace.toml");
    if !ws.exists() {
        return Ok(obj(vec![(
            "error",
            Value::String(format!(
                "{} is missing — that is where [[routes]] are declared.",
                ws.display()
            )),
        )]));
    }
    let text = std::fs::read_to_string(&ws).map_err(|e| CallErr::Fail(format!("OSError: {e}")))?;
    let doc: toml::Value =
        toml::from_str(&text).map_err(|e| CallErr::Fail(format!("TOMLDecodeError: {e}")))?;
    let declared: Vec<Value> = match doc.get("routes") {
        Some(toml::Value::Array(items)) => items
            .iter()
            .map(|d| d.get("name").map(toml_to_json).unwrap_or(Value::Null))
            .collect(),
        _ => Vec::new(),
    };
    let name_v = args.get("name").cloned().unwrap_or(Value::Null);
    if !truthy(&name_v) {
        return Ok(obj(vec![
            ("declared_routes", Value::Array(declared)),
            ("caveat", Value::String(ROUTE_LIST_CAVEAT.to_owned())),
        ]));
    }
    let found = match &name_v {
        Value::String(n) => declared.iter().any(|d| d.as_str() == Some(n.as_str())),
        _ => false,
    };
    if !found {
        return Ok(obj(vec![
            ("error", Value::String("unknown route".to_owned())),
            ("declared_routes", Value::Array(declared)),
        ]));
    }
    Ok(stub("mcview_route"))
}

// ----------------------------------------------------------------------- dispatch

fn call(srv: &mut Server, name_v: &Value, args_v: &Value) -> Result<Value, CallErr> {
    let name = name_v.as_str().unwrap_or("");
    // `mcview_init` runs before config resolution in Python (it exists for
    // repos without one); it is a write tool and stays unported here.
    if name == "mcview_init" {
        return Ok(stub(name));
    }
    let args: &Map<String, Value> = match args_v {
        Value::Object(m) => m,
        other if truthy(other) => {
            return fail(format!(
                "AttributeError: '{}' object has no attribute 'get'",
                type_name(other)
            ))
        }
        _ => {
            // `p.get("arguments") or {}` — a falsy value means no arguments.
            // Leak-free path: use a static empty map via a thread-local is
            // overkill; the empty map lives for the call in a local below.
            return call_with_empty_args(srv, name_v);
        }
    };
    call_inner(srv, name_v, args)
}

fn call_with_empty_args(srv: &mut Server, name_v: &Value) -> Result<Value, CallErr> {
    let empty = Map::new();
    call_inner(srv, name_v, &empty)
}

fn call_inner(
    srv: &mut Server,
    name_v: &Value,
    args: &Map<String, Value>,
) -> Result<Value, CallErr> {
    let name = name_v.as_str().unwrap_or("");
    let cfg_path = resolve_config(args)?;
    // T-RUST-19CJ: exists and diff read the config, the files on disk and
    // git; they never need the built project, so they answer before it.
    match name {
        "mcview_exists" => return tool_exists(&cfg_path, args),
        "mcview_diff" => return tool_diff(&cfg_path, args),
        _ => {}
    }
    let project = srv.project(&cfg_path)?;
    match name {
        "mcview_map" => tool_map(project, args),
        "mcview_status" => tool_status(project, args),
        "mcview_orient" => tool_orient(project, args),
        "mcview_process" => tool_process(project, args),
        "mcview_blueprint" => tool_blueprint(project),
        "mcview_seams" => tool_seams(project, args),
        "mcview_locks" => tool_locks(project, args),
        "mcview_primitives" => tool_primitives(project),
        "mcview_route" => tool_route(project, args, &cfg_path),
        "mcview_duplicates" => tool_duplicates(project, args),
        "mcview_latency" => tool_latency(project, args),
        _ => Ok(obj(vec![(
            "error",
            Value::String(format!("unknown tool: {}", py_display(name_v))),
        )])),
    }
}

// ------------------------------------------------------------------------- serve

fn text_result(payload: &Value) -> Value {
    obj(vec![(
        "content",
        Value::Array(vec![obj(vec![
            ("type", Value::String("text".to_owned())),
            (
                "text",
                Value::String(serde_json::to_string_pretty(payload).unwrap_or_default()),
            ),
        ])]),
    )])
}

fn send(out: &mut impl Write, v: &Value) {
    let line = serde_json::to_string(v).unwrap_or_default();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

pub fn serve() -> i32 {
    let mut srv = Server::new();
    let stdin = std::io::stdin();
    let mut reader = stdin.lock();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let msg = match msg.as_object() {
            Some(m) => m.clone(),
            None => continue,
        };
        let id_v = msg.get("id").cloned().unwrap_or(Value::Null);
        let has_id = msg.get("id").map(|v| !v.is_null()).unwrap_or(false);
        let method_s = msg.get("method").and_then(Value::as_str).map(str::to_owned);
        let method_display: String = match msg.get("method") {
            Some(Value::String(s)) => s.clone(),
            Some(v) => py_display(v),
            None => "None".to_owned(),
        };

        match method_s.as_deref() {
            Some("initialize") => {
                let resp = obj(vec![
                    ("jsonrpc", Value::String("2.0".to_owned())),
                    ("id", id_v),
                    (
                        "result",
                        obj(vec![
                            ("protocolVersion", Value::String(PROTOCOL.to_owned())),
                            (
                                "capabilities",
                                obj(vec![("tools", Value::Object(Map::new()))]),
                            ),
                            (
                                "serverInfo",
                                obj(vec![
                                    ("name", Value::String("mcview".to_owned())),
                                    ("version", Value::String(VERSION.to_owned())),
                                ]),
                            ),
                            ("instructions", Value::String(instructions())),
                        ]),
                    ),
                ]);
                send(&mut out, &resp);
            }
            Some("tools/list") => {
                let resp = obj(vec![
                    ("jsonrpc", Value::String("2.0".to_owned())),
                    ("id", id_v),
                    ("result", obj(vec![("tools", srv.tools.clone())])),
                ]);
                send(&mut out, &resp);
            }
            Some("tools/call") => {
                let params = msg.get("params").cloned().unwrap_or(Value::Null);
                let params_obj: Map<String, Value> = match &params {
                    Value::Object(m) => m.clone(),
                    _ => Map::new(),
                };
                let name_v = params_obj
                    .get("name")
                    .cloned()
                    .unwrap_or_else(|| Value::String(String::new()));
                let args_v = params_obj.get("arguments").cloned().unwrap_or(Value::Null);
                let t0 = Instant::now();
                let result = call(&mut srv, &name_v, &args_v);
                let resp = match result {
                    Ok(mut payload) => {
                        let secs = crate::cmd_common::round2(t0.elapsed().as_secs_f64());
                        if let Value::Object(m) = &mut payload {
                            m.insert("_seconds".to_owned(), serde_json::json!(secs));
                        }
                        obj(vec![
                            ("jsonrpc", Value::String("2.0".to_owned())),
                            ("id", id_v),
                            ("result", text_result(&payload)),
                        ])
                    }
                    Err(CallErr::Missing(e)) => {
                        let payload = obj(vec![
                            ("error", Value::String(e)),
                            ("next", Value::String("mcview_init".to_owned())),
                        ]);
                        obj(vec![
                            ("jsonrpc", Value::String("2.0".to_owned())),
                            ("id", id_v),
                            ("result", text_result(&payload)),
                        ])
                    }
                    Err(CallErr::Fail(first_line)) => {
                        let text = format!("{first_line}\n");
                        obj(vec![
                            ("jsonrpc", Value::String("2.0".to_owned())),
                            ("id", id_v),
                            (
                                "result",
                                obj(vec![
                                    ("isError", Value::Bool(true)),
                                    (
                                        "content",
                                        Value::Array(vec![obj(vec![
                                            ("type", Value::String("text".to_owned())),
                                            ("text", Value::String(text)),
                                        ])]),
                                    ),
                                ]),
                            ),
                        ])
                    }
                    Err(CallErr::Tool(payload)) => {
                        let mut result = text_result(&payload);
                        if let Value::Object(m) = &mut result {
                            m.insert("isError".to_owned(), Value::Bool(true));
                        }
                        obj(vec![
                            ("jsonrpc", Value::String("2.0".to_owned())),
                            ("id", id_v),
                            ("result", result),
                        ])
                    }
                };
                send(&mut out, &resp);
            }
            _ => {
                if has_id {
                    let resp = obj(vec![
                        ("jsonrpc", Value::String("2.0".to_owned())),
                        ("id", id_v),
                        (
                            "error",
                            obj(vec![
                                ("code", serde_json::json!(-32601)),
                                (
                                    "message",
                                    Value::String(format!("method not found: {method_display}")),
                                ),
                            ]),
                        ),
                    ]);
                    send(&mut out, &resp);
                }
            }
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// T-RUST-19DT: el sello de la caché del MCP poda `[exclude].dirs` con la
    /// misma regla (un archivo bajo una carpeta excluida no mueve el sello).
    #[test]
    fn tree_stamp_prunes_exclude_dirs() {
        let root = std::env::temp_dir().join(format!(
            "mcview-mcp-newest-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(root.join("src")).expect("src");
        std::fs::create_dir_all(root.join("target")).expect("target");
        let set = |rel: &str, secs: u64| {
            let path = root.join(rel);
            std::fs::write(&path, "x = 1\n").expect("write");
            let file = std::fs::File::options().write(true).open(&path).expect("open");
            file.set_times(
                std::fs::FileTimes::new()
                    .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs)),
            )
            .expect("set mtime");
        };
        set("src/a.py", 1_000);
        set("target/gen.py", 2_000);

        let mut excludes = DirExcludes::new();
        excludes.declare("target/");
        let stamp = tree_stamp(&root, &mut excludes);
        assert_eq!(
            stamp.keys().collect::<Vec<_>>(),
            [&root.join("src/a.py")],
            "gen.py en target/ no mueve el sello"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
