//! Paridad contra el oráculo único (`selfcheck/oracle_dump.py`, T-RUST-03C).
//!
//! Los hechos y el grafo esperado se leen del golden compartido
//! (`crates/facts/tests/golden/facts.json` + `graph.json`, en el contrato
//! de `mcview-facts`); la config, de la congelada del corpus
//! (`crates/extract/tests/corpus/corpus.toml`, igual que
//! `golden_parity.rs`; desde T-RUST-13A el `mcview.toml` vivo es el mapa
//! Rust); y lo que solo esta paridad necesita, del golden
//! compartido `crates/facts/tests/golden/ast.json` (AST del corpus de
//! fingerprints con la forma que consume `astx`, métodos builtin del
//! intérprete que corre el oráculo, caso fijo de `condense`).
//! Sin formas legacy: el golden compartido ya habla el contrato.

use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mcview_facts::Config;
use mcview_graph::astx::{blocks as ast_blocks, skeleton as ast_skeleton, AstMeta};
use mcview_graph::blocks::{condense, Edge as CEdge, Node as CNode};
use mcview_graph::{build, pagerank, BUILTIN_METHODS};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Cada literal numérico `"key": <número>` del texto, en orden de documento,
/// parseado con el parser std (el caveat de 1-ulp de `heatmap_parity.rs`:
/// `serde_json` difiere en 1 ulp del redondeo correcto en algunos
/// literales, y Python escribe el redondeo correcto).
fn exact_floats(text: &str, key: &str) -> Vec<f64> {
    let pat = format!("\"{key}\": ");
    text.split(&pat)
        .skip(1)
        .map(|part| {
            let lit: String = part
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == 'e' || *c == '+')
                .collect();
            lit.parse::<f64>()
                .unwrap_or_else(|e| panic!("float literal for {key}: {lit:?}: {e}"))
        })
        .collect()
}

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
struct Expected {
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
    roots_by_reason: BTreeMap<String, Vec<String>>,
    reasons: BTreeMap<String, i64>,
    levels: BTreeMap<String, Vec<String>>,
    pagerank: Vec<GoldenPagerank>,
}

#[derive(Deserialize)]
struct AstExpected {
    skeleton: Option<String>,
    blocks: Vec<(i64, String, String)>,
}

#[derive(Deserialize)]
struct AstFile {
    tree: Value,
    expected: BTreeMap<String, AstExpected>,
}

#[derive(Deserialize)]
struct AstCorpus {
    meta: AstMeta,
    files: BTreeMap<String, AstFile>,
}

#[derive(Deserialize)]
struct AstGolden {
    builtin_methods: Vec<String>,
    ast: AstCorpus,
    condense_case: CondenseCase,
}

#[derive(Deserialize)]
struct CNodeIn {
    id: String,
    name: String,
    #[serde(default)]
    pct: f64,
}

#[derive(Deserialize)]
struct CEdgeIn {
    from: String,
    to: String,
    #[serde(default = "one")]
    weight: f64,
    #[serde(default)]
    seam: bool,
    p: Option<f64>,
}

fn one() -> f64 {
    1.0
}

#[derive(Deserialize)]
struct CNodeOut {
    id: String,
    name: String,
    members: Vec<String>,
    steps: usize,
    pct: f64,
    lane: String,
    collapsed: bool,
}

#[derive(Deserialize)]
struct CEdgeOut {
    from: String,
    to: String,
    weight: f64,
    seam: bool,
    p: Option<f64>,
}

#[derive(Deserialize)]
struct CondenseCase {
    nodes: Vec<CNodeIn>,
    edges: Vec<CEdgeIn>,
    lane_of: BTreeMap<String, String>,
    forking: Vec<String>,
    expected_nodes: Vec<CNodeOut>,
    expected_edges: Vec<CEdgeOut>,
}

fn facts() -> BTreeMap<String, mcview_facts::FileFacts> {
    let path = repo_root().join("crates/facts/tests/golden/facts.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing golden {}: {e}", path.display()));
    serde_json::from_str(&text).expect("facts.json es el contrato")
}

fn graph_text() -> String {
    let path = repo_root().join("crates/facts/tests/golden/graph.json");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing golden {}: {e}", path.display()))
}

