//! `mcview` — thin CLI over `mcview-graph` + `mcview-views`.
//!
//! T-RUST-07, recorte del PO (M-179, opción B): solo el subconjunto calculable.
//! Modos: resumen/censo, `--map`, `--sequence` (sin weave:
//! `--to` da el literal y `▸` no resuelve), `--blueprint`, `--seams` y
//! `--orient`. Más `--json` transversal y los modificadores `--depth`,
//! `--all`, `--runtime`, `--mermaid` (secuencia). Además `--mcp` (T-RUST-08):
//! el servidor MCP por stdio de `src/mcp.rs`, con la misma paridad de
//! protocolo que `mcp_server.py` medida por `tests/mcp_parity.py`.
//!
//! T-RUST-07B completa el recorte: REDUNDANCY/twins (con las huellas de
//! T-RUST-02B), `--exists`, y `--flow`/`--mermaid` de mapa/`--html` sobre
//! `--orient` (con T-RUST-05C/06B en main).
//!
//! Reglas de la biblioteca (M-171): la lógica vive en los crates; aquí solo
//! parseo de flags, discovery, E/S y los `print_rows` de presentación que el
//! propio epic asignó a este ticket (el encabezado de `views::orient` dice
//! "minus print_rows (CLI presentation, T-RUST-07)"). Sin estado global,
//! sin rutas propias del CLI dentro de los crates, sin Python en el camino.
//! Determinismo: todo mapa que cruza a salidas es `BTreeMap` o vectores
//! ordenados; ningún `HashMap` se itera en un resultado.

mod mcp;

use mcview_extract::{extract_for_language, extract_for_path};
use mcview_facts::{discover, Config as FactsConfig, FileFacts};
use mcview_graph::{build as build_graph, Graph as ResolvedGraph};
use mcview_views::config::ProjectConfig;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

const ORDEN: [&str; 5] = [
    "ALIVE_PRODUCT",
    "ALIVE_PRODUCT_WEAK",
    "ALIVE_NOT_PRODUCT",
    "ALIVE_BY_NESTING",
    "DEAD_CANDIDATE",
];

const GLOSA: [(&str, &str); 5] = [
    (
        "ALIVE_PRODUCT",
        "reachable from a real root, by an unambiguous name",
    ),
    (
        "ALIVE_PRODUCT_WEAK",
        "reachable ONLY via an ambiguous name (homonyms)",
    ),
    (
        "ALIVE_NOT_PRODUCT",
        "reachable, but never from a product root",
    ),
    (
        "ALIVE_BY_NESTING",
        "alive only through nesting (its own, or its only caller's)",
    ),
    (
        "DEAD_CANDIDATE",
        "unreachable from every root — a hypothesis, NOT a deletion order",
    ),
];

fn glosa(status: &str) -> &str {
    GLOSA
        .iter()
        .find(|(k, _)| *k == status)
        .map(|(_, g)| *g)
        .unwrap_or("")
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round_ties_even() / 100.0
}

// --------------------------------------------------------------------- args

#[derive(Debug, Default)]
struct Args {
    config: Option<String>,
    project: Option<String>,
    json: bool,
    map: bool,
    orient: Option<String>,
    no_twins: bool,
    sequence: Option<String>,
    depth: i64,
    to: Option<String>,
    todas: bool,
    runtime: bool,
    mermaid: Option<String>,
    blueprint: bool,
    seams: bool,
    no_duplicates: bool,
    mcp: bool,
    exists: Option<String>,
    flow: bool,
    html: bool,
}

const USAGE: &str = "usage: mcview [--config PATH] [--project NAME] [--json] [--map] [--orient TARGET [--flow [--html|--mermaid [sequence|map]]]] [--sequence TARGET [--depth N] [--all] [--mermaid [sequence|map]] [--to TARGET]] [--blueprint] [--seams] [--runtime] [--exists FILE]";

fn usage_error(msg: &str) -> ! {
    eprintln!("mcview: {msg}");
    eprintln!("{USAGE}");
    std::process::exit(2);
}

fn parse_args() -> Args {
    let mut a = Args {
        depth: 4,
        ..Args::default()
    };
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < raw.len() {
        let flag = raw[i].as_str();
        let mut next_value = |name: &str| -> String {
            i += 1;
            if i >= raw.len() {
                usage_error(&format!("{name} needs a value"));
            }
            raw[i].clone()
        };
        match flag {
            "--config" => a.config = Some(next_value("--config")),
            "--project" => a.project = Some(next_value("--project")),
            "--json" => a.json = true,
            "--map" => a.map = true,
            "--orient" => a.orient = Some(next_value("--orient")),
            "--no-twins" => a.no_twins = true,
            "--sequence" => a.sequence = Some(next_value("--sequence")),
            "--depth" => {
                let v = next_value("--depth");
                a.depth = v
                    .parse::<i64>()
                    .unwrap_or_else(|_| usage_error("--depth needs an integer"));
            }
            "--to" => a.to = Some(next_value("--to")),
            "--all" => a.todas = true,
            "--runtime" => a.runtime = true,
            "--mermaid" => {
                if i + 1 < raw.len() && (raw[i + 1] == "sequence" || raw[i + 1] == "map") {
                    i += 1;
                    a.mermaid = Some(raw[i].clone());
                } else if i + 1 < raw.len() && !raw[i + 1].starts_with("--") {
                    usage_error("--mermaid must be one of: sequence, map");
                } else {
                    a.mermaid = Some("sequence".to_owned());
                }
            }
            "--blueprint" => a.blueprint = true,
            "--seams" => a.seams = true,
            "--mcp" => a.mcp = true,
            "--no-duplicates" => a.no_duplicates = true,
            "--exists" => a.exists = Some(next_value("--exists")),
            "--flow" => a.flow = true,
            "--html" => a.html = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            other => usage_error(&format!("unrecognized arguments: {other}")),
        }
        i += 1;
    }
    a
}

// -------------------------------------------------------------- config I/O

/// Resuelve el `.toml` igual que `extraction/config.py:discover` + el
/// despacho de `mcview.py`: `--config` manda; si no, se descubre caminando
/// hacia arriba. Mensajes y código de salida idénticos a Python.
fn resolve_config(args: &Args) -> String {
    if let Some(c) = &args.config {
        return c.clone();
    }
    discover(args.project.as_deref(), None)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn config_missing(which: &str) -> ! {
    let cwd = std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| ".".to_owned());
    eprintln!(
        "could not find {which} walking up from {cwd}.\n\
         Declaring the roots is mandatory: write a {which} at the project \
         root, or pass --config <path>."
    );
    std::process::exit(1);
}

// ------------------------------------------------------------------ extract

/// Extensiones leídas por lenguaje, espejo de `core.Project._files` (solo
/// `.py`), `ts.TSProject._files` (EXTENSIONS menos `.d.ts`) y el registro
/// de `mcview-extract` para el resto.
fn wanted(rel: &str, language: &str) -> bool {
    match language {
        "python" => rel.ends_with(".py"),
        "typescript" => {
            (rel.ends_with(".ts")
                || rel.ends_with(".tsx")
                || rel.ends_with(".mts")
                || rel.ends_with(".cts"))
                && !rel.ends_with(".d.ts")
        }
        _ => extract_for_path(rel, "").is_some(),
    }
}

