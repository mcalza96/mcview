//! `mcview --mcp` — stdio JSON-RPC 2.0 server (T-RUST-08).
//!
//! Hand-written protocol (no MCP framework crate): newline-delimited JSON-RPC
//! with `initialize`, `tools/list` and `tools/call`. Each tool calls the same
//! function as its command and returns that `--json`, plus the caveats that
//! must travel with it.
//!
//! Cache: one project per config path. Its stamp is the path, mtime and length
//! of every file of a registered language and every `.toml`/`.json` under the
//! config root (excluded folders skipped), plus the `.json` files above the
//! root up to the config folder (T-RUST-19FH: the TS graph reads the
//! tsconfig/package.json there). The config is reloaded on every call; a
//! changed stamp rebuilds the project.

use mcview_facts::{absolute, discover, is_git_tree, Config as FactsConfig, DirExcludes};
use mcview_index::Index;
use mcview_views::graph::Graph as ViewsGraph;
use crate::cmd_common::{estados_validos, json_for_display, ORDEN};
use mcview_views::orient::{qualified_choices, SymbolChoice};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

const PROTOCOL: &str = "2024-11-05";
const VERSION: &str = env!("CARGO_PKG_VERSION");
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
const CAVEAT_IMPACT: &str = "Impact follows firm uses only: `evidence` counts the steps followed by class and the ambiguous uses of every symbol on the chain, and where those doubts can be looked at is named under `ambiguous` and `module_terminated`, never followed. `type_only` names the files that use the type or trait while no use of this symbol was seen there: they may or may not break. What no block here can count is what mcview never sees: names built at runtime, plugins loaded by name, or a file that only uses a derived type — so absence from the chain is not proof of no use.";
const CAVEAT_DIFF: &str = "Typed signals, never a single score: a composite number is unfalsifiable. Only `net_symbols` is validated against history; change heat and concentration are NOT validated. A 0 can also mean 'not measured' if the change touches an excluded area.";
const ROUTE_LIST_CAVEAT: &str = "Pick one by name. Routes are declared because the junctions between repositories are strings, not calls.";

// ------------------------------------------------------------------------ args

