//! T-RUST-05G2: the optional MCL prune (`PodaMcl`, off by default).
//!
//! The measured configuration (`UMBRAL_PODA`, `TOP_K_PODA`, mirrored in
//! the T-RUST-05G2 report): same threshold as the
//! unpruned baseline, so the only delta is the top-k cap per column.
//! Scan that fixed it (fusion graph with main cf084b7, 319 repo nodes,
//! `_mcl_on` 1.4 / 20 iters, same method both sides): top_k ≤102 differ,
//! 103 preserves (103/104/105/110/115/120/150/200/300 verified); umbral
//! 1e-5 is the unpruned baseline threshold, so the only delta is the
//! top-k cap per column. `None` (default) is byte-for-byte the
//! T-RUST-05G behaviour. (Delivery graph had 306 nodes with the boundary
//! at 95/100; main's growth moved it to 102/103; the three new RSProject
//! transport methods of T-RUST-04S moved it to 103/104.)

mod common;
use common::*;
use mcview_views::communities::{adjacency, cluster, cluster_with, mcl_on, mcl_on_all, mcl_on_run, mcl_on_with, mcl_on_with_poda, nodes_of, ClusterOptions, PodaMcl};
use mcview_views::graph::Graph;
use mcview_views::{CsrMatrix, ProjectConfig};
use std::collections::BTreeSet;


/// Measured configuration: declared here, in the example, and in the report.
pub const UMBRAL_PODA: f64 = 1e-5;
pub const TOP_K_PODA: usize = 104;

/// Destructive probe: measured to break group identity on the repo graph,
/// so the identity test below is not vacuous (if pruning ever became a
/// no-op, this test fails).
pub const TOP_K_DESTRUCTIVO: usize = 5;

const INFLATION: f64 = 1.4;
const ITERACIONES: usize = 20;
const THRESHOLD: f64 = 1e-5;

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

fn sizes(groups: &[Vec<String>]) -> Vec<usize> {
    groups.iter().map(|g| g.len()).collect()
}

#[test]
fn poda_desactivada_es_legacy() {
    let cfg = oracle_config();
    let repo = load_graph("crates/facts/tests/golden/graph.json");
    let ts = load_graph("crates/facts/tests/golden/ts_fixture_graph.json");

    // `ClusterOptions::default()` carries `poda_mcl: None`: identical calls.
    let def = ClusterOptions::default();
    assert_eq!(def.poda_mcl, None, "prune option defaults to off");
    assert_eq!(cluster_with(&repo, &cfg, &def), cluster(&repo, &cfg, 1.8));
    assert_eq!(cluster_with(&ts, &cfg, &def), cluster(&ts, &cfg, 1.8));

    // `_mcl_on` with `None` is the legacy threshold-only path.
    for (label, graph) in [("repo", &repo), ("ts", &ts)] {
        let nodes = nodes_of(graph, &cfg);
        let a = adjacency(graph, &nodes);
        let legacy = mcl_on_with(&a, &nodes, INFLATION, ITERACIONES, THRESHOLD, 30);
        assert_eq!(
            mcl_on_with_poda(&a, &nodes, INFLATION, ITERACIONES, THRESHOLD, None),
            legacy,
            "{label}: default-off must equal the T-RUST-05G path"
        );
        assert_eq!(
            mcl_on(&a, &nodes, INFLATION),
            legacy,
            "{label}: mcl_on defaults unchanged"
        );
    }
}

#[test]
fn poda_declarada_preserva_grupos() {
    let cfg = oracle_config();
    let poda = Some(PodaMcl {
        umbral: UMBRAL_PODA,
        top_k: TOP_K_PODA,
    });
    for (label, name) in [
        ("repo", "crates/facts/tests/golden/graph.json"),
        ("ts", "crates/facts/tests/golden/ts_fixture_graph.json"),
    ] {
        let graph = load_graph(name);
        let nodes = nodes_of(&graph, &cfg);
        let a = adjacency(&graph, &nodes);
        let sin = mcl_on_run(&a, &nodes, INFLATION, ITERACIONES, THRESHOLD, None);
        let con = mcl_on_run(&a, &nodes, INFLATION, ITERACIONES, THRESHOLD, poda);
        println!(
            "{label}: sin nnz={} grupos={} sizes={:?} | con nnz={} grupos={} sizes={:?}",
            sin.nnz,
            sin.grupos.len(),
            sizes(&sin.grupos),
            con.nnz,
            con.grupos.len(),
            sizes(&con.grupos),
        );
        assert_eq!(con.iteraciones, ITERACIONES);
        assert_eq!(
            canon(&con.grupos),
            canon(&sin.grupos),
            "{label}: pruned partition must hold the same symbol sets"
        );
        assert_eq!(
            sizes(&con.grupos),
            sizes(&sin.grupos),
            "{label}: same size sequence"
        );
    }
}

#[test]
fn poda_agresiva_cambia_grupos() {
    // Sensitivity probe (repo graph): top_k=5 breaks identity, so the
    // test above can actually fail if pruning ever stops applying.
    let cfg = oracle_config();
    let graph = load_graph("crates/facts/tests/golden/graph.json");
    let nodes = nodes_of(&graph, &cfg);
    let a = adjacency(&graph, &nodes);
    let sin = mcl_on_run(&a, &nodes, INFLATION, ITERACIONES, THRESHOLD, None);
    let con = mcl_on_run(
        &a,
        &nodes,
        INFLATION,
        ITERACIONES,
        THRESHOLD,
        Some(PodaMcl {
            umbral: UMBRAL_PODA,
            top_k: TOP_K_DESTRUCTIVO,
        }),
    );
    assert_ne!(
        canon(&con.grupos),
        canon(&sin.grupos),
        "top_k=5 must disturb the repo partition (probe sensitivity)"
    );
}

/// T-OPT-06: la parada temprana (iterado idéntico bit a bit al anterior)
/// no cambia el resultado: 20 pasos y 200 dan lo mismo, y el corto paró
/// antes de 20.
#[test]
fn parada_temprana_no_cambia_el_resultado() {
    let n = 3usize;
    let triplets: Vec<(usize, usize, f64)> = (0..n)
        .flat_map(|i| (0..n).filter(move |&j| i != j).map(move |j| (i, j, 1.0)))
        .collect();
    let a = CsrMatrix::from_triplets(n, n, &triplets);
    let nodes: Vec<String> = (0..n).map(|i| format!("n{i}")).collect();
    let corto = mcl_on_run(&a, &nodes, 1.4, 20, 1e-5, None);
    let largo = mcl_on_run(&a, &nodes, 1.4, 200, 1e-5, None);
    assert_eq!(corto.iteraciones, 20, "el campo pedido no cambia");
    assert!(corto.corridas < 20, "converge antes de 20: {}", corto.corridas);
    assert_eq!(corto.grupos, largo.grupos);
    assert_eq!(corto.nnz, largo.nnz);
}

/// T-OPT-06: compartir la matriz de partida entre inflaciones no cambia
/// ninguna partición.
#[test]
fn mcl_on_all_es_mcl_on_por_inflacion() {
    let cfg = oracle_config();
    let graph = load_graph("crates/facts/tests/golden/graph.json");
    let nodes = nodes_of(&graph, &cfg);
    let a = adjacency(&graph, &nodes);
    let inflaciones = [1.2, 1.4];
    let todas = mcl_on_all(&a, &nodes, &inflaciones);
    for (i, infl) in inflaciones.iter().enumerate() {
        assert_eq!(todas[i], mcl_on(&a, &nodes, *infl), "inflation {infl}");
    }
}
