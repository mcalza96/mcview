//! Parity tests for the atlas against the Python oracle.
//!
//! Provenance: `golden/atlas.json` + `golden/statuses.json` are generated
//! by the single oracle (`python3 selfcheck/oracle_dump.py`, module
//! `selfcheck/oracle/oracle_atlas.py`, T-RUST-03C) over a stub built from
//! the T-RUST-01 golden graph in golden order, with the corpus cfg plus
//! one code-built fixed surface (`web`, dispatch opened by
//! `decorator:root_module`). The previous generator
//! (`crates/views/tests/gen_atlas_blueprint_oracle.py`) was deleted in
//! T-RUST-03C; this test only consumes the goldens.
//!
//! Float caveat, as in `heatmap_parity`: `serde_json`'s decimal parse
//! can differ by 1 ulp from Python's, so `pct` literals are re-parsed
//! with the std parser in document order and patched into the structs.

use mcview_views::{
    atlas_build, depths, from_surface, layers, pagerank, AtlasEdge, AtlasModel, AtlasNode, Graph,
    ProjectConfig, Seam, SurfaceResult, SUELTO,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn exact_floats(text: &str, key: &str) -> Vec<f64> {
    let pat = format!("\"{key}\": ");
    text.split(&pat)
        .skip(1)
        .map(|part| {
            let lit: String = part
                .chars()
                .take_while(|c| {
                    c.is_ascii_digit() || *c == '.' || *c == '-' || *c == 'e' || *c == '+'
                })
                .collect();
            lit.parse::<f64>()
                .unwrap_or_else(|e| panic!("float literal for {key}: {lit:?}: {e}"))
        })
        .collect()
}

fn graph() -> Graph {
    let path = repo_root().join("crates/facts/tests/golden/graph.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing golden {}: {e}", path.display()));
    let mut g: Graph =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("graph.json deserialize: {e}"));
    let weights = exact_floats(&text, "weight");
    assert_eq!(weights.len(), g.weights.len(), "weight literals vs weights");
    for (entry, w) in g.weights.iter_mut().zip(weights) {
        entry.weight = w;
    }
    let masses = exact_floats(&text, "mass");
    assert_eq!(masses.len(), g.pagerank.len(), "mass literals vs pagerank");
    for (entry, m) in g.pagerank.iter_mut().zip(masses) {
        entry.mass = m;
    }
    g
}

fn statuses() -> BTreeMap<String, String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/statuses.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing statuses {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("statuses.json deserialize: {e}"))
}

#[derive(Deserialize)]
struct FromSurfaceOracle {
    entries: Vec<String>,
    reachable: Vec<String>,
    error: Option<String>,
    seam: Option<Seam>,
}

#[derive(Deserialize)]
struct SurfaceOracle {
    config: ProjectConfig,
    #[allow(dead_code)]
    name: String,
    from_surface: FromSurfaceOracle,
    model: AtlasModel,
}

#[derive(Deserialize)]
struct UndeclaredOracle {
    #[allow(dead_code)]
    name: String,
    #[serde(flatten)]
    result: FromSurfaceOracle,
}

#[derive(Deserialize)]
struct AtlasOracle {
    config: ProjectConfig,
    default: AtlasModel,
    surface: SurfaceOracle,
    undeclared_surface: UndeclaredOracle,
}

fn nodes_in_doc_order(model: &mut AtlasModel) -> Vec<&mut AtlasNode> {
    // sort_keys dump: levels appear as file, module, symbol.
    let mut out: Vec<&mut AtlasNode> = Vec::new();
    out.extend(model.levels.file.nodes.iter_mut());
    out.extend(model.levels.module_.nodes.iter_mut());
    out.extend(model.levels.symbol.nodes.iter_mut());
    out
}

fn oracle() -> AtlasOracle {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/atlas.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing oracle {}: {e}", path.display()));
    let mut o: AtlasOracle =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("atlas.json deserialize: {e}"));
    let pcts = exact_floats(&text, "pct");
    let mut cursor = 0;
    for model in [&mut o.default, &mut o.surface.model] {
        for node in nodes_in_doc_order(model) {
            assert!(cursor < pcts.len(), "more pct-patched nodes than literals");
            node.pct = pcts[cursor];
            cursor += 1;
        }
    }
    assert_eq!(cursor, pcts.len(), "oracle pct literals vs model nodes");
    o
}

fn as_set(items: &[String]) -> BTreeSet<String> {
    items.iter().cloned().collect()
}

