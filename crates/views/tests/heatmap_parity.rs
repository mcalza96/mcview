//! Parity tests for the heatmap against the versioned goldens.
//!
//! Provenance: instantáneas de mcview; se regeneran con
//! `MCVIEW_BLESS=1 cargo test -p mcview-views --test heatmap_parity`; todo cambio se
//! revisa en el diff del PR.
//!
//! The exported `graph.json` (live walk order) is the reference for the
//! PageRank acceptance: same ranking, relative deviation ≤ 1e-9.
//!
//! Float parsing caveat (measured): `serde_json`'s decimal-to-f64 parse
//! differs by 1 ulp from Python's `json` (and from Rust's std parser) on
//! 15 literals of `graph.json` — 1 distinct weight and 14 pagerank masses.
//! Bit-exact parity therefore re-parses those literals with the std parser
//! (correctly rounded, like Python's) and patches them into the
//! deserialized structs, in document order. The algorithm under test is
//! untouched; without the patch every weight/mass would carry a spurious
//! 1-ulp input difference (PageRank still lands ~1e-15 relative, as the
//! tolerance test shows either way).

use mcview_golden::Golden;
use mcview_views::{
    by_file, by_module, concentration, deletion_risk, pagerank, Concentration, DeletionRisk,
    FileMass, Graph, ModuleMass, ProjectConfig,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every `"key": <number>` literal of `text`, in document order, parsed
/// with the std parser (see the module note on the 1-ulp caveat).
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

#[derive(Deserialize, Serialize)]
struct HeatmapOracle {
    config: ProjectConfig,
    by_file: Vec<FileMass>,
    by_module: Vec<ModuleMass>,
    concentration: Concentration,
    deletion_risk: Vec<DeletionRisk>,
}

fn oracle() -> Golden<HeatmapOracle> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/heatmap.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing oracle {}: {e}", path.display()));
    let mut golden: Golden<HeatmapOracle> = Golden::open(path);
    let o = golden.value_mut();
    // Same 1-ulp caveat as graph(): patch floats in document order.
    // In this file "mass" is by_file-only and "pct" literals run
    // by_file rows first, then by_module rows (sorted-keys dump).
    let masses = exact_floats(&text, "mass");
    assert_eq!(masses.len(), o.by_file.len(), "oracle mass literals vs by_file");
    for (row, m) in o.by_file.iter_mut().zip(masses) {
        row.mass = m;
    }
    let pcts = exact_floats(&text, "pct");
    assert_eq!(pcts.len(), o.by_file.len() + o.by_module.len(), "oracle pct literals");
    for (row, p) in o.by_file.iter_mut().zip(pcts.iter().copied()) {
        row.pct = p;
    }
    for (row, p) in o.by_module.iter_mut().zip(pcts.iter().skip(o.by_file.len()).copied()) {
        row.pct = p;
    }
    for key in ["surroundings", "outgoing", "dead_frac", "surroundings_n", "outgoing_n", "risk"] {
        let vals = exact_floats(&text, key);
        assert_eq!(vals.len(), o.deletion_risk.len(), "oracle {key} literals vs deletion_risk");
        for (row, v) in o.deletion_risk.iter_mut().zip(vals) {
            match key {
                "surroundings" => row.surroundings = v,
                "outgoing" => row.outgoing = v,
                "dead_frac" => row.dead_frac = v,
                "surroundings_n" => row.surroundings_n = v,
                "outgoing_n" => row.outgoing_n = v,
                _ => row.risk = v,
            }
        }
    }
    golden
}

