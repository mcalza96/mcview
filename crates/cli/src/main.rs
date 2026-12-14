//! `mcview` — thin CLI over `mcview-index` (T-RUST-10B): la unión
//! hechos→grafo→vistas→censo vive en la biblioteca `mcview-index`
//! (la misma que consumirá el MCP de T-RUST-08); aquí solo parseo de
//! flags, resolución de la config, presentación y despacho de modos.
//!
//! T-RUST-07, recorte del PO (M-179, opción B): solo el subconjunto calculable.
//! Modos: resumen/censo con REDUNDANCY (T-RUST-07B, salvo
//! `--no-duplicates`), `--map`, `--sequence` (sin weave:
//! `--to` da el literal y `▸` no resuelve), `--blueprint`, `--seams`,
//! `--exists` y `--orient` con twins (salvo `--no-twins`), más `--flow`
//! con `--mermaid`/`--html` sobre `--orient`. Más `--json` transversal y
//! los modificadores `--depth`, `--all`, `--runtime`,
//! `--mermaid` (secuencia). Además `--mcp` (T-RUST-08):
//!
//! T-RUST-07C suma el resto de los flags de `mcview.py --help`:
//! `--diff`/`--risk`/`--status`/`--limit`/`--reindex`, la familia de
//! comunidades (`--views`/`--weights`/`--k`/`--islands`/`--hierarchy`/
//! `--modules`/`--inflation`), contratos y weave (`--locks`/`--propose`/
//! `--route`/`--cross`/`--no-collapse`/`--decisions`, `--sequence` con
//! `▸`/`--to`/`--html`), atlas (`--atlas`/`--workshop`/`--from`),
//! servicios (`--services`/`--no-consumer`/`--primitives`/`--bridges`/
//! `--reach`) y
//! `--walkthrough`/`--png`. Solo quedan fuera `--init`/`--force`
//! (T-RUST-07D). T-RUST-14A suma `--check-dead --root` (verificación de
//! candidatos a muerte en una pasada, puerto del `check_dead.py` de la
//! skill `mcview-repo`).
//! el servidor MCP por stdio de `src/mcp.rs` (paridad de protocolo fijada
//! por los tests Rust de `crates/cli/tests/mcp.rs`).
//!
//! Reglas de la biblioteca (M-171): la lógica vive en los crates; aquí solo
//! parseo de flags, discovery, E/S y los `print_rows` de presentación que el
//! propio epic asignó a este ticket (el encabezado de `views::orient` dice
//! "minus print_rows (CLI presentation, T-RUST-07)"). Sin estado global,
//! sin rutas propias del CLI dentro de los crates, sin Python en el camino.
//! Determinismo: todo mapa que cruza a salidas es `BTreeMap` o vectores
//! ordenados; ningún `HashMap` se itera en un resultado.

mod check_dead;
mod init;
mod mcp;

use mcview_facts::{discover, Config as FactsConfig};
use mcview_index::Index;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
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
    init: bool,
    force: bool,
    // T-RUST-07C: los flags restantes de `mcview.py --help`.
    status: Option<String>,
    limit: i64,
    diff: Option<String>,
    risk: bool,
    reindex: bool,
    all_views: bool,
    weights: String,
    islands: bool,
    hierarchy: bool,
    k: bool,
    modules_flag: bool,
    inflation: f64,
    locks: bool,
    propose: Option<(String, String)>,
    no_collapse: bool,
    decisions: bool,
    walkthrough: Option<String>,
    png: Option<String>,
    route: Option<String>,
    workshop: bool,
    origin: Option<String>,
    atlas: bool,
    services: bool,
    no_consumer: bool,
    bridges: bool,
    reach: bool,
    cross: bool,
    primitives: bool,
    // T-RUST-14A: `--check-dead` (port of the skill's `check_dead.py`).
    check_dead: bool,
    // T-RUST-17A: `--duplicates [TARGET] [--all]` — lista TODOS los
    // duplicados del proyecto, o solo los que tocan TARGET. Sin target
    // es el proyecto entero; `--all` se acepta y no acota nada más.
    duplicates_mode: bool,
    duplicates_target: Option<String>,
    check_root: Option<String>,
    check_symbols: Option<String>,
    json_stdin: bool,
    check_git: bool,
}

const USAGE: &str = "usage: mcview [--config PATH] [--project NAME] [--json] [--mcp] [--init [--force]] [--status STATUS [--limit N]] [--no-duplicates] [--duplicates [TARGET] [--all]] [--diff REF] [--risk] [--reindex] [--exists FILE] [--views [--weights W]] [--islands] [--hierarchy] [--k] [--modules [--inflation F]] [--locks] [--propose FROM TO] [--map] [--orient TARGET [--no-twins] [--flow [--cross] [--html|--mermaid [sequence|map]]]] [--sequence TARGET [--depth N] [--all] [--runtime] [--html|--mermaid [sequence|map]] [--to TARGET [--decisions [--no-collapse]]]] [--route NAME] [--atlas [--workshop|--from SURFACE]] [--blueprint] [--seams] [--services] [--no-consumer] [--primitives] [--bridges] [--reach] [--walkthrough SPEC [--png FILE]]] [--check-dead --root DIR [--symbols LIST|--json-stdin] [--git]]";

fn usage_error(msg: &str) -> ! {
    eprintln!("mcview: {msg}");
    eprintln!("{USAGE}");
    std::process::exit(2);
}