fn node_edge_sets(
    model: &AtlasModel,
) -> (
    BTreeSet<(String, String)>,
    BTreeSet<(String, String, String, usize)>,
) {
    let mut nodes = BTreeSet::new();
    let mut edges = BTreeSet::new();
    for (level, data) in [
        ("module", &model.levels.module_),
        ("file", &model.levels.file),
        ("symbol", &model.levels.symbol),
    ] {
        for n in &data.nodes {
            nodes.insert((level.to_owned(), n.id.clone()));
        }
        for e in &data.edges {
            edges.insert((
                level.to_owned(),
                e.origin.clone(),
                e.target.clone(),
                e.weight,
            ));
        }
    }
    (nodes, edges)
}

fn assert_set_diff_empty(label: &str, mine: &AtlasModel, oracle: &AtlasModel) {
    let (my_nodes, my_edges) = node_edge_sets(mine);
    let (or_nodes, or_edges) = node_edge_sets(oracle);
    let node_diff: Vec<_> = my_nodes.symmetric_difference(&or_nodes).collect();
    let edge_diff: Vec<_> = my_edges.symmetric_difference(&or_edges).collect();
    println!(
        "{label}: nodes rust={} oracle={} symdiff={}; edges rust={} oracle={} symdiff={}",
        my_nodes.len(),
        or_nodes.len(),
        node_diff.len(),
        my_edges.len(),
        or_edges.len(),
        edge_diff.len()
    );
    assert!(node_diff.is_empty(), "{label} node set diff: {node_diff:?}");
    assert!(edge_diff.is_empty(), "{label} edge set diff: {edge_diff:?}");
}

#[test]
fn statuses_fixture_covers_every_symbol() {
    let g = graph();
    let st = statuses();
    let ids: BTreeSet<String> = g.symbols.iter().map(|s| s.id.clone()).collect();
    let keys: BTreeSet<String> = st.keys().cloned().collect();
    assert_eq!(keys, ids, "status fixture keys vs golden symbols");
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for v in st.values() {
        *counts.entry(v.clone()).or_default() += 1;
    }
    println!("status counts: {counts:?}");
    assert_eq!(
        counts,
        BTreeMap::from([
            ("ALIVE_BY_NESTING".to_owned(), 35),
            ("ALIVE_NOT_PRODUCT".to_owned(), 2),
            ("ALIVE_PRODUCT".to_owned(), 189),
            ("ALIVE_PRODUCT_WEAK".to_owned(), 155),
            ("DEAD_CANDIDATE".to_owned(), 1),
        ]),
        "every census level is exercised by the fixture"
    );
}

#[test]
fn atlas_default_matches_oracle_exactly() {
    let g = graph();
    let o = oracle();
    let cfg = o.config.clone();
    let rank = pagerank(&g, &cfg);
    let st = statuses();
    let roots: BTreeSet<String> = g
        .product_roots
        .iter()
        .filter(|id| g.symbol(id).is_some_and(|s| cfg.is_product(&s.file)))
        .cloned()
        .collect();
    let mine = atlas_build(&g, &cfg, &rank, &st, &roots, None, None, "layer");
    assert_eq!(mine, o.default, "default atlas model exact");
    assert_set_diff_empty("atlas default", &mine, &o.default);
}

#[test]
fn atlas_fixed_surface_matches_oracle_exactly() {
    let g = graph();
    let o = oracle();
    let cfg = o.surface.config.clone();
    let rank = pagerank(&g, &cfg);
    let st = statuses();

    let res: SurfaceResult = from_surface(&g, &cfg, "web");
    assert_eq!(res.error, None, "fixed surface resolves");
    assert_eq!(
        res.entries,
        as_set(&o.surface.from_surface.entries),
        "entries"
    );
    assert_eq!(
        res.reachable,
        as_set(&o.surface.from_surface.reachable),
        "reachable"
    );
    assert_eq!(res.seam, o.surface.from_surface.seam, "seam");

    let seam = res.seam.clone().expect("seam present on success");
    let mine = atlas_build(
        &g,
        &cfg,
        &rank,
        &st,
        &res.entries,
        Some(&res.reachable),
        Some(&seam),
        "layer",
    );
    assert_eq!(mine, o.surface.model, "fixed-surface atlas model exact");
    assert_set_diff_empty("atlas surface", &mine, &o.surface.model);
    for (label, data) in [
        ("module", &mine.levels.module_),
        ("file", &mine.levels.file),
        ("symbol", &mine.levels.symbol),
    ] {
        assert!(
            data.nodes.iter().any(|n| n.dispatch == Some(true)),
            "{label} level carries the dispatch node"
        );
    }
}

