//! Paridad contra el golden de T-RUST-01 (`crates/facts/tests/golden/`):
//! los hechos exportados (`facts.json`) más la config congelada del corpus
//! (`crates/extract/tests/corpus/corpus.toml`, la Python que el oráculo leyó;
//! desde T-RUST-13A el `mcview.toml` vivo es el mapa Rust) construyen
//! el grafo esperado (`graph.json`) campo a campo. Los fingerprints de
//! skeleton/blocks no van en ese golden; los cubre `tests/parity.rs`
//! contra su oráculo.

use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mcview_facts::{Config, FileFacts};
use mcview_graph::{build, pagerank, AMORTIGUACION};

#[derive(Deserialize)]
struct GoldenSymbol {
    id: String,
    name: String,
    kind: String,
    file: String,
    line: i64,
    end: i64,
}

#[derive(Deserialize)]
struct GoldenWeight {
    from: String,
    to: String,
    weight: f64,
}

#[derive(Deserialize)]
struct GoldenPagerank {
    id: String,
    mass: f64,
}

#[derive(Deserialize)]
struct GoldenGraph {
    symbols: Vec<GoldenSymbol>,
    edges: BTreeMap<String, Vec<String>>,
    strong_edges: BTreeMap<String, Vec<String>>,
    weights: Vec<GoldenWeight>,
    call_order: BTreeMap<String, Vec<(i64, String)>>,
    branches: BTreeMap<String, String>,
    module_refs: BTreeMap<String, Vec<String>>,
    strong_module_refs: BTreeMap<String, Vec<String>>,
    roots: Vec<String>,
    product_roots: Vec<String>,
    reasons: BTreeMap<String, i64>,
    roots_by_reason: BTreeMap<String, Vec<String>>,
    levels: BTreeMap<String, Vec<String>>,
    pagerank: Vec<GoldenPagerank>,
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn to_sets(m: &BTreeMap<String, Vec<String>>) -> BTreeMap<String, BTreeSet<String>> {
    m.iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| (k.clone(), v.iter().cloned().collect()))
        .collect()
}