fn collect_facts(root: &Path, cfg: &FactsConfig) -> BTreeMap<String, FileFacts> {
    let excluded: Vec<regex::Regex> = cfg
        .excluded_patterns
        .iter()
        .map(|p| regex::Regex::new(p).expect("invalid exclude pattern in mcview.toml"))
        .collect();
    let mut out: BTreeMap<String, FileFacts> = BTreeMap::new();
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
                if !cfg.ignored_dirs.contains(&name) {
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
            let src = match std::fs::read_to_string(&path) {
                Ok(s) => s,
                Err(_) => continue,
            };
            if let Some(facts) = extract_for_path(&rel, &src) {
                // Como `core._build` + el `by_file[rel]` de `_resolve`: todo
                // archivo que parsea existe en `by_file`, aunque no aporte
                // símbolos (p. ej. `scripts/*.py`, 0 símbolos). Lo que NO
                // parsea no entra (`facts is None: continue`).
                // Matiz declarado: el extract Rust mapea "no parsea" a
                // hechos vacíos sin señal, así que un archivo inválido
                // contaría aquí y Python lo excluiría; en este repo no hay
                // ninguno y el comparador lo cubre.
                out.insert(rel, facts);
            }
        }
    }
    out
}

// ------------------------------------------------------- graph -> views glue

/// `ProjectConfig` (lo que leen las vistas) desde el `Config` de hechos.
/// Solo cableado: las reglas (`module_of`, `is_product_dir`, ...) viven en
/// los crates, no aquí.
fn to_project_config(cfg: &FactsConfig) -> ProjectConfig {
    let string_values = |value: &toml::Value| -> BTreeMap<String, String> {
        match value {
            toml::Value::Table(t) => t
                .iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                .collect(),
            _ => BTreeMap::new(),
        }
    };
    let string_lists = |value: &toml::Value| -> BTreeMap<String, Vec<String>> {
        match value {
            toml::Value::Table(t) => t
                .iter()
                .map(|(k, v)| {
                    let items = match v {
                        toml::Value::Array(items) => items
                            .iter()
                            .filter_map(|i| i.as_str().map(str::to_owned))
                            .collect(),
                        toml::Value::String(s) => vec![s.clone()],
                        _ => Vec::new(),
                    };
                    (k.clone(), items)
                })
                .collect(),
            _ => BTreeMap::new(),
        }
    };
    ProjectConfig {
        name: cfg.name.clone(),
        root_dirs: cfg.root_dirs.clone(),
        product_dirs: cfg.product_dirs.clone(),
        modules: cfg.modules.clone(),
        areas: cfg.areas.clone(),
        surfaces: cfg.surfaces.clone(),
        crosscutting_modules: cfg.crosscutting_modules.clone(),
        observability: cfg.observability.clone(),
        transport: cfg.transport.clone(),
        dispatch: string_values(&cfg.dispatch),
        seams: string_lists(&cfg.seams),
    }
}

/// El grafo resuelto (`mcview-graph`, espejo de `core.Project`) al grafo
/// exportado que consumen las vistas (`views::graph`, espejo del JSON del
/// oráculo). Conversión ordenada (BTreeMap/vectores ordenados): el mismo
/// árbol da la misma salida.
fn to_views_graph(g: &ResolvedGraph) -> mcview_views::graph::Graph {
    use mcview_views::graph::{Symbol, Weight};
    let mut symbols: Vec<Symbol> = g
        .symbols
        .values()
        .map(|s| Symbol {
            id: s.id(),
            name: s.name.clone(),
            kind: s.kind.clone(),
            file: s.file.clone(),
            line: s.line as u32,
            end: s.end as u32,
        })
        .collect();
    symbols.sort_by(|a, b| a.id.cmp(&b.id));
    let set_to_sorted = |set: &BTreeSet<String>| -> Vec<String> {
        set.iter().cloned().collect()
    };
    mcview_views::graph::Graph {
        symbols,
        edges: g
            .edges
            .iter()
            .map(|(k, v)| (k.clone(), set_to_sorted(v)))
            .collect(),
        strong_edges: g
            .strong_edges
            .iter()
            .map(|(k, v)| (k.clone(), set_to_sorted(v)))
            .collect(),
        weights: g
            .weights
            .iter()
            .map(|((o, t), w)| Weight {
                origin: o.clone(),
                target: t.clone(),
                weight: *w,
            })
            .collect(),
        call_order: g
            .call_order
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    v.iter().map(|(l, s)| (*l as u32, s.clone())).collect(),
                )
            })
            .collect(),
        branches: g.branches.clone(),
        module_refs: g
            .module_refs
            .iter()
            .map(|(k, v)| (k.clone(), set_to_sorted(v)))
            .collect(),
        strong_module_refs: g
            .strong_module_refs
            .iter()
            .map(|(k, v)| (k.clone(), set_to_sorted(v)))
            .collect(),
        roots: set_to_sorted(&g.roots),
        product_roots: set_to_sorted(&g.product_roots),
        reasons: g.reasons.clone(),
        roots_by_reason: g
            .roots_by_reason
            .iter()
            .map(|(k, v)| (k.clone(), set_to_sorted(v)))
            .collect(),
        levels: g
            .levels()
            .into_iter()
            .map(|(k, v)| (k, set_to_sorted(&v)))
            .collect(),
        pagerank: Vec::new(),
    }
}

// ------------------------------------------------------------- duplicates

/// Aplica el mínimo de statements de Python (`_fingerprint(body, min)`):
/// el extract transporta la huella sin filtrar y el conteo se lee de la
/// propia huella (`statement_count`). Con mínimo ≤ 0 una función python
/// sin cuerpo rinde `"Module([])"`, como el oráculo.
fn fingerprinted(skeleton: Option<String>, min: usize, python_row: bool) -> Option<String> {
    match skeleton {
        Some(s) if !s.is_empty() && mcview_views::statement_count(&s) >= min => Some(s),
        _ if min == 0 && python_row => Some("Module([])".to_owned()),
        _ => None,
    }
}