#[test]
fn golden_graph_counts_match_the_dump() {
    // Expected counts come from the versioned golden itself, not from
    // literals: the raw `Value` and the typed `Graph` parse the same
    // versioned bytes through independent paths, so a golden whose content
    // diverges from what the suite builds from it fails here instead of
    // needing a literal updated by hand.
    let path = repo_root().join("crates/facts/tests/golden/graph.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing golden {}: {e}", path.display()));
    let raw: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("graph.json raw parse: {e}"));
    let g = graph();

    let obj = raw
        .as_object()
        .expect("golden graph.json is an object");
    let array_len = |key: &str| -> usize {
        obj.get(key)
            .unwrap_or_else(|| panic!("golden graph.json lacks {key:?}"))
            .as_array()
            .unwrap_or_else(|| panic!("golden graph.json[{key:?}] is not an array"))
            .len()
    };
    let map_len = |key: &str| -> usize {
        obj.get(key)
            .unwrap_or_else(|| panic!("golden graph.json lacks {key:?}"))
            .as_object()
            .unwrap_or_else(|| panic!("golden graph.json[{key:?}] is not an object"))
            .len()
    };
    assert_eq!(g.symbols.len(), array_len("symbols"), "symbols");
    assert_eq!(g.edges.len(), map_len("edges"), "edges keys");
    assert_eq!(g.strong_edges.len(), map_len("strong_edges"), "strong_edges keys");
    assert_eq!(g.weights.len(), array_len("weights"), "weights");
    assert_eq!(g.call_order.len(), map_len("call_order"), "call_order keys");
    assert_eq!(g.branches.len(), map_len("branches"), "branches");
    assert_eq!(g.module_refs.len(), map_len("module_refs"), "module_refs");
    assert_eq!(
        g.strong_module_refs.len(),
        map_len("strong_module_refs"),
        "strong_module_refs"
    );
    assert_eq!(g.roots.len(), array_len("roots"), "roots");
    assert_eq!(g.product_roots.len(), array_len("product_roots"), "product_roots");
    assert_eq!(
        g.pagerank.len(),
        array_len("pagerank"),
        "pagerank ranking size (product only)"
    );

    let reasons = obj
        .get("reasons")
        .unwrap_or_else(|| panic!("golden graph.json lacks \"reasons\""))
        .as_object()
        .expect("golden graph.json[\"reasons\"] is not an object");
    assert_eq!(g.reasons.len(), reasons.len(), "reasons keys");
    let roots_by_reason = obj
        .get("roots_by_reason")
        .unwrap_or_else(|| panic!("golden graph.json lacks \"roots_by_reason\""))
        .as_object()
        .expect("golden graph.json[\"roots_by_reason\"] is not an object");
    assert_eq!(
        g.roots_by_reason.len(),
        roots_by_reason.len(),
        "roots_by_reason keys"
    );
    for (reason, count) in reasons {
        let count = count
            .as_i64()
            .unwrap_or_else(|| panic!("golden reasons[{reason:?}] is not an integer"));
        assert_eq!(g.reasons[reason], count, "roots by {reason}");
        let listed = roots_by_reason
            .get(reason)
            .unwrap_or_else(|| panic!("golden roots_by_reason lacks {reason:?}"))
            .as_array()
            .unwrap_or_else(|| panic!("golden roots_by_reason[{reason:?}] is not an array"))
            .len();
        assert_eq!(listed as i64, count, "roots listed by {reason}");
        assert_eq!(
            g.roots_by_reason[reason].len(),
            listed,
            "typed roots listed by {reason}"
        );
    }

    let raw_levels = obj
        .get("levels")
        .unwrap_or_else(|| panic!("golden graph.json lacks \"levels\""))
        .as_object()
        .expect("golden graph.json[\"levels\"] is not an object");
    let expected_levels: BTreeMap<&str, usize> = raw_levels
        .iter()
        .map(|(k, v)| {
            (
                k.as_str(),
                v.as_array()
                    .unwrap_or_else(|| panic!("golden levels[{k:?}] is not an array"))
                    .len(),
            )
        })
        .collect();
    let levels: BTreeMap<&str, usize> = g.levels.iter().map(|(k, v)| (k.as_str(), v.len())).collect();
    assert_eq!(levels, expected_levels, "level sizes");

    let extract = g
        .symbol("extraction/core.py:87:_extract")
        .expect("_extract in golden symbols");
    assert_eq!(
        (extract.name.as_str(), extract.kind.as_str(), extract.file.as_str(), extract.line, extract.end),
        ("_extract", "function", "extraction/core.py", 87, 183)
    );
    assert_eq!(extract.loc(), "extraction/core.py:87");
    assert_eq!(g.pagerank.first().expect("golden ranking is nonempty").id, "mcp_server.py:234:get", "golden ranking top");
}