fn nonempty(m: &BTreeMap<String, BTreeSet<String>>) -> BTreeMap<String, BTreeSet<String>> {
    m.iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

#[test]
fn grafo_desde_hechos_del_contrato_coincide_con_graph_json() {
    let golden_dir = repo_root().join("crates/facts/tests/golden");
    let facts_text = std::fs::read_to_string(golden_dir.join("facts.json")).expect("facts.json");
    let facts: BTreeMap<String, FileFacts> =
        serde_json::from_str(&facts_text).expect("facts.json es el contrato");
    let graph_text = std::fs::read_to_string(golden_dir.join("graph.json")).expect("graph.json");
    let expected: GoldenGraph = serde_json::from_str(&graph_text).expect("graph.json parsea");

    let cfg = Config::load(
        &repo_root().join("crates/extract/tests/corpus/corpus.toml"),
    )
    .expect("config congelada del corpus");
    let graph = build(&facts, &cfg);

    // symbols (id, name, kind, file, line, end)
    let got_symbols: BTreeMap<String, (String, String, String, i64, i64)> = graph
        .symbols
        .iter()
        .map(|(id, s)| {
            (
                id.clone(),
                (s.name.clone(), s.kind.clone(), s.file.clone(), s.line, s.end),
            )
        })
        .collect();
    let want_symbols: BTreeMap<String, (String, String, String, i64, i64)> = expected
        .symbols
        .iter()
        .map(|s| {
            (
                s.id.clone(),
                (s.name.clone(), s.kind.clone(), s.file.clone(), s.line, s.end),
            )
        })
        .collect();
    assert_eq!(got_symbols.len(), want_symbols.len(), "conteo de símbolos");
    assert_eq!(got_symbols, want_symbols, "símbolos campo a campo");

    assert_eq!(nonempty(&graph.edges), to_sets(&expected.edges), "edges");
    assert_eq!(
        nonempty(&graph.strong_edges),
        to_sets(&expected.strong_edges),
        "strong_edges"
    );
    assert_eq!(
        nonempty(&graph.module_refs),
        to_sets(&expected.module_refs),
        "module_refs"
    );
    assert_eq!(
        nonempty(&graph.strong_module_refs),
        to_sets(&expected.strong_module_refs),
        "strong_module_refs"
    );

    // weights: exactos (misma secuencia de sumas por clave).
    let got_weights: BTreeMap<(String, String), f64> = graph
        .weights
        .iter()
        .map(|(k, w)| (k.clone(), *w))
        .collect();
    assert_eq!(got_weights.len(), expected.weights.len(), "conteo de pesos");
    // Pesos bit exactos: el golden guarda los decimales `repr` de Python y
    // el parseo es el redondeo al f64 más cercano (`float_roundtrip`).
    let mut weight_diffs: Vec<String> = Vec::new();
    for w in &expected.weights {
        let got = got_weights[&(w.from.clone(), w.to.clone())];
        if got != w.weight {
            weight_diffs.push(format!("{} -> {} rust={got:?} golden={:?}", w.from, w.to, w.weight));
        }
    }
    assert!(
        weight_diffs.is_empty(),
        "pesos no bit-exactos ({}): {}",
        weight_diffs.len(),
        weight_diffs[..weight_diffs.len().min(10)].join("; ")
    );

    // call_order: el golden trae clave por símbolo (vacías incluidas).
    let want_call_order: BTreeMap<String, Vec<(i64, String)>> = expected
        .call_order
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    assert_eq!(graph.call_order, want_call_order, "call_order");
    assert_eq!(graph.branches, expected.branches, "branches");

    assert_eq!(
        graph.roots.iter().cloned().collect::<Vec<_>>(),
        expected.roots,
        "roots"
    );
    assert_eq!(
        graph
            .product_roots
            .iter()
            .cloned()
            .collect::<Vec<String>>(),
        expected.product_roots,
        "product_roots"
    );
    assert_eq!(graph.reasons, expected.reasons, "reasons");
    assert_eq!(
        nonempty(&graph.roots_by_reason),
        to_sets(&expected.roots_by_reason),
        "roots_by_reason"
    );
    assert_eq!(graph.levels(), to_sets(&expected.levels), "levels");

    // PageRank del golden: ranking descendente, solo producto.
    let got = pagerank(&graph, &cfg, AMORTIGUACION, true);
    assert_eq!(got.len(), expected.pagerank.len(), "nodos en pagerank");
    let want: BTreeMap<String, f64> = expected
        .pagerank
        .iter()
        .map(|p| (p.id.clone(), p.mass))
        .collect();
    let mut max_rel = 0.0f64;
    let mut worst = String::new();
    for (sid, w) in &want {
        let have = got[sid];
        let rel = if *w != 0.0 {
            (have - w).abs() / w.abs()
        } else {
            (have - w).abs()
        };
        if rel > max_rel {
            max_rel = rel;
            worst = sid.clone();
        }
    }
    let ranking = |m: &BTreeMap<String, f64>| -> Vec<String> {
        let mut v: Vec<(&String, &f64)> = m.iter().collect();
        v.sort_by(|a, b| b.1.partial_cmp(a.1).unwrap().then(a.0.cmp(b.0)));
        v.iter().map(|(k, _)| (*k).clone()).collect()
    };
    assert_eq!(
        ranking(&got),
        expected
            .pagerank
            .iter()
            .map(|p| p.id.clone())
            .collect::<Vec<_>>(),
        "orden del ranking pagerank del golden"
    );
    eprintln!(
        "golden graph.json: simbolos={} edges={} strong_edges={} pesos={} \
         call_order={} branches={} module_refs={} strong_module_refs={} \
         roots={} product_roots={} pagerank_nodos={} max_desvio_relativo={max_rel:e} en {worst}",
        expected.symbols.len(),
        expected.edges.values().map(|v| v.len()).sum::<usize>(),
        expected.strong_edges.values().map(|v| v.len()).sum::<usize>(),
        expected.weights.len(),
        expected.call_order.values().map(|v| v.len()).sum::<usize>(),
        expected.branches.len(),
        expected.module_refs.values().map(|v| v.len()).sum::<usize>(),
        expected.strong_module_refs.values().map(|v| v.len()).sum::<usize>(),
        expected.roots.len(),
        expected.product_roots.len(),
        expected.pagerank.len(),
    );
    assert!(
        max_rel <= 1e-9,
        "desvío relativo máximo {max_rel:e} en {worst} supera 1e-9"
    );
}
