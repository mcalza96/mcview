use super::Ctx;
use super::cmd_common::{config_dir_abs};
use super::cmd_seams::{is_empty, NOT_DETECTED_YET};
use std::collections::BTreeSet;
use mcview_index::Index;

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
    undetected: bool,
) {
    println!("\n  BRIDGES — {catalogs_n} projects joined by their literals\n");
    if undetected {
        println!("  {NOT_DETECTED_YET}\n");
        return;
    }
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

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let cfg_path = ctx.cfg_path.clone();
    let pcfg = ctx.pcfg.clone();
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
    let (m, bound) = mcview_views::services::reach_pair(vgraph, &declared);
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
    // Solo entran proyectos con `[seams]` declarado.
    let undetected = !cats.is_empty() && cats.values().all(is_empty);
    if undetected && (args.html || args.json) {
        eprintln!("  {NOT_DETECTED_YET}");
    }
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
    print_bridges_rows(&bridges, cats.len(), undetected);
    return;
}
}