fn expected() -> Expected {
    let text = graph_text();
    let mut e: Expected =
        serde_json::from_str(&text).expect("graph.json parsea al contrato");
    // Pesos bit-exactos: el golden guarda los decimales `repr` de Python y
    // el parseo es el redondeo al f64 más cercano (`float_roundtrip`): se
    // reparan los literales con el parser std en orden de documento.
    let weights = exact_floats(&text, "weight");
    assert_eq!(weights.len(), e.weights.len(), "weight literals vs weights");
    for (entry, w) in e.weights.iter_mut().zip(weights) {
        entry.weight = w;
    }
    let masses = exact_floats(&text, "mass");
    assert_eq!(masses.len(), e.pagerank.len(), "mass literals vs pagerank");
    for (entry, m) in e.pagerank.iter_mut().zip(masses) {
        entry.mass = m;
    }
    e
}

fn ast_golden() -> AstGolden {
    let path = repo_root().join("crates/facts/tests/golden/ast.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("golden {}: {e}", path.display()));
    serde_json::from_str(&text).expect("ast.json válido")
}

fn corpus_config() -> Config {
    // T-RUST-13A: el golden se construyó con la config Python congelada del
    // corpus; el `mcview.toml` vivo ya es el mapa Rust.
    Config::load(&repo_root().join("crates/extract/tests/corpus/corpus.toml"))
        .expect("config congelada del corpus")
}

fn to_sets(m: &BTreeMap<String, Vec<String>>) -> BTreeMap<String, BTreeSet<String>> {
    m.iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| {
            (
                k.clone(),
                v.iter().filter(|s| !s.is_empty()).cloned().collect(),
            )
        })
        .collect()
}