/// Orden de archivos de `os.walk` (orden del directorio, sin ordenar):
/// el orden en que Python inserta los símbolos y, por tanto, el orden de
/// primera aparición que desempata grupos y pares en `analyze`. Mismo
/// recorrido que `build_index`.
fn walk_order(root: &Path, cfg: &FactsConfig) -> BTreeMap<String, usize> {
    fn rec(dir: &Path, root: &Path, cfg: &FactsConfig, out: &mut Vec<String>) {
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
                if !cfg.ignored_dirs.contains(&name) {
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

/// `views/duplicates.py:analyze` sobre los hechos: espejo del cableado de
/// `core.Project.skeleton/blocks` (funciones no excluidas, bloques
/// anidados del mismo símbolo). El análisis en sí vive en `mcview-views`.
fn duplicates_report(
    facts_by_file: &BTreeMap<String, FileFacts>,
    cfg: &FactsConfig,
) -> mcview_views::duplicates::DuplicatesReport {
    use mcview_views::duplicates::{SkeletonBlock, SkeletonEntry};
    let min_fn = cfg.min_statements.max(0) as usize;
    let min_blk = cfg.min_statements_block.max(0) as usize;
    let python_row = cfg.language == "python";
    let order = walk_order(&cfg.root, cfg);
    let mut ordered: Vec<(&String, &FileFacts)> = facts_by_file.iter().collect();
    ordered.sort_by(|a, b| {
        let pa = order.get(a.0).copied().unwrap_or(usize::MAX);
        let pb = order.get(b.0).copied().unwrap_or(usize::MAX);
        pa.cmp(&pb).then_with(|| a.0.cmp(b.0))
    });
    let mut entries: Vec<SkeletonEntry> = Vec::new();
    for (rel, facts) in ordered {
        if cfg.excluded_from_duplicates(rel) {
            continue;
        }
        for sym in &facts.symbols {
            if sym.kind != "function" {
                continue;
            }
            let raw = facts
                .skeletons
                .iter()
                .find(|e| e.line == sym.line && e.name == sym.name)
                .and_then(|e| e.skeleton.clone());
            let blocks: Vec<SkeletonBlock> = facts
                .blocks
                .iter()
                .filter(|b| b.line == sym.line && b.name == sym.name)
                .filter(|b| {
                    !b.skeleton.is_empty()
                        && mcview_views::statement_count(&b.skeleton) >= min_blk
                })
                .map(|b| SkeletonBlock {
                    line: b.start,
                    label: b.label.clone(),
                    skeleton: b.skeleton.clone(),
                })
                .collect();
            entries.push(SkeletonEntry {
                name: sym.name.clone(),
                file: rel.clone(),
                line: sym.line,
                kind: sym.kind.clone(),
                skeleton: fingerprinted(raw, min_fn, python_row),
                blocks,
            });
        }
    }
    mcview_views::duplicates::analyze(&entries, cfg.jaccard_threshold, true)
}

/// `DuplicatesReport` a la forma que `orient` consume (sin fingerprint ni
/// tokens: `_duplicates_of_target` no los lee).
fn orient_duplicates(
    r: &mcview_views::duplicates::DuplicatesReport,
) -> mcview_views::orient::Duplicates {
    use mcview_views::orient::{DupSymbol, DupType12, DupType3, Duplicates};
    let conv = |s: &mcview_views::duplicates::DupSymbol| DupSymbol {
        name: s.name.clone(),
        file: s.file.clone(),
        line: s.line,
    };
    Duplicates {
        type12: r
            .type12
            .iter()
            .map(|g| DupType12 {
                symbols: g.symbols.iter().map(conv).collect(),
            })
            .collect(),
        type3: r
            .type3
            .iter()
            .map(|p| DupType3 {
                a: conv(&p.a),
                b: conv(&p.b),
                jaccard: p.jaccard,
            })
            .collect(),
    }
}

/// `[services]` en orden de declaración (el orden del `.toml`, como el
/// dict de Python; `services::reach` lo preserva).
fn services_declared(cfg: &FactsConfig) -> Vec<(String, String)> {
    match &cfg.services {
        toml::Value::Table(t) => t
            .iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
            .collect(),
        _ => Vec::new(),
    }
}

// ------------------------------------------------------------------ runtime

/// Censo de ejecución (`graph/runtime.py:observed` + `summary`). Sin
/// `.mcview/*liveness*.jsonl` ni `.salud/*liveness*.jsonl` vuelve vacío,
/// igual que Python.
fn read_runtime(
    root: &Path,
    symbols: &BTreeMap<String, mcview_graph::Symbol>,
) -> BTreeMap<String, i64> {
    let mut rows: BTreeMap<String, BTreeMap<String, (i64, i64)>> = BTreeMap::new();
    for dir in ["mcview", "salud"] {
        let dir_path = root.join(dir);
        let entries = match std::fs::read_dir(&dir_path) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        files.sort();
        for path in files {
            let fname = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !fname.contains("liveness") || !fname.ends_with(".jsonl") {
                continue;
            }
            let text = match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(_) => continue,
            };
            for line in text.lines() {
                let v: serde_json::Value = match serde_json::from_str(line) {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                let f = v.get("f").and_then(|x| x.as_str()).unwrap_or("");
                let q = v.get("q").and_then(|x| x.as_str()).unwrap_or("");
                if f.is_empty() || q.is_empty() {
                    continue;
                }
                let name = q.rsplit('.').next().unwrap_or(q).to_owned();
                let l = v.get("l").and_then(|x| x.as_i64()).unwrap_or(0);
                let t = v.get("t").and_then(|x| x.as_i64()).unwrap_or(0);
                let entry = rows
                    .entry(f.to_owned())
                    .or_default()
                    .entry(name)
                    .or_insert((l, t));
                if t < entry.1 {
                    *entry = (l, t);
                }
            }
        }
    }
    if rows.is_empty() {
        return BTreeMap::new();
    }
    let known: BTreeSet<&str> = symbols.values().map(|s| s.file.as_str()).collect();
    let mut by_suffix: BTreeMap<String, String> = BTreeMap::new();
    for f in rows.keys() {
        let parts: Vec<&str> = f.trim_matches('/').split('/').collect();
        for i in 0..parts.len() {
            let cand = parts[i..].join("/");
            if known.contains(cand.as_str()) {
                by_suffix.insert(f.clone(), cand);
                break;
            }
        }
    }
    let mut out: BTreeMap<String, i64> = BTreeMap::new();
    for (f, names) in &rows {
        let rel = match by_suffix.get(f) {
            Some(r) => r,
            None => continue,
        };
        for (sid, s) in symbols {
            if &s.file != rel {
                continue;
            }
            if let Some((line, t)) = names.get(&s.name) {
                if (line - s.line).abs() <= 3 {
                    out.insert(sid.clone(), *t);
                }
            }
        }
    }
    out
}

// ------------------------------------------------------------------ outputs

#[allow(clippy::too_many_arguments)]
fn print_summary(
    name: &str,
    symbols: usize,
    files: usize,
    elapsed: f64,
    reasons: &BTreeMap<String, i64>,
    levels: &BTreeMap<String, BTreeSet<String>>,
    proven: &BTreeSet<String>,
    window: i64,
    json: bool,
    dup: Option<&mcview_views::duplicates::DuplicatesReport>,
    min_statements: i64,
    min_statements_block: i64,
) {
    if json {
        let mut levels_obj = serde_json::Map::new();
        for k in ORDEN {
            let ids = levels.get(k);
            let n = ids.map(|s| s.len()).unwrap_or(0);
            let pr = ids
                .map(|s| s.intersection(proven).count())
                .unwrap_or(0);
            levels_obj.insert(
                k.to_owned(),
                serde_json::json!({"n": n, "runtime_proven": pr}),
            );
        }
        let out = serde_json::json!({
            "project": name,
            "symbols": symbols,
            "seconds": round2(elapsed),
            "roots": reasons,
            "runtime_window_min": window / 60,
            "levels": levels_obj,
            "duplicates": match dup {
                Some(r) => serde_json::json!({
                    "type12_grupos": r.type12.len(),
                    "type3_pares": r.type3.len(),
                }),
                None => serde_json::Value::Null,
            },
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return;
    }
    println!("\n{}", "=" .repeat(66));
    println!("  MCVIEW — {name}");
    println!("{}", "=" .repeat(66));
    println!("  {symbols} symbols · {files} files · {elapsed:.1}s");
    println!("\n  DECLARED ROOTS");
    let mut ordered: Vec<(&String, &i64)> = reasons.iter().collect();
    ordered.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    for (k, v) in ordered {
        println!("    {k:24} {v}");
    }
    if reasons.is_empty() {
        println!("    none — check [roots] in the .toml; with no roots everything looks dead");
    }
    println!("\n  LIVENESS LEVELS");
    for k in ORDEN {
        let n = levels.get(k).map(|s| s.len()).unwrap_or(0);
        let pr = levels
            .get(k)
            .map(|s| s.intersection(proven).count())
            .unwrap_or(0);
        let extra = if pr > 0 {
            format!("   ({pr} proven at runtime)")
        } else {
            String::new()
        };
        println!("    {k:20} {n:5}{extra}");
        println!("    {:20}       {}", "", glosa(k));
    }
    if window > 0 {
        let n = proven.len();
        println!("\n  RUNTIME: {n} symbols executed (window {} min)", window / 60);
        let dead = levels.get("DEAD_CANDIDATE");
        if let Some(d) = dead {
            let contra: Vec<&String> = d.intersection(proven).collect();
            if !contra.is_empty() {
                println!(
                    "    ⚠ {} DEAD_CANDIDATE symbols EXECUTED — the static analysis was wrong, check the roots:",
                    contra.len()
                );
                let mut sorted = contra;
                sorted.sort();
                for sid in sorted.into_iter().take(5) {
                    println!("        {sid}");
                }
            }
        }
    } else {
        println!("\n  RUNTIME: no census — the candidates are NOT deletable yet");
    }
    if let Some(dup) = dup {
        println!(
            "\n  REDUNDANCY ({} fingerprints: functions with ≥{} statements + {} nested \
             blocks with ≥{})",
            dup.analizadas, min_statements, dup.blocks, min_statements_block
        );
        println!("    Type-1/2 (identical skeleton): {} groups", dup.type12.len());
        for g in dup.type12.iter().take(6) {
            let mut names: Vec<&str> = g.symbols.iter().map(|s| s.name.as_str()).collect();
            names.sort();
            names.dedup();
            let joined = names.join(", ");
            let shown: String = joined.chars().take(60).collect();
            println!("      ×{}  {shown}", g.symbols.len());
            for s in g.symbols.iter().take(3) {
                println!("            {}", s.loc());
            }
        }
        println!("    Type-3 (similar shape): {} pairs", dup.type3.len());
        for p in dup.type3.iter().take(6) {
            println!(
                "      {:.2}  ~{} tok  {} ~ {}",
                p.jaccard, p.tokens, p.a.name, p.b.name
            );
            println!("            {}", p.a.loc());
            println!("            {}", p.b.loc());
        }
    }
    println!("\n  Detail: --status <STATUS> [--limit N] [--json]\n");
}

fn print_map(
    name: &str,
    rows: &[mcview_views::heatmap::FileMass],
    conc: &mcview_views::heatmap::Concentration,
    has_modules: bool,
    json: bool,
) {
    if json {
        let files: Vec<serde_json::Value> = rows
            .iter()
            .map(|f| {
                serde_json::json!({
                    "file": f.file,
                    "pct": f.pct,
                    "symbols": f.symbols,
                    "frios": f.frios,
                })
            })
            .collect();
        let out = serde_json::json!({
            "project": name,
            "concentration": {
                "archivos_50pct": conc.archivos_50pct,
                "archivos_80pct": conc.archivos_80pct,
                "total": conc.total,
            },
            "files": files,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return;
    }
    if !has_modules {
        println!("\n  \u{26a0} no [modules] in the .toml: grouping by DIRECTORY. Every row below");
        println!("    is a folder, so this measures proximity, not lines of work. Declaring");
        println!("    them by responsibility is what makes this table mean something.");
    }
    println!("\n  HEAT MAP — {name}");
    println!("  expected usage mass, derived from structure (without executing anything)");
    let c50 = conc
        .archivos_50pct
        .map(|n| n.to_string())
        .unwrap_or_else(|| "None".to_owned());
    let c80 = conc
        .archivos_80pct
        .map(|n| n.to_string())
        .unwrap_or_else(|| "None".to_owned());
    println!("\n  {c50} files concentrate 50% of usage · {c80} hold 80%   (of {})\n", conc.total);
    let ancho = 42usize;
    let top = rows.first().map(|f| f.pct).unwrap_or(1.0).max(1e-9);
    for f in rows.iter().take(30) {
        let n = std::cmp::max(1, (f.pct / top * ancho as f64) as usize);
        let barra = "█".repeat(n);
        println!("  {:5.2}% {barra:<ancho$} {}", f.pct, f.file);
    }
    let cold = rows.iter().filter(|f| f.pct < 0.01).count();
    println!("\n  {cold} product files with mass < 0.01% — cold periphery.");
    println!("  They are not DEAD_CANDIDATE: they are referenced, but the system");
    println!("  barely goes through them. It is where entropy piles up unsignalled.\n");
}

/// `views/orient.py:print_rows` en el CLI (presentación, T-RUST-07). La
/// composición (`orient`) vive en `mcview-views`; aquí solo el formato.
fn print_orient(r: &mcview_views::orient::OrientBrief) {
    println!("\n  ORIENTATION — {}   ({})", r.target, r.kind);
    if let Some(seam) = &r.seam {
        if !seam.is_empty() {
            println!("  not a symbol: a RESOURCE. Who touches it:");
            for c in seam {
                println!("    {}/{}  ×{}", c.side, c.kind, c.where_.len());
                for d in c.where_.iter().take(6) {
                    println!("        {d}");
                }
                if c.where_.len() > 6 {
                    println!("        … and {} more", c.where_.len() - 6);
                }
            }
        }
    }
    println!(
        "  {} files · {} symbols · {:.2}% of the project's mass\n",
        r.files.len(),
        r.symbols,
        r.mass_pct
    );
    let mut note = String::new();
    if r.cohesion < mcview_views::orient::COHESION_MINIMA {
        note = if r.transversal_declarado {
            "  ← crosscutting, already declared as such".to_owned()
        } else {
            "  ← below 0.15: not a unit, this is crosscutting infrastructure".to_owned()
        };
    }
    println!("  cohesion {:.2}{note}", r.cohesion);
    println!("  (complete graph; --hierarchy measures it without hubs — not interchangeable)\n");
    println!("  ── TEMPERATURE ────────────────────────────────────────────");
    let mut temp: Vec<(&str, usize)> = Vec::new();
    for k in ORDEN {
        if let Some(n) = r.temperatura.get(k) {
            temp.push((k, *n));
        }
    }
    // Estable sobre ORDEN, igual que Python sobre el orden de `levels`.
    temp.sort_by(|a, b| b.1.cmp(&a.1));
    for (status, n) in temp {
        if n > 0 {
            println!("    {status:22} {n:4}");
        }
    }
    println!(
        "    {:22} {:4}   referenced, but the system does not go through them",
        "cold (mass ~0)",
        r.frios
    );
    if !r.calientes.is_empty() {
        println!("\n  ── WHERE IT GOES, INSIDE ──────────────────────────────────");
        for c in &r.calientes {
            println!("    {:6.2}%  {:32} {}", c.mass_pct, c.symbol, c.loc);
        }
    }
    for (etq, key) in [("WHO USES IT", &r.incoming), ("WHAT IT DEPENDS ON", &r.outgoing)] {
        if key.is_empty() {
            continue;
        }
        let (total, ambiguous) = if etq == "WHO USES IT" {
            (r.incoming_total, r.incoming_ambiguous)
        } else {
            (r.outgoing_total, r.outgoing_ambiguous)
        };
        println!("\n  ── {etq} ── ordered by the mass of the other side ({} of {total}) ──", key.len());
        for f in key {
            println!("    {:6.2}%  {:52} {:6.1} refs", f.mass_pct, f.file, f.refs);
        }
        if ambiguous > 0 {
            println!(
                "    (+{ambiguous} files linked ONLY by an ambiguous name — weak evidence, not listed)"
            );
        }
    }
    if !r.duplicates.is_empty() {
        println!("\n  ── ALREADY EXISTS ─────────────────────────────────────────");
        for d in &r.duplicates {
            println!(
                "    {:9} ({:.2})  ×{}  {}",
                d.kind,
                d.jaccard,
                d.where_.len(),
                d.what
            );
            for w in &d.where_ {
                println!("                          {w}");
            }
        }
    }
    println!();
}

/// Servicios adjuntos al flow (`mcview.py`): (por servicio, compartidos,
/// files_total) — solo cuando hay `[services]` declarado con alcance.
type FlowServices = (Vec<(String, usize)>, usize, usize);

/// `views/flow.py:print_rows` en el CLI (presentación, T-RUST-07B). La
/// composición (`flow::trace`) vive en `mcview-views`; aquí solo el formato.
fn print_flow_rows(
    outcome: &mcview_views::flow::FlowOutcome,
    target: &str,
    usan: &[mcview_views::flow::NeighborModule],
    depende: &[mcview_views::flow::NeighborModule],
    serv: Option<&FlowServices>,
) {
    use mcview_views::flow::FlowOutcome;
    let r = match outcome {
        FlowOutcome::Error(e) => {
            println!("\n  ── FLOW ── {e}");
            println!();
            return;
        }
        FlowOutcome::Traced(r) => r,
    };
    if let Some((list, compartidos, files_total)) = serv {
        if !list.is_empty() {
            let tot = if *files_total > 0 {
                *files_total
            } else {
                list.iter().map(|(_, n)| *n).max().unwrap_or(0)
            };
            println!("\n  ── WHICH PROCESSES IT RUNS IN ── of the target's {tot} files ──");
            let mut rows: Vec<&(String, usize)> = list.iter().collect();
            rows.sort_by(|a, b| b.1.cmp(&a.1));
            for (s, n) in rows {
                println!("    {s:12} {n:4}/{tot}");
            }
            if list.len() > 1 {
                println!(
                    "    ⚠ {compartidos}/{tot} run in MORE THAN ONE: touching them \
                     forces restarting every process that reaches them"
                );
            }
        }
    }
    if !usan.is_empty() || !depende.is_empty() {
        println!("\n  ── ON THE MAP ── lines of work around it (no tests, no scripts) ──");
        for m in usan.iter().take(5) {
            println!("    {:28} ──{:6.0} refs──▶  ({target})", m.module, m.refs);
        }
        for m in depende.iter().take(5) {
            println!(
                "    {:28} ──{:6.0} refs──▶  {}",
                format!("({target})"),
                m.refs,
                m.module
            );
        }
    }
    println!(
        "\n  ── HOW YOU GET IN ── {} declared entries of {} symbols on the boundary \
         · {} roots ──",
        r.puertas_declaradas, r.gates_total, r.raices_que_llegan
    );
    for p in &r.gates {
        let mark = if p.declarada { "▶" } else { " " };
        println!("   {mark} {:5.2}%  {:32} {}", p.mass_pct, p.name, p.loc);
    }
    println!("     ▶ = a declared entry point (tool, route, handler). The rest is boundary:");
    println!("       they are called from outside, but that is not how you get in.");
    if !r.steps.is_empty() {
        println!("\n  ── WHERE IT GOES ── nodes ON the path ──");
        for p in &r.steps {
            println!("    {:5.0}%  {:34} {}", 100.0 * p.fraccion, p.name, p.loc);
        }
    }
    if !r.guards.is_empty() {
        println!("\n  ── WHAT IT CROSSES FIRST ── what the path CALLS without being on it ──");
        for p in &r.guards {
            println!("    {:5.0}%  {:34} {}", 100.0 * p.fraccion, p.name, p.loc);
        }
    }
    if !r.ramifica.is_empty() {
        println!("\n  ── WHERE IT DECIDES ── reading these first explains the subsystem ──");
        for p in &r.ramifica {
            println!("    {:3} outputs  {:32} {}", p.outputs, p.name, p.loc);
        }
    }
    if !r.targets.is_empty() {
        println!("\n  ── WHERE IT REACHES ── {} symbols reached ──", r.alcanzados);
        for d in &r.targets {
            let end = if d.terminales > 0 {
                format!(" · {} end there", d.terminales)
            } else {
                String::new()
            };
            println!("    {:6.2}%  {:48} {:3} sym{end}", d.mass_pct, d.file, d.n);
        }
    }
    if !r.camino_ejemplo.is_empty() {
        println!("\n  ── ONE CONCRETE PATH ── the longest, to verify by reading ──");
        println!("    {}", r.camino_ejemplo.join(" → "));
    }
    println!();
}

/// El dict `flow` de `mcview.py` como JSON: claves del trace, luego
/// `usan`/`depende`/`target` y, si hay servicios, `services`/
/// `compartidos`/`files_total` (en ese orden de inserción, como Python).
/// `crossings` sale: solo existe con `--cross`, fuera de este recorte.
fn flow_json(
    outcome: &mcview_views::flow::FlowOutcome,
    target: &str,
    usan: &[mcview_views::flow::NeighborModule],
    depende: &[mcview_views::flow::NeighborModule],
    serv: Option<&FlowServices>,
) -> serde_json::Value {
    use mcview_views::flow::FlowOutcome;
    let mut obj = serde_json::Map::new();
    match outcome {
        FlowOutcome::Error(e) => {
            obj.insert("error".to_owned(), serde_json::json!(e));
        }
        FlowOutcome::Traced(r) => {
            let v = serde_json::to_value(r.as_ref()).unwrap();
            if let serde_json::Value::Object(m) = v {
                for (k, val) in m {
                    if k != "crossings" {
                        obj.insert(k, val);
                    }
                }
            }
        }
    }
    obj.insert("usan".to_owned(), serde_json::to_value(usan).unwrap());
    obj.insert("depende".to_owned(), serde_json::to_value(depende).unwrap());
    obj.insert("target".to_owned(), serde_json::json!(target));
    if let Some((list, compartidos, files_total)) = serv {
        let mut services = serde_json::Map::new();
        for (s, n) in list {
            services.insert(s.clone(), serde_json::json!(n));
        }
        obj.insert("services".to_owned(), serde_json::Value::Object(services));
        obj.insert("compartidos".to_owned(), serde_json::json!(compartidos));
        obj.insert("files_total".to_owned(), serde_json::json!(files_total));
    }
    serde_json::Value::Object(obj)
}

fn print_orient_error(error: &str, modules: &[String], coincidencias: &[String]) {
    println!("\n  {error}");
    if !coincidencias.is_empty() {
        println!("  ambiguous between: {}", coincidencias.join(", "));
    } else if !modules.is_empty() {
        println!("  declared modules: {}", modules.join(", "));
    }
    println!();
}

// -------------------------------------------------------------------- exists

/// `str(float)` de Python para los jaccards de `--exists`: `1.0` no `1`.
fn py_float(v: f64) -> String {
    let s = format!("{v}");
    if s.contains('.') || s.contains('e') || s.contains("inf") || s.contains("NaN") {
        s
    } else {
        format!("{s}.0")
    }
}

/// Entradas del índice para un archivo (`graph/index.py:_analyze_source`):
/// funciones y clases en orden de hechos (walk BFS, como `ast.walk`), con
/// la huella solo si alcanza el mínimo duro del índice (4 statements).
fn index_entries(
    facts: &FileFacts,
    rel: &str,
) -> Vec<mcview_views::exists::IndexEntry> {
    use mcview_views::exists::IndexEntry;
    let mut out = Vec::new();
    for sym in &facts.symbols {
        if sym.kind != "function" && sym.kind != "class" {
            continue;
        }
        let skeleton = if sym.kind == "function" {
            let raw = facts
                .skeletons
                .iter()
                .find(|e| e.line == sym.line && e.name == sym.name)
                .and_then(|e| e.skeleton.clone());
            fingerprinted(raw, 4, true)
        } else {
            None
        };
        out.push(IndexEntry {
            name: sym.name.clone(),
            file: rel.to_owned(),
            line: sym.line,
            kind: sym.kind.clone(),
            skeleton,
        });
    }
    out
}

/// El índice de `--exists`, construido fresco en el orden de `os.walk`
/// (`graph/index.py:build`): archivos en el orden del directorio, luego
/// subdirectorios en el mismo orden, solo `.py`, fuera los excluidos por
/// patrón. Python cachea en `.mcview/index.json`; aquí se recalcula
/// siempre (sin caché: una caché rancia daría otra respuesta).
fn build_index(
    root: &Path,
    cfg: &FactsConfig,
) -> Vec<(String, Vec<mcview_views::exists::IndexEntry>)> {
    let excluded: Vec<regex::Regex> = cfg
        .excluded_patterns
        .iter()
        .map(|p| regex::Regex::new(p).expect("invalid exclude pattern in mcview.toml"))
        .collect();
    fn walk(
        dir: &Path,
        root: &Path,
        cfg: &FactsConfig,
        excluded: &[regex::Regex],
        out: &mut Vec<(String, Vec<mcview_views::exists::IndexEntry>)>,
    ) {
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
                if !cfg.ignored_dirs.contains(&name) {
                    dirs.push(path);
                }
            } else {
                files.push(path);
            }
        }
        for path in files {
            if !path.to_string_lossy().ends_with(".py") {
                continue;
            }
            let rel = match path.strip_prefix(root) {
                Ok(r) => r.to_string_lossy().replace('\\', "/"),
                Err(_) => continue,
            };
            if excluded.iter().any(|rx| rx.is_match(&rel)) {
                continue;
            }
            let entries_for_file = match std::fs::read_to_string(&path) {
                Ok(src) => extract_for_language("python", &src)
                    .map(|f| index_entries(&f, &rel))
                    .unwrap_or_default(),
                Err(_) => continue,
            };
            out.push((rel, entries_for_file));
        }
        for d in dirs {
            walk(&d, root, cfg, excluded, out);
        }
    }
    let mut out = Vec::new();
    walk(root, root, cfg, &excluded, &mut out);
    out
}

/// `mcview.py --exists`: lee el candidato (o stdin con `-`), consulta el
/// índice y reporta. Un archivo que no se puede leer sale con código 1 y
/// el errno visible; el traceback de CPython es el delta declarado.
fn run_exists(cfg: &FactsConfig, file_arg: &str, json: bool) {
    use std::io::Read;
    let index = build_index(&cfg.root, cfg);
    let (src, rel) = if file_arg == "-" {
        let mut s = String::new();
        match std::io::stdin().lock().read_to_string(&mut s) {
            Ok(_) => (s, "<stdin>".to_owned()),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    } else {
        match std::fs::read_to_string(file_arg) {
            Ok(s) => (s, file_arg.to_owned()),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    };
    let new_entries = extract_for_language("python", &src)
        .map(|f| index_entries(&f, &rel))
        .unwrap_or_default();
    let r = mcview_views::exists::query(
        &index,
        &new_entries,
        &rel,
        mcview_views::exists::DEFAULT_THRESHOLD,
    );
    if json {
        println!("{}", serde_json::to_string_pretty(&r).unwrap());
        return;
    }
    if r.by_shape.is_empty() && r.by_name.is_empty() {
        println!("  nothing similar among the {} symbols analyzed", r.new);
        return;
    }
    for c in &r.by_shape {
        println!(
            "  ⚠ {}: {} shape (jaccard {}) to {}",
            c.name,
            c.kind,
            py_float(c.jaccard),
            c.already_in
        );
    }
    for c in &r.by_name {
        println!(
            "  · {}: there is already a {} with that name in {}",
            c.name, c.kind, c.already_in
        );
    }
}

// ---------------------------------------------------------------------- main

fn main() {
    let t0 = Instant::now();
    let args = parse_args();

    // --mcp runs before everything, like `mcview.py --mcp`: the server
    // resolves its own config per call.
    if args.mcp {
        std::process::exit(mcp::serve());
    }

    let cfg_path = resolve_config(&args);
    let which = if let Some(p) = &args.project {
        format!("mcview.{p}.toml")
    } else {
        "mcview.toml".to_owned()
    };
    if cfg_path.is_empty() || !Path::new(&cfg_path).exists() {
        config_missing(&which);
    }
    let facts_cfg = match FactsConfig::load(Path::new(&cfg_path)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };

    if let Some(file) = &args.exists {
        run_exists(&facts_cfg, file, args.json);
        return;
    }

    let facts_by_file = collect_facts(&facts_cfg.root, &facts_cfg);
    let graph = build_graph(&facts_by_file, &facts_cfg);
    let pcfg = to_project_config(&facts_cfg);
    let vgraph = to_views_graph(&graph);
    let rank = mcview_views::heatmap::pagerank(&vgraph, &pcfg);
    let levels: BTreeMap<String, BTreeSet<String>> = vgraph
        .levels
        .iter()
        .map(|(k, v)| (k.clone(), v.iter().cloned().collect()))
        .collect();
    let obs = read_runtime(&facts_cfg.root, &graph.symbols);
    let proven: BTreeSet<String> = obs.keys().cloned().collect();
    let window: i64 = if obs.is_empty() {
        0
    } else {
        obs.values().max().unwrap_or(&0) - obs.values().min().unwrap_or(&0)
    };
    // Duplicados: para el resumen (salvo `--no-duplicates`) y para los
    // twins de `--orient` (salvo `--no-twins`), como en `mcview.py`.
    let dup_report: Option<mcview_views::duplicates::DuplicatesReport> =
        if (!args.no_duplicates && args.orient.is_none() && !args.blueprint && !args.seams
            && args.sequence.is_none() && !args.map)
            || (args.orient.is_some() && !args.no_twins)
        {
            Some(duplicates_report(&facts_by_file, &facts_cfg))
        } else {
            None
        };
    let elapsed = t0.elapsed().as_secs_f64();
    // `len(project.by_file)`: todo archivo que parsea cuenta, tenga o no
    // símbolos (el `defaultdict` de Python crea la entrada al resolver).
    let nfiles = facts_by_file.len();

    // --orient: con twins salvo `--no-twins`; `--flow` adjunta la ruta y
    // habilita `--html`/`--mermaid` (mapa o secuencia), en ese orden de
    // precedencia, como `mcview.py`. Sin flow esos flags no hacen nada.
    if let Some(target) = &args.orient {
        let dups = dup_report.as_ref().map(orient_duplicates);
        match mcview_views::orient::orient(
            &vgraph,
            &pcfg,
            &rank,
            &vgraph.levels,
            dups.as_ref(),
            target,
            8,
        ) {
            Err(mcview_views::orient::OrientError::Resolve {
                error,
                modules,
                coincidencias,
            }) => {
                if args.json {
                    let out = serde_json::json!({
                        "error": error,
                        "modules": modules,
                        "coincidencias": coincidencias,
                    });
                    println!("{}", serde_json::to_string_pretty(&out).unwrap());
                } else {
                    print_orient_error(&error, &modules, &coincidencias);
                }
                return;
            }
            Err(mcview_views::orient::OrientError::Message { error }) => {
                if args.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({"error": error})).unwrap()
                    );
                } else {
                    println!("\n  {error}\n");
                }
                return;
            }
            Ok(brief) => {
                // --flow: la ruta del target (T-RUST-05C) con vecinos por
                // línea de trabajo y servicios, como adjunta `mcview.py`.
                let flow_data: Option<(
                    mcview_views::flow::FlowOutcome,
                    Vec<mcview_views::flow::NeighborModule>,
                    Vec<mcview_views::flow::NeighborModule>,
                    Option<FlowServices>,
                )> = if args.flow {
                    let files_set: BTreeSet<String> =
                        brief.files.iter().cloned().collect();
                    let inside: BTreeSet<String> = vgraph
                        .symbols
                        .iter()
                        .filter(|s| files_set.contains(&s.file))
                        .map(|s| s.id.clone())
                        .collect();
                    let outcome =
                        mcview_views::flow::trace(&vgraph, &pcfg, &inside, &rank);
                    let (usan, depende) = mcview_views::flow::neighbors_by_module(
                        &vgraph, &pcfg, &inside, &files_set,
                    );
                    let declared = services_declared(&facts_cfg);
                    let reach = mcview_views::services::reach(&vgraph, &declared);
                    let serv = if reach.is_empty() {
                        None
                    } else {
                        let shared = mcview_views::services::shared(&reach);
                        let compartidos =
                            files_set.intersection(&shared).count();
                        Some((
                            mcview_views::services::from_files(&reach, &files_set),
                            compartidos,
                            brief.files.len(),
                        ))
                    };
                    Some((outcome, usan, depende, serv))
                } else {
                    None
                };
                if args.html {
                    if let Some((outcome, usan, depende, serv)) = &flow_data {
                        let _ = serv;
                        let files_set: BTreeSet<String> =
                            brief.files.iter().cloned().collect();
                        let seq = mcview_views::flow::mermaid_sequence(
                            outcome,
                            &brief.target,
                            9,
                        );
                        let map = mcview_views::flow::mermaid(
                            outcome,
                            &brief.target,
                            usan,
                            depende,
                            &mcview_views::flow::internal_parts(&files_set, 5),
                        );
                        let comando = std::env::args().collect::<Vec<_>>().join(" ");
                        let bf = mcview_views::page::BriefFlow {
                            flow: outcome,
                            usan,
                            depende,
                            crossings: None,
                        };
                        println!(
                            "{}",
                            mcview_views::page::render(&brief, Some(bf), &seq, &map, &comando)
                        );
                        return;
                    }
                }
                if let Some(kind) = &args.mermaid {
                    if let Some((outcome, usan, depende, _serv)) = &flow_data {
                        let files_set: BTreeSet<String> =
                            brief.files.iter().cloned().collect();
                        if kind == "map" {
                            println!(
                                "{}",
                                mcview_views::flow::mermaid(
                                    outcome,
                                    &brief.target,
                                    usan,
                                    depende,
                                    &mcview_views::flow::internal_parts(&files_set, 5),
                                )
                            );
                        } else {
                            println!(
                                "{}",
                                mcview_views::flow::mermaid_sequence(
                                    outcome,
                                    &brief.target,
                                    9,
                                )
                            );
                        }
                        return;
                    }
                }
                if args.json {
                    let mut v = serde_json::to_value(&brief).unwrap();
                    if let Some((outcome, usan, depende, serv)) = &flow_data {
                        if let serde_json::Value::Object(obj) = &mut v {
                            obj.insert(
                                "flow".to_owned(),
                                flow_json(outcome, &brief.target, usan, depende, serv.as_ref()),
                            );
                        }
                    }
                    println!("{}", serde_json::to_string_pretty(&v).unwrap());
                } else {
                    print_orient(&brief);
                    if let Some((outcome, _usan, _depende, serv)) = &flow_data {
                        print_flow_rows(
                            outcome,
                            &brief.target,
                            _usan,
                            _depende,
                            serv.as_ref(),
                        );
                    }
                }
                return;
            }
        }
    }

    if args.blueprint {
        let obsmap: BTreeMap<String, i64> = obs.clone();
        let bp = mcview_views::blueprint::build(
            &vgraph,
            &pcfg,
            &rank,
            if args.runtime { Some(&obsmap) } else { None },
        );
        if args.json {
            println!("{}", serde_json::to_string_pretty(&bp).unwrap());
        } else {
            println!("{}", mcview_views::blueprint::report(&bp));
        }
        return;
    }

    if args.seams {
        let declared = matches!(&facts_cfg.seams, toml::Value::Table(t) if !t.is_empty());
        if args.json {
            if !declared {
                let out = serde_json::json!({
                    "exports": {},
                    "touches": {},
                    "consumes": {},
                    "declarado": false,
                });
                println!("{}", serde_json::to_string_pretty(&out).unwrap());
            } else {
                let input = seams_input(&facts_cfg);
                let cat = mcview_views::seams::detect(&input);
                let out = serde_json::json!({
                    "exports": cat.exports,
                    "touches": cat.touches,
                    "consumes": cat.consumes,
                    "declarado": true,
                });
                println!("{}", serde_json::to_string_pretty(&out).unwrap());
            }
            return;
        }
        if !declared {
            println!("\n  {}: no `[seams]` in the .toml — nothing declared to detect.", pcfg.name);
            println!("  It is optional: without it the rest of the tool works the same.\n");
            return;
        }
        let input = seams_input(&facts_cfg);
        let cat = mcview_views::seams::detect(&input);
        print_seams(&pcfg.name, &cat);
        return;
    }

    if let Some(entry) = args.sequence.clone() {
        // Sin weave: `--to` da el literal (M-179) y `▸` no resuelve (el
        // weave vive en `graph/weave.py`, fuera del recorte y sin
        // contraparte en los crates).
        if let Some(dst) = &args.to {
            let _ = dst;
            let msg = "«--to» needs the workspace weave";
            if args.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({"error": msg})).unwrap()
                );
            } else {
                println!("\n  {msg}\n");
            }
            return;
        }
        let obs_set: Option<BTreeSet<String>> = if args.runtime {
            if proven.is_empty() {
                println!(
                    "  no runtime census in .mcview/ or .salud/ — the steps go unmarked (absence of evidence, not evidence of absence)\n"
                );
            }
            Some(proven.clone())
        } else {
            None
        };
        let opts = mcview_views::sequence::TraceOptions {
            depth: args.depth,
            top: mcview_views::sequence::TOPE_POR_NIVEL,
            dst: None,
            obs: obs_set.as_ref(),
        };
        if args.todas {
            let narrated = match mcview_views::sequence::trace_with(&vgraph, &pcfg, &rank, &entry, &opts) {
                mcview_views::sequence::TraceOutcome::Traced(r) => {
                    let mut vistos = BTreeSet::new();
                    mcview_views::sequence::collect_ids(&r.tree, &mut vistos);
                    Some(vistos)
                }
                mcview_views::sequence::TraceOutcome::Error(_) => Some(BTreeSet::new()),
            };
            let outcome = mcview_views::sequence::reach_all(
                &vgraph,
                &pcfg,
                &entry,
                obs_set.as_ref(),
                narrated.as_ref(),
            );
            if args.json {
                println!("{}", reach_json(&outcome));
            } else {
                println!(
                    "{}",
                    mcview_views::sequence::report_reach(&vgraph, &pcfg, &outcome)
                );
            }
            return;
        }
        let outcome = mcview_views::sequence::trace_with(&vgraph, &pcfg, &rank, &entry, &opts);
        if args.mermaid.is_some() {
            // `mermaid` de mapa (con --flow) queda fuera; aquí solo el de
            // secuencia, igual que Python en esta rama.
            println!(
                "{}",
                mcview_views::sequence::mermaid(&vgraph, &pcfg, &outcome)
            );
            return;
        }
        if args.json {
            println!("{}", trace_json(&outcome));
            return;
        }
        println!(
            "{}",
            mcview_views::sequence::report(&vgraph, &pcfg, &outcome)
        );
        return;
    }

    if args.map {
        let rows = mcview_views::heatmap::by_file(&vgraph, &rank);
        let conc = mcview_views::heatmap::concentration(&rows);
        print_map(&pcfg.name, &rows, &conc, !pcfg.modules.is_empty(), args.json);
        return;
    }

    print_summary(
        &pcfg.name,
        graph.symbols.len(),
        nfiles,
        elapsed,
        &graph.reasons,
        &levels,
        &proven,
        window,
        args.json,
        dup_report.as_ref(),
        facts_cfg.min_statements,
        facts_cfg.min_statements_block,
    );
}

/// `ProjectInput` para `seams::detect` con observaciones vacías. Sin `[seams]`
/// declarado no se usa (rama trivial); con declaración, los literales no
/// tienen productor en el extract (delta declarado, causa
/// `python_extract.rs:417-419` + `seams.rs` fuera de alcance).
fn seams_input(facts_cfg: &FactsConfig) -> mcview_views::seams::ProjectInput {
    let seams: mcview_views::seams::SeamsConfig = facts_cfg
        .seams
        .clone()
        .try_into()
        .unwrap_or_default();
    mcview_views::seams::ProjectInput {
        name: facts_cfg.name.clone(),
        language: facts_cfg.language.clone(),
        seams: Some(seams),
        py: Default::default(),
        ts: Default::default(),
    }
}

/// Espejo de `views/seams.py:print_rows` (rama declarada).
fn print_seams(name: &str, cat: &mcview_views::seams::Catalog) {
    if !cat.declarado {
        println!("\n  {name}: no `[seams]` in the .toml — nothing declared to detect.");
        println!("  It is optional: without it the rest of the tool works the same.\n");
        return;
    }
    println!("\n  COSTURAS — {name}");
    println!("  the literals through which this project joins others\n");
    for (side, glosa) in [
        ("exports", "what others can ask it for"),
        ("touches", "the resources it uses"),
        ("consumes", "what it asks of others"),
    ] {
        let mapping = match side {
            "exports" => &cat.exports,
            "touches" => &cat.touches,
            _ => &cat.consumes,
        };
        if mapping.is_empty() {
            continue;
        }
        println!("  ── {} ── {glosa}", side.to_uppercase());
        for (kind, entries) in mapping {
            println!("    {kind}: {} distintos", entries.len());
            let mut ordered: Vec<(&String, &Vec<String>)> = entries.iter().collect();
            ordered.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
            for (lit, locs) in ordered.into_iter().take(12) {
                let shown: String = lit.chars().take(58).collect();
                println!("      {:3}×  {shown}", locs.len());
            }
        }
        println!();
    }
}

/// JSON de `trace` con las claves exactas de `views/sequence.py`.
fn trace_json(outcome: &mcview_views::sequence::TraceOutcome) -> String {
    use mcview_views::sequence::TraceOutcome;
    match outcome {
        TraceOutcome::Error(e) => {
            serde_json::to_string_pretty(&serde_json::json!({"error": e})).unwrap()
        }
        TraceOutcome::Traced(r) => {
            let mut v = serde_json::to_value(r).unwrap();
            if let Some(obj) = v.as_object_mut() {
                let en = obj.remove("en_algun_camino");
                if let Some(v) = en {
                    if !v.is_null() {
                        obj.insert("en_algun_camino".to_owned(), v);
                    }
                }
                let rt = obj.remove("runtime_observados");
                if let Some(serde_json::Value::Array(pair)) = rt {
                    if pair.len() == 2 {
                        obj.insert(
                            "runtime".to_owned(),
                            serde_json::json!({
                                "observados_en_el_relato": pair,
                                "regla": "confirma, no descarta",
                            }),
                        );
                    }
                }
            }
            serde_json::to_string_pretty(&v).unwrap()
        }
    }
}

/// JSON de `reach_all` con las claves exactas de `views/sequence.py`.
fn reach_json(outcome: &mcview_views::sequence::ReachOutcome) -> String {
    use mcview_views::sequence::ReachOutcome;
    match outcome {
        ReachOutcome::Error(e) => {
            serde_json::to_string_pretty(&serde_json::json!({"error": e})).unwrap()
        }
        ReachOutcome::Reached(r) => {
            let mut v = serde_json::to_value(r).unwrap();
            if let Some(obj) = v.as_object_mut() {
                for key in ["executed", "narrated"] {
                    let present = obj.remove(key);
                    if let Some(val) = present {
                        if !val.is_null() {
                            obj.insert(key.to_owned(), val);
                        }
                    }
                }
            }
            serde_json::to_string_pretty(&v).unwrap()
        }
    }
}
