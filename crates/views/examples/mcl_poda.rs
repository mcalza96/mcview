//! Before/after measurement for T-RUST-05G2: the same `_mcl_on` with
//! (`Some(PodaMcl)`) and without (`None`) the standard prune, over the
//! same input and method. Prints elapsed time, iterations, converged nnz
//! and the group-size sequence per configuration, plus whether the two
//! partitions hold exactly the same symbol sets.
//!
//! Inputs (no Python tree touched): `crates/facts/tests/golden/graph.json`
//! (this repo) and `crates/facts/tests/golden/ts_fixture_graph.json`
//! (T-RUST-01 fixture), with the 05G oracle config for the repo graph.
//! Usage: `mcl_poda [top_k] [umbral]` (defaults: the measured config).

use mcview_views::communities::{adjacency, mcl_on_run, nodes_of, PodaMcl};
use mcview_views::graph::Graph;
use mcview_views::ProjectConfig;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Instant;

/// Measured configuration (mirrored in `tests/mcl_poda.rs` and the report).
pub const UMBRAL_PODA: f64 = 1e-5;
pub const TOP_K_PODA: usize = 100;

const INFLATION: f64 = 1.4;
const ITERACIONES: usize = 20;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load_graph(name: &str) -> Graph {
    let path = repo_root().join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name} deserialize: {e}"))
}

fn oracle_config() -> ProjectConfig {
    let path = repo_root().join("crates/views/tests/golden/numeric/numeric.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing oracle {}: {e}", path.display()));
    let v: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("numeric.json parse: {e}"));
    serde_json::from_value(v["config"].clone())
        .unwrap_or_else(|e| panic!("oracle config deserialize: {e}"))
}

fn canon(groups: &[Vec<String>]) -> BTreeSet<BTreeSet<String>> {
    groups.iter().map(|g| g.iter().cloned().collect()).collect()
}

fn run_case(label: &str, graph: &Graph, cfg: &ProjectConfig, poda: Option<PodaMcl>) {
    let nodes = nodes_of(graph, cfg);
    let a = adjacency(graph, &nodes);
    let t0 = Instant::now();
    let run = mcl_on_run(&a, &nodes, INFLATION, ITERACIONES, 1e-5, poda);
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    let sizes: Vec<usize> = run.grupos.iter().map(|g| g.len()).collect();
    let cfg_txt = match poda {
        Some(p) => format!("con-poda(umbral={},top_k={})", p.umbral, p.top_k),
        None => "sin-poda".to_string(),
    };
    println!(
        "{label} {cfg_txt}: nodos={} inflation={INFLATION} iteraciones={} elapsed_ms={ms:.1} nnz={} grupos={} sizes={sizes:?}",
        nodes.len(),
        run.iteraciones,
        run.nnz,
        run.grupos.len(),
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let top_k: usize = args.get(1).map(|s| s.parse().expect("top_k")).unwrap_or(TOP_K_PODA);
    let umbral: f64 = args.get(2).map(|s| s.parse().expect("umbral")).unwrap_or(UMBRAL_PODA);
    let poda = Some(PodaMcl { umbral, top_k });
    let cfg = oracle_config();
    let repo = load_graph("crates/facts/tests/golden/graph.json");
    let ts = load_graph("crates/facts/tests/golden/ts_fixture_graph.json");

    // Timing runs (each case separately so shells can repeat per config).
    run_case("repo", &repo, &cfg, None);
    run_case("repo", &repo, &cfg, poda);
    run_case("ts", &ts, &cfg, None);
    run_case("ts", &ts, &cfg, poda);

    // Group identity (same method, same input, both configs).
    for (label, graph) in [("repo", &repo), ("ts", &ts)] {
        let nodes = nodes_of(graph, &cfg);
        let a = adjacency(graph, &nodes);
        let sin = mcl_on_run(&a, &nodes, INFLATION, ITERACIONES, 1e-5, None);
        let con = mcl_on_run(&a, &nodes, INFLATION, ITERACIONES, 1e-5, poda);
        println!(
            "{label} identidad: {} (sin={} con={} nnz-sin={} nnz-con={})",
            if canon(&sin.grupos) == canon(&con.grupos) {
                "IGUALES"
            } else {
                "DIFIEREN"
            },
            sin.grupos.len(),
            con.grupos.len(),
            sin.nnz,
            con.nnz,
        );
    }
}