#[test]
fn atlas_undeclared_surface_matches_oracle() {
    let g = graph();
    let o = oracle();
    let res = from_surface(&g, &o.config, "web");
    assert_eq!(res.error, o.undeclared_surface.result.error, "error text");
    assert!(res.entries.is_empty() && res.reachable.is_empty() && res.seam.is_none());
}

#[test]
fn atlas_is_deterministic_across_two_runs() {
    let g = graph();
    let o = oracle();
    let cfg = o.surface.config.clone();
    let rank = pagerank(&g, &cfg);
    let st = statuses();
    let res = from_surface(&g, &cfg, "web");
    let seam = res.seam.clone().unwrap();

    let run = |g: &Graph| {
        atlas_build(
            &g,
            &cfg,
            &rank,
            &st,
            &res.entries,
            Some(&res.reachable),
            Some(&seam),
            "layer",
        )
    };
    let a = run(&g);
    let b = run(&g);
    assert_eq!(a, b, "two runs differ");
    assert_eq!(
        serde_json::to_string(&a).unwrap(),
        serde_json::to_string(&b).unwrap(),
        "second serialization differs"
    );
}

#[test]
fn synthetic_depths_layers_and_depth_axis() {
    let g: Graph = serde_json::from_value(serde_json::json!({
        "symbols": [
            {"id": "a.py:1:a", "name": "a", "kind": "function", "file": "a.py", "line": 1, "end": 2},
            {"id": "b.py:1:b", "name": "b", "kind": "function", "file": "b.py", "line": 1, "end": 2},
            {"id": "c.py:1:c", "name": "c", "kind": "function", "file": "c.py", "line": 1, "end": 2}
        ],
        "edges": {"a.py:1:a": ["b.py:1:b"], "b.py:1:b": [], "c.py:1:c": []},
        "strong_edges": {"a.py:1:a": ["b.py:1:b"], "b.py:1:b": [], "c.py:1:c": []},
        "weights": [{"from": "a.py:1:a", "to": "b.py:1:b", "weight": 1.0}],
        "call_order": {}, "branches": {}, "module_refs": {}, "strong_module_refs": {},
        "roots": ["a.py:1:a"], "product_roots": ["a.py:1:a"], "reasons": {},
        "roots_by_reason": {}, "levels": {}, "pagerank": []
    }))
    .expect("synthetic graph deserializes");

    let roots: BTreeSet<String> = ["a.py:1:a".to_owned()].into_iter().collect();
    let depth = depths(&g, &roots);
    assert_eq!(
        depth,
        BTreeMap::from([("a.py:1:a".to_owned(), 0), ("b.py:1:b".to_owned(), 1)]),
        "BFS depths (c hangs from no root)"
    );

    let ids = vec!["a.py:1:a".to_owned(), "b.py:1:b".to_owned()];
    let edges = vec![AtlasEdge {
        origin: "a.py:1:a".to_owned(),
        target: "b.py:1:b".to_owned(),
        weight: 3,
        seam: None,
    }];
    assert_eq!(
        layers(&ids, &edges, 3),
        BTreeMap::from([("a.py:1:a".to_owned(), 1), ("b.py:1:b".to_owned(), 0)]),
        "a sits above the plumbing it uses"
    );

    // eje="depth": the Python oracle crashes here (its `depth` variable is
    // shadowed by an int); the Rust mirror computes the intended inverted
    // axis instead of raising (see atlas.rs module note).
    let cfg = ProjectConfig {
        name: "synthetic".to_owned(),
        ..Default::default()
    };
    let rank: BTreeMap<String, f64> = g.symbols.iter().map(|s| (s.id.clone(), 0.5)).collect();
    let model = atlas_build(
        &g,
        &cfg,
        &rank,
        &BTreeMap::new(),
        &roots,
        None,
        None,
        "depth",
    );
    let sym = |id: &str| {
        model
            .levels
            .symbol
            .nodes
            .iter()
            .find(|n| n.id == id)
            .unwrap()
    };
    assert_eq!(sym("a.py:1:a").depth, 0);
    assert_eq!(
        sym("a.py:1:a").layer,
        1,
        "entry at the far layer, inverted axis"
    );
    assert_eq!(sym("b.py:1:b").layer, 0);
    assert_eq!(
        sym("c.py:1:c").depth,
        SUELTO,
        "unreachable symbol stays loose"
    );
    assert_eq!(model.max_depth, 1);
    assert_eq!(model.sueltos, 1);
}