fn nonempty(m: &BTreeMap<String, BTreeSet<String>>) -> BTreeMap<String, BTreeSet<String>> {
    m.iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

#[test]
fn builtin_methods_coinciden_con_el_interprete() {
    let g = ast_golden();
    let crate_list: BTreeSet<&str> = BUILTIN_METHODS.iter().copied().collect();
    let golden_list: BTreeSet<&str> = g.builtin_methods.iter().map(|s| s.as_str()).collect();
    assert_eq!(
        crate_list, golden_list,
        "BUILTIN_METHODS embebido vs intérprete: solo-crate={:?} solo-golden={:?}",
        crate_list.difference(&golden_list).collect::<Vec<_>>(),
        golden_list.difference(&crate_list).collect::<Vec<_>>(),
    );
    eprintln!("builtin_methods: {} métodos idénticos", golden_list.len());
}

#[test]
fn grafo_repo_completo_contra_oraculo() {
    let cfg = corpus_config();
    let graph = build(&facts(), &cfg);
    let e = expected();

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
    let want_symbols: BTreeMap<String, (String, String, String, i64, i64)> = e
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
    assert_eq!(got_symbols, want_symbols, "inventario de símbolos");

    assert_eq!(
        nonempty(&graph.edges),
        to_sets(&e.edges),
        "edges ({} esperados, {} obtenidos)",
        e.edges.values().map(|v| v.len()).sum::<usize>(),
        graph.edges.values().map(|v| v.len()).sum::<usize>()
    );
    assert_eq!(
        nonempty(&graph.strong_edges),
        to_sets(&e.strong_edges),
        "strong_edges ({} esperados, {} obtenidos)",
        e.strong_edges.values().map(|v| v.len()).sum::<usize>(),
        graph.strong_edges.values().map(|v| v.len()).sum::<usize>()
    );
    assert_eq!(
        nonempty(&graph.module_refs),
        to_sets(&e.module_refs),
        "module_refs"
    );
    assert_eq!(
        nonempty(&graph.strong_module_refs),
        to_sets(&e.strong_module_refs),
        "strong_module_refs"
    );

    // weights: igualdad exacta de float (misma secuencia de sumas por clave).
    let got_weights: BTreeMap<(String, String), f64> = graph
        .weights
        .iter()
        .map(|(k, w)| (k.clone(), *w))
        .collect();
    assert_eq!(got_weights.len(), e.weights.len(), "conteo de pesos");
    let mut max_dev = 0.0f64;
    let mut diffs: Vec<String> = Vec::new();
    for w in &e.weights {
        let got = got_weights[&(w.from.clone(), w.to.clone())];
        max_dev = max_dev.max((got - w.weight).abs());
        if got != w.weight {
            diffs.push(format!("{} -> {} rust={got:?} golden={:?}", w.from, w.to, w.weight));
        }
    }
    assert!(
        diffs.is_empty(),
        "weights exactos (max |Δ|={max_dev:e}); difieren {}: {}",
        diffs.len(),
        diffs[..diffs.len().min(10)].join("; ")
    );

    // call_order: el golden trae clave por símbolo (vacías incluidas).
    let want_call_order: BTreeMap<String, Vec<(i64, String)>> = e
        .call_order
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    assert_eq!(graph.call_order, want_call_order, "call_order");
    assert_eq!(graph.branches, e.branches, "branches");

    let got_roots: Vec<String> = graph.roots.iter().cloned().collect();
    assert_eq!(got_roots, e.roots, "roots");
    let got_product: Vec<String> = graph.product_roots.iter().cloned().collect();
    assert_eq!(got_product, e.product_roots, "product_roots");
    assert_eq!(
        nonempty(&graph.roots_by_reason),
        to_sets(&e.roots_by_reason),
        "roots_by_reason"
    );
    assert_eq!(graph.reasons, e.reasons, "reasons (conteos)");

    assert_eq!(graph.levels(), to_sets(&e.levels), "levels");

    let facts_count = facts().len();
    eprintln!(
        "paridad de grafo: archivos={facts_count} simbolos={} edges={} strong_edges={} \
         pesos={} (max|Δ|={max_dev:e}) suma_call_order={} branches={} \
         module_refs={} strong_module_refs={} roots={} product_roots={} \
         niveles={:?}",
        want_symbols.len(),
        e.edges.values().map(|v| v.len()).sum::<usize>(),
        e.strong_edges.values().map(|v| v.len()).sum::<usize>(),
        e.weights.len(),
        e.call_order.values().map(|v| v.len()).sum::<usize>(),
        e.branches.len(),
        e.module_refs.values().map(|v| v.len()).sum::<usize>(),
        e.strong_module_refs.values().map(|v| v.len()).sum::<usize>(),
        e.roots.len(),
        e.product_roots.len(),
        e.levels
            .iter()
            .map(|(k, v)| format!("{k}={}", v.len()))
            .collect::<Vec<_>>()
            .join(","),
    );
}

#[test]
fn pagerank_mismo_orden_y_valores_1e9() {
    let cfg = corpus_config();
    let graph = build(&facts(), &cfg);
    let e = expected();
    let got = pagerank(&graph, &cfg, mcview_graph::AMORTIGUACION, true);
    let exp: BTreeMap<String, f64> = e
        .pagerank
        .iter()
        .map(|p| (p.id.clone(), p.mass))
        .collect();
    let exp = &exp;
    assert_eq!(got.len(), exp.len(), "nodos en pagerank");

    let mut max_rel = 0.0f64;
    let mut worst = String::new();
    for (sid, want) in exp {
        let have = got[sid];
        let rel = if *want != 0.0 {
            (have - want).abs() / want.abs()
        } else {
            (have - want).abs()
        };
        if rel > max_rel {
            max_rel = rel;
            worst = sid.clone();
        }
    }
    eprintln!(
        "pagerank: nodos={} max_desvio_relativo={max_rel:e} en {worst}",
        exp.len()
    );
    assert!(
        max_rel <= 1e-9,
        "desvío relativo máximo {max_rel:e} en {worst} supera 1e-9"
    );

    let ranking = |m: &BTreeMap<String, f64>| -> Vec<String> {
        let mut v: Vec<(&String, &f64)> = m.iter().collect();
        v.sort_by(|a, b| b.1.partial_cmp(a.1).unwrap().then(a.0.cmp(b.0)));
        v.iter().map(|(k, _)| (*k).clone()).collect()
    };
    assert_eq!(ranking(&got), ranking(exp), "orden del ranking completo");
}

#[test]
fn fingerprints_skeleton_y_blocks_identicos() {
    let g = ast_golden();
    let cfg = corpus_config();
    let graph = build(&facts(), &cfg);
    let meta = &g.ast.meta;
    let mut total = 0usize;
    let mut with_skeleton = 0usize;
    let mut total_blocks = 0usize;
    for (rel, file) in &g.ast.files {
        for (sid, want) in &file.expected {
            let s = &graph.symbols[sid];
            assert_eq!(s.file, *rel);
            let got_skel =
                ast_skeleton(&file.tree, s, cfg.min_statements as usize, meta);
            assert_eq!(
                got_skel, want.skeleton,
                "skeleton de {sid} ({} caracteres esperados)",
                want.skeleton.as_ref().map(|x| x.len()).unwrap_or(0)
            );
            let got_blocks =
                ast_blocks(&file.tree, s, cfg.min_statements_block as usize, meta);
            assert_eq!(
                got_blocks, want.blocks,
                "blocks de {sid} ({} esperados, {} obtenidos)",
                want.blocks.len(),
                got_blocks.len()
            );
            total += 1;
            if want.skeleton.is_some() {
                with_skeleton += 1;
            }
            total_blocks += want.blocks.len();
        }
    }
    eprintln!(
        "fingerprints: simbolos={total} con_skeleton={with_skeleton} bloques={total_blocks}"
    );
}

#[test]
fn condense_contra_oraculo() {
    let g = ast_golden();
    let case = &g.condense_case;
    let nodes: Vec<CNode> = case
        .nodes
        .iter()
        .map(|n| CNode {
            id: n.id.clone(),
            name: n.name.clone(),
            pct: n.pct,
        })
        .collect();
    let edges: Vec<CEdge> = case
        .edges
        .iter()
        .map(|e| CEdge {
            from: e.from.clone(),
            to: e.to.clone(),
            weight: e.weight,
            seam: e.seam,
            p: e.p,
        })
        .collect();
    let forking: BTreeSet<String> = case.forking.iter().cloned().collect();
    let (out_nodes, out_edges) = condense(&nodes, &edges, &case.lane_of, &forking);

    assert_eq!(out_nodes.len(), case.expected_nodes.len(), "nodos condensados");
    for (got, want) in out_nodes.iter().zip(&case.expected_nodes) {
        assert_eq!(got.id, want.id);
        assert_eq!(got.name, want.name, "nombre de {}", want.id);
        assert_eq!(got.members, want.members, "miembros de {}", want.id);
        assert_eq!(got.steps, want.steps, "steps de {}", want.id);
        assert_eq!(got.pct, want.pct, "pct de {}", want.id);
        assert_eq!(got.lane, want.lane, "lane de {}", want.id);
        assert_eq!(got.collapsed, want.collapsed, "collapsed de {}", want.id);
    }
    assert_eq!(out_edges.len(), case.expected_edges.len(), "aristas condensadas");
    for (got, want) in out_edges.iter().zip(&case.expected_edges) {
        assert_eq!(got.from, want.from);
        assert_eq!(got.to, want.to);
        assert_eq!(got.weight, want.weight, "peso {}->{}", want.from, want.to);
        assert_eq!(got.seam, want.seam, "seam {}->{}", want.from, want.to);
        assert_eq!(got.p, want.p, "p {}->{}", want.from, want.to);
    }
    eprintln!(
        "condense: nodos={} aristas={}",
        out_nodes.len(),
        out_edges.len()
    );
}

#[test]
fn config_del_repo_es_el_mapa_rust() {
    // T-RUST-13A: el `mcview.toml` vivo es el mapa de los crates Rust.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cfg = Config::load(&root.join("mcview.toml")).expect("mcview.toml del repo");
    assert_eq!(cfg.name, "mcview-rust");
    assert_eq!(cfg.language, "rust");
    // T-RUST-16A: `xtask/src/main.rs` y los examples son raíces (prefijos
    // literales, sin glob).
    assert_eq!(
        cfg.root_dirs,
        vec![
            "crates/cli/src/main.rs",
            "crates/extract/src/main.rs",
            "xtask/src/main.rs",
            "crates/cli/tests/",
            "crates/extract/tests/",
            "crates/facts/tests/",
            "crates/graph/tests/",
            "crates/views/tests/",
            "crates/extract/examples/",
            "crates/index/examples/",
            "crates/views/examples/"
        ]
    );
    assert_eq!(
        cfg.product_dirs,
        vec![
            "crates/cli/src/main.rs",
            "crates/extract/src/main.rs"
        ]
    );
    assert!(cfg.is_root_dir("crates/cli/tests/x.rs"));
    assert!(cfg.is_product_dir("crates/cli/src/main.rs"));
    assert!(!cfg.is_product_dir("crates/cli/tests/x.rs"));
    assert_eq!(cfg.module_of("crates/extract/src/lib.rs"), "Extraccion");
    assert_eq!(cfg.area_of("crates/views/examples/x.rs"), "auxiliary");
    assert_eq!(cfg.area_of("crates/extract/src/lib.rs"), "core");
}
