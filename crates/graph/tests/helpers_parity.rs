//! Paridad de `paths`/`contracts`/`markov` contra el oráculo único
//! (`selfcheck/oracle_dump.py → crates/facts/tests/golden/graph_helpers.json`,
//! T-RUST-03D).
//!
//! El grafo se reconstruye desde los hechos del golden compartido
//! (`facts.json` + config congelada del corpus en
//! `crates/extract/tests/corpus/corpus.toml`; desde T-RUST-13A el
//! `mcview.toml` vivo es el mapa Rust); todo lo demás sale del golden
//! extendido: las ENTRADAS (sinks/roots/top, pares de contratos,
//! entry/damping) se releen del golden y las SALIDAS se recomputan en
//! Rust y se comparan campo a campo. Nada de generador propio.
//!
//! Tolerancias: los conteos, ids, órdenes y veredictos son exactos; los
//! floats de `transitions`/`expected_visits`/`decisions` admiten desvío
//! relativo ≤ 1e-9 (la suma flotante en orden canónico difiere en los
//! últimos bits de la de Python, que suma en orden de inserción).

mod common;
use common::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use mcview_facts::Config;
use mcview_graph::contracts::{self, Kind};
use mcview_graph::{markov, build, paths};



fn facts() -> BTreeMap<String, mcview_facts::FileFacts> {
    let path = repo_root().join("crates/facts/tests/golden/facts.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing golden {}: {e}", path.display()));
    serde_json::from_str(&text).expect("facts.json es el contrato")
}

fn corpus_config() -> Config {
    Config::load(&repo_root().join("crates/extract/tests/corpus/corpus.toml"))
        .expect("config congelada del corpus")
}

#[derive(Deserialize)]
struct PathsGolden {
    sinks: Vec<String>,
    roots: Vec<String>,
    top: usize,
    paths: Vec<Vec<String>>,
}

#[derive(Deserialize)]
struct GuardGolden {
    id: String,
    name: String,
    loc: String,
    fraccion: f64,
    en: usize,
    from: usize,
}

#[derive(Deserialize)]
struct GuardsGolden {
    threshold: f64,
    guards: Vec<GuardGolden>,
}

#[derive(Deserialize)]
struct ContractGolden {
    name: String,
    src: Vec<String>,
    dst: Vec<String>,
    kind: String,
    guarantee: Vec<String>,
    verdict: String,
    path: Option<Vec<String>>,
    evidence: Option<String>,
    why: Option<String>,
}

#[derive(Deserialize)]
struct MarkovGolden {
    seams: Vec<(String, String)>,
    transitions: BTreeMap<String, Vec<(String, f64)>>,
    visits: VisitsGolden,
    decisions: DecisionsGolden,
    forks: Vec<ForkGolden>,
}

#[derive(Deserialize)]
struct VisitsGolden {
    entry: Vec<String>,
    damping: f64,
    visits: BTreeMap<String, f64>,
}

#[derive(Deserialize)]
struct DecisionGolden {
    id: String,
    branches: Vec<(String, f64)>,
    largest: f64,
    weight: f64,
}

#[derive(Deserialize)]
struct DecisionsGolden {
    threshold: f64,
    min_branches: usize,
    decisions: Vec<DecisionGolden>,
}

#[derive(Deserialize)]
struct ForkOptionGolden {
    branch: String,
    targets: Vec<String>,
}

#[derive(Deserialize)]
struct ForkGolden {
    id: String,
    conditional: String,
    options: Vec<ForkOptionGolden>,
}

#[derive(Deserialize)]
struct HelpersGolden {
    paths: PathsGolden,
    guards: GuardsGolden,
    contracts: Vec<ContractGolden>,
    markov: MarkovGolden,
}

fn golden() -> HelpersGolden {
    let path = repo_root().join("crates/facts/tests/golden/graph_helpers.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing golden {}: {e}", path.display()));
    serde_json::from_str(&text).expect("graph_helpers.json válido")
}

