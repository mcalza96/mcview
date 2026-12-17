//! Parity tests for the blueprint against the versioned goldens.
//!
//! Provenance: instantáneas de mcview; se regeneran con
//! `MCVIEW_BLESS=1 cargo test -p mcview-views --test blueprint_parity`; todo cambio se
//! revisa en el diff del PR.

use mcview_golden::Golden;
use mcview_views::{
    blueprint_build, blueprint_report, door_candidates, pagerank, Blueprint, Graph, ProjectConfig,
};
use serde::{Deserialize, Serialize};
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

#[derive(Deserialize, Serialize)]
struct DoorCandidatesOracle {
    candidates: Vec<String>,
    question: String,
}

#[derive(Deserialize, Serialize)]
struct BlueprintOracle {
    config: ProjectConfig,
    default: Blueprint,
    #[allow(dead_code)]
    report: String,
    with_obs: Blueprint,
    with_surface_config: ProjectConfig,
    with_surface: Blueprint,
    #[allow(dead_code)]
    with_surface_report: String,
    door_candidates: DoorCandidatesOracle,
}

fn oracle() -> Golden<BlueprintOracle> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/blueprint.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing oracle {}: {e}", path.display()));
    let mut golden: Golden<BlueprintOracle> = Golden::open(path);
    let o = golden.value_mut();
    // Document order under sort_keys: default, with_obs, with_surface nodes.
    let pcts = exact_floats(&text, "mass_pct");
    let mut cursor = 0;
    for model in [&mut o.default, &mut o.with_obs, &mut o.with_surface] {
        for node in &mut model.nodes {
            assert!(cursor < pcts.len(), "more mass_pct nodes than literals");
            node.mass_pct = pcts[cursor];
            cursor += 1;
        }
    }
    assert_eq!(cursor, pcts.len(), "oracle mass_pct literals vs nodes");
    golden
}

