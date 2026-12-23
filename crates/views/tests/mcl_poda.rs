//! MCL: los valores por defecto, la parada temprana y la matriz de partida
//! compartida entre inflaciones.

mod common;
use common::*;
use mcview_views::communities::{adjacency, cluster, cluster_with, mcl_on, mcl_on_all, mcl_on_run, mcl_on_with, nodes_of, ClusterOptions};
use mcview_views::graph::Graph;
use mcview_views::{CsrMatrix, ProjectConfig};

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

#[test]
fn valores_por_defecto_no_cambian() {
    let cfg = oracle_config();
    let repo = load_graph("crates/facts/tests/golden/graph.json");
    let ts = load_graph("crates/facts/tests/golden/ts_fixture_graph.json");

    let def = ClusterOptions::default();
    assert_eq!(cluster_with(&repo, &cfg, &def), cluster(&repo, &cfg, 1.8));
    assert_eq!(cluster_with(&ts, &cfg, &def), cluster(&ts, &cfg, 1.8));

    for (label, graph) in [("repo", &repo), ("ts", &ts)] {
        let nodes = nodes_of(graph, &cfg);
        let a = adjacency(graph, &nodes);
        let legacy = mcl_on_with(&a, &nodes, INFLATION, ITERACIONES, THRESHOLD, 30);
        assert_eq!(
            mcl_on(&a, &nodes, INFLATION),
            legacy,
            "{label}: mcl_on defaults unchanged"
        );
    }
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
    let corto = mcl_on_run(&a, &nodes, 1.4, 20, 1e-5);
    let largo = mcl_on_run(&a, &nodes, 1.4, 200, 1e-5);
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