fn rel(a: f64, b: f64) -> f64 {
    if b != 0.0 { (a - b).abs() / b.abs() } else { (a - b).abs() }
}

#[test]
fn paths_y_guardas_identicos() {
    let g = golden();
    let graph = build(&facts(), &corpus_config());
    let sinks: BTreeSet<String> = g.paths.sinks.into_iter().collect();
    let roots: BTreeSet<String> = g.paths.roots.into_iter().collect();
    let got = paths::paths_to(&graph, &sinks, &roots, g.paths.top);
    assert_eq!(got.len(), g.paths.paths.len(), "conteo de caminos");
    assert_eq!(got, g.paths.paths, "caminos campo a campo");
    let got_guards = paths::discovered_guards(&graph, &got, g.guards.threshold);
    assert_eq!(got_guards.len(), g.guards.guards.len(), "conteo de guardas");
    for (have, want) in got_guards.iter().zip(&g.guards.guards) {
        assert_eq!(have.id, want.id);
        assert_eq!(have.name, want.name, "nombre de {}", want.id);
        assert_eq!(have.loc, want.loc, "loc de {}", want.id);
        assert_eq!(have.fraccion, want.fraccion, "fracción de {}", want.id);
        assert_eq!(have.en, want.en);
        assert_eq!(have.from, want.from);
    }
    eprintln!(
        "paths: caminos={} guardas={}",
        got.len(),
        got_guards.len()
    );
}

#[test]
fn contratos_por_par_identicos() {
    let g = golden();
    let graph = build(&facts(), &corpus_config());
    assert_eq!(g.contracts.len(), 11, "pares fijos del oráculo");
    for c in &g.contracts {
        let src: BTreeSet<String> = c.src.iter().cloned().collect();
        let dst: BTreeSet<String> = c.dst.iter().cloned().collect();
        let guarantee: BTreeSet<String> = c.guarantee.iter().cloned().collect();
        let kind = Kind::parse(&c.kind).expect("kind conocido");
        let got = contracts::verify(&graph, &src, &dst, kind, &guarantee);
        assert_eq!(got.verdict, c.verdict, "veredicto de {}", c.name);
        assert_eq!(got.path, c.path, "camino de {}", c.name);
        assert_eq!(got.evidence, c.evidence, "evidencia de {}", c.name);
        assert_eq!(got.why, c.why, "porqué de {}", c.name);
    }
    let rotos = g.contracts.iter().filter(|c| c.verdict == "BROKEN").count();
    eprintln!("contracts: pares={} rotos={}", g.contracts.len(), rotos);
}

/// The numbers of `graph_helpers.json` come from the frozen graph, which still
/// split a call between homonyms of several files: the formulas are compared
/// over that same graph.
fn frozen_graph() -> mcview_graph::Graph {
    let mut g = build(&facts(), &corpus_config());
    let path = repo_root().join("crates/facts/tests/golden/graph.json");
    let text = std::fs::read_to_string(path).expect("graph.json");
    let v: serde_json::Value = serde_json::from_str(&text).expect("graph.json parses");
    let of = |k: &str| v[k].clone();
    g.edges = serde_json::from_value(of("edges")).expect("edges");
    g.strong_edges = serde_json::from_value(of("strong_edges")).expect("strong_edges");
    g.call_order = serde_json::from_value(of("call_order")).expect("call_order");
    g.weights = of("weights")
        .as_array()
        .expect("weights")
        .iter()
        .map(|w| {
            let end = |k: &str| w[k].as_str().expect("id").to_owned();
            ((end("from"), end("to")), w["weight"].as_f64().expect("weight"))
        })
        .collect();
    g
}