fn assert_set_diff_empty(label: &str, mine: &Blueprint, oracle: &Blueprint) {
    let my_nodes: BTreeSet<&str> = mine.nodes.iter().map(|n| n.id.as_str()).collect();
    let or_nodes: BTreeSet<&str> = oracle.nodes.iter().map(|n| n.id.as_str()).collect();
    let my_edges: BTreeSet<(&str, &str, usize, usize)> = mine
        .edges
        .iter()
        .map(|e| (e.origin.as_str(), e.target.as_str(), e.refs, e.unambiguous))
        .collect();
    let or_edges: BTreeSet<(&str, &str, usize, usize)> = oracle
        .edges
        .iter()
        .map(|e| (e.origin.as_str(), e.target.as_str(), e.refs, e.unambiguous))
        .collect();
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
fn blueprint_matches_oracle_exactly() {
    let g = graph();
    let mut o = oracle();

    let rank = pagerank(&g, &o.value().config);
    let mine = blueprint_build(&g, &o.value().config, &rank, None);
    o.check(|o| &mut o.default, mine.clone(), "default blueprint skeleton exact");
    assert_set_diff_empty("blueprint default", &mine, &o.value().default);
    assert!(
        mine.nodes.iter().all(|n| n.responsibility.is_none()),
        "responsibility stays empty on purpose"
    );

    // obs variant: the generator took the first three ranked ids, sorted.
    let obs: BTreeMap<String, i64> = rank.keys().take(3).map(|sid| (sid.clone(), 1)).collect();
    let mine_obs = blueprint_build(&g, &o.value().config, &rank, Some(&obs));
    o.check(|o| &mut o.with_obs, mine_obs, "blueprint with obs exact");
    assert!(
        o.value().with_obs.nodes.iter().any(|n| n.seen_running == Some(1)),
        "obs marks the modules it saw running"
    );

    let rank2 = pagerank(&g, &o.value().with_surface_config);
    let mine_aug = blueprint_build(&g, &o.value().with_surface_config, &rank2, None);
    o.check(|o| &mut o.with_surface, mine_aug.clone(), "blueprint with surface/dispatch/seams exact");
    assert_set_diff_empty("blueprint surface", &mine_aug, &o.value().with_surface);
    println!(
        "augmented doors={} cuts={} (dispatch + seams, inert/selectors skipped)",
        o.value().with_surface.doors.len(),
        o.value().with_surface.cuts.len()
    );
    assert_eq!(o.value().with_surface.cuts.len(), 3, "1 dispatch cut + 2 seam cuts");
    assert_eq!(o.value().with_surface.cuts[0].kind, "dispatch");
    assert_eq!(
        o.value().with_surface.cuts[2].literals.as_ref().map(|v| v.len()),
        Some(8),
        "seam literals truncated to 8"
    );
}

#[test]
fn blueprint_report_is_byte_identical() {
    let g = graph();
    let mut o = oracle();
    let rank = pagerank(&g, &o.value().config);
    let mine = blueprint_build(&g, &o.value().config, &rank, None);
    let text = blueprint_report(&mine);
    o.check(|o| &mut o.report, text.clone(), "report bytes differ (default cfg)");
    println!("report default bytes: {}", text.len());

    let rank2 = pagerank(&g, &o.value().with_surface_config);
    let mine_aug = blueprint_build(&g, &o.value().with_surface_config, &rank2, None);
    let text2 = blueprint_report(&mine_aug);
    o.check(
        |o| &mut o.with_surface_report,
        text2.clone(),
        "report bytes differ (augmented cfg)",
    );
    println!("report augmented bytes: {}", text2.len());
}

#[test]
fn door_candidates_match_oracle_and_synthetic() {
    let g = graph();
    let mut o = oracle();
    let (cands, question) = door_candidates(&g, 8);
    o.check(|o| &mut o.door_candidates.candidates, cands.clone(), "candidates vs oracle");
    o.check(|o| &mut o.door_candidates.question, question, "question vs oracle");
    assert!(
        cands.is_empty(),
        "this graph only declares root_module roots"
    );

    // First branch (file counter) with a synthetic graph: http_route roots
    // in two files; `root_module` is skipped even though it repeats a.py.
    let g2: Graph = serde_json::from_value(serde_json::json!({
        "symbols": [
            {"id": "a.py:1:f", "name": "f", "kind": "function", "file": "a.py", "line": 1, "end": 2},
            {"id": "a.py:5:g", "name": "g", "kind": "function", "file": "a.py", "line": 5, "end": 6},
            {"id": "b.py:1:h", "name": "h", "kind": "function", "file": "b.py", "line": 1, "end": 2}
        ],
        "edges": {}, "strong_edges": {}, "weights": [], "call_order": {},
        "branches": {}, "module_refs": {}, "strong_module_refs": {},
        "roots": ["a.py:1:f"], "product_roots": [], "reasons": {},
        "roots_by_reason": {
            "http_route": ["a.py:1:f", "a.py:5:g", "b.py:1:h"],
            "root_module": ["a.py:1:f"]
        },
        "levels": {}, "pagerank": []
    }))
    .expect("synthetic graph deserializes");
    let (cands, question) = door_candidates(&g2, 8);
    assert_eq!(
        cands,
        vec![
            "a.py  (2 entries)".to_owned(),
            "b.py  (1 entries)".to_owned()
        ],
        "most_common order and format"
    );
    assert_eq!(
        question,
        "ASK THE USER which of these files are the doors of the product and how to GROUP \
         them (\"the web app\", \"the Telegram webhook\"). The grouping is a statement \
         about the product; nothing in the code knows it. Then declare them under \
         [surfaces] and run this again."
    );
    let (top1, _) = door_candidates(&g2, 1);
    assert_eq!(top1, vec!["a.py  (2 entries)".to_owned()], "top truncates");
}

#[test]
fn blueprint_grouping_fallback_is_reported() {
    // No [modules] declared: nodes are directories and the model says so.
    let g: Graph = serde_json::from_value(serde_json::json!({
        "symbols": [
            {"id": "src/a.py:1:f", "name": "f", "kind": "function", "file": "src/a.py", "line": 1, "end": 2},
            {"id": "src/b.py:1:g", "name": "g", "kind": "function", "file": "src/b.py", "line": 1, "end": 2}
        ],
        "edges": {"src/a.py:1:f": ["src/b.py:1:g"], "src/b.py:1:g": []},
        "strong_edges": {"src/a.py:1:f": ["src/b.py:1:g"], "src/b.py:1:g": []},
        "weights": [], "call_order": {}, "branches": {},
        "module_refs": {}, "strong_module_refs": {},
        "roots": ["src/a.py:1:f"], "product_roots": ["src/a.py:1:f"], "reasons": {},
        "roots_by_reason": {}, "levels": {}, "pagerank": []
    }))
    .expect("synthetic graph deserializes");
    let cfg = ProjectConfig {
        name: "fallback".to_owned(),
        ..Default::default()
    };
    let rank: BTreeMap<String, f64> = g.symbols.iter().map(|s| (s.id.clone(), 0.5)).collect();
    let bp = blueprint_build(&g, &cfg, &rank, None);
    assert_eq!(bp.grouping, "directory");
    assert!(
        bp.grouping_note.is_some(),
        "fallback is reported, not silent"
    );
    assert!(
        bp.warnings.iter().any(|w| w.starts_with("NO DOORS")),
        "missing surfaces warn: {warnings:?}",
        warnings = bp.warnings
    );
    assert!(bp.nodes.iter().all(|n| !n.declared));
}

#[test]
fn blueprint_is_deterministic_across_two_runs() {
    let g = graph();
    let o = oracle();
    let rank = pagerank(&g, &o.value().config);
    let a = blueprint_build(&g, &o.value().config, &rank, None);
    let b = blueprint_build(&g, &o.value().config, &rank, None);
    assert_eq!(a, b, "two runs differ");
    assert_eq!(blueprint_report(&a), blueprint_report(&b), "reports differ");
    assert_eq!(
        serde_json::to_string(&a).unwrap(),
        serde_json::to_string(&b).unwrap(),
        "second serialization differs"
    );
}