#[test]
fn pagerank_matches_golden_ranking_within_tolerance() {
    let g = graph();
    let cfg = oracle().value().config.clone();
    let rank = pagerank(&g, &cfg);
    assert_eq!(rank.len(), g.pagerank.len(), "rank keyset size vs golden");

    let mut rust_ranking: Vec<(&String, &f64)> = rank.iter().collect();
    rust_ranking.sort_by(|a, b| b.1.partial_cmp(a.1).unwrap().then_with(|| a.0.cmp(b.0)));
    let rust_ids: Vec<&str> = rust_ranking.iter().map(|(id, _)| id.as_str()).collect();
    let golden_ids: Vec<&str> = g.pagerank.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(rust_ids, golden_ids, "full ranking order vs golden");

    let (mut max_rel, mut max_id) = (0.0f64, String::new());
    for e in &g.pagerank {
        let mine = rank[e.id.as_str()];
        let rel = if e.mass == 0.0 { (mine - e.mass).abs() } else { (mine - e.mass).abs() / e.mass.abs() };
        if rel > max_rel {
            max_rel = rel;
            max_id = e.id.clone();
        }
        assert!(rel <= 1e-9, "{}: relative deviation {rel:e} > 1e-9", e.id);
    }
    println!("pagerank max relative deviation vs golden: {max_rel:e} at {max_id}");
}

#[test]
fn heatmap_views_match_oracle_exactly() {
    let g = graph();
    let mut o = oracle();
    let rank = pagerank(&g, &o.value().config);

    let files = by_file(&g, &rank);
    let conc = concentration(&files);
    o.check(|o| &mut o.by_file, files, "by_file exact rows");

    let modules = by_module(&g, &o.value().config, &rank);
    o.check(|o| &mut o.by_module, modules, "by_module exact rows");

    o.check(|o| &mut o.concentration, conc, "concentration exact");

    let dead = g.levels["DEAD_CANDIDATE"].clone();
    let risk = deletion_risk(&g, &dead, &rank);
    o.check(|o| &mut o.deletion_risk, risk, "deletion_risk exact rows");
}

#[test]
fn heatmap_is_deterministic_across_two_runs() {
    let g = graph();
    let cfg = oracle().value().config.clone();
    let dead = g.levels["DEAD_CANDIDATE"].clone();

    let run = |g: &Graph| {
        let rank = pagerank(g, &cfg);
        (
            rank.clone(),
            by_file(g, &rank),
            by_module(g, &cfg, &rank),
            deletion_risk(g, &dead, &rank),
        )
    };
    let a = run(&g);
    let b = run(&g);
    assert_eq!(a, b, "two runs differ");

    // Round-trip through Value, not text: re-parsing the decimal text with
    // serde_json would reintroduce its 1-ulp parse difference (module note).
    let value = serde_json::to_value(&g).expect("graph to value");
    let reparsed: Graph = serde_json::from_value(value).expect("graph from value");
    assert_eq!(reparsed, g, "graph round-trip lost data");
    let once = serde_json::to_string(&g).expect("serialize graph");
    assert_eq!(serde_json::to_string(&reparsed).unwrap(), once, "second serialization differs");
}

#[test]
fn synthetic_edges() {
    // Empty graph: no nodes, no ranking.
    let empty = Graph::default();
    let cfg = ProjectConfig::default();
    assert!(pagerank(&empty, &cfg).is_empty());
    assert_eq!(
        concentration(&[]),
        Concentration { archivos_50pct: None, archivos_80pct: None, total: 0 }
    );

    // Sink handling: `a` (root) -> `b` (sink); mass must sum to 1.
    let g: Graph = serde_json::from_value(serde_json::json!({
        "symbols": [
            {"id": "a.py:1:a", "name": "a", "kind": "function", "file": "a.py", "line": 1, "end": 2},
            {"id": "b.py:1:b", "name": "b", "kind": "function", "file": "b.py", "line": 1, "end": 2}
        ],
        "edges": {"a.py:1:a": ["b.py:1:b"], "b.py:1:b": []},
        "strong_edges": {},
        "weights": [{"from": "a.py:1:a", "to": "b.py:1:b", "weight": 1.0}],
        "call_order": {}, "branches": {}, "module_refs": {}, "strong_module_refs": {},
        "roots": ["a.py:1:a"], "product_roots": ["a.py:1:a"], "reasons": {},
        "roots_by_reason": {}, "levels": {}, "pagerank": []
    }))
    .expect("synthetic graph deserializes");
    let rank = pagerank(&g, &cfg);
    let total: f64 = rank.values().sum();
    assert!((total - 1.0).abs() <= 1e-12, "sink rank must conserve mass, got {total}");
    assert!(rank["b.py:1:b"] > 0.0 && rank["a.py:1:a"] > 0.0, "both nodes carry mass: {rank:?}");
}