#[test]
fn markov_paridad_con_tolerancia_1e9() {
    let g = golden();
    let graph = frozen_graph();
    let m = &g.markov;

    assert_eq!(
        markov::seam_pairs(&graph),
        m.seams.iter().cloned().collect::<BTreeSet<_>>(),
        "seam_pairs"
    );

    let got_t = markov::transitions(&graph, None, None);
    assert_eq!(got_t.len(), m.transitions.len(), "filas de transitions");
    let mut max_rel_t = 0.0f64;
    let mut worst_t = String::new();
    for (i, want_br) in &m.transitions {
        let have_br = got_t.get(i).unwrap_or_else(|| panic!("fila {i} ausente"));
        assert_eq!(have_br.len(), want_br.len(), "ramas de {i}");
        for ((hj, hp), (wj, wp)) in have_br.iter().zip(want_br) {
            assert_eq!(hj, wj, "destino en fila {i}");
            let r = rel(*hp, *wp);
            if r > max_rel_t {
                max_rel_t = r;
                worst_t = format!("{i}->{wj}");
            }
        }
    }

    let entry: BTreeSet<String> = m.visits.entry.iter().cloned().collect();
    let got_v = markov::expected_visits(&got_t, &entry, m.visits.damping);
    assert_eq!(got_v.len(), m.visits.visits.len(), "nodos en visits");
    let mut max_rel_v = 0.0f64;
    let mut worst_v = String::new();
    for (sid, want) in &m.visits.visits {
        let have = got_v.get(sid).unwrap_or_else(|| panic!("visita {sid} ausente"));
        let r = rel(*have, *want);
        if r > max_rel_v {
            max_rel_v = r;
            worst_v = sid.clone();
        }
    }

    let got_d = markov::decisions(&got_t, &got_v, m.decisions.threshold, m.decisions.min_branches);
    assert_eq!(got_d.len(), m.decisions.decisions.len(), "conteo de decisions");
    let mut max_rel_d = 0.0f64;
    for (have, want) in got_d.iter().zip(&m.decisions.decisions) {
        assert_eq!(have.id, want.id, "orden de decisions");
        assert_eq!(have.branches.len(), want.branches.len(), "ramas de {}", want.id);
        for ((hj, _), (wj, _)) in have.branches.iter().zip(&want.branches) {
            assert_eq!(hj, wj, "rama de {}", want.id);
        }
        max_rel_d = max_rel_d.max(rel(have.largest, want.largest));
        max_rel_d = max_rel_d.max(rel(have.weight, want.weight));
        for ((_, hp), (_, wp)) in have.branches.iter().zip(&want.branches) {
            max_rel_d = max_rel_d.max(rel(*hp, *wp));
        }
    }

    let got_f = markov::forks(&graph, None);
    assert_eq!(got_f.len(), m.forks.len(), "conteo de forks");
    for (have, want) in got_f.iter().zip(&m.forks) {
        assert_eq!(have.id, want.id, "orden de forks");
        assert_eq!(have.conditional, want.conditional, "condicional de {}", want.id);
        assert_eq!(have.options.len(), want.options.len(), "opciones de {}", want.id);
        for (ho, wo) in have.options.iter().zip(&want.options) {
            assert_eq!(ho.branch, wo.branch, "rama de {}", want.id);
            assert_eq!(ho.targets, wo.targets, "objetivos de {}#{}", want.id, wo.branch);
        }
    }

    eprintln!(
        "markov: trans_filas={} visits={} decisions={} forks={} \
         max_rel(trans)={max_rel_t:e} en {worst_t} \
         max_rel(visits)={max_rel_v:e} en {worst_v} max_rel(decisions)={max_rel_d:e}",
        m.transitions.len(),
        m.visits.visits.len(),
        m.decisions.decisions.len(),
        m.forks.len(),
    );
    assert!(max_rel_t <= 1e-9, "transitions supera 1e-9");
    assert!(max_rel_v <= 1e-9, "expected_visits supera 1e-9");
    assert!(max_rel_d <= 1e-9, "decisions supera 1e-9");
}
