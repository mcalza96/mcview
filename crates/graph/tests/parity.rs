//! Paridad contra el oráculo Python vivo, exportado por
//! `crates/graph/tests/gen_oracle.py` a `golden/oracle.json`
//! (comando y commit del oráculo en el propio JSON, campo `provenance`).

use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mcview_facts::Config;
use mcview_graph::astx::{blocks as ast_blocks, skeleton as ast_skeleton, AstMeta};
use mcview_graph::blocks::{condense, Edge as CEdge, Node as CNode};
use mcview_graph::{build, pagerank, BUILTIN_METHODS};

/// Forma legacy de los hechos en el `oracle.json` de este crate (tuplas,
/// tal como los exporta `gen_oracle.py` desde el `FileFacts` de Python).
/// Se convierte al contrato de `mcview-facts` en `contract_facts`.
#[derive(Deserialize, Default)]
struct LegacyFileFacts {
    #[serde(default)]
    symbols: Vec<(String, String, i64, i64)>,
    #[serde(default)]
    locales: Vec<((i64, String), Vec<String>)>,
    #[serde(default)]
    alias: BTreeMap<String, String>,
    #[serde(default)]
    branches: Vec<(i64, String)>,
    #[serde(default)]
    ref_sites: Vec<(i64, String, f64, bool)>,
    #[serde(default)]
    decorators: Vec<((i64, String), Vec<String>)>,
}

fn contract_facts(
    legacy: &BTreeMap<String, LegacyFileFacts>,
) -> BTreeMap<String, mcview_facts::FileFacts> {
    use mcview_facts::{BranchMark, DecoratorEntry, LocaleScope, RefSite, SymbolFact};
    legacy
        .iter()
        .map(|(rel, f)| {
            (
                rel.clone(),
                mcview_facts::FileFacts {
                    symbols: f
                        .symbols
                        .iter()
                        .map(|(n, k, l, e)| SymbolFact {
                            name: n.clone(),
                            kind: k.clone(),
                            line: *l as u32,
                            end: *e as u32,
                            // T-RUST-04Q: only the Rust row resolves modules.
                            module: String::new(),
                        })
                        .collect(),
                    locales: f
                        .locales
                        .iter()
                        .map(|((l, n), names)| LocaleScope {
                            line: *l as u32,
                            name: n.clone(),
                            names: names.clone(),
                        })
                        .collect(),
                    alias: f.alias.clone(),
                    branches: f
                        .branches
                        .iter()
                        .map(|(l, m)| BranchMark {
                            line: *l as u32,
                            mark: m.clone(),
                        })
                        .collect(),
                    ref_sites: f
                        .ref_sites
                        .iter()
                        .map(|(l, n, fuerza, lexico)| RefSite {
                            line: *l as u32,
                            name: n.clone(),
                            fuerza: *fuerza,
                            lexico: *lexico,
                            // T-RUST-04Q: only the Rust row resolves paths.
                            path: String::new(),
                        })
                        .collect(),
                    decorators: f
                        .decorators
                        .iter()
                        .map(|((l, n), decs)| DecoratorEntry {
                            line: *l as u32,
                            name: n.clone(),
                            decorators: decs.clone(),
                        })
                        .collect(),
                    // T-RUST-04S: fingerprints travel only on the Rust row.
                    skeletons: Vec::new(),
                    blocks: Vec::new(),
                },
            )
        })
        .collect()
}

fn base_config() -> Config {
    Config {
        name: String::new(),
        root: PathBuf::from("."),
        language: "python".to_owned(),
        root_decorators: BTreeSet::new(),
        route_methods: BTreeSet::new(),
        route_objects: BTreeSet::new(),
        route_object_prefixes: Vec::new(),
        root_dirs: Vec::new(),
        product_dirs: Vec::new(),
        excluded_patterns: Vec::new(),
        ignored_dirs: mcview_facts::DEFAULT_IGNORED
            .iter()
            .map(|s| s.to_string())
            .collect(),
        areas: BTreeMap::new(),
        modules: BTreeMap::new(),
        crosscutting_modules: Vec::new(),
        exclude_duplicates: Vec::new(),
        seams: toml::Value::Table(Default::default()),
        services: toml::Value::Table(Default::default()),
        observability: Vec::new(),
        transport: Vec::new(),
        locks: Vec::new(),
        surfaces: BTreeMap::new(),
        dispatch: toml::Value::Table(Default::default()),
        min_statements: 4,
        min_statements_block: 3,
        jaccard_threshold: 0.80,
    }
}

#[derive(Deserialize)]
struct GoldenConfig {
    root_dirs: Vec<String>,
    product_dirs: Vec<String>,
    root_decorators: Vec<String>,
    route_methods: Vec<String>,
    route_objects: Vec<String>,
    route_object_prefixes: Vec<String>,
    surfaces: BTreeMap<String, Vec<String>>,
    modules: BTreeMap<String, Vec<String>>,
    areas: BTreeMap<String, Vec<String>>,
    min_statements: usize,
    min_statements_block: usize,
    excluded_patterns: Vec<String>,
}