/// A `tools/call` failure: `isError` with a `"{type}: {message}"` text, `isError`
/// with an object, or, for a missing config, the
/// `{"error": …, "next": "mcview --init"}` result.
enum CallErr {
    /// Missing config: (error text, `next` step). The step differs for a
    /// named project: `--init` never writes `mcview.<project>.toml`.
    Missing(String, String),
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

/// Text of the scalars that can show up in a name or a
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

/// A required text argument.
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

/// An integer argument; text that spells an integer counts.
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

/// A non-negative integer argument; rejects negative values with an error.
fn non_negative_int(args: &Map<String, Value>, key: &str, default: i64) -> Result<i64, CallErr> {
    let v = py_int(args, key, default)?;
    if v < 0 {
        return fail(format!("'{key}' needs an integer, 0 or more"));
    }
    Ok(v)
}

// --------------------------------------------------------------------- project

struct Project {
    /// Config reloaded on the latest call.
    fresh_cfg: FactsConfig,
    /// Live index: facts, views graph, PageRank and runtime census. The
    /// config it was built with is `index.config()`.
    index: Index,
}

fn build_project(cfg: FactsConfig, cfg_path: &str) -> Result<Project, String> {
    // T-RUST-19FD: con la ruta del toml el índice sabe cuál es la raíz
    // del proyecto frente a `project.root`, y el error de `--orient`
    // por MCP puede decir que un archivo existe fuera de ella.
    let index = Index::from_config_at(cfg.clone(), Path::new(cfg_path))?;
    Ok(Project {
        fresh_cfg: cfg,
        index,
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
            // T-RUST-19FP: el sello sigue la misma regla de archivo que
            // el índice; si la carpeta pasa a estar seguida (o deja de
            // estarlo), el sello cambia porque el archivo entra o sale.
            let rel = mcview_facts::relative_dir(root, &path);
            if !excludes.allows_file(&rel) {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            // T-RUST-19FH: `.json` entra —el grafo TS lee tsconfig y
            // package.json bajo la raíz— para que editarlos reconstruya.
            if name.ends_with(".toml")
                || name.ends_with(".json")
                || mcview_extract::entry_for_path(&name).is_some()
            {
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

/// T-RUST-19FH: sella los `.json` de cada carpeta entre la raíz medida
/// y la del toml (inclusive), nunca más allá —los mismos archivos que
/// la búsqueda de configuración TS puede leer sobre la raíz—, para
/// que editar el tsconfig/package.json de arriba reconstruya igual
/// que editar el de dentro. Sin toml (raíz implícita) no sella nada.
fn stamp_arriba(stamp: &mut Stamp, cfg: &FactsConfig) {
    let Some(tope) = &cfg.config_dir else {
        return;
    };
    if cfg.root.strip_prefix(tope).is_err() || cfg.root == *tope {
        return;
    }
    let mut dir = cfg.root.parent().map(Path::to_path_buf);
    while let Some(d) = dir {
        if let Ok(entries) = std::fs::read_dir(&d) {
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().ends_with(".json")
                    && !entry.file_type().map(|t| t.is_dir()).unwrap_or(false)
                {
                    stamp_file(stamp, entry.path());
                }
            }
        }
        if d == *tope {
            break;
        }
        dir = d.parent().map(Path::to_path_buf);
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

    /// Reload the config, stamp-check, reuse or rebuild.
    fn project(&mut self, cfg_path: &str) -> Result<&mut Project, CallErr> {
        let cfg = FactsConfig::load(Path::new(cfg_path)).map_err(|e| CallErr::Fail(e))?;
        let mut excludes = cfg.dir_excludes();
        let mut stamp = tree_stamp(&cfg.root, &mut excludes);
        // The config can live outside the root it declares.
        stamp_file(&mut stamp, PathBuf::from(cfg_path));
        stamp_arriba(&mut stamp, &cfg);
        excludes.warn_unmatched();
        let hit = match self.cache.get_mut(cfg_path) {
            Some((hit_stamp, project)) if *hit_stamp == stamp => {
                project.fresh_cfg = cfg.clone();
                true
            }
            _ => false,
        };
        if !hit {
            let project = build_project(cfg, cfg_path).map_err(CallErr::Fail)?;
            self.cache.insert(cfg_path.to_owned(), (stamp, project));
        }
        Ok(&mut self.cache.get_mut(cfg_path).expect("just inserted").1)
    }
}

fn expanduser(s: &str) -> String {
    if s == "~" || s.starts_with("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return format!("{home}{}", &s[1..]);
        }
    }
    s.to_owned()
}

/// Discover the config walking up from `projectPath` (or the cwd), else the
/// `Missing` error with its exact next step.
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
            let abs = absolute(Path::new(&expanded));
            src_display = Some(abs.to_string_lossy().into_owned());
            src_path = Some(PathBuf::from(expanded));
        }
    }

    match discover(project_name.as_deref(), src_path.as_deref()) {
        Some(p) => Ok(p.to_string_lossy().into_owned()),
        None => {
            let from = src_display.unwrap_or_else(|| cwd.to_string_lossy().into_owned());
            // T-RUST-19DQ: `--init` only writes `./mcview.toml`; for a named
            // project the advice must say to copy the result to the variant.
            let (text, next) = match &project_name {
                Some(p) => (
                    format!(
                        "No {which} found walking up from {from}. Declaring the roots is \
                         mandatory — without them reachability declares the whole project \
                         dead. Run `mcview --init` in the project: it derives mcview.toml, \
                         not {which}. Read what it wrote, copy it to {which}, and check it \
                         with `mcview --map` passing that project before believing any \
                         number."
                    ),
                    format!("mcview --init (then copy mcview.toml to mcview.{p}.toml)"),
                ),
                None => (
                    format!(
                        "No {which} found walking up from {from}. Declaring the roots is \
                         mandatory — without them reachability declares the whole project \
                         dead. Run `mcview --init` to derive a starter config from what \
                         this project already declares, then read what it wrote before \
                         believing any number."
                    ),
                    "mcview --init".to_owned(),
                ),
            };
            Err(CallErr::Missing(text, next))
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

/// La respuesta del CLI más la advertencia propia del MCP, al final.
fn with_caveat(mut out: Value, caveat: &str) -> Value {
    if let Value::Object(m) = &mut out {
        m.insert("caveat".to_owned(), Value::String(caveat.to_owned()));
    }
    out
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
/// T-RUST-19GR (punto D): con `name` en vez de `content`, el mismo
/// objeto que `--exists NOMBRE --json` (punto A).
fn tool_exists(cfg_path: &str, args: &Map<String, Value>) -> Result<Value, CallErr> {
    if let (None, Some(name)) = (opt_string(args, "content"), opt_string(args, "name")) {
        return crate::cmd_exists::exists_by_name_value(cfg_path, &name)
            .map_err(CallErr::Fail);
    }
    let content = arg_string(args, "content")?;
    let rel = opt_string(args, "path").unwrap_or_else(|| "<stdin>".to_owned());
    let lang_arg = opt_string(args, "lang");
    let lang = Index::exists_language(&rel, lang_arg.as_deref()).map_err(CallErr::Fail)?;
    let r = Index::exists_from_config(Path::new(cfg_path), &content, &rel, lang)
        .map_err(CallErr::Fail)?;
    let mut v = serde_json::to_value(&r).map_err(|e| CallErr::Fail(e.to_string()))?;
    // T-RUST-19GN: same compared/not-compared datum as `--exists --json`,
    // as fields only — no prose notice is repeated here.
    crate::cmd_exists::add_compared_counts(&mut v, r.new, r.too_small.len());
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
    // `from`: una entrada o varias (T-RUST-19EA), como `--from` repetible.
    let mut froms: Vec<String> = Vec::new();
    match args.get("from") {
        None | Some(Value::Null) => {}
        Some(Value::String(s)) => froms.push(s.clone()),
        Some(Value::Array(items)) => {
            for item in items {
                match item {
                    Value::String(s) => froms.push(s.clone()),
                    other => {
                        return fail(format!("'from' items must be strings, got {other}"))
                    }
                }
            }
        }
        Some(other) => {
            return fail(format!(
                "'from' must be a string or an array of strings, got {other}"
            ))
        }
    }
    let limit = non_negative_int(args, "limit", 25)?;
    let (d, v, _after) = crate::cmd_diff::compute(
        Path::new(&repo),
        cfg_path,
        &reference,
        fan_in,
        &froms,
        limit,
    )
    .map_err(CallErr::Fail)?;
    let changed = crate::cmd_diff::changed_symbols(Path::new(&repo), cfg_path, &reference)
        .map_err(CallErr::Fail)?;
    let mut res = crate::cmd_diff::to_json(&d, &v);
    if let Value::Object(m) = &mut res {
        m.insert("changed_symbols".to_owned(), Value::Array(changed));
        m.insert("ref".to_owned(), Value::String(reference));
        let caveat = if froms.is_empty() {
            CAVEAT_DIFF.to_owned()
        } else {
            format!("{CAVEAT_DIFF} {}", crate::cmd_diff::CAVEAT_ALCANCE)
        };
        m.insert("caveat".to_owned(), Value::String(caveat));
    }
    Ok(res)
}

fn tool_map(server: &mut Project, args: &Map<String, Value>) -> Result<Value, CallErr> {
    let lim = non_negative_int(args, "limit", 25)?;
    let (vgraph, rank, _pcfg) = server.snapshot();
    let rows = mcview_views::heatmap::by_file(&vgraph, &rank);
    let conc = mcview_views::heatmap::concentration(&rows);
    let rows = &rows[..crate::cmd_common::py_slice_len(rows.len(), lim)];
    let out = crate::cmd_map::to_json(&server.fresh_cfg.name, rows, &conc);
    Ok(with_caveat(out, CAVEAT_MASS))
}

fn tool_status(
    server: &mut Project,
    args: &Map<String, Value>,
    cfg_path: &str,
) -> Result<Value, CallErr> {
    let lim = non_negative_int(args, "limit", 25)?;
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
    let level_name = level_v.and_then(Value::as_str).unwrap_or("");
    // T-RUST-19DS: un nivel que no existe no puede volver como
    // `total: 0` y parecer un nivel vacío; se nombran los válidos.
    if !crate::cmd_common::status_valido(level_name) {
        return fail(format!(
            "unknown level: '{level_name}'; valid levels: {}",
            estados_validos()
        ));
    }
    // The runtime census is not part of the stamp: read it again.
    server.index.refresh_runtime();
    let crate::cmd_status::Listado {
        filas,
        omitidos_generado,
    } = crate::cmd_status::listado(&mut server.index, level_name);
    let symbols: Vec<Value> = filas
        .iter()
        .take(usize::try_from(lim.max(0)).unwrap_or(usize::MAX))
        .map(|f| Value::Object(f.json(level_name)))
        .collect();
    let mostrados = symbols.len();
    let mut v = obj(vec![
        ("level", Value::String(level_name.to_owned())),
        ("total", serde_json::json!(filas.len())),
        ("symbols", Value::Array(symbols)),
        ("omitidos_generado", serde_json::json!(omitidos_generado)),
        ("caveat", Value::String(CAVEAT_DEAD.to_owned())),
    ]);
    // T-RUST-19GN: the MCP object can carry the cut the CLI text names
    // and the bare `--json` array cannot: `symbols_omitted`, only when
    // `limit` actually dropped rows (the `<key>_omitted` pattern).
    if filas.len() > mostrados {
        v["symbols_omitted"] = serde_json::json!(filas.len() - mostrados);
    }
    // T-RUST-19FI (since 0.7.0): la consulta viaja con sus dos grupos y
    // el aviso de que no es un nivel; cada fila ya trae `group`/`reason`.
    if level_name == crate::cmd_common::CONSULTA {
        let cuenta = |grupo: &str| {
            filas.iter().filter(|f| f.group == Some(grupo)).count()
        };
        v["groups"] = serde_json::json!({
            "unused": cuenta("unused"),
            "check": cuenta("check"),
        });
        v["caveat"] = Value::String(
            "NO_DIRECT_USE is a query, not a liveness level: product functions with no firm direct use from product code. It is a hypothesis, not a deletion order: names reached only through a string are invisible to it. Confirm by hand before deleting."
                .to_owned(),
        );
    }
    // What `--status` says on stderr, where an MCP client never looks.
    let generated = server.index.generated_files().clone();
    if let Some(aviso) = crate::init::aviso_desfasada(
        server.index.config(),
        Path::new(cfg_path),
        Some(&generated),
    ) {
        v["aviso_config"] = Value::String(aviso);
    }
    Ok(v)
}

/// `mcview_orient`: the brief of `--orient` (`Index::orient_with`), with its
/// route under `flow` when asked, as `--orient --flow` gives it.
fn tool_orient(server: &mut Project, args: &Map<String, Value>) -> Result<Value, CallErr> {
    use mcview_views::orient::OrientError;
    let target = arg_string(args, "target")?;
    let want = |k: &str| args.get(k).is_some_and(truthy);
    // T-RUST-19EZ (since 0.7.0): `impact: true` answers only the chain
    // that reaches this symbol — no brief, no route (the CLI rejects
    // `--impact` with `--flow`/`--html`/`--mermaid` the same way).
    if want("impact") {
        if want("flow") {
            return Err(CallErr::Tool(obj(vec![
                (
                    "error",
                    Value::String(
                        "impact cannot combine with flow: ask for one or the other"
                            .to_owned(),
                    ),
                ),
                ("caveat", Value::String(CAVEAT_IMPACT.to_owned())),
            ])));
        }
        // T-RUST-19GM: with `full: true` the doubtful list arrives
        // whole from the index (no view cap); without it, the
        // default cap rides along with `files_omitted` counted.
        let resultado = if want("full") {
            server.index.impact_full(&target)
        } else {
            server.index.impact(&target)
        };
        return match resultado {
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
                ("caveat", Value::String(CAVEAT_IMPACT.to_owned())),
            ])),
            Ok(impacts) => {
                // T-RUST-19FB (since 0.7.0): in the MCP the
                // non-product side is summarized — `other_total`
                // plus the `other_files` routes, no row per file
                // (the view already carries `other_files`). Text
                // and CLI JSON keep the full rows. The measured
                // `scope` block travels once, here at the top.
                let mut impact_v =
                    serde_json::to_value(&impacts).unwrap_or(Value::Null);
                if let Some(arr) = impact_v.as_array_mut() {
                    for imp in arr {
                        if let Some(o) = imp.as_object_mut() {
                            o.remove("other");
                            if let Some(t) = o.get_mut("type_only").and_then(Value::as_object_mut) {
                                t.remove("other");
                            }
                        }
                    }
                }
                let scope =
                    serde_json::to_value(server.index.impact_scope())
                        .unwrap_or(Value::Null);
                let mut v = obj(vec![
                    ("target", Value::String(target)),
                    ("kind", Value::String("symbol".to_owned())),
                    ("impact", impact_v),
                    ("scope", scope),
                    ("caveat", Value::String(CAVEAT_IMPACT.to_owned())),
                ]);
                if !want("full") {
                    crate::mcp_brief::impact(&mut v);
                }
                Ok(v)
            }
        };
    }
    let brief = match server.index.orient_with(&target, want("twins")) {
        Err(OrientError::Resolve {
            error,
            modules,
            coincidencias,
        }) => {
            return Err(CallErr::Tool(obj(vec![
                ("error", Value::String(error)),
                ("modules", serde_json::json!(modules)),
                ("coincidencias", serde_json::json!(coincidencias)),
                ("caveat", Value::String(ORIENT_ERROR_CAVEAT.to_owned())),
            ])))
        }
        Err(OrientError::Message { error }) => {
            return Ok(obj(vec![
                ("error", Value::String(error)),
                ("caveat", Value::String(ORIENT_ERROR_CAVEAT.to_owned())),
            ]))
        }
        Ok(brief) => brief,
    };
    let mut v = serde_json::to_value(&brief).unwrap_or(Value::Null);
    if want("flow") {
        let fd = server.index.flow_for(&brief);
        v["flow"] = crate::cmd_orient::flow_json(
            &fd.outcome,
            &brief.target,
            &fd.usan,
            &fd.depende,
            fd.services.as_ref(),
            None,
        );
    }
    v["caveat"] = Value::String(format!("{CAVEAT_MASS} {CAVEAT_COHESION}"));
    if want("twins") {
        v["twins_caveat"] = Value::String(CAVEAT_TWINS.to_owned());
    }
    if !want("full") {
        crate::mcp_brief::orient(&mut v);
    } else {
        // T-RUST-19GJ: con `full: true` no hay recorte, pero la nota
        // de `name_mentions` va igual (con lo mostrado, que es todo).
        crate::mcp_brief::add_name_mentions_notes(&mut v);
    }
    Ok(v)
}

/// `mcview_calls` (T-RUST-19BE): the `--calls` listing for one function —
/// where each call goes and how the graph resolved it (`resolution`),
/// with the receiver type when known. Same report as `--calls --json`.
fn tool_calls(server: &mut Project, args: &Map<String, Value>) -> Result<Value, CallErr> {
    let target = arg_string(args, "target")?;
    // Load the call-sites entry on demand, before the snapshot clone;
    // other tools snapshot the main graph without it (19BE rework).
    let _ = server.index.call_sites();
    let (vgraph, _rank, pcfg) = server.snapshot();
    match mcview_views::calls::calls_for(&vgraph, &pcfg, &target) {
        Ok(r) => Ok(serde_json::to_value(&r).unwrap_or(Value::Null)),
        Err(e) => Err(CallErr::Tool(obj(vec![
            ("error", Value::String(e)),
            (
                "caveat",
                Value::String(mcview_views::calls::CAVEAT.to_owned()),
            ),
        ]))),
    }
}

/// T-RUST-17A: `mcview_duplicates` — TODOS los duplicados del proyecto
/// (o los que tocan `target`), sin preview ni tope 4+4: el mismo cálculo y
/// JSON que `--duplicates`.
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
    let target = target.as_deref();
    Ok(match crate::cmd_duplicates::compute(&mut server.index, target) {
        Ok((report, generated)) => {
            let name = &server.index.project_config().name;
            let out = crate::cmd_duplicates::to_json(name, target, &report, &generated);
            with_caveat(out, CAVEAT_TWINS)
        }
        Err(e) => with_caveat(serde_json::json!(e), ORIENT_ERROR_CAVEAT),
    })
}

fn tool_process(
    server: &mut Project,
    args: &Map<String, Value>,
    cfg_path: &str,
) -> Result<Value, CallErr> {
    use crate::cmd_common::{config_dir_abs, weave_obs};
    use mcview_graph::weave::config_label;
    use crate::cmd_sequence::{alcanzar, trazar, unido};
    use mcview_views::sequence::{TraceOptions, TraceOutcome, TOPE_POR_NIVEL};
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
        // The index caches the census against its facts hash, and new
        // liveness files can land without a source change.
        server.index.refresh_runtime();
        server.index.runtime().clone()
    } else {
        BTreeMap::new()
    };
    let obs_set: Option<BTreeSet<String>> = want_runtime.then(|| {
        let seen = obs_map.keys().cloned().collect();
        if target.contains('▸') {
            weave_obs(&seen, &config_label(Path::new(cfg_path)))
        } else {
            seen
        }
    });
    let to_v = args.get("to").cloned().unwrap_or(Value::Null);
    let has_to = truthy(&to_v);

    // `project▸point` walks the woven graph of the workspace, as `--sequence`.
    let ground = |server: &mut Project, to: Option<&str>| {
        if target.contains('▸') {
            unido(&config_dir_abs(cfg_path), &target, to)
                .map(|u| (u.graph, u.rank, u.cfg, Some(u.entrada)))
                .map_err(CallErr::Fail)
        } else {
            let (graph, rank, cfg) = server.snapshot();
            Ok((graph, rank, cfg, None))
        }
    };

    // `all` branch. `all` and `to` do not compose, and that error is
    // returned before any depth is read.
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
        let opts = TraceOptions {
            depth,
            top: TOPE_POR_NIVEL,
            dst: None,
            obs: obs_set.as_ref(),
        };
        let (vgraph, rank, pcfg, entrada) = ground(server, None)?;
        let weak = args.get("weak").map(truthy).unwrap_or(false);
        let outcome = alcanzar(&vgraph, &pcfg, &rank, &target, entrada.as_ref(), &opts, weak);
        let mut v: Value =
            serde_json::from_str(&crate::cmd_sequence::reach_json(&outcome, false))
                .unwrap_or(Value::Null);
        if args.get("full").map(truthy).unwrap_or(false) {
            crate::mcp_brief::reach(&mut v, &vgraph, &outcome);
        }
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
    // (T-RUST-19CB): the same `route_inside` the CLI uses.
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
    let (vgraph, rank, pcfg, entrada) = ground(server, dst.as_deref())?;
    let mut outcome = trazar(&vgraph, &pcfg, &rank, &target, entrada.as_ref(), &opts);
    if entrada.is_none() {
        let root = server.fresh_cfg.root.clone();
        crate::cmd_sequence::marcar_bucles(&vgraph, &mut outcome, &root);
    }
    let mut v: Value = serde_json::from_str(&crate::cmd_sequence::trace_json_with_types(&vgraph, &outcome)).unwrap_or(Value::Null);
    if let Value::Object(m) = &mut v {
        m.insert("caveat".to_owned(), Value::String(CAVEAT_ORDER.to_owned()));
        if let TraceOutcome::Traced(r) = &outcome {
            if r.of_candidates > 1 {
                // The user named the start; what is open is WHICH of the
                // symbols it names. Say which one was taken and list the
                // others, never the product's doors (T-RUST-19BX).
                let woven = entrada.is_some();
                let named = match entrada {
                    Some(en) => en.map(|en| en.ids).unwrap_or_default(),
                    None => mcview_views::sequence::resolve(&vgraph, &pcfg, &target)
                        .unwrap_or_default(),
                };
                let mut cands: Vec<(f64, SymbolChoice)> = named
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
                // A symbol of the weave is only named with its project.
                let (qualified, form) = if woven {
                    (
                        choices.iter().map(|c| format!("{}:{}", c.file, c.name)).collect(),
                        "`project▸path:symbol`",
                    )
                } else {
                    (
                        qualified_choices(&vgraph, &choices),
                        "`path::symbol` (or `path:line`)",
                    )
                };
                let names: Vec<String> = qualified.into_iter().take(8).collect();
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
                            Value::String(format!(
                                "Ask which one the user means, unless the context already \
                                 says so; then call again with {form} as the target."
                            )),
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

fn tool_seams(
    server: &mut Project,
    args: &Map<String, Value>,
    cfg_path: &str,
) -> Result<Value, CallErr> {
    let cat = server.index.seams_catalog();
    let catalog = crate::cmd_seams::catalog_json(&cat);
    let language = &server.index.config().language;
    let empty = crate::cmd_seams::why_empty(&server.fresh_cfg.name, language, &cat);
    let mut v = obj(vec![
        ("project", Value::String(server.fresh_cfg.name.clone())),
        ("catalog", catalog),
        ("caveat", Value::String(CAVEAT_SEAMS.to_owned())),
    ]);
    if let Some(why) = empty {
        v["note"] = Value::String(why);
    }
    if args.get("workspace").is_some_and(truthy) {
        let ws = Index::bridges_catalogs(&crate::cmd_common::config_dir_abs(cfg_path));
        let bridges = mcview_views::seams::join(&ws.catalogs);
        let notes = crate::cmd_seams::bridges_notes(&ws, &bridges);
        v["bridges"] = serde_json::to_value(bridges).unwrap_or(Value::Null);
        if !notes.is_empty() {
            v["bridges_notes"] = serde_json::json!(notes);
        }
    }
    Ok(v)
}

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

/// Run the declared contracts, or with `from` and `to` propose where to put
/// one: `views::locks`, the same answers as `--locks` and `--propose`.
fn tool_locks(server: &mut Project, args: &Map<String, Value>) -> Result<Value, CallErr> {
    let given = |k: &str| args.get(k).is_some_and(truthy);
    let (vgraph, rank, pcfg) = server.snapshot();
    let (mut v, caveat) = if given("from") && given("to") {
        let src = arg_string(args, "from")?;
        let dst = arg_string(args, "to")?;
        (
            mcview_views::locks::propose(&vgraph, &pcfg, &rank, &src, &dst, 10),
            format!(
                "{CAVEAT_LOCKS} An empty candidate list is NOT 'found nothing': \
                 it is 'nothing is interposed'. The chokepoint to put a guarantee \
                 on does not exist yet."
            ),
        )
    } else {
        let mut report = mcview_views::locks::verify(&vgraph, &pcfg);
        // T-RUST-19CA: el gate del CLI se expone como dato en el MCP.
        let broken = report["count"]
            .get(mcview_graph::contracts::BROKEN)
            .and_then(Value::as_i64)
            .unwrap_or(0);
        report["broken"] = serde_json::json!(broken);
        (report, CAVEAT_LOCKS.to_owned())
    };
    v["caveat"] = Value::String(caveat);
    Ok(v)
}

// ------------------------------------------------------------------------- route

fn tool_route(cfg_path: &str, args: &Map<String, Value>) -> Result<Value, CallErr> {
    let dir = crate::cmd_common::config_dir_abs(cfg_path);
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
    let routes = doc
        .get("routes")
        .and_then(toml::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let declared: Vec<Value> = routes
        .iter()
        .map(|d| d.get("name").map(toml_to_json).unwrap_or(Value::Null))
        .collect();
    let name_v = args.get("name").cloned().unwrap_or(Value::Null);
    if !truthy(&name_v) {
        return Ok(obj(vec![
            ("declared_routes", Value::Array(declared)),
            ("caveat", Value::String(ROUTE_LIST_CAVEAT.to_owned())),
        ]));
    }
    let chosen = routes
        .iter()
        .find(|d| name_v.is_string() && d.get("name").and_then(toml::Value::as_str) == name_v.as_str());
    let Some(chosen) = chosen else {
        return Ok(obj(vec![
            ("error", Value::String("unknown route".to_owned())),
            ("declared_routes", Value::Array(declared)),
        ]));
    };
    let (src, dst) = crate::cmd_route::route_ends(chosen);
    let weave = Index::weave_for(&dir).map_err(CallErr::Fail)?;
    let outcome = Index::weave_input(&weave).route(&src, &dst);
    Ok(crate::cmd_route::route_json(&outcome))
}

// ----------------------------------------------------------------------- dispatch

fn call(srv: &mut Server, name_v: &Value, args_v: &Value) -> Result<Value, CallErr> {
    let name = name_v.as_str().unwrap_or("");
    // Answered before config resolution: it is for repos without one.
    if name == "mcview_init" {
        return Ok(obj(vec![(
            "error",
            Value::String(
                "This server does not write configs. Run `mcview --init` in the \
                 repository: it proposes the mcview.toml with the provenance of \
                 every root."
                    .to_owned(),
            ),
        )]));
    }
    let none = Map::new();
    let args = match args_v {
        Value::Object(m) => m,
        other if truthy(other) => {
            return fail(format!(
                "AttributeError: '{}' object has no attribute 'get'",
                type_name(other)
            ))
        }
        _ => &none,
    };
    let cfg_path = resolve_config(args)?;
    // T-RUST-19CJ: exists and diff read the config, the files on disk and
    // git, and route weaves every project of the workspace; none needs this
    // project's index, so they answer before it is built.
    match name {
        "mcview_exists" => return tool_exists(&cfg_path, args),
        "mcview_diff" => return tool_diff(&cfg_path, args),
        "mcview_route" => return tool_route(&cfg_path, args),
        _ => {}
    }
    let project = srv.project(&cfg_path)?;
    match name {
        "mcview_map" => tool_map(project, args),
        "mcview_status" => tool_status(project, args, &cfg_path),
        "mcview_orient" => tool_orient(project, args),
        "mcview_process" => tool_process(project, args, &cfg_path),
        "mcview_blueprint" => tool_blueprint(project),
        "mcview_seams" => tool_seams(project, args, &cfg_path),
        "mcview_locks" => tool_locks(project, args),
        "mcview_primitives" => tool_primitives(project),
        "mcview_duplicates" => tool_duplicates(project, args),
        "mcview_latency" => tool_latency(project, args),
        "mcview_calls" => tool_calls(project, args),
        _ => Ok(obj(vec![(
            "error",
            Value::String(format!("unknown tool: {}", py_display(name_v))),
        )])),
    }
}

// ------------------------------------------------------------------------- serve

fn compact_json(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

/// T-RUST-19HA: el texto MCP del fallback de `text_result`, sin sangría:
/// un nodo va en una sola línea si no contiene otra lista u objeto o si
/// su forma compacta mide 160 caracteres o menos; si no, un hijo por
/// línea, sin sangría ni espacio tras `:`. Un solo documento JSON: el
/// mismo valor y el mismo orden que el `Value` recibido (el llamador
/// ya aplicó `json_for_display`).
fn json_sin_sangria(v: &Value) -> String {
    let mut out = String::new();
    escribir_sin_sangria(v, &mut out);
    out
}

fn escribir_sin_sangria(v: &Value, out: &mut String) {
    match v {
        Value::Array(a) if !a.is_empty() => {
            if !contiene_contenedor(v) || cabe_compacto(v, 160) {
                out.push_str(&compact_json(v));
                return;
            }
            out.push('[');
            for (i, item) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push('\n');
                escribir_sin_sangria(item, out);
            }
            out.push_str("\n]");
        }
        Value::Object(o) if !o.is_empty() => {
            if !contiene_contenedor(v) || cabe_compacto(v, 160) {
                out.push_str(&compact_json(v));
                return;
            }
            out.push('{');
            for (i, (k, item)) in o.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push('\n');
                out.push_str(&serde_json::to_string(k).unwrap_or_default());
                out.push(':');
                escribir_sin_sangria(item, out);
            }
            out.push_str("\n}");
        }
        _ => out.push_str(&compact_json(v)),
    }
}

/// `true` si algún hijo directo es lista u objeto: equivale a que el nodo
/// contenga otra lista u objeto, porque todo contenedor descendiente
/// cuelga de un hijo contenedor.
fn contiene_contenedor(v: &Value) -> bool {
    let es_contenedor = |x: &Value| matches!(x, Value::Array(_) | Value::Object(_));
    match v {
        Value::Array(a) => a.iter().any(es_contenedor),
        Value::Object(o) => o.values().any(es_contenedor),
        _ => false,
    }
}

/// `true` if the compact form of `v` takes at most `limite` bytes. The
/// writer refuses the first byte past the limit, so a large subtree is
/// not serialized once per level.
fn cabe_compacto(v: &Value, limite: usize) -> bool {
    struct Tope(usize);
    impl std::io::Write for Tope {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.checked_sub(b.len()).ok_or(std::io::ErrorKind::WriteZero)?;
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Tope(limite), v).is_ok()
}

/// One compact row for the MCP text (T-RUST-19FB, T-RUST-19FC;
/// T-RUST-19GB reuses it for the `uses` rows of `mcview_orient`):
/// braces inside string values — a proof line from the source
/// carries them — are `\uXXXX`-escaped, so the row line keeps
/// exactly one structural `{` and a line reader can always tell
/// where a row starts. The parsed JSON value is unchanged.
fn compact_row_line(v: &Value) -> String {
    let raw = compact_json(v);
    let mut out = String::with_capacity(raw.len());
    let mut in_string = false;
    let mut escaped = false;
    for c in raw.chars() {
        if in_string && !escaped && c == '{' {
            out.push_str("\\u007b");
            continue;
        }
        if in_string && !escaped && c == '}' {
            out.push_str("\\u007d");
            continue;
        }
        out.push(c);
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
        }
    }
    out
}

/// One `impact` symbol rendered for the MCP text (T-RUST-19FB,
/// since 0.7.0): the header fields, then `product_files`, then one
/// compact `product` row per line with no indent inside the row;
/// `other_files` already summarized the non-product side in
/// `tool_orient`. Any remaining field (the capped warnings) is one
/// compact line. Entries keep this fixed order regardless of the
/// map order.
fn impact_symbol_text(imp: &Value) -> String {
    let Some(o) = imp.as_object() else {
        return compact_json(imp);
    };
    let files_of = |key: &str| -> Value {
        o.get(key).cloned().unwrap_or_else(|| Value::Array(Vec::new()))
    };
    let mut handled: Vec<&str> = vec![
        "symbol",
        "file",
        "line",
        "end_line",
        "state",
        "product_total",
        "product_files",
        "product",
        "other_total",
        "other_files",
        "other",
    ];
    let mut entries: Vec<String> = Vec::new();
    for key in [
        "symbol",
        "file",
        "line",
        "end_line",
        "state",
        "product_total",
    ] {
        if let Some(v) = o.get(key) {
            entries.push(format!("\"{key}\": {}", compact_json(v)));
        }
    }
    if o.contains_key("product_files") {
        entries.push(format!(
            "\"product_files\": {}",
            compact_json(&files_of("product_files"))
        ));
    }
    let product = o
        .get("product")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if product.is_empty() {
        entries.push("\"product\": []".to_owned());
    } else {
        let rows: Vec<String> = product
            .iter()
            .map(|r| format!("        {}", compact_row_line(r)))
            .collect();
        entries.push(format!("\"product\": [\n{}\n      ]", rows.join(",\n")));
    }
    if let Some(v) = o.get("other_total") {
        entries.push(format!("\"other_total\": {}", compact_json(v)));
    }
    if o.contains_key("other_files") {
        entries.push(format!(
            "\"other_files\": {}",
            compact_json(&files_of("other_files"))
        ));
    }
    for (k, v) in o {
        if !handled.contains(&k.as_str()) {
            entries.push(format!("{}: {}", compact_json(&Value::String(k.clone())), compact_json(v)));
            handled.push(k.as_str());
        }
    }
    format!("    {{\n      {}\n    }}", entries.join(",\n      "))
}

/// The MCP `impact: true` answer as text (T-RUST-19FB, since
/// 0.7.0): still ONE valid JSON document — `json_for_display`
/// first, so repo names and paths get the same visible escaping
/// as everywhere else — but each `product` row on its own line
/// with no indent inside it, instead of the pretty printer's
/// field-per-line. Recognized by the `scope` block `tool_orient`
/// adds to a successful impact answer. (The plain symbol brief
/// gets the same one-row-per-line treatment for its `uses` lists
/// in `orient_text` below, T-RUST-19GB; other tools go through `json_sin_sangria`.)
fn impact_text(payload: &Value) -> Option<String> {
    let displayed = json_for_display(payload.clone());
    let obj = displayed.as_object()?;
    let impacts = obj.get("impact")?.as_array()?;
    if !obj.contains_key("scope") {
        return None;
    }
    let mut entries: Vec<String> = Vec::new();
    for (k, v) in obj {
        if k == "impact" {
            if impacts.is_empty() {
                entries.push("\"impact\": []".to_owned());
            } else {
                let syms: Vec<String> =
                    impacts.iter().map(impact_symbol_text).collect();
                entries.push(format!("\"impact\": [\n{}\n  ]", syms.join(",\n")));
            }
        } else {
            entries.push(format!(
                "{}: {}",
                compact_json(&Value::String(k.clone())),
                compact_json(v)
            ));
        }
    }
    Some(format!("{{\n  {}\n}}", entries.join(",\n  ")))
}

/// A `uses` row like [`compact_row_line`], with one space after each
/// structural colon (T-RUST-19GB): the size cost is one char per field
/// and the pretty printer's `"file": "..."` shape survives in the row,
/// which name-safety checks on the wire look for. Colons inside
/// string values (a proof line carries plenty) are untouched.
fn compact_uses_row(v: &Value) -> String {
    let raw = compact_row_line(v);
    let mut out = String::with_capacity(raw.len() + 8);
    let mut in_string = false;
    let mut escaped = false;
    for c in raw.chars() {
        out.push(c);
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
        } else if c == ':' {
            out.push(' ');
        }
    }
    out
}

/// One `symbol_targets` entry rendered for the MCP text (T-RUST-19GB):
/// header fields compact, then one compact row per line for `uses`,
/// `ambiguous_uses` and `linked` (the same row rendering as
/// `impact_symbol_text`), so a symbol with many uses costs one line
/// per use instead of the pretty printer's seven now that each row
/// also carries `text`/`why`.
fn orient_symbol_text(st: &Value) -> String {
    let Some(o) = st.as_object() else {
        return compact_row_line(st);
    };
    let mut entries: Vec<String> = Vec::new();
    for (k, v) in o {
        match (k.as_str(), v.as_array()) {
            ("uses" | "ambiguous_uses" | "linked" | "import_only", Some(rows)) => {
                if rows.is_empty() {
                    entries.push(format!("\"{k}\": []"));
                } else {
                    let lines: Vec<String> =
                        rows.iter().map(|r| format!("        {}", compact_uses_row(r))).collect();
                    entries.push(format!("\"{k}\": [\n{}\n      ]", lines.join(",\n")));
                }
            }
            // T-RUST-19GY: una entrada por base, compacta en una
            // línea (sus `uses` no se aplanan a filas de `uses`).
            ("reached_via", Some(rows)) => {
                if rows.is_empty() {
                    entries.push("\"reached_via\": []".to_owned());
                } else {
                    let lines: Vec<String> =
                        rows.iter().map(|r| format!("        {}", compact_json(r))).collect();
                    entries.push(format!("\"reached_via\": [\n{}\n      ]", lines.join(",\n")));
                }
            }
            _ => entries.push(format!(
                "{}: {}",
                compact_json(&Value::String(k.clone())),
                compact_json(v)
            )),
        }
    }
    format!("    {{\n      {}\n    }}", entries.join(",\n      "))
}

/// The MCP symbol `--orient` answer as text (T-RUST-19GB): still ONE
/// valid JSON document (`json_for_display` first, as in
/// `impact_text`), with every `uses`/`ambiguous_uses`/`linked` row on
/// its own line and the same fields. Recognized by a non-empty
/// `symbol_targets` block; file and module briefs go
/// through `json_sin_sangria`.
fn orient_text(payload: &Value) -> Option<String> {
    let displayed = json_for_display(payload.clone());
    let obj = displayed.as_object()?;
    let targets = obj.get("symbol_targets")?.as_array()?;
    if targets.is_empty() {
        return None;
    }
    let mut entries: Vec<String> = Vec::new();
    for (k, v) in obj {
        if k == "symbol_targets" {
            let syms: Vec<String> = targets.iter().map(orient_symbol_text).collect();
            entries.push(format!("\"symbol_targets\": [\n{}\n  ]", syms.join(",\n")));
        } else {
            entries.push(format!(
                "{}: {}",
                compact_json(&Value::String(k.clone())),
                compact_json(v)
            ));
        }
    }
    Some(format!("{{\n  {}\n}}", entries.join(",\n  ")))
}

fn text_result(payload: &Value) -> Value {
    obj(vec![(
        "content",
        Value::Array(vec![obj(vec![
            ("type", Value::String("text".to_owned())),
            (
                "text",
                // T-SEG-01: lo que lee el agente por MCP lleva la misma
                // regla que el `--json` de la CLI (ver `json_for_display`).
                // Impact (19FB), symbol orient (19GB) and reach answers
                // have their own row layout; everything else goes
                // through `json_sin_sangria` (19HA), same value.
                Value::String(
                    impact_text(payload).or_else(|| orient_text(payload)).or_else(|| crate::mcp_brief::reach_text(payload)).unwrap_or_else(|| {
                        json_sin_sangria(&json_for_display(payload.clone()))
                    }),
                ),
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
        // T-SEG-04: el aviso de estado sale una vez por proceso, en
        // stderr (el cliente MCP no lo ve mezclado con el protocolo).
        crate::cmd_common::warn_state_link();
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
                    Err(CallErr::Missing(e, next)) => {
                        let payload = obj(vec![
                            ("error", Value::String(e)),
                            ("next", Value::String(next)),
                        ]);
                        obj(vec![
                            ("jsonrpc", Value::String("2.0".to_owned())),
                            ("id", id_v),
                            ("result", text_result(&payload)),
                        ])
                    }
                    Err(CallErr::Fail(first_line)) => {
                        // Texto plano (no JSON): un nombre del repo en el
                        // error no puede abrir su propia línea (T-SEG-01).
                        let text = format!("{}\n", mcview_views::display_message(&first_line));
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
    crate::cmd_common::warn_state_link();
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
        let root = crate::tmp_test::fixture("mcp-newest");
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

    /// T-RUST-19FH: el sello cubre el tsconfig/package.json de arriba de
    /// la raíz (hasta la carpeta del toml) y el de dentro, así que
    /// editar cualquiera reconstruye el proyecto en el MCP.
    #[test]
    fn stamp_cubre_tsconfig_arriba_y_adentro() {
        let proyecto = crate::tmp_test::fixture("mcp-stamp-19fh");
        let raiz_medida = proyecto.join("src");
        std::fs::create_dir_all(&raiz_medida).expect("src");
        for rel in ["tsconfig.json", "package.json", "src/tsconfig.json", "src/a.py"] {
            std::fs::write(proyecto.join(rel), "{}\n").expect("write");
        }
        let cfg = FactsConfig {
            root: raiz_medida.clone(),
            config_dir: Some(proyecto.to_path_buf()),
            ..Default::default()
        };
        let mut excludes = DirExcludes::new();
        let mut stamp = tree_stamp(&cfg.root, &mut excludes);
        stamp_arriba(&mut stamp, &cfg);
        for rel in ["tsconfig.json", "package.json", "src/tsconfig.json"] {
            assert!(
                stamp.contains_key(&proyecto.join(rel)),
                "el sello debe cubrir {rel}: {stamp:?}"
            );
        }
        let arriba = proyecto.join("tsconfig.json");
        let antes = stamp.get(&arriba).cloned();
        std::fs::write(&arriba, "{\"compilerOptions\":{}}\n").expect("rewrite");
        let file = std::fs::File::options().write(true).open(&arriba).expect("open");
        file.set_times(
            std::fs::FileTimes::new()
                .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(9_999)),
        )
        .expect("set mtime");
        let mut despues = tree_stamp(&cfg.root, &mut DirExcludes::new());
        stamp_arriba(&mut despues, &cfg);
        assert_ne!(
            antes,
            despues.get(&arriba).cloned(),
            "editar el tsconfig de arriba debe mover el sello"
        );
        let _ = std::fs::remove_dir_all(&proyecto);
    }

    /// T-RUST-19FP: el sello sigue la regla de la carpeta rescatada: un
    /// archivo de `build` entra al pasar a estar seguido y sale al
    /// dejar de estarlo, sin que su contenido ni su fecha cambien.
    #[test]
    fn tree_stamp_cambia_cuando_build_pasa_a_seguida() {
        fn git_mcp(dir: &Path, args: &[&str]) {
            let st = std::process::Command::new("git")
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .current_dir(dir)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .expect("git");
            assert!(st.success(), "git {args:?}");
        }
        let root = crate::tmp_test::fixture("mcp-stamp-build-19fp");
        std::fs::create_dir_all(root.join("src/build")).expect("carpetas");
        std::fs::write(root.join("src/build/a.py"), "x = 1\n").expect("a.py");
        std::fs::write(root.join("src/build/gen.py"), "y = 2\n").expect("gen.py");
        git_mcp(&root, &["init", "-q", "."]);
        git_mcp(&root, &["add", "src/build/a.py"]);

        let mut excludes = DirExcludes::new();
        excludes.set_root(&root);
        excludes.builtin("build");
        let antes = tree_stamp(&root, &mut excludes);
        assert!(
            antes.contains_key(&root.join("src/build/a.py")),
            "seguido entra al sello: {antes:?}"
        );
        assert!(
            !antes.contains_key(&root.join("src/build/gen.py")),
            "lo no seguido no entra: {antes:?}"
        );

        git_mcp(&root, &["rm", "-q", "--cached", "src/build/a.py"]);
        let mut excludes = DirExcludes::new();
        excludes.set_root(&root);
        excludes.builtin("build");
        let despues = tree_stamp(&root, &mut excludes);
        assert_ne!(antes, despues, "dejar de estar seguida mueve el sello");
        assert!(!despues.contains_key(&root.join("src/build/a.py")));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// T-RUST-19HA: `json_sin_sangria` es el mismo documento que el pretty
    /// printer —mismo valor y mismo orden de claves— para vacíos, anidados
    /// y textos con Unicode, comillas, escapes y saltos de línea.
    #[test]
    fn sin_sangria_iguala_valor_y_orden_19ha() {
        let casos = vec![
            serde_json::json!([]),
            serde_json::json!({}),
            serde_json::json!({"vacia19ha": [], "vacio19ha": {}, "n": null, "b": true}),
            serde_json::json!({"anidada19ha": {"lista19ha": [{"x19ha": 1}, [], {}], "n19ha": null}}),
            serde_json::json!([1, "dos19ha", true, null, {"k19ha": "v19ha"}, []]),
            serde_json::json!({
                "texto19ha": "café \"x\" \\ \n\t\u{1} ñandú19ha",
                "lista19ha": ["salto\nadentro19ha", ""],
            }),
            serde_json::json!({"a19ha": "x".repeat(200), "b19ha": [], "c19ha": {}}),
        ];
        for v in casos {
            let texto = json_sin_sangria(&v);
            let salida: Value = serde_json::from_str(&texto).expect("un solo documento JSON");
            assert_eq!(salida, v, "mismo valor: {texto}");
            // El compacto re-serializado fija valor y orden de claves.
            assert_eq!(
                compact_json(&salida),
                compact_json(&v),
                "mismo orden: {texto}"
            );
            let pretty: Value =
                serde_json::from_str(&serde_json::to_string_pretty(&v).unwrap()).unwrap();
            assert_eq!(
                compact_json(&salida),
                compact_json(&pretty),
                "como pretty: {texto}"
            );
        }
    }

    /// T-RUST-19HA: en una línea hasta 160 compactos (o sin contenedores
    /// adentro); después, un hijo por línea sin sangría ni espacio tras `:`.
    #[test]
    fn sin_sangria_en_linea_hasta_160_y_expandido_despues_19ha() {
        let justo = "a".repeat(146);
        let v160 = serde_json::json!({"a19ha": [justo]});
        assert_eq!(compact_json(&v160).len(), 160);
        assert_eq!(json_sin_sangria(&v160), compact_json(&v160));

        let pasado = "a".repeat(147);
        let v161 = serde_json::json!({"a19ha": [pasado.clone()]});
        assert_eq!(compact_json(&v161).len(), 161);
        // El objeto pasa de 160 y se expande; su único hijo compacta 151
        // y queda en la línea de la clave.
        assert_eq!(
            json_sin_sangria(&v161),
            format!("{{\n\"a19ha\":[\"{pasado}\"]\n}}")
        );

        // Sin otra lista u objeto adentro: una línea aunque pase de 160.
        let plano = serde_json::json!({"k19ha": "b".repeat(200)});
        let texto_plano = json_sin_sangria(&plano);
        assert!(
            !texto_plano.contains('\n'),
            "plano en una línea: {texto_plano}"
        );
        assert_eq!(texto_plano, compact_json(&plano));

        // El objeto contiene una lista y pasa de 160: se expande. La lista
        // no contiene otra lista u objeto: va en una sola línea.
        let relleno = "c".repeat(100);
        let v = serde_json::json!({"a19ha": [relleno.clone(), relleno.clone()], "b19ha": 1});
        let texto = json_sin_sangria(&v);
        assert_eq!(
            texto,
            format!("{{\n\"a19ha\":[\"{relleno}\",\"{relleno}\"],\n\"b19ha\":1\n}}")
        );
        // Una lista que sí contiene objetos y pasa de 160 se expande,
        // un objeto hijo por línea.
        let v_arr = serde_json::json!([{"k19ha": relleno.clone()}, {"k19ha": relleno.clone()}]);
        assert_eq!(
            json_sin_sangria(&v_arr),
            format!("[\n{{\"k19ha\":\"{relleno}\"}},\n{{\"k19ha\":\"{relleno}\"}}\n]")
        );
        assert!(
            texto.lines().all(|l| !l.starts_with(' ')),
            "ninguna línea empieza con espacio: {texto}"
        );
    }

    /// T-RUST-19HA: la medida cortada coincide con serializar, carácter a
    /// carácter (Unicode y escapes incluidos), y corta al pasar de 160.
    #[test]
    fn sin_sangria_mide_sin_serializar_19ha() {
        let casos = vec![
            serde_json::json!([]),
            serde_json::json!({}),
            serde_json::json!({"t19ha": "café \"\\ \n\u{8}\u{c}\u{1f} ñ19ha", "n19ha": 3.5}),
            serde_json::json!([1, -2, true, false, null, {"k19ha": [[]]}]),
        ];
        for v in casos {
            let n = compact_json(&v).len();
            assert!(cabe_compacto(&v, n), "exact size fits: {v}");
            assert!(!cabe_compacto(&v, n - 1), "one byte less does not: {v}");
        }
        let grande = serde_json::json!({"a19ha": ["x".repeat(500), "y".repeat(500)]});
        assert!(!cabe_compacto(&grande, 160));
    }
}