fn parse_args() -> Args {
    let mut a = Args {
        depth: 4,
        limit: 25,
        weights: "1,0.5,0.3".to_owned(),
        inflation: 1.4,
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
        if let Some(t) = flag.strip_prefix("--duplicates=") {
            a.duplicates_mode = true;
            if !t.is_empty() {
                a.duplicates_target = Some(t.to_owned());
            }
            i += 1;
            continue;
        }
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
            "--duplicates" => {
                a.duplicates_mode = true;
                // TARGET es opcional: solo se consume el siguiente
                // argumento si no es otro flag.
                if i + 1 < raw.len() && !raw[i + 1].starts_with("--") {
                    i += 1;
                    a.duplicates_target = Some(raw[i].clone());
                }
            }
            "--exists" => a.exists = Some(next_value("--exists")),
            "--status" => a.status = Some(next_value("--status")),
            "--limit" => {
                let v = next_value("--limit");
                a.limit = v
                    .parse::<i64>()
                    .unwrap_or_else(|_| usage_error("--limit needs an integer"));
            }
            "--flow" => a.flow = true,
            "--html" => a.html = true,
            "--init" => a.init = true,
            "--force" => a.force = true,
            "--diff" => a.diff = Some(next_value("--diff")),
            "--risk" => a.risk = true,
            "--reindex" => a.reindex = true,
            "--views" => a.all_views = true,
            "--weights" => a.weights = next_value("--weights"),
            "--islands" => a.islands = true,
            "--hierarchy" => a.hierarchy = true,
            "--k" => a.k = true,
            "--modules" => a.modules_flag = true,
            "--inflation" => {
                let v = next_value("--inflation");
                a.inflation = v
                    .parse::<f64>()
                    .unwrap_or_else(|_| usage_error("--inflation needs a number"));
            }
            "--locks" => a.locks = true,
            "--propose" => {
                let from = next_value("--propose");
                let to = next_value("--propose");
                a.propose = Some((from, to));
            }
            "--no-collapse" => a.no_collapse = true,
            "--decisions" => a.decisions = true,
            "--walkthrough" => a.walkthrough = Some(next_value("--walkthrough")),
            "--png" => a.png = Some(next_value("--png")),
            "--route" => a.route = Some(next_value("--route")),
            "--workshop" => a.workshop = true,
            "--from" => a.origin = Some(next_value("--from")),
            "--atlas" => a.atlas = true,
            "--services" => a.services = true,
            "--no-consumer" => a.no_consumer = true,
            "--primitives" => a.primitives = true,
            "--bridges" => a.bridges = true,
            "--reach" => a.reach = true,
            "--cross" => a.cross = true,
            "--check-dead" => a.check_dead = true,
            "--root" => a.check_root = Some(next_value("--root")),
            "--symbols" => a.check_symbols = Some(next_value("--symbols")),
            "--json-stdin" => a.json_stdin = true,
            "--git" => a.check_git = true,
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
            "\n  REDUNDANCY ({} fingerprints: functions (≥{} statements, or identical in ≥3 files) + \
             {} nested blocks with ≥{})",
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

/// T-RUST-17A: TODOS los duplicados, sin el recorte de preview del
/// resumen (6+6) ni el tope 4+4 de `orient`. Con target, solo los que
/// lo tocan (filtrados en `duplicates::for_files`).
fn print_duplicates(
    name: &str,
    target: Option<&str>,
    report: &mcview_views::duplicates::DuplicatesReport,
    min_statements: i64,
    min_statements_block: i64,
    json: bool,
    generated: &BTreeSet<String>,
) {
    use mcview_views::duplicates::{group_is_generated, sort_generated_last};
    // T-RUST-18K (área `generated`, M-417): los grupos generados van al
    // final marcados, sin esconderse; mismo orden que MCP y orient.
    let mut ordered = report.clone();
    sort_generated_last(&mut ordered, generated);
    let generado12: Vec<bool> = ordered
        .type12
        .iter()
        .map(|g| group_is_generated(&g.symbols, generated))
        .collect();
    let generado3: Vec<bool> = ordered
        .type3
        .iter()
        .map(|p| group_is_generated(&[p.a.clone(), p.b.clone()], generated))
        .collect();
    if json {
        let type12: Vec<serde_json::Value> = ordered
            .type12
            .iter()
            .zip(generado12.iter())
            .map(|(g, gen)| {
                serde_json::json!({
                    "fingerprint": g.fingerprint,
                    "symbols": g.symbols,
                    "generado": gen,
                })
            })
            .collect();
        let type3: Vec<serde_json::Value> = ordered
            .type3
            .iter()
            .zip(generado3.iter())
            .map(|(p, gen)| {
                serde_json::json!({
                    "jaccard": p.jaccard,
                    "a": p.a,
                    "b": p.b,
                    "tokens": p.tokens,
                    "generado": gen,
                })
            })
            .collect();
        let out = serde_json::json!({
            "project": name,
            "target": target,
            "analizadas": ordered.analizadas,
            "blocks": ordered.blocks,
            "total": ordered.total(),
            "type12_grupos": ordered.type12.len(),
            "type3_pares": ordered.type3.len(),
            "grupos_identicos": ordered.type12.len(),
            "pares_casi_identicos": ordered.type3.len(),
            "type12": type12,
            "type3": type3,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return;
    }
    match target {
        Some(t) => println!("\n  DUPLICATES — {name} (target: {t})"),
        None => println!("\n  DUPLICATES — {name}"),
    }
        println!(
        "  REDUNDANCY ({} fingerprints: functions (≥{} statements, or identical in ≥3 files) + \
         {} nested blocks with ≥{})",
        ordered.analizadas, min_statements, ordered.blocks, min_statements_block
    );
    println!("    Type-1/2 (identical skeleton): {} groups", ordered.type12.len());
    for (g, gen) in ordered.type12.iter().zip(generado12.iter()) {
        let mut names: Vec<&str> = g.symbols.iter().map(|s| s.name.as_str()).collect();
        names.sort();
        names.dedup();
        let marca = if *gen { "  [generado]" } else { "" };
        println!("      ×{}  {}{}", g.symbols.len(), names.join(", "), marca);
        for s in &g.symbols {
            println!("            {}  {}", s.loc(), s.name);
        }
    }
    println!("    Type-3 (similar shape): {} pairs", ordered.type3.len());
    for (p, gen) in ordered.type3.iter().zip(generado3.iter()) {
        let marca = if *gen { "  [generado]" } else { "" };
        println!(
            "      {:.2}  ~{} tok  {} ~ {}{}",
            p.jaccard, p.tokens, p.a.name, p.b.name, marca
        );
        println!("            {}  {}", p.a.loc(), p.a.name);
        println!("            {}  {}", p.b.loc(), p.b.name);
    }
    println!(
        "    Total: {} ({} identical groups + {} near pairs)",
        ordered.total(),
        ordered.type12.len(),
        ordered.type3.len()
    );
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
            // T-RUST-18K: las filas generadas van al final (las ordena la
            // vista) y se marcan `generado`, sin esconderse.
            let marca = if d.generado { "  [generado]" } else { "" };
            println!(
                "    {:9} ({:.2})  ×{}  {}{}",
                d.kind,
                d.jaccard,
                d.where_.len(),
                d.what,
                marca
            );
            for w in &d.where_ {
                println!("                          {w}");
            }
        }
    }
    if !r.homonyms.is_empty() {
        println!("\n  ── HOMONYMS — same name in 2+ files, grouped by body ──");
        for g in &r.homonyms {
            let marca = if g.divergent { "DIVERGED " } else { "identical" };
            println!(
                "    {marca}  {}  ×{} copies · {} variant{} · {} files",
                g.name,
                g.copies(),
                g.variants.len(),
                if g.variants.len() == 1 { "" } else { "s" },
                g.files.len(),
            );
            for (i, v) in g.variants.iter().enumerate() {
                if g.variants.len() > 1 {
                    println!("      variant {}:", i + 1);
                }
                for s in &v.symbols {
                    println!("        {}", s.loc());
                }
            }
        }
    }
    println!();
}

/// Servicios adjuntos al flow (`mcview.py`): (por servicio, compartidos,
/// files_total) — solo cuando hay `[services]` declarado con alcance.
type FlowServices = mcview_index::FlowServices;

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
    crossings: Option<&mcview_views::seams::Crossings>,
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
    if let Some(cr) = crossings {
        obj.insert(
            "crossings".to_owned(),
            serde_json::to_value(cr).unwrap_or(serde_json::Value::Null),
        );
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

/// `mcview.py --exists`: lee el candidato (o stdin con `-`), consulta el
/// índice de `mcview-index` y reporta. Un archivo que no se puede leer
/// sale con código 1 y el errno visible; el traceback de CPython es el
/// delta declarado.
fn run_exists(index: &Index, file_arg: &str, json: bool) {
    use std::io::Read;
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
    let r = index.exists_query(&src, &rel);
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

// ------------------------------------------------------- T-RUST-07C helpers

/// `os.path.dirname(os.path.abspath(cfg))` — the workspace root the
/// weave/route/workshop branches discover configs from.
fn config_dir_abs(cfg_path: &str) -> std::path::PathBuf {
    let p = Path::new(cfg_path);
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(p))
            .unwrap_or_else(|_| p.to_path_buf())
    };
    abs.parent()
        .map(|d| d.to_path_buf())
        .unwrap_or_else(|| abs.clone())
}

/// Workspace label of a config path (`mcview.toml` → `principal`,
/// `mcview.<label>.toml` → label), as `config.workspace_configs`.
fn config_label(cfg_path: &str) -> String {
    let base = Path::new(cfg_path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = base.trim_end_matches(".toml");
    match stem.split_once('.') {
        Some((_, rest)) => rest.to_owned(),
        None => "principal".to_owned(),
    }
}

/// Python slice length for `xs[:limit]` (negative counts from the end).
fn py_slice_len(n: usize, limit: i64) -> usize {
    if limit >= 0 {
        (limit as usize).min(n)
    } else {
        (n as i64 + limit).max(0) as usize
    }
}

/// Python `repr` of a short string (single-quoted unless it contains one).
fn py_repr(s: &str) -> String {
    if !s.contains('\'') {
        format!("'{s}'")
    } else if !s.contains('"') {
        format!("\"{s}\"")
    } else {
        let escaped = s.replace('\\', "\\\\").replace('\'', "\\'");
        format!("'{escaped}'")
    }
}

/// Python dict repr for the locks count (`{'PASS': 2}`).
fn py_count_repr(count: &[(String, i64)]) -> String {
    let parts: Vec<String> = count
        .iter()
        .map(|(k, v)| format!("{}: {}", py_repr(k), v))
        .collect();
    format!("{{{}}}", parts.join(", "))
}

/// Run git and return trimmed stdout; `None` on any failure (Python
/// surfaces the same failures as exceptions at its dispatch sites).
fn git_capture(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(args)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// `{s: level}` with Python's dict order (`ORDEN`): the level sets
/// overlap (a symbol can be both WEAK and BY_NESTING) and the later
/// level wins — BY_NESTING over WEAK. Iterating a `BTreeMap` would
/// invert that (alphabetical puts WEAK last).
fn status_map_from(
    levels: &BTreeMap<String, BTreeSet<String>>,
) -> BTreeMap<String, String> {
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    for level in ORDEN {
        if let Some(ids) = levels.get(level) {
            for id in ids {
                map.insert(id.clone(), level.to_owned());
            }
        }
    }
    map
}

/// Prefix runtime-proven ids for a weave trace: the main index's ids
/// are unprefixed; over the weave they carry the config's label.
fn weave_obs(proven: &BTreeSet<String>, label: &str) -> BTreeSet<String> {
    proven
        .iter()
        .map(|id| format!("{label}▸{id}"))
        .collect()
}

/// Espejo de `views/consumption.py:print_rows`.
fn print_no_consumer(
    name: &str,
    findings: &[mcview_views::consumption::NoConsumerFinding],
    declarado: bool,
) {
    if !declarado {
        println!("\n  {name}: no `[consumption]` in the .toml — nothing to separate.\n");
        println!("  Declare which modules ONLY WATCH (observability) and which ONLY RELAY");
        println!("  (transport) reaches; the rest is computed.\n");
        println!("      [consumption]");
        println!("      observability = [\"pkg/observability/\", \"telemetry.py\"]");
        println!("      transport     = [\"routers/mcp_server.py\"]\n");
        return;
    }
    println!("\n  IT IS COMPUTED AND DOES NOT GOVERN — {name}");
    println!("  symbols whose external readers ONLY watch or relay\n");
    if findings.is_empty() {
        println!("    none. Everything computed is read by some decision path.\n");
        return;
    }
    for h in findings {
        println!("    {:34} {}", h.symbol, h.where_);
        println!(
            "      read only by ({}): {}",
            h.layers.join("+"),
            h.readers.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
        );
    }
    println!(
        "\n  {} symbol(s). NOT a deletion order: it may be a metric that",
        findings.len()
    );
    println!("  exists to be looked at, a capability whose consumer was never wired, or a");
    println!("  value consumed by ANOTHER repository (see --seams).\n");
}

/// Espejo de `views/primitives.py:print_rows` (presentación, T-RUST-17B).
fn print_primitives(
    name: &str,
    report: &mcview_views::primitives::PrimitivesReport,
) {
    if report.declared.is_empty() {
        println!("\n  {name}: no hay primitivas declaradas.");
        println!("  Declara cada primitiva con su implementación canónica y sus");
        println!("  marcadores crudos para listar sus reimplementaciones.\n");
        println!("      [primitives.pid_alive]");
        println!("      canonical = \"relay_core::proceso::viva\"");
        println!("      raw = [\"nix::sys::signal::kill\", \"Command::new(\\\"kill\\\")\"]\n");
        return;
    }
    println!("\n  DESVÍOS DE PRIMITIVA — {name}");
    println!("  funciones que usan un marcador crudo fuera del canónico\n");
    if report.deviations.is_empty() {
        println!("    none. Ninguna reimplementación fuera del canónico.\n");
        return;
    }
    let mut actual: Option<&str> = None;
    for d in &report.deviations {
        if actual != Some(d.primitive.as_str()) {
            actual = Some(d.primitive.as_str());
            println!("    {}  (canónico: {})", d.primitive, d.canonical);
        }
        println!("      {:28} {}  [{}]", d.loc(), d.name, d.marker);
    }
    println!(
        "\n  {} desvío(s). NO es orden de borrar: unifica donde convenga,",
        report.deviations.len()
    );
    println!("  el canónico listado arriba es el destino.\n");
}

/// Espejo de `views/services.py:print_rows`.
fn print_services_rows(
    name: &str,
    mapping: &[(String, BTreeSet<String>)],
    bound: &[(String, BTreeSet<String>)],
) {
    if mapping.is_empty() {
        println!("\n  {name}: no `[services]` in the .toml — nothing to derive.");
        println!("  Declaring each process's entrypoint is enough; the rest is computed.\n");
        return;
    }
    let comun = mcview_views::services::shared(mapping);
    println!("\n  SERVICIOS — {name}");
    println!("  what code each process can execute, derived from its entrypoint\n");
    let mut rows: Vec<&(String, BTreeSet<String>)> = mapping.iter().collect();
    rows.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
    for (s, files) in rows {
        let own = files.difference(&comun).count();
        println!(
            "    {s:12} {:4} files   ({own} only theirs, {} compartidos)",
            files.len(),
            files.len() - own
        );
    }
    println!("\n  {} files run in MORE THAN ONE process. Touching one forces", comun.len());
    println!("  restarting every process that reaches it — and a process that is not restarted");
    println!("  keeps the old code in memory without giving any signal.");
    if !bound.is_empty() {
        println!(
            "  (conservative bound, over the complete graph: {} shared — the conclusion does not change)",
            mcview_views::services::shared(bound).len()
        );
    }
    println!();
}

/// Espejo de `views/seams.py:print_bridges`.
fn print_bridges_rows(
    bridges: &[mcview_views::seams::Bridge],
    catalogs_n: usize,
) {
    println!("\n  BRIDGES — {catalogs_n} projects joined by their literals\n");
    if bridges.is_empty() {
        println!("  none. Either there is no relation, or `[seams]` is undeclared on one side.\n");
        return;
    }
    let recursos: Vec<&mcview_views::seams::Bridge> =
        bridges.iter().filter(|p| p.recurso.unwrap_or(false)).collect();
    let rest: Vec<&mcview_views::seams::Bridge> =
        bridges.iter().filter(|p| !p.recurso.unwrap_or(false)).collect();
    let exact: Vec<&mcview_views::seams::Bridge> = rest
        .iter()
        .copied()
        .filter(|p| p.exacto && p.in_product.unwrap_or(true))
        .collect();
    let solo_test: Vec<&mcview_views::seams::Bridge> = rest
        .iter()
        .copied()
        .filter(|p| p.exacto && !p.in_product.unwrap_or(true))
        .collect();
    let indicios: Vec<&mcview_views::seams::Bridge> =
        rest.iter().copied().filter(|p| !p.exacto).collect();
    // Counter.most_common: count desc, first-seen on ties.
    let mut pair_counts: Vec<((String, String), usize)> = Vec::new();
    for p in &exact {
        let key = (
            p.from.clone().unwrap_or_default(),
            p.to.clone().unwrap_or_default(),
        );
        if let Some(e) = pair_counts.iter_mut().find(|(k, _)| *k == key) {
            e.1 += 1;
        } else {
            pair_counts.push((key, 1));
        }
    }
    pair_counts.sort_by(|a, b| b.1.cmp(&a.1));
    println!("  ── per pair of projects ──");
    for ((de, a), n) in &pair_counts {
        println!("    {de}  ──{n} literales──▶  {a}");
    }
    println!();
    let top = 14usize;
    if !exact.is_empty() {
        println!("  ── EXACT ── the consumer writes the same identifier");
        for p in exact.iter().take(top) {
            let lit: String = p.literal.chars().take(46).collect();
            println!(
                "    {:6} {:46} {} → {}  ×{}",
                p.kind,
                lit,
                p.from.clone().unwrap_or_default(),
                p.to.clone().unwrap_or_default(),
                p.usos
            );
        }
        if exact.len() > top {
            println!("    … and {} more", exact.len() - top);
        }
    }
    if !recursos.is_empty() {
        println!("\n  ── SHARED RESOURCE ── {} tables/RPCs touched by TWO or more", recursos.len());
        println!("     projects. Not a call: it is shared state, and it appears in");
        println!("     no call graph.");
        for p in recursos.iter().take(top) {
            let lit: String = p.literal.chars().take(40).collect();
            println!(
                "    {:6} {:40} {}",
                p.kind,
                lit,
                p.compartido_por.clone().unwrap_or_default().join(" + ")
            );
        }
        if recursos.len() > top {
            println!("    … and {} more", recursos.len() - top);
        }
    }
    if !solo_test.is_empty() {
        println!("\n  ── TESTS ONLY ── {} literals this project names", solo_test.len());
        println!("     only from its own suite. They do not prove a production relation.");
    }
    if !indicios.is_empty() {
        println!("\n  ── HINTS ── {} path matches by SUFFIX.", indicios.len());
        println!("     What is exported carries no `include_router` prefix, so this is NOT");
        println!("     a proven edge: it is a candidate to verify.");
    }
    println!();
}

/// Espejo de `views/seams.py:print_reach`.
fn print_reach_rows(rows: &[mcview_views::seams::ReachRow], top: i64) {
    println!("\n  REACHABILITY BY NAME — {} exported literals\n", rows.len());
    for e in mcview_views::seams::REACH_STATUSES {
        let n = rows.iter().filter(|f| f.status == e).count();
        println!("    {n:4}  {e}");
    }
    if rows.is_empty() {
        println!("\n  (no exported literals of the requested kinds — is [seams] declared?)");
        return;
    }
    let take = py_slice_len(rows.len(), top);
    for e in ["ORPHAN", "INERT_ONLY"] {
        let hits: Vec<&mcview_views::seams::ReachRow> =
            rows.iter().filter(|f| f.status == e).collect();
        if hits.is_empty() {
            continue;
        }
        println!("\n  ── {e}  ({})", hits.len());
        for f in hits.iter().take(take) {
            let where0 = f.declared_in.first().cloned().unwrap_or_else(|| "?".to_owned());
            let where_base = where0.rsplit('/').next().unwrap_or(&where0);
            let mut extra = String::new();
            if e == "INERT_ONLY" {
                let bases: Vec<&str> = f
                    .mentioned_in
                    .iter()
                    .take(3)
                    .map(|x| x.rsplit('/').next().unwrap_or(x.as_str()))
                    .collect();
                extra = format!("   only in: {}", bases.join(", "));
            }
            println!("     {:<44} {:<26}{extra}", f.literal, where_base);
        }
        if hits.len() > take {
            println!("     … and {} more", hits.len() - take);
        }
    }
    println!("\n  ORPHAN = nobody writes that name.  INERT_ONLY = only artifacts that do not");
    println!("  make it selectable write it (docs, tests): it looks alive and is never offered.");
}

/// Espejo de `views/seams.py:print_crossings`.
fn print_crossings_rows(c: &mcview_views::seams::Crossings) {
    if c.sale.is_empty() && c.entra.is_empty() {
        return;
    }
    let top = 8usize;
    println!("\n  ── CROSSES INTO ANOTHER PROJECT ── the path does not end at the repo edge ──");
    for x in c.entra.iter().take(top) {
        let lit: String = x.literal.chars().take(44).collect();
        println!("    ◀ ENTRA  {:5} {lit}", x.kind);
        println!(
            "             {} {}  →  {}",
            x.project,
            x.src.first().cloned().unwrap_or_default(),
            x.hacia.first().cloned().unwrap_or_default()
        );
    }
    for x in c.sale.iter().take(top) {
        let lit: String = x.literal.chars().take(44).collect();
        println!("    ▶ SALE   {:5} {lit}", x.kind);
        println!(
            "             {}  →  {} {}",
            x.src.first().cloned().unwrap_or_default(),
            x.project,
            x.hacia.first().cloned().unwrap_or_default()
        );
    }
    let rest = (c.entra.len().saturating_sub(top)) + (c.sale.len().saturating_sub(top));
    if rest > 0 {
        println!("    … and {rest} more crossings");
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

    // --init runs before config discovery, like `mcview.py --init`: it exists
    // for the repo that does not have a config yet.
    if args.init {
        std::process::exit(init::run(args.json, args.force));
    }

    // --check-dead runs before config discovery: it verifies candidates
    // over an explicit --root tree (its stdin may be another repo's
    // --status JSON), so no config of its own applies.
    if args.check_dead {
        let Some(root) = args.check_root else {
            usage_error("--check-dead needs --root");
        };
        std::process::exit(check_dead::run(
            root,
            args.check_symbols,
            args.json_stdin,
            args.check_git,
            args.json,
        ));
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

    // --diff runs before the index opens, like `mcview.py`: both
    // snapshots are built from their own trees (the ref in a detached
    // worktree, removed afterwards).
    if let Some(reference) = &args.diff {
        let repo = match git_capture(&["rev-parse", "--show-toplevel"]) {
            Some(r) => r,
            None => {
                eprintln!("git rev-parse failed");
                std::process::exit(1);
            }
        };
        let repo_path = Path::new(&repo);
        let before = match Index::snapshot_of(repo_path, Some(reference), Path::new(&cfg_path)) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        };
        let after = match Index::snapshot_of(repo_path, None, Path::new(&cfg_path)) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        };
        let d = mcview_views::diff::compare(&before, &after);
        let v = mcview_views::diff::verdict(&d);
        if args.json {
            let mut out = serde_json::Map::new();
            out.insert("verdict".to_owned(), serde_json::json!(v.label));
            out.insert("signals".to_owned(), serde_json::json!(v.signals));
            out.insert(
                "duplicacion_introducida".to_owned(),
                serde_json::to_value(&d.duplicacion_introducida).unwrap(),
            );
            out.insert(
                "huerfanos_nuevos".to_owned(),
                serde_json::to_value(&d.huerfanos_nuevos).unwrap(),
            );
            out.insert(
                "net_symbols".to_owned(),
                serde_json::to_value(&d.net_symbols).unwrap(),
            );
            out.insert("net_total".to_owned(), serde_json::json!(d.net_total));
            out.insert("debiles_delta".to_owned(), serde_json::json!(d.debiles_delta));
            out.insert(
                "concentration".to_owned(),
                serde_json::json!({
                    "before": d.concentration.before,
                    "after": d.concentration.after,
                }),
            );
            out.insert(
                "change_heat_pct".to_owned(),
                serde_json::json!(d.change_heat_pct),
            );
            out.insert("files_touched".to_owned(), serde_json::json!(d.files_touched));
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::Value::Object(out)).unwrap()
            );
            return;
        }
        println!("\n  DIFF vs {reference} — {}\n", v.label.to_uppercase());
        for s in &v.signals {
            println!("    · {s}");
        }
        if v.signals.is_empty() {
            println!("    no signals");
        }
        println!("\n  net symbols per area:");
        for (k, n) in &d.net_symbols {
            if *n != 0 {
                println!("    {k:16} {n:+}");
            }
        }
        println!(
            "\n  files touched: {}   mass they represent: {}%",
            d.files_touched,
            py_float(d.change_heat_pct)
        );
        println!(
            "  concentration (files = 50% of usage): {} → {}",
            d.concentration
                .before
                .map(|n| n.to_string())
                .unwrap_or_else(|| "None".to_owned()),
            d.concentration
                .after
                .map(|n| n.to_string())
                .unwrap_or_else(|| "None".to_owned())
        );
        for h in d.duplicacion_introducida.iter().take(8) {
            println!("\n    ⚠ structural twin: {}  {}  [{}]", h.name, h.file, h.area);
        }
        println!();
        return;
    }

    // --reindex: build/update the caches before opening (the stale
    // count is measured against the pre-run cache, like Python's).
    if args.reindex {
        let t = Instant::now();
        match Index::reindex(Path::new(&cfg_path)) {
            Ok(r) => {
                println!(
                    "  index: {} symbols · {} files · {} reparsed · {:.2}s",
                    r.symbols,
                    r.files,
                    r.reparsed,
                    t.elapsed().as_secs_f64()
                );
                return;
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }

    let mut index = match Index::open(Path::new(&cfg_path)) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    if let Some(file) = &args.exists {
        run_exists(&index, file, args.json);
        return;
    }

    // La unión hechos→grafo→vistas→censo y sus cachés viven en
    // `mcview-index` (T-RUST-10B); el CLI consume el índice y presenta.
    // `facts_cfg` queda para la rama `--seams`, que lee su `seams` crudo.
    let facts_cfg = index.config().clone();
    let pcfg = index.project_config().clone();
    let rank = index.pagerank().clone();
    let census = index.census();
    // T-RUST-18K (área `generated`, M-417): el conjunto se calcula una vez
    // por corrida (una lectura de cabecera por archivo, cacheada): la
    // presentación lo aparta, el grafo queda intacto.
    let generated = index.generated_files().clone();
    let proven = census.proven.clone();
    let window = census.window;
    // REDUNDANCY para el resumen (salvo `--no-duplicates`), como en
    // `mcview.py`; los twins de `--orient` los pide su rama al índice.
    let dup_report: Option<mcview_views::duplicates::DuplicatesReport> =
        if !args.no_duplicates
            && !args.duplicates_mode
            && args.orient.is_none()
            && !args.blueprint
            && !args.seams
            && args.sequence.is_none()
            && !args.map
        {
            Some(index.duplicates().clone())
        } else {
            None
        };
    // REDUNDANCY para el resumen se calcula justo antes de imprimirlo
    // (como `mcview.py`, tras el despacho de modos): ningún modo
    // intermedio la paga.
    let elapsed = t0.elapsed().as_secs_f64();
    // `len(project.by_file)`: todo archivo que parsea cuenta, tenga o no
    // símbolos (el `defaultdict` de Python crea la entrada al resolver).
    let nfiles = census.files;

    // --duplicates [TARGET] [--all] (T-RUST-17A): TODOS los duplicados
    // del proyecto, o solo los que tocan TARGET, sin preview ni tope.
    // El `--all` (args.todas) se acepta; listar todo es el modo mismo.
    if args.duplicates_mode {
        let full = index.duplicates().clone();
        let report = match &args.duplicates_target {
            None => full,
            Some(target) => {
                let vgraph = index.views_graph().clone();
                match mcview_views::orient::resolve(&vgraph, &pcfg, target) {
                    mcview_views::orient::ResolveOutcome::Target(resolved) => {
                        let files: BTreeSet<String> =
                            resolved.files.iter().cloned().collect();
                        mcview_views::duplicates::for_files(&full, &files)
                    }
                    mcview_views::orient::ResolveOutcome::Error(e) => {
                        if args.json {
                            let out = serde_json::json!({
                                "error": e.error,
                                "modules": e.modules,
                                "coincidencias": e.coincidencias,
                            });
                            println!("{}", serde_json::to_string_pretty(&out).unwrap());
                        } else {
                            print_orient_error(&e.error, &e.modules, &e.coincidencias);
                        }
                        return;
                    }
                }
            }
        };
        print_duplicates(
            &pcfg.name,
            args.duplicates_target.as_deref(),
            &report,
            facts_cfg.min_statements,
            facts_cfg.min_statements_block,
            args.json,
            &generated,
        );
        return;
    }

    // --views: structural + lexical + evolutionary (T-RUST-07C).
    // Python exige numpy/scipy aquí (`require_algebra`); el puerto
    // Rust no los necesita —la misma matemática corre sin ellos— así
    // que el modo responde siempre (delta declarado frente al oráculo
    // sin dependencias, que sale con el mensaje de instalación).
    if args.all_views {
        let vgraph = index.views_graph();
        let repo = match git_capture(&["rev-parse", "--show-toplevel"]) {
            Some(r) => r,
            None => {
                eprintln!("git rev-parse failed");
                std::process::exit(1);
            }
        };
        let nodes = mcview_views::communities::nodes_of(vgraph, &pcfg);
        let e_mat = mcview_views::communities::adjacency(vgraph, &nodes);
        let root_str = facts_cfg.root.to_string_lossy().into_owned();
        let root_rel = root_str.replace(&format!("{repo}/"), "");
        let mut sources: BTreeMap<String, String> = BTreeMap::new();
        {
            let mut files: Vec<&str> = Vec::new();
            for sid in &nodes {
                if let Some(s) = vgraph.symbol(sid) {
                    if !files.contains(&s.file.as_str()) {
                        files.push(&s.file);
                    }
                }
            }
            for f in files {
                let text = std::fs::read_to_string(facts_cfg.root.join(f))
                    .unwrap_or_default();
                sources.insert(f.to_owned(), text);
            }
        }
        let l_mat =
            mcview_views::views::lexical_view(&vgraph.symbols, &nodes, &sources, 30);
        let log_text = git_capture(&[
            "-C",
            &repo,
            "log",
            "-400",
            "--name-only",
            "--pretty=format:%H",
            "--",
            &root_rel,
        ])
        .unwrap_or_default();
        let v_mat = mcview_views::views::evolution_view(
            &vgraph.symbols,
            &nodes,
            &log_text,
            &root_rel,
            30,
        );
        let parts: Vec<f64> = args.weights.split(',').map(|s| s.trim().to_owned()).collect::<Vec<_>>().iter().map(|s| s.parse::<f64>().unwrap_or_else(|_| usage_error("--weights needs three numbers"))).collect();
        if parts.len() != 3 {
            usage_error("--weights needs three numbers (structural,lexical,evolutionary)");
        }
        let (we, wl, wv) = (parts[0], parts[1], parts[2]);
        let vacia = mcview_views::CsrMatrix::new(e_mat.nrows, e_mat.ncols);
        let combos: [(&str, (f64, f64, f64)); 4] = [
            ("structure only", (1.0, 0.0, 0.0)),
            ("+ lexical", (1.0, wl, 0.0)),
            ("+ evolution", (1.0, 0.0, wv)),
            ("all three", (we, wl, wv)),
        ];
        #[derive(Clone)]
        struct ViewRow {
            view: String,
            inflation: f64,
            k: usize,
            purity: f64,
            nmi: f64,
        }
        let mut rows: Vec<ViewRow> = Vec::new();
        for (etq, (a, b, c)) in combos {
            let s_mat = mcview_views::views::combine(
                &e_mat,
                if b != 0.0 { &l_mat } else { &vacia },
                if c != 0.0 { &v_mat } else { &vacia },
                (a, b, c),
            );
            let mut best: Option<ViewRow> = None;
            for infl in [1.2, 1.3, 1.4, 1.6] {
                let gs = mcview_views::communities::mcl_on(&s_mat, &nodes, infl);
                let m = mcview_views::views::nmi(&gs, &vgraph.symbols, &pcfg, 3);
                let best_nmi = best.as_ref().map(|r| r.nmi);
                if best.is_none() || m > best_nmi.unwrap_or(f64::NEG_INFINITY) {
                    best = Some(ViewRow {
                        view: etq.to_owned(),
                        inflation: infl,
                        k: gs.iter().filter(|g| g.len() >= 5).count(),
                        purity: (mcview_views::views::purity(
                            &gs,
                            &vgraph.symbols,
                            &pcfg,
                            5,
                        ) * 1000.0)
                            .round_ties_even()
                            / 1000.0,
                        nmi: (m * 1000.0).round_ties_even() / 1000.0,
                    });
                }
            }
            rows.push(best.expect("one inflation at least"));
        }
        if args.json {
            let mut resultados = Vec::new();
            for f in &rows {
                resultados.push(serde_json::json!({
                    "view": f.view,
                    "inflation": f.inflation,
                    "k": f.k,
                    "purity": f.purity,
                    "NMI": f.nmi,
                }));
            }
            let out = serde_json::json!({
                "project": pcfg.name,
                "symbols": nodes.len(),
                "nnz": {
                    "estructural": e_mat.nnz(),
                    "lexica": l_mat.nnz(),
                    "evolutiva": v_mat.nnz(),
                },
                "resultados": resultados,
            });
            println!("{}", serde_json::to_string_pretty(&out).unwrap());
            return;
        }
        println!("\n  MULTIPLE VIEWS — {}   ({} symbols)", pcfg.name, nodes.len());
        println!("  topology says who calls whom, not what each thing is about\n");
        println!(
            "    structural nnz={}   lexical nnz={}   evolutionary nnz={}\n",
            e_mat.nnz(),
            l_mat.nnz(),
            v_mat.nnz()
        );
        println!("  {:20} {:>5} {:>4} {:>8} {:>7}", "view", "infl", "k", "purity", "NMI");
        let base = rows.first().map(|r| r.nmi).unwrap_or(0.0);
        for f in &rows {
            let d = f.nmi - base;
            let mark = if d != 0.0 { format!("   {d:+.3}") } else { String::new() };
            println!(
                "  {:20} {:5.1} {:4} {:8.3} {:7.3}{mark}",
                f.view, f.inflation, f.k, f.purity, f.nmi
            );
        }
        println!("\n  NMI = agreement with YOUR declared partition, penalizing");
        println!("  fragmentation. Purity is NO good for comparing: it grows with k by");
        println!("  construction (single-symbol groups give purity 1.0).");
        println!("\n  The weights {} are a declared choice, not an optimum.", args.weights);
        println!("  And the declared partition as a yardstick is partly circular: it rewards");
        println!("  agreeing with whoever wrote it, not with an external truth.\n");
        return;
    }

    // --orient: con twins salvo `--no-twins`; `--flow` adjunta la ruta y
    // habilita `--html`/`--mermaid` (mapa o secuencia), en ese orden de
    // precedencia, como `mcview.py`. Sin flow esos flags no hacen nada.
    if let Some(target) = &args.orient {
        match index.orient_with(target, !args.no_twins) {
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
                // línea de trabajo y servicios, derivada por el índice;
                // aquí solo se presenta.
                let flow_data: Option<mcview_index::FlowData> = if args.flow {
                    Some(index.flow_for(&brief))
                } else {
                    None
                };
                // --cross: las costuras del target hacia los otros
                // proyectos del workspace (solo con --flow).
                let crossings: Option<mcview_views::seams::Crossings> =
                    if args.cross && flow_data.is_some() {
                        let files_set: BTreeSet<String> =
                            brief.files.iter().cloned().collect();
                        Some(index.crossings_for(
                            &files_set,
                            &config_dir_abs(&cfg_path),
                        ))
                    } else {
                        None
                    };
                if args.html {
                    if let Some(fd) = &flow_data {
                        let files_set: BTreeSet<String> =
                            brief.files.iter().cloned().collect();
                        let seq = mcview_views::flow::mermaid_sequence(
                            &fd.outcome,
                            &brief.target,
                            9,
                        );
                        let map = mcview_views::flow::mermaid(
                            &fd.outcome,
                            &brief.target,
                            &fd.usan,
                            &fd.depende,
                            &mcview_views::flow::internal_parts(&files_set, 5),
                        );
                        let comando = std::env::args().collect::<Vec<_>>().join(" ");
                        let bf = mcview_views::page::BriefFlow {
                            flow: &fd.outcome,
                            usan: &fd.usan,
                            depende: &fd.depende,
                            crossings: crossings.as_ref(),
                        };
                        println!(
                            "{}",
                            mcview_views::page::render(&brief, Some(bf), &seq, &map, &comando)
                        );
                        return;
                    }
                }
                if let Some(kind) = &args.mermaid {
                    if let Some(fd) = &flow_data {
                        let files_set: BTreeSet<String> =
                            brief.files.iter().cloned().collect();
                        if kind == "map" {
                            println!(
                                "{}",
                                mcview_views::flow::mermaid(
                                    &fd.outcome,
                                    &brief.target,
                                    &fd.usan,
                                    &fd.depende,
                                    &mcview_views::flow::internal_parts(&files_set, 5),
                                )
                            );
                        } else {
                            println!(
                                "{}",
                                mcview_views::flow::mermaid_sequence(
                                    &fd.outcome,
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
                    if let Some(fd) = &flow_data {
                        if let serde_json::Value::Object(obj) = &mut v {
                            obj.insert(
                                "flow".to_owned(),
                                flow_json(
                                    &fd.outcome,
                                    &brief.target,
                                    &fd.usan,
                                    &fd.depende,
                                    fd.services.as_ref(),
                                    crossings.as_ref(),
                                ),
                            );
                        }
                    }
                    println!("{}", serde_json::to_string_pretty(&v).unwrap());
                } else {
                    print_orient(&brief);
                    if let Some(fd) = &flow_data {
                        print_flow_rows(
                            &fd.outcome,
                            &brief.target,
                            &fd.usan,
                            &fd.depende,
                            fd.services.as_ref(),
                        );
                        if let Some(cr) = &crossings {
                            print_crossings_rows(cr);
                        }
                    }
                }
                return;
            }
        }
    }

    // El grafo se pide prestado tras la rama --orient (que muta el
    // índice vía `index.orient`) y sirve al resto de modos sin clonarlo.
    let declared_services = index.services();
    let vgraph = index.views_graph();

    if args.no_consumer {
        let declarado =
            !pcfg.observability.is_empty() || !pcfg.transport.is_empty();
        let h = mcview_views::consumption::no_consumer(vgraph, &pcfg);
        if args.json {
            println!("{}", serde_json::to_string_pretty(&h).unwrap());
            return;
        }
        print_no_consumer(&pcfg.name, &h, declarado);
        return;
    }

    if args.primitives {
        let report = index.primitives();
        if args.json {
            println!("{}", serde_json::to_string_pretty(&report).unwrap());
            return;
        }
        print_primitives(&pcfg.name, &report);
        return;
    }

    if args.services {
        let declared = &declared_services;
        let m = mcview_views::services::reach(vgraph, &declared);
        let bound = mcview_views::services::reach_with(vgraph, &declared, false);
        if args.json {
            let mut obj = serde_json::Map::new();
            for (svc, files) in &m {
                let mut sorted: Vec<String> = files.iter().cloned().collect();
                sorted.sort();
                obj.insert(svc.clone(), serde_json::json!(sorted));
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::Value::Object(obj)).unwrap()
            );
            return;
        }
        print_services_rows(&pcfg.name, &m, &bound);
        return;
    }

    if args.bridges {
        let cats = Index::bridges_catalogs(&config_dir_abs(&cfg_path));
        let bridges = mcview_views::seams::join(&cats);
        if args.html {
            let comando = std::env::args().collect::<Vec<_>>().join(" ");
            println!(
                "{}",
                mcview_views::page::render_bridges(&bridges, &cats, &comando)
            );
            return;
        }
        if args.json {
            println!("{}", serde_json::to_string_pretty(&bridges).unwrap());
            return;
        }
        print_bridges_rows(&bridges, cats.len());
        return;
    }

    if let Some(spec_path) = &args.walkthrough {
        let spec = match mcview_views::walkthrough::load(spec_path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        };
        let crosses = spec
            .stage
            .iter()
            .any(|st| st.verify.as_deref().unwrap_or("").contains('▸'));
        // (base graph, pcfg, rank, resolver) — project or weave.
        let (bp, failures) = if crosses {
            let weave = match Index::weave_for(&config_dir_abs(&cfg_path)) {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            };
            let (wgraph, wpcfg) = Index::weave_views(&weave);
            let wrank = mcview_views::heatmap::pagerank(&wgraph, &wpcfg);
            let bp = mcview_views::blueprint::build(&wgraph, &wpcfg, &wrank, None);
            let failures = mcview_views::walkthrough::verify(&spec, &|target: &str| {
                let (ids, err) = weave.resolve(target);
                (ids.into_iter().collect(), err)
            });
            (bp, failures)
        } else {
            let bp = mcview_views::blueprint::build(vgraph, &pcfg, &rank, None);
            let failures = mcview_views::walkthrough::verify(&spec, &|target: &str| {
                match mcview_views::sequence::resolve(vgraph, &pcfg, target) {
                    Ok(ids) => (ids.into_iter().collect(), None),
                    Err(e) => (Vec::new(), Some(e)),
                }
            });
            (bp, failures)
        };
        if !failures.is_empty() {
            eprintln!(
                "  the walkthrough does not check out:\n    {}",
                failures.join("\n    ")
            );
            std::process::exit(1);
        }
        let caveats: Vec<(String, String)> = mcview_views::blueprint::CAVEATS
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let svg = mcview_views::walkthrough::draw(&spec, &bp.cuts, &caveats);
        if let Some(png_dest) = &args.png {
            let hecho = mcview_views::walkthrough::to_png(&svg, png_dest);
            println!(
                "{}",
                if hecho.is_some() {
                    format!("  wrote {}", png_dest)
                } else {
                    "  no converter (rsvg-convert / cairosvg): PNG skipped, SVG below"
                        .to_owned()
                }
            );
            if hecho.is_some() {
                return;
            }
        }
        println!("{svg}");
        return;
    }

    if args.blueprint {
        let obsmap: BTreeMap<String, i64> = census.observed.clone();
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

    if args.reach {
        let cat = index.seams_catalog();
        let mut lits: Vec<String> = cat
            .exports
            .get("tool")
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        lits.sort();
        lits.dedup();
        let root_string = facts_cfg.root.to_string_lossy().into_owned();
        let ignored: Vec<String> = facts_cfg.ignored_dirs.iter().cloned().collect();
        let mentions = mcview_views::seams::scan_mentions(
            &lits,
            &[root_string],
            &ignored,
            mcview_views::seams::DEFAULT_TOPE_BYTES,
        );
        let seams_table = match &facts_cfg.seams {
            toml::Value::Table(t) => Some(t),
            _ => None,
        };
        let str_list = |key: &str| -> Vec<String> {
            seams_table
                .and_then(|t| t.get(key))
                .and_then(toml::Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default()
        };
        let rows = mcview_views::seams::reachability(
            &cat,
            &mentions,
            &str_list("inert"),
            &["tool".to_owned()],
            &str_list("selectors"),
        );
        if args.json {
            println!("{}", serde_json::to_string_pretty(&rows).unwrap());
            return;
        }
        print_reach_rows(&rows, args.limit);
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

    if args.risk {
        let dead_ids: Vec<String> = census
            .levels
            .get("DEAD_CANDIDATE")
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default();
        let rows = mcview_views::heatmap::deletion_risk(vgraph, &dead_ids, &rank);
        if args.json {
            let take = py_slice_len(rows.len(), args.limit);
            println!(
                "{}",
                serde_json::to_string_pretty(&rows[..take]).unwrap()
            );
            return;
        }
        let mut grouped: Vec<(String, Vec<&mcview_views::heatmap::DeletionRisk>)> =
            Vec::new();
        for f in &rows {
            if let Some(g) = grouped.iter_mut().find(|(file, _)| *file == f.file) {
                g.1.push(f);
            } else {
                grouped.push((f.file.clone(), vec![f]));
            }
        }
        let mut res: Vec<(String, usize, f64, f64)> = grouped
            .iter()
            .map(|(file, v)| {
                let mean = v.iter().map(|x| x.risk).sum::<f64>() / v.len() as f64;
                (file.clone(), v.len(), mean, v[0].dead_frac)
            })
            .collect();
        res.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
        println!(
            "\n  DELETION RISK — {} candidates across {} files",
            rows.len(),
            grouped.len()
        );
        println!("  from SAFEST to RISKIEST. It does not change the verdict, it changes the order.\n");
        println!("  {:46} {:>7} {:>6} {:>7}", "file", "dead", "%file", "risk");
        let trunc = |s: &str| -> String { s.chars().take(46).collect() };
        for r in res.iter().take(12) {
            println!(
                "  {:46} {:7} {:5.0}% {:7.3}",
                trunc(&r.0),
                r.1,
                100.0 * r.3,
                r.2
            );
        }
        println!("  {:46}", "…");
        for r in res.iter().rev().take(5).rev() {
            println!(
                "  {:46} {:7} {:5.0}% {:7.3}",
                trunc(&r.0),
                r.1,
                100.0 * r.3,
                r.2
            );
        }
        println!("\n  It ranks by IMPACT if the verdict is wrong, NOT by the probability");
        println!("  that it is: a dead symbol in a hot zone breaks more when deleted.");
        println!("  (The hypothesis 'hot zone = more false positives' was refuted:");
        println!("   the 4 worst-ranked turned out to be genuinely dead.)\n");
        return;
    }

    if args.islands {
        let r = mcview_views::communities::islands(vgraph, &pcfg);
        if args.json {
            println!("{}", serde_json::to_string_pretty(&r).unwrap());
            return;
        }
        println!("\n  ISLANDS — {}", pcfg.name);
        println!("  size is NOT a splitting criterion; fragmentation is\n");
        println!(
            "  {:44} {:>5} {:>5} {:>6} {:>6}",
            "file", "sym", "coh", "largest", "islands"
        );
        println!("  {}", "-".repeat(76));
        for f in r.iter().take(16) {
            let file: String = f.file.chars().take(44).collect();
            println!(
                "  {:44} {:5} {:5.2} {:4.0}% {:6}   {}",
                file, f.symbols, f.cohesion, f.mayor_pct * 100.0, f.islands, f.verdict
            );
        }
        let a_div = r.iter().find(|f| f.verdict.starts_with("DIVIDIR"));
        if let Some(f) = a_div {
            println!("\n  Where to cut {} — each island is a file:", f.file);
            for c in f.cortes.iter().take(6) {
                let names: Vec<&str> = c.iter().take(6).map(String::as_str).collect();
                println!("    [{:2}] {}", c.len(), names.join(", "));
            }
        }
        println!("\n  largest≥60% = one big thing, do not split even at 2,000 lines.");
        println!("  largest<30% with ≥3 islands = several things cohabiting.");
        println!("  cohesion<0.15 = it is not even cohesive; splitting does not fix it.\n");
        return;
    }

    if args.hierarchy {
        let subs = mcview_views::communities::submodules(
            vgraph,
            &pcfg,
            &pcfg.crosscutting_modules,
        );
        let merges = mcview_views::communities::merges(vgraph, &pcfg);
        if args.json {
            let out = serde_json::json!({
                "project": pcfg.name,
                "submodules": subs,
                "merges": merges,
            });
            println!("{}", serde_json::to_string_pretty(&out).unwrap());
            return;
        }
        fn verdict(c: f64, k: usize, transversal: bool) -> String {
            if transversal {
                "crosscutting — plumbing, not applicable".to_owned()
            } else if c >= 0.40 {
                "cohesive — leave it".to_owned()
            } else if c >= 0.15 {
                format!("split into {k}")
            } else {
                "SCATTERED — not a module".to_owned()
            }
        }
        println!("\n  HIERARCHY — {}", pcfg.name);
        println!("  the same Markov chain, run INSIDE each module\n");
        println!("  ── SPLIT ──────────────────────────────────────────────────");
        println!("  cohesion = fraction of the module's references that stay inside\n");
        println!(
            "  {:26} {:>5} {:>6} {:>6}   verdict",
            "module", "sym", "cohes", "k_sub"
        );
        let mut sorted_subs = subs.clone();
        sorted_subs.sort_by(|a, b| {
            b.cohesion
                .partial_cmp(&a.cohesion)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for f in &sorted_subs {
            let module: String = f.module.chars().take(26).collect();
            println!(
                "  {:26} {:5} {:6.2} {:6}   {}",
                module,
                f.symbols,
                f.cohesion,
                f.k_sub,
                verdict(f.cohesion, f.k_sub, f.transversal)
            );
        }
        println!("\n  ── MERGE ──────────────────────────────────────────────────");
        let positives: Vec<&mcview_views::communities::MergeRow> =
            merges.iter().filter(|x| x.delta_q > 0.0).collect();
        println!("  ΔQ>0 = there are more edges between those two modules than chance predicts\n");
        for x in merges.iter().take(8) {
            let a: String = x.a.chars().take(24).collect();
            let b: String = x.b.chars().take(24).collect();
            println!("    {:+8.4}  {:24} + {}", x.delta_q, a, b);
        }
        if !positives.is_empty() {
            let largest = positives[0].delta_q;
            println!("\n    {} pairs with ΔQ>0 out of {}.", positives.len(), merges.len());
            println!(
                "    The largest is {largest:.4} — judge the MAGNITUDE, not the sign:"
            );
            println!("    a merge that moves less than 5% of total Q changes nothing.");
        }
        println!();
        return;
    }

    if args.k {
        let r = mcview_views::communities::sweep_k(vgraph, &pcfg);
        if args.json {
            println!("{}", serde_json::to_string_pretty(&r).unwrap());
            return;
        }
        println!("\n  NATURAL K — {}   ({} core symbols)", pcfg.name, r.symbols);
        println!("  Newman modularity: internal density minus what chance would predict\n");
        println!("    {:>10} {:>5} {:>8}", "inflation", "k", "Q");
        for f in &r.barrido {
            let mark = if f.q == r.optima.q { "  ←" } else { "" };
            println!("    {:10.2} {:5} {:8.3}{mark}", f.inflation, f.k, f.q);
        }
        let (d, o) = (&r.declarada, &r.optima);
        println!("\n    declared by you:   k={}   Q={:.3}", format_args!("{:3}", d.k), d.q);
        println!("    graph optimum:     k={}   Q={:.3}", format_args!("{:3}", o.k), o.q);
        if d.q > 0.0 {
            println!(
                "    → your partition captures {:.0}% of the reachable modularity",
                100.0 * d.q / o.q
            );
        }
        println!("\n    Q>0.3 = clear modular structure · Q<0.3 = high coupling");
        println!("    Careful: maximizing Q has a resolution limit — k is an order of");
        println!("    magnitude, not an exact number.\n");
        return;
    }

    if args.modules_flag {
        let grupos = mcview_views::communities::cluster(vgraph, &pcfg, args.inflation);
        let c = mcview_views::communities::contrast(vgraph, &pcfg, &grupos);
        let rows = mcview_views::heatmap::by_module(vgraph, &pcfg, &rank);
        if args.json {
            let describes: Vec<mcview_views::communities::Describe> = grupos
                .iter()
                .filter(|g| g.len() >= 6)
                .map(|g| mcview_views::communities::describe(vgraph, &pcfg, g, Some(&rank)))
                .collect();
            let out = serde_json::json!({
                "project": pcfg.name,
                "inflation": args.inflation,
                "declarados": rows,
                "contrast": c,
                "grupos": describes,
            });
            println!("{}", serde_json::to_string_pretty(&out).unwrap());
            return;
        }
        if pcfg.modules.is_empty() {
            println!("\n  \u{26a0} no [modules] in the .toml: grouping by DIRECTORY. Every row below");
            println!("    is a folder, so this measures proximity, not lines of work. Declaring");
            println!("    them by responsibility is what makes this table mean something.");
        }
        println!("\n  LINES OF WORK — {}   (inflation {})", pcfg.name, py_float(args.inflation));
        println!("  declared by you vs discovered by the walker\n");
        println!(
            "  {:26} {:>7} {:>5} {:>6} {:>11}",
            "declared line", "mass", "sym", "cold", "sym/%mass"
        );
        println!("  {}", "-".repeat(62));
        for f in &rows {
            if f.symbols < 12 {
                continue;
            }
            let module: String = f.module.chars().take(26).collect();
            println!(
                "  {:26} {:6.2}% {:5} {:5.0}% {:11.0}",
                module,
                f.pct,
                f.symbols,
                100.0 * f.frios as f64 / f.symbols as f64,
                f.symbols as f64 / f.pct.max(0.01)
            );
        }
        println!("\n  ── DISAGREEMENT ───────────────────────────────────────────");
        if !c.partidos.is_empty() {
            println!("\n  SPLIT — the name hides more than one thing:");
            for x in &c.partidos {
                let module: String = x.module.chars().take(28).collect();
                println!(
                    "    {:28} {:4} sym across {:2} groups · {:.0}% in the largest",
                    module, x.symbols, x.grupos, x.concentration * 100.0
                );
            }
        } else {
            println!("\n  SPLIT: none — every declared line is coherent");
        }
        if !c.fundidos.is_empty() {
            println!("\n  MERGED — the code does not tell them apart:");
            for x in c.fundidos.iter().take(8) {
                let mods: Vec<String> = x
                    .modules
                    .iter()
                    .take(3)
                    .map(|m| m.chars().take(22).collect())
                    .collect();
                println!("    {}", mods.join(" + "));
            }
        } else {
            println!("\n  MERGED: none");
        }
        let large: Vec<&Vec<String>> =
            grupos.iter().filter(|g| g.len() >= 8).collect();
        println!("\n  ── DISCOVERED GROUPS ({} with ≥8 symbols) ──", large.len());
        for g in large.iter().take(10) {
            let d = mcview_views::communities::describe(vgraph, &pcfg, g, Some(&rank));
            let dec: Vec<String> = d
                .declarados
                .iter()
                .take(2)
                .map(|(m, n)| format!("{m}({n})"))
                .collect();
            let purity = d
                .declarados
                .first()
                .map(|(_, n)| *n as f64 / d.symbols as f64)
                .unwrap_or(0.0);
            println!(
                "\n    {:4} sym · {:3} files · purity {:.0}%",
                d.symbols, d.files, purity * 100.0
            );
            println!("         {}", dec.join(", "));
            if let Some((top, _)) = d.top_files.first() {
                println!("         {top}");
            }
        }
        println!();
        return;
    }

    if args.locks || args.propose.is_some() {
        if let Some((from, to)) = &args.propose {
            let outcome =
                mcview_views::locks::propose(vgraph, &pcfg, &rank, from, to, 10);
            if args.json {
                println!("{}", serde_json::to_string_pretty(&outcome).unwrap());
                return;
            }
            if let Some(e) = outcome.get("error").and_then(serde_json::Value::as_str) {
                println!("\n  {e}\n");
                return;
            }
            let get_str = |k: &str| {
                outcome
                    .get(k)
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            println!("\n  CANDIDATES — {} → {}\n", get_str("src"), get_str("dst"));
            let candidates = outcome
                .get("candidates")
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default();
            if candidates.is_empty() {
                println!("    {}\n", get_str("no_candidates"));
                if let Some(dp) = outcome
                    .get("direct_path")
                    .and_then(serde_json::Value::as_array)
                {
                    for step in dp.iter().take(6) {
                        println!("      ↳ {}", step.as_str().unwrap_or_default());
                    }
                }
                println!();
            } else {
                for c in &candidates {
                    let field = |k: &str| c.get(k).and_then(serde_json::Value::as_str).unwrap_or_default();
                    println!(
                        "    {:6.2}%  {:12} {:34} {}",
                        c.get("mass_pct").and_then(serde_json::Value::as_f64).unwrap_or(0.0),
                        field("kind"),
                        field("guarantee"),
                        field("loc")
                    );
                }
                println!("\n  To lock it, paste into the .toml:\n\n{}", get_str("toml"));
            }
            return;
        }
        let report = mcview_views::locks::verify(vgraph, &pcfg);
        if args.json {
            println!("{}", serde_json::to_string_pretty(&report).unwrap());
            return;
        }
        let project = report
            .get("project")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        println!("\n  LOCKS ON CONNECTIONS — {project}\n");
        let display_val = |v: &serde_json::Value| match v {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        if let Some(rows) = report.get("locks").and_then(serde_json::Value::as_array) {
            for c in rows {
                println!(
                    "    {:9} {}",
                    c.get("verdict").and_then(serde_json::Value::as_str).unwrap_or_default(),
                    c.get("name").map(display_val).unwrap_or_default()
                );
                if let Some(w) = c.get("why").and_then(serde_json::Value::as_str) {
                    if !w.is_empty() {
                        println!("              {w}");
                    }
                }
                if let Some(p) = c.get("path").and_then(serde_json::Value::as_array) {
                    for step in p.iter().take(6) {
                        println!("              ↳ {}", step.as_str().unwrap_or_default());
                    }
                }
            }
        }
        let count: Vec<(String, i64)> = report
            .get("count")
            .and_then(serde_json::Value::as_object)
            .map(|m| {
                m.iter()
                    .map(|(k, v)| (k.clone(), v.as_i64().unwrap_or(0)))
                    .collect()
            })
            .unwrap_or_default();
        println!("\n  {}\n", py_count_repr(&count));
        return;
    }

    // --sequence + --decisions: el árbol de decisiones sobre el weave.
    if args.sequence.is_some() && args.decisions {
        let entry = args.sequence.clone().expect("checked above");
        let Some(dst) = &args.to else {
            eprintln!(
                "  --decisions needs --to: the tree is built between an entry and a \
                 destination.\n  e.g. --sequence 'principal▸Ingesta' \
                 --to 'principal▸services/enrichment_service.py'"
            );
            std::process::exit(1);
        };
        let weave = match Index::weave_for(&config_dir_abs(&cfg_path)) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        };
        let statuses = status_map_from(weave.levels());
        let obs_map: Option<BTreeMap<String, i64>> = if args.runtime {
            let label = config_label(&cfg_path);
            let mut mapped: BTreeMap<String, i64> = BTreeMap::new();
            for (id, t) in index.runtime().clone() {
                let key = format!("{label}▸{id}");
                if weave.graph.symbols.contains_key(&key) {
                    mapped.insert(key, t);
                }
            }
            Some(mapped)
        } else {
            None
        };
        let weave_input = Index::weave_input(&weave);
        let outcome = mcview_views::decisions::build(
            &weave_input,
            &entry,
            dst,
            &statuses,
            obs_map.as_ref(),
            !args.no_collapse,
        );
        if args.json {
            match &outcome {
                mcview_views::decisions::DecisionsOutcome::Error(e) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({"error": e})).unwrap()
                    );
                }
                mcview_views::decisions::DecisionsOutcome::Model(m) => {
                    println!("{}", serde_json::to_string_pretty(m).unwrap());
                }
            }
        } else if args.html {
            match &outcome {
                mcview_views::decisions::DecisionsOutcome::Model(m) => {
                    let datos = serde_json::to_string(m).unwrap();
                    println!(
                        "{}",
                        mcview_views::canvas::page_datos(&m.project, &datos)
                    );
                }
                mcview_views::decisions::DecisionsOutcome::Error(_) => {
                    println!("{}", mcview_views::decisions::report(&outcome));
                }
            }
        } else {
            println!("{}", mcview_views::decisions::report(&outcome));
        }
        return;
    }

    if let Some(entry) = args.sequence.clone() {
        let use_weave = entry.contains('▸');
        let obs_set: Option<BTreeSet<String>> = if args.runtime {
            if proven.is_empty() {
                println!(
                    "  no runtime census in .mcview/ or .salud/ — the steps go unmarked (absence of evidence, not evidence of absence)\n"
                );
            }
            if use_weave {
                Some(weave_obs(&proven, &config_label(&cfg_path)))
            } else {
                Some(proven.clone())
            }
        } else {
            None
        };
        let weave_owned: Option<mcview_graph::weave::Weave> = if use_weave {
            match Index::weave_for(&config_dir_abs(&cfg_path)) {
                Ok(w) => Some(w),
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        } else {
            None
        };
        let wviews: Option<(
            mcview_views::graph::Graph,
            mcview_views::config::ProjectConfig,
            BTreeMap<String, f64>,
        )> = weave_owned.as_ref().map(|w| {
            let (g, c) = Index::weave_views(w);
            let r = mcview_views::heatmap::pagerank(&g, &c);
            (g, c, r)
        });
        let (graph_ref, cfg_ref, rank_ref): (
            &mcview_views::graph::Graph,
            &mcview_views::config::ProjectConfig,
            &BTreeMap<String, f64>,
        ) = match &wviews {
            Some((g, c, r)) => (g, c, r),
            None => (vgraph, &pcfg, &rank),
        };
        let mut resolved_ids: Option<BTreeSet<String>> = None;
        let mut resolved_inside: Option<BTreeSet<String>> = None;
        let mut resolve_error: Option<String> = None;
        if let Some(weave) = &weave_owned {
            let (ids, err) = weave.resolve(&entry);
            match err {
                Some(e) => resolve_error = Some(e),
                None => {
                    resolved_ids = Some(ids);
                    if let Some(dst) = &args.to {
                        match mcview_views::route::trace_weave(weave, &entry, dst) {
                            mcview_views::route::RouteOutcome::Trace(r) => {
                                resolved_inside =
                                    Some(r.inside.iter().cloned().collect());
                            }
                            mcview_views::route::RouteOutcome::Error(e) => {
                                resolve_error = Some(e);
                            }
                        }
                    }
                }
            }
        }
        let opts = mcview_views::sequence::TraceOptions {
            depth: args.depth,
            top: mcview_views::sequence::TOPE_POR_NIVEL,
            dst: args.to.as_deref(),
            obs: obs_set.as_ref(),
        };
        if args.todas {
            let opts_no_dst = mcview_views::sequence::TraceOptions {
                dst: None,
                ..opts
            };
            let traced = if let Some(e) = &resolve_error {
                mcview_views::sequence::TraceOutcome::Error(e.clone())
            } else if let Some(ids) = &resolved_ids {
                mcview_views::sequence::trace_with_resolved(
                    graph_ref,
                    rank_ref,
                    &entry,
                    ids,
                    None,
                    &opts_no_dst,
                )
            } else {
                mcview_views::sequence::trace_with(
                    graph_ref,
                    cfg_ref,
                    rank_ref,
                    &entry,
                    &opts_no_dst,
                )
            };
            let narrated = match &traced {
                mcview_views::sequence::TraceOutcome::Traced(r) => {
                    let mut vistos = BTreeSet::new();
                    mcview_views::sequence::collect_ids(&r.tree, &mut vistos);
                    Some(vistos)
                }
                mcview_views::sequence::TraceOutcome::Error(_) => Some(BTreeSet::new()),
            };
            let outcome = if let Some(e) = &resolve_error {
                mcview_views::sequence::ReachOutcome::Error(e.clone())
            } else if let Some(ids) = &resolved_ids {
                mcview_views::sequence::reach_all_resolved(
                    graph_ref,
                    cfg_ref,
                    &entry,
                    ids,
                    obs_set.as_ref(),
                    narrated.as_ref(),
                )
            } else {
                mcview_views::sequence::reach_all(
                    graph_ref,
                    cfg_ref,
                    &entry,
                    obs_set.as_ref(),
                    narrated.as_ref(),
                )
            };
            if args.json {
                println!("{}", reach_json(&outcome));
            } else {
                println!(
                    "{}",
                    mcview_views::sequence::report_reach(graph_ref, cfg_ref, &outcome)
                );
            }
            return;
        }
        let outcome = if let Some(e) = &resolve_error {
            mcview_views::sequence::TraceOutcome::Error(e.clone())
        } else if !use_weave && args.to.is_some() {
            // Python: sin weave (entrada sin ▸) `--to` no tiene ruta que
            // recorrer — el literal es la respuesta (`sequence.trace`).
            mcview_views::sequence::TraceOutcome::Error(
                "«--to» needs the workspace weave".to_owned(),
            )
        } else if let Some(ids) = &resolved_ids {
            mcview_views::sequence::trace_with_resolved(
                graph_ref,
                rank_ref,
                &entry,
                ids,
                resolved_inside.clone(),
                &opts,
            )
        } else {
            mcview_views::sequence::trace_with(graph_ref, cfg_ref, rank_ref, &entry, &opts)
        };
        if args.json {
            println!("{}", trace_json(&outcome));
            return;
        }
        if args.html {
            let comando = std::env::args().collect::<Vec<_>>().join(" ");
            println!(
                "{}",
                mcview_views::page::render_sequence(&outcome, &comando, &|sid| {
                    mcview_views::sequence::lane(graph_ref, cfg_ref, sid)
                })
            );
            return;
        }
        if args.mermaid.is_some() {
            println!(
                "{}",
                mcview_views::sequence::mermaid(graph_ref, cfg_ref, &outcome)
            );
            return;
        }
        println!(
            "{}",
            mcview_views::sequence::report(graph_ref, cfg_ref, &outcome)
        );
        return;
    }

    if let Some(route_name) = &args.route.clone() {
        let ws_root = config_dir_abs(&cfg_path);
        let ws = ws_root.join("mcview.workspace.toml");
        if !ws.exists() {
            eprintln!(
                "  {} is missing — that is where [[routes]] are declared",
                ws.display()
            );
            std::process::exit(1);
        }
        let text = std::fs::read_to_string(&ws).unwrap_or_else(|e| {
            eprintln!("{e}");
            std::process::exit(1);
        });
        let doc: toml::Value = toml::from_str(&text).unwrap_or_else(|e| {
            eprintln!("{e}");
            std::process::exit(1);
        });
        let decl: Vec<toml::Value> = doc
            .get("routes")
            .and_then(toml::Value::as_array)
            .cloned()
            .unwrap_or_default();
        let elegido = decl
            .iter()
            .find(|d| d.get("name").and_then(toml::Value::as_str) == Some(route_name.as_str()));
        let Some(elegido) = elegido else {
            let names: Vec<String> = decl
                .iter()
                .map(|d| py_repr(d.get("name").and_then(toml::Value::as_str).unwrap_or("")))
                .collect();
            eprintln!("  declared routes: {}", names.join(", "));
            std::process::exit(1);
        };
        let rsrc = elegido
            .get("src")
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let rdst = elegido
            .get("dst")
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let weave = match Index::weave_for(&ws_root) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        };
        let outcome = mcview_views::route::trace_weave(&weave, &rsrc, &rdst);
        if args.json {
            let out = match &outcome {
                mcview_views::route::RouteOutcome::Error(e) => {
                    serde_json::json!({"error": e})
                }
                mcview_views::route::RouteOutcome::Trace(r) => {
                    serde_json::json!({
                        "src": r.src,
                        "dst": r.dst,
                        "inside": r.inside,
                        "origin": r.origin,
                        "sink": r.sink,
                        "symbols": r.symbols,
                        "projects": r.projects,
                        "chokepoints": r.chokepoints,
                        "seams": r.seams,
                        "shortest_path": r.shortest_path,
                    })
                }
            };
            println!("{}", serde_json::to_string_pretty(&out).unwrap());
            return;
        }
        if args.html {
            if let mcview_views::route::RouteOutcome::Trace(r) = &outcome {
                let (wgraph, wpcfg) = Index::weave_views(&weave);
                let wrank = mcview_views::heatmap::pagerank(&wgraph, &wpcfg);
                let status_map = status_map_from(weave.levels());
                let origin_set: BTreeSet<String> = r.origin.iter().cloned().collect();
                let inside_set: BTreeSet<String> = r.inside.iter().cloned().collect();
                let mut modelo = mcview_views::atlas::build(
                    &wgraph,
                    &wpcfg,
                    &wrank,
                    &status_map,
                    &origin_set,
                    Some(&inside_set),
                    None,
                    "depth",
                );
                modelo.project = format!("{route_name}: {rsrc} → {rdst}");
                println!("{}", mcview_views::canvas::page(&modelo));
                return;
            }
        }
        println!("{}", mcview_views::route::report_weave(&weave, &outcome));
        return;
    }

    if args.atlas && args.workshop {
        let modelo = match Index::workshop_for(&config_dir_abs(&cfg_path)) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        };
        if args.json {
            println!("{}", serde_json::to_string(&modelo).unwrap());
            return;
        }
        let title = modelo
            .get("project")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let datos = serde_json::to_string(&modelo).unwrap();
        println!("{}", mcview_views::canvas::page_datos(&title, &datos));
        return;
    }

    if args.atlas {
        let status_map = status_map_from(&census.levels);
        let mut roots: BTreeSet<String> = vgraph
            .product_roots
            .iter()
            .filter(|r| {
                vgraph
                    .symbol(r)
                    .map(|s| pcfg.is_product(&s.file))
                    .unwrap_or(false)
            })
            .cloned()
            .collect();
        let mut only: Option<BTreeSet<String>> = None;
        let mut seam: Option<mcview_views::atlas::Seam> = None;
        if let Some(surface) = &args.origin {
            let sr = mcview_views::atlas::from_surface(vgraph, &pcfg, surface);
            if let Some(err) = sr.error {
                eprintln!("  {err}");
                std::process::exit(1);
            }
            roots = sr.entries;
            only = Some(sr.reachable);
            seam = sr.seam;
        }
        let modelo = mcview_views::atlas::build(
            vgraph,
            &pcfg,
            &rank,
            &status_map,
            &roots,
            only.as_ref(),
            seam.as_ref(),
            "layer",
        );
        let mut v = serde_json::to_value(&modelo).unwrap();
        if let serde_json::Value::Object(obj) = &mut v {
            obj.insert(
                "surface".to_owned(),
                serde_json::to_value(&args.origin).unwrap(),
            );
        }
        if args.json {
            println!("{}", serde_json::to_string(&v).unwrap());
            return;
        }
        let datos = serde_json::to_string(&v).unwrap();
        println!(
            "{}",
            mcview_views::canvas::page_datos(&modelo.project, &datos)
        );
        return;
    }

    if args.map {
        let rows = mcview_views::heatmap::by_file(&vgraph, &rank);
        let conc = mcview_views::heatmap::concentration(&rows);
        print_map(&pcfg.name, &rows, &conc, !pcfg.modules.is_empty(), args.json);
        return;
    }

    // `--status`: espejo de la rama homónima de `mcview.py` — lista un
    // nivel (`--status DEAD_CANDIDATE [--limit N] [--json]`); quien está
    // probado en runtime sale `ALIVE_PROVEN`. En `DEAD_CANDIDATE` además
    // ordenan primero las dos señales de T-RUST-18O (resto de
    // refactorización, chequeo sin conectar) y salen como campo `señal`
    // en el JSON. Sin señal el orden relativo no cambia (archivo, id).
    // T-RUST-18S afina 'chequeo': solo funciones/métodos a mano no-test,
    // doc solo en su primera línea.
    if let Some(status) = &args.status {
        // Ficha propia (sin pedir prestado el grafo) para poder leer los
        // hechos del índice después sin pelear con el borrow.
        struct Ficha {
            name: String,
            kind: String,
            file: String,
            line: u32,
            end: u32,
        }
        impl Ficha {
            fn loc(&self) -> String {
                format!("{}:{}", self.file, self.line)
            }
        }
        let fichas: BTreeMap<String, Ficha> = vgraph
            .symbols
            .iter()
            .map(|s| {
                (
                    s.id.clone(),
                    Ficha {
                        name: s.name.clone(),
                        kind: s.kind.clone(),
                        file: s.file.clone(),
                        line: s.line,
                        end: s.end,
                    },
                )
            })
            .collect();
        let mut chosen: Vec<&String> = census
            .levels
            .get(status)
            .map(|ids| ids.iter().collect())
            .unwrap_or_default();
        // T-RUST-18K (área `generated`, M-417): los DEAD_CANDIDATE de código
        // generado no se listan; se cuentan aparte con su línea. El grafo
        // los conserva, así que lo que solo el generado usa sigue vivo.
        let mut omitidos_generado = 0usize;
        if status == "DEAD_CANDIDATE" {
            let mut fuera = Vec::new();
            let mut dentro = Vec::new();
            for sid in chosen {
                let es_generado = fichas
                    .get(sid.as_str())
                    .map(|s| generated.contains(s.file.as_str()))
                    .unwrap_or(false);
                if es_generado {
                    fuera.push(sid);
                } else {
                    dentro.push(sid);
                }
            }
            omitidos_generado = fuera.len();
            chosen = dentro;
        }
        // Señales solo sobre DEAD_CANDIDATE: la candidatura la decide el
        // grafo y aquí no se toca.
        let mut senal: BTreeMap<String, mcview_views::signals::Senal> = BTreeMap::new();
        if status == "DEAD_CANDIDATE" {
            use mcview_views::signals::Senal;
            let facts = index.facts().clone();
            let muertos: BTreeSet<String> = chosen.iter().map(|s| (*s).clone()).collect();
            let mut esqueletos: BTreeMap<String, String> = BTreeMap::new();
            for (id, f) in &fichas {
                if f.kind != "function" {
                    continue;
                }
                if let Some(esq) = facts.get(&f.file).and_then(|ff| {
                    ff.skeletons
                        .iter()
                        .find(|e| e.line == f.line && e.name == f.name)
                        .and_then(|e| e.skeleton.clone())
                }) {
                    esqueletos.insert(id.clone(), esq);
                }
            }
            let min = facts_cfg.min_statements.max(0) as usize;
            let vivos: BTreeSet<String> = esqueletos
                .iter()
                .filter(|(id, _)| !muertos.contains(*id) || proven.contains(*id))
                .map(|(_, esq)| esq.clone())
                .collect();
            for id in mcview_views::signals::resto_ids(&esqueletos, &muertos, &vivos, min) {
                senal.insert(id, Senal::Resto);
            }
            let mut fuentes: BTreeMap<&str, String> = BTreeMap::new();
            for sid in &muertos {
                if senal.contains_key(sid.as_str()) {
                    continue;
                }
                let Some(f) = fichas.get(sid.as_str()) else {
                    continue;
                };
                // T-RUST-18S: 'chequeo' solo para funciones y métodos en
                // archivos a mano: fuera const/static/tipos (regla 1),
                // fuera tests por nombre o archivo (regla 2) y fuera
                // código generado — 18K ya lo aparta de `muertos`, este
                // guarda es cinturón (regla 4).
                if !mcview_views::signals::es_funcion(&f.kind) {
                    continue;
                }
                if mcview_views::signals::es_test(&f.name, &f.file) {
                    continue;
                }
                if generated.contains(f.file.as_str()) {
                    continue;
                }
                if mcview_views::signals::nombre_chequeo(&f.name) {
                    senal.insert((*sid).clone(), Senal::Chequeo);
                    continue;
                }
                let src = fuentes.entry(f.file.as_str()).or_insert_with(|| {
                    std::fs::read_to_string(facts_cfg.root.join(&f.file)).unwrap_or_default()
                });
                // T-RUST-18S regla 3: el doc solo cuenta en su primera línea.
                let primera = mcview_views::signals::primera_doc(src, f.line, f.end);
                if mcview_views::signals::doc_chequeo(&primera) {
                    senal.insert((*sid).clone(), Senal::Chequeo);
                }
            }
        }
        chosen.sort_by(|a, b| {
            let (ra, rb) = (
                senal.get(*a).map(|s| s.rango()).unwrap_or(u8::MAX),
                senal.get(*b).map(|s| s.rango()).unwrap_or(u8::MAX),
            );
            let (fa, fb) = (
                fichas.get(*a).map(|s| s.file.as_str()).unwrap_or(""),
                fichas.get(*b).map(|s| s.file.as_str()).unwrap_or(""),
            );
            ra.cmp(&rb).then_with(|| fa.cmp(fb)).then_with(|| a.cmp(b))
        });
        let limit = usize::try_from(args.limit.max(0)).unwrap_or(usize::MAX);
        if args.json {
            let rows: Vec<serde_json::Value> = chosen
                .iter()
                .take(limit)
                .filter_map(|sid| {
                    fichas.get(*sid).map(|s| {
                        serde_json::json!({
                            "name": s.name,
                            "kind": s.kind,
                            "loc": s.loc(),
                            "status": if proven.contains(*sid) {
                                "ALIVE_PROVEN"
                            } else {
                                status.as_str()
                            },
                            "señal": senal.get(*sid).map(|x| x.as_str()),
                        })
                    })
                })
                .collect();
            if status == "DEAD_CANDIDATE" && omitidos_generado > 0 {
                // El stdout sigue siendo el array de siempre (contrato
                // intacto); el conteo aparte va a stderr.
                eprintln!("  {omitidos_generado} en código generado (omitidos)");
            }
            println!("{}", serde_json::to_string_pretty(&rows).unwrap());
        } else {
            println!("{status} — {}", glosa(status));
            println!("  {} symbols\n", chosen.len());
            for sid in chosen.iter().take(limit) {
                if let Some(s) = fichas.get(*sid) {
                    let mark = if proven.contains(*sid) {
                        "  [EXECUTED]"
                    } else {
                        ""
                    };
                    let tag = match senal.get(*sid) {
                        Some(mcview_views::signals::Senal::Resto) => "  [resto]",
                        Some(mcview_views::signals::Senal::Chequeo) => "  [chequeo]",
                        None => "",
                    };
                    println!("  {:8} {:34} {}{}{}", s.kind, s.name, s.loc(), mark, tag);
                }
            }
            if omitidos_generado > 0 {
                println!("  {omitidos_generado} en código generado (omitidos)");
            }
        }
        return;
    }

    print_summary(
        &pcfg.name,
        census.symbols,
        nfiles,
        elapsed,
        &census.reasons,
        &census.levels,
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