#[derive(Deserialize)]
struct Expected {
    symbols: BTreeMap<String, (String, String, String, i64, i64)>,
    edges: BTreeMap<String, Vec<String>>,
    strong_edges: BTreeMap<String, Vec<String>>,
    // Floats del oráculo como string repr() de Python (ver gen_oracle.py).
    weights: BTreeMap<String, String>,
    call_order: BTreeMap<String, Vec<(i64, String)>>,
    branches: BTreeMap<String, String>,
    module_refs: BTreeMap<String, Vec<String>>,
    strong_module_refs: BTreeMap<String, Vec<String>>,
    roots: Vec<String>,
    product_roots: Vec<String>,
    roots_by_reason: BTreeMap<String, Vec<String>>,
    reasons: BTreeMap<String, i64>,
    levels: BTreeMap<String, Vec<String>>,
    pagerank: BTreeMap<String, String>,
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

#[derive(Deserialize)]
struct Golden {
    builtin_methods: Vec<String>,
    config: GoldenConfig,
    facts_by_file: BTreeMap<String, LegacyFileFacts>,
    expected: Expected,
    ast_corpus: AstCorpus,
    condense_case: CondenseCase,
}

fn load_golden() -> Golden {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden/oracle.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("golden {}: {e}", path.display()));
    serde_json::from_str(&text).expect("golden válido")
}

fn graph_config(gc: &GoldenConfig) -> Config {
    // El `Config` es el de `mcview-facts`: sin patrones compilados (ese
    // crate no compila regex; la resolución no los consume).
    let mut c = base_config();
    c.root_dirs = gc.root_dirs.clone();
    c.product_dirs = gc.product_dirs.clone();
    c.root_decorators = gc.root_decorators.iter().cloned().collect();
    c.route_methods = gc.route_methods.iter().cloned().collect();
    c.route_objects = gc.route_objects.iter().cloned().collect();
    c.route_object_prefixes = gc.route_object_prefixes.clone();
    c.surfaces = gc.surfaces.clone();
    c.modules = gc.modules.clone();
    c.areas = gc.areas.clone();
    c.min_statements = gc.min_statements as i64;
    c.min_statements_block = gc.min_statements_block as i64;
    c.excluded_patterns = gc.excluded_patterns.clone();
    c
}

fn to_sets(m: &BTreeMap<String, Vec<String>>) -> BTreeMap<String, BTreeSet<String>> {
    m.iter()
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
    let g = load_golden();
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
    let g = load_golden();
    let cfg = graph_config(&g.config);
    let graph = build(&contract_facts(&g.facts_by_file), &cfg);
    let e = &g.expected;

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
    assert_eq!(got_symbols.len(), e.symbols.len(), "conteo de símbolos");
    assert_eq!(got_symbols, e.symbols, "inventario de símbolos");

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
    let got_weights: BTreeMap<String, f64> = graph
        .weights
        .iter()
        .map(|((o, t), w)| (format!("{o}\t{t}"), *w))
        .collect();
    assert_eq!(got_weights.len(), e.weights.len(), "conteo de pesos");
    let mut max_dev = 0.0f64;
    let mut diffs: Vec<String> = Vec::new();
    for (k, ws) in &e.weights {
        let w: f64 = ws.parse().expect("repr de float del oráculo parsea");
        let got = got_weights[k];
        max_dev = max_dev.max((got - w).abs());
        if got != w {
            diffs.push(format!("{k}: rust={got} python={w}"));
        }
    }
    assert!(
        diffs.is_empty(),
        "weights exactos (max |Δ|={max_dev:e}); difieren {}: {}",
        diffs.len(),
        diffs[..diffs.len().min(10)].join("; ")
    );

    assert_eq!(graph.call_order, e.call_order, "call_order");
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

    eprintln!(
        "paridad de grafo: archivos={} simbolos={} edges={} strong_edges={} \
         pesos={} (max|Δ|={max_dev:e}) suma_call_order={} branches={} \
         module_refs={} strong_module_refs={} roots={} product_roots={} \
         niveles={:?}",
        g.facts_by_file.len(),
        e.symbols.len(),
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
    let g = load_golden();
    let cfg = graph_config(&g.config);
    let graph = build(&contract_facts(&g.facts_by_file), &cfg);
    let got = pagerank(&graph, &cfg, mcview_graph::AMORTIGUACION, true);
    let exp: BTreeMap<String, f64> = g
        .expected
        .pagerank
        .iter()
        .map(|(k, v)| (k.clone(), v.parse().expect("repr pagerank parsea")))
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
    let g = load_golden();
    let cfg = graph_config(&g.config);
    let graph = build(&contract_facts(&g.facts_by_file), &cfg);
    let meta = &g.ast_corpus.meta;
    let mut total = 0usize;
    let mut with_skeleton = 0usize;
    let mut total_blocks = 0usize;
    for (rel, file) in &g.ast_corpus.files {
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
    let g = load_golden();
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
fn config_del_repo_carga_como_en_python() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cfg = Config::load(&root.join("mcview.toml")).expect("mcview.toml del repo");
    assert_eq!(cfg.name, "mcview");
    assert_eq!(cfg.root_dirs, vec!["mcview.py", "mcp_server.py", "gate.py", "selfcheck/"]);
    assert_eq!(cfg.product_dirs, vec!["mcview.py", "mcp_server.py", "gate.py"]);
    assert!(cfg.is_root_dir("selfcheck/check_x.py"));
    assert!(cfg.is_product_dir("mcview.py"));
    assert!(!cfg.is_product_dir("selfcheck/check_x.py"));
    assert_eq!(cfg.module_of("extraction/core.py"), "Extracción");
    assert_eq!(cfg.area_of("scripts/x.py"), "auxiliary");
    assert_eq!(cfg.area_of("extraction/core.py"), "core");
}
