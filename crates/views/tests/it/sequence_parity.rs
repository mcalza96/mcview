//! Parity tests for sequence/reach against the versioned goldens.
//!
//! Provenance: instantáneas de mcview; se regeneran con
//! `MCVIEW_BLESS=1 cargo test -p mcview-views --test it sequence_parity`; todo cambio se
//! revisa en el diff del PR.
//!
//! Float literals are re-parsed with the std parser (serde_json differs
//! by 1 ulp on some literals; see heatmap_parity.rs): "share" runs over
//! every target's lines in sorted-key order, then "visits" likewise is
//! NOT the document order — patching is per-key over the whole document,
//! which matches sorted-keys dumps target by target.

use crate::common::*;
use mcview_golden::Golden;
use mcview_views::{
    collapse, collect_ids, count_leaves, mermaid, mermaid_id, reach_all, report, report_reach,
    signature, trace_with, Graph, ProjectConfig, ReachOutcome, ReachResult, Signature,
    StepNode, TraceOptions, TraceOutcome,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

fn graph() -> Graph {
    let path = repo_root().join("crates/facts/tests/golden/graph.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing golden {}: {e}", path.display()));
    let mut g: Graph =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("graph.json deserialize: {e}"));
    let masses = exact_floats(&text, "mass");
    assert_eq!(masses.len(), g.pagerank.len(), "mass literals vs pagerank");
    for (entry, m) in g.pagerank.iter_mut().zip(masses) {
        entry.mass = m;
    }
    g
}

fn rank_of(g: &Graph) -> BTreeMap<String, f64> {
    g.pagerank.iter().map(|e| (e.id.clone(), e.mass)).collect()
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct RuntimeOracle {
    observados_en_el_relato: (usize, usize),
    regla: String,
}

#[derive(Clone, Deserialize, Serialize)]
struct TraceOracle {
    entry: String,
    steps_before_collapse: usize,
    steps: usize,
    dst: Option<String>,
    starts_at: String,
    of_candidates: usize,
    tree: StepNode,
    en_algun_camino: Option<usize>,
    runtime: Option<RuntimeOracle>,
}

#[derive(Clone, Deserialize, Serialize)]
struct TargetOracle {
    trace: TraceOracle,
    report: String,
    mermaid: String,
    reach: ReachResult,
    report_reach: String,
}

#[derive(Deserialize, Serialize)]
struct SequenceOracle {
    config: ProjectConfig,
    targets: BTreeMap<String, TargetOracle>,
}

fn oracle() -> Golden<SequenceOracle> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/sequence.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing oracle {}: {e}", path.display()));
    let mut golden: Golden<SequenceOracle> = Golden::open(path);
    let o = golden.value_mut();
    // Patch "share"/"visits" literals in document order (sorted keys:
    // targets in key order, lines before symbols inside each reach).
    let shares = exact_floats(&text, "share");
    let total_lines: usize = o.targets.values().map(|t| t.reach.lines.len()).sum();
    assert_eq!(shares.len(), total_lines, "share literals vs lines");
    let mut share_iter = shares.iter();
    for t in o.targets.values_mut() {
        for row in t.reach.lines.iter_mut() {
            row.share = *share_iter.next().expect("share chunk");
        }
    }
    let visits = exact_floats(&text, "visits");
    let total_syms: usize = o.targets.values().map(|t| t.reach.symbols.len()).sum();
    assert_eq!(visits.len(), total_syms, "visits literals vs symbols");
    let mut visit_iter = visits.iter();
    for t in o.targets.values_mut() {
        for row in t.reach.symbols.iter_mut() {
            row.visits = *visit_iter.next().expect("visits chunk");
        }
    }
    golden
}

fn obs_fixed(g: &Graph) -> BTreeSet<String> {
    g.symbols
        .iter()
        .filter(|s| s.file == "views/sequence.py")
        .map(|s| s.id.clone())
        .collect()
}

fn run_case(
    g: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    key: &str,
    t: &TargetOracle,
) -> (TraceOutcome, ReachOutcome) {
    let entry = t.trace.entry.as_str();
    let obs = if key.contains("(obs)") {
        Some(obs_fixed(g))
    } else {
        None
    };
    let mut options = TraceOptions::new();
    if key.contains("(top=2)") {
        options.top = 2;
    }
    if obs.is_some() {
        options.obs = obs.as_ref();
    }
    if key.contains("(dst)") {
        options.dst = Some("views/sequence.py:collapse");
    }
    let outcome = trace_with(g, cfg, rank, entry, &options);
    let reach = reach_all(g, cfg, entry, obs.as_ref(), None, false);
    (outcome, reach)
}

#[test]
fn sequence_views_match_oracle_exactly() {
    let g = graph();
    let mut o = oracle();
    let cfg = o.value().config.clone();
    let rank = rank_of(&g);
    assert_eq!(
        o.value().targets.len(),
        5,
        "golden targets (check_view + fixed + 3 variants)"
    );

    let keys: Vec<String> = o.value().targets.keys().cloned().collect();
    for key in keys {
        let t = o.value().targets[&key].clone();
        let (outcome, reach) = run_case(&g, &cfg, &rank, &key, &t);
        let traced = match &outcome {
            TraceOutcome::Traced(r) => r.as_ref(),
            TraceOutcome::Error(e) => panic!("{key}: unexpected trace error {e}"),
        };
        let actual_runtime = traced.runtime_observados.map(|n| RuntimeOracle {
            observados_en_el_relato: n,
            regla: "confirma, no descarta".to_owned(),
        });
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().trace.entry,
            traced.entry.clone(),
            &format!("{key}: entry"),
        );
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().trace.steps,
            traced.steps,
            &format!("{key}: steps"),
        );
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().trace.steps_before_collapse,
            traced.steps_before_collapse,
            &format!("{key}: steps_before_collapse"),
        );
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().trace.dst,
            traced.dst.clone(),
            &format!("{key}: dst"),
        );
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().trace.starts_at,
            traced.starts_at.clone(),
            &format!("{key}: starts_at"),
        );
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().trace.of_candidates,
            traced.of_candidates,
            &format!("{key}: of_candidates"),
        );
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().trace.tree,
            traced.tree.clone(),
            &format!("{key}: tree exact"),
        );
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().trace.en_algun_camino,
            traced.en_algun_camino,
            &format!("{key}: en_algun_camino"),
        );
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().trace.runtime,
            actual_runtime,
            &format!("{key}: runtime (observed, total)"),
        );
        match (&traced.runtime_observados, &o.value().targets[&key].trace.runtime) {
            (Some(n), Some(rt)) => {
                assert_eq!(
                    *n, rt.observados_en_el_relato,
                    "{key}: runtime (observed, total)"
                );
                assert_eq!(n.1, traced.steps, "{key}: runtime total = collapsed steps");
                assert_eq!(rt.regla, "confirma, no descarta", "{key}: runtime regla");
            }
            (None, None) => {}
            other => panic!("{key}: runtime mismatch {other:?}"),
        }
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().report,
            report(&g, &cfg, &outcome),
            &format!("{key}: report byte-identical"),
        );
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().mermaid,
            mermaid(&g, &cfg, &outcome),
            &format!("{key}: mermaid byte-identical"),
        );

        match &reach {
            ReachOutcome::Reached(r) => {
                // T-RUST-19CH: `reachable_ids` is not in the oracle (it is
                // never serialized); it must list exactly `reachable` ids,
                // and everything else matches the oracle exactly.
                assert_eq!(r.reachable_ids.len(), r.reachable, "{key}: reachable_ids");
                let mut sin_ids = r.clone();
                sin_ids.reachable_ids.clear();
                o.check(
                    |o| &mut o.targets.get_mut(&key).unwrap().reach,
                    sin_ids,
                    &format!("{key}: reach exact"),
                )
            }
            ReachOutcome::Error(e) => panic!("{key}: unexpected reach error {e}"),
        }
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().report_reach,
            report_reach(&reach),
            &format!("{key}: report_reach byte-identical"),
        );
    }
}

#[test]
fn sequence_is_deterministic_across_two_runs() {
    let g = graph();
    let o = oracle();
    let cfg = o.value().config.clone();
    let rank = rank_of(&g);
    for (key, t) in &o.value().targets {
        let (a_out, a_reach) = run_case(&g, &cfg, &rank, key, t);
        let (b_out, b_reach) = run_case(&g, &cfg, &rank, key, t);
        assert_eq!(a_out, b_out, "{key}: trace differs between runs");
        assert_eq!(a_reach, b_reach, "{key}: reach differs between runs");
        assert_eq!(
            report(&g, &cfg, &a_out),
            report(&g, &cfg, &b_out),
            "{key}: report differs"
        );
        assert_eq!(
            report_reach(&a_reach),
            report_reach(&b_reach),
            "{key}: report_reach differs"
        );
    }
}

fn node(id: &str, name: &str, loc: &str, steps: Vec<StepNode>) -> StepNode {
    StepNode {
        id: id.to_owned(),
        name: name.to_owned(),
        loc: loc.to_owned(),
        line: None,
        steps,
        pruned: 0,
        off_path: None,
        ejecutado: None,
        repeats: None,
        times: None,
        already_told: None,
        hidden: None,
        has_loop: false,
        inside_loop: false,
    }
}

#[test]
fn synthetic_collapse_signature_and_counts() {
    // Mismo destino en cada repetición (T-RUST-19EH): p1/p2 comparten id
    // (y el de su hijo x), y los tres y comparten el suyo; los loc son
    // solo para nombrar qué nodo quedó.
    let leaf = |loc: &str| node("x-dest", "x", loc, vec![]);
    let p1 = node("p-dest", "p", "f.py:1", vec![leaf("f.py:2")]);
    let p2 = node("p-dest", "p", "f.py:9", vec![leaf("f.py:10")]);
    let tree = node(
        "root-id",
        "root",
        "f.py:0",
        vec![
            p1,
            p2,
            node("y-dest", "y", "f.py:20", vec![]),
            node("y-dest", "y", "f.py:21", vec![]),
            node("y-dest", "y", "f.py:22", vec![]),
        ],
    );
    assert_eq!(
        signature(&tree.steps[0]),
        Signature(
            "p".to_owned(),
            "p-dest".to_owned(),
            vec![Signature("x".to_owned(), "x-dest".to_owned(), vec![])]
        ),
        "signature is the recursive shape, with destination"
    );
    let collapsed = collapse(tree);
    assert_eq!(
        collapsed.steps.len(),
        3,
        "kept p1, truncated p2, merged y×3"
    );
    assert_eq!(collapsed.steps[0].times, None, "p1 carries no counter");
    assert_eq!(collapsed.steps[0].steps.len(), 1, "p1 narrated in full");
    assert_eq!(
        collapsed.steps[1].already_told.as_deref(),
        Some("f.py:1"),
        "p2 references where its shape was told"
    );
    assert_eq!(collapsed.steps[1].hidden, Some(2), "p2 hides itself + leaf");
    assert!(collapsed.steps[1].steps.is_empty(), "p2 not repeated");
    assert_eq!(
        collapsed.steps[2].times,
        Some(3),
        "three y siblings merge to ×3"
    );
    assert_eq!(collapsed.steps[2].loc, "f.py:20", "first sibling kept");
    assert_eq!(count_leaves(&collapsed), 5, "root + p1+x + p2 + merged y");
    let mut ids = BTreeSet::new();
    collect_ids(&collapsed, &mut ids);
    assert_eq!(ids.len(), 4, "collect_ids over the collapsed tree");
}

#[test]
fn collapse_no_junta_homonimos_de_distinto_destino() {
    // Caso del ticket: dos `push` homónimos, seguidos, en archivos
    // distintos. No se juntan en «×2»: el segundo destino queda a la vista.
    let tree = node(
        "src/lib.rs:5:dos",
        "dos",
        "src/lib.rs:5",
        vec![
            node("src/pila.rs:3:push", "push", "src/pila.rs:3", vec![]),
            node("src/otra.rs:3:push", "push", "src/otra.rs:3", vec![]),
        ],
    );
    let collapsed = collapse(tree);
    assert_eq!(collapsed.steps.len(), 2, "ambos push quedan");
    assert_eq!(collapsed.steps[0].loc, "src/pila.rs:3");
    assert_eq!(collapsed.steps[1].loc, "src/otra.rs:3");
    assert_eq!(collapsed.steps[0].times, None, "sin contador en el primero");
    assert_eq!(collapsed.steps[1].times, None, "sin contador en el segundo");
    let mut ids = BTreeSet::new();
    collect_ids(&collapsed, &mut ids);
    assert!(ids.contains("src/pila.rs:3:push"), "id pila presente: {ids:?}");
    assert!(ids.contains("src/otra.rs:3:push"), "id otra presente: {ids:?}");
}

#[test]
fn collapse_junta_llamadas_al_mismo_destino() {
    // Mismo destino repetido: sí sale «×2».
    let tree = node(
        "src/lib.rs:5:dos",
        "dos",
        "src/lib.rs:5",
        vec![
            node("src/pila.rs:3:push", "push", "src/pila.rs:3", vec![]),
            node("src/pila.rs:3:push", "push", "src/pila.rs:3", vec![]),
        ],
    );
    let collapsed = collapse(tree);
    assert_eq!(collapsed.steps.len(), 1, "quedan en un paso");
    assert_eq!(collapsed.steps[0].times, Some(2), "mismo destino: ×2");
    assert_eq!(collapsed.steps[0].loc, "src/pila.rs:3", "primer destino");
}

#[test]
fn collapse_no_omite_subarbol_de_otro_destino() {
    // «already told» solo para el mismo destino: el subárbol del segundo
    // push (otra.rs) se narra, no se omite como el de pila.rs.
    let tree = node(
        "src/lib.rs:5:dos",
        "dos",
        "src/lib.rs:5",
        vec![
            node(
                "src/pila.rs:3:push",
                "push",
                "src/pila.rs:3",
                vec![node("src/pila.rs:6:anota", "anota", "src/pila.rs:6", vec![])],
            ),
            node(
                "src/otra.rs:3:push",
                "push",
                "src/otra.rs:3",
                vec![node("src/otra.rs:6:anota", "anota", "src/otra.rs:6", vec![])],
            ),
        ],
    );
    let collapsed = collapse(tree);
    assert_eq!(collapsed.steps.len(), 2, "ambos push quedan");
    assert_eq!(collapsed.steps[1].already_told, None, "no se omite");
    assert_eq!(collapsed.steps[1].hidden, None, "nada oculto");
    assert_eq!(collapsed.steps[1].steps.len(), 1, "su hijo se narra");
    assert_eq!(collapsed.steps[1].steps[0].loc, "src/otra.rs:6");
    assert_eq!(collapsed.steps[1].steps[0].id, "src/otra.rs:6:anota");
}

fn synthetic_graph() -> Graph {
    serde_json::from_value(serde_json::json!({
        "symbols": [
            {"id": "m.py:1:a", "name": "a", "kind": "function", "file": "m.py", "line": 1, "end": 9},
            {"id": "m.py:2:b", "name": "b", "kind": "function", "file": "m.py", "line": 2, "end": 9},
            {"id": "m.py:3:c", "name": "c", "kind": "function", "file": "m.py", "line": 3, "end": 9},
            {"id": "m.py:4:d", "name": "d", "kind": "function", "file": "m.py", "line": 4, "end": 9},
            {"id": "e.py:1:e", "name": "e", "kind": "function", "file": "e.py", "line": 1, "end": 9}
        ],
        "edges": {"m.py:1:a": ["m.py:2:b", "m.py:3:c", "m.py:4:d"],
                  "m.py:2:b": ["m.py:3:c", "m.py:1:a"], "m.py:3:c": [], "m.py:4:d": [], "e.py:1:e": []},
        "strong_edges": {"m.py:1:a": ["m.py:2:b", "m.py:3:c", "m.py:4:d"],
                  "m.py:2:b": ["m.py:3:c", "m.py:1:a"], "m.py:3:c": [], "m.py:4:d": [], "e.py:1:e": []},
        "weights": [{"from": "m.py:1:a", "to": "m.py:2:b", "weight": 1.0},
                    {"from": "m.py:1:a", "to": "m.py:3:c", "weight": 1.0},
                    {"from": "m.py:1:a", "to": "m.py:4:d", "weight": 1.0},
                    {"from": "m.py:2:b", "to": "m.py:3:c", "weight": 1.0},
                    {"from": "m.py:2:b", "to": "m.py:1:a", "weight": 1.0}],
        "call_order": {"m.py:1:a": [[2, "m.py:2:b"], [3, "m.py:3:c"], [4, "m.py:4:d"]],
                       "m.py:2:b": [[5, "m.py:3:c"], [6, "m.py:1:a"]],
                       "m.py:3:c": [], "m.py:4:d": [], "e.py:1:e": []},
        "branches": {}, "module_refs": {}, "strong_module_refs": {},
        "roots": ["m.py:1:a"], "product_roots": ["m.py:1:a"], "reasons": {},
        "roots_by_reason": {}, "levels": {}, "pagerank": []
    }))
    .expect("synthetic graph deserializes")
}

fn synthetic_rank() -> BTreeMap<String, f64> {
    BTreeMap::from([
        ("m.py:1:a".to_owned(), 10.0),
        ("m.py:2:b".to_owned(), 5.0),
        ("m.py:3:c".to_owned(), 1.0),
        ("m.py:4:d".to_owned(), 3.0),
    ])
}

#[test]
fn synthetic_trace_cycles_obs_and_depth() {
    let g = synthetic_graph();
    let cfg = ProjectConfig::default();
    let rank = synthetic_rank();

    // A symbol name is that symbol (T-RUST-19BX); a file widens to its
    // symbols and the heaviest starts, as before.
    let named = match trace_with(&g, &cfg, &rank, "b", &TraceOptions::new()) {
        TraceOutcome::Traced(r) => r,
        e => panic!("expected traced, got {e:?}"),
    };
    assert_eq!(named.of_candidates, 1, "a symbol name is that symbol");
    assert_eq!(named.starts_at, "m.py:2", "the named symbol starts, not the heaviest");
    let traced = match trace_with(&g, &cfg, &rank, "m.py", &TraceOptions::new()) {
        TraceOutcome::Traced(r) => r,
        e => panic!("expected traced, got {e:?}"),
    };
    assert_eq!(traced.of_candidates, 4, "a file widens to its symbols");
    assert_eq!(traced.starts_at, "m.py:1", "heaviest candidate starts");
    let names: Vec<&str> = traced.tree.steps.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["b", "c", "d"], "chosen by mass, narrated by line");
    let b = &traced.tree.steps[0];
    assert_eq!(b.steps[1].name, "a", "b calls back into a");
    assert_eq!(b.steps[1].repeats, Some(true), "cycle cut and marked");
    assert_eq!(
        traced.tree.steps[1].repeats, None,
        "expanded leaf: no repeats key"
    );
    assert_eq!(traced.tree.pruned, 0);

    // Depth 1: children are cut leaves with repeats=false (not seen).
    let shallow = match trace_with(
        &g,
        &cfg,
        &rank,
        "a",
        &TraceOptions {
            depth: 1,
            ..TraceOptions::new()
        },
    ) {
        TraceOutcome::Traced(r) => r,
        e => panic!("expected traced, got {e:?}"),
    };
    assert_eq!(
        shallow.tree.steps[0].repeats,
        Some(false),
        "depth cut, not a cycle"
    );
    assert!(shallow.tree.steps.iter().all(|s| s.steps.is_empty()));

    // Observation: only membership marks; runtime counts after collapse.
    let obs: BTreeSet<String> = ["m.py:1:a".to_owned(), "m.py:2:b".to_owned()]
        .into_iter()
        .collect();
    let observed = match trace_with(
        &g,
        &cfg,
        &rank,
        "a",
        &TraceOptions {
            obs: Some(&obs),
            ..TraceOptions::new()
        },
    ) {
        TraceOutcome::Traced(r) => r,
        e => panic!("expected traced, got {e:?}"),
    };
    assert_eq!(observed.tree.ejecutado, Some(true), "root observed");
    assert_eq!(observed.tree.steps[0].ejecutado, Some(true), "b observed");
    assert_eq!(
        observed.tree.steps[1].ejecutado,
        Some(false),
        "c not observed"
    );
    assert_eq!(
        observed.runtime_observados,
        Some((3, 6)),
        "root a, b, and the repeats-a cut node are marked (ejecutado is set before the cut)"
    );
    let text = report(&g, &cfg, &TraceOutcome::Traced(observed));
    assert!(text.contains("✓"), "observed mark in report:\n{text}");
    assert!(text.contains("· "), "not-observed mark in report:\n{text}");

    // Unresolved entry: error text, report and mermaid mirrors.
    let failed = trace_with(&g, &cfg, &rank, "nope", &TraceOptions::new());
    assert_eq!(
        failed,
        TraceOutcome::Error("did not resolve: nope".to_owned())
    );
    assert_eq!(report(&g, &cfg, &failed), "\n  did not resolve: nope\n");
    assert_eq!(mermaid(&g, &cfg, &failed), "did not resolve: nope");
}

#[test]
fn synthetic_dst_off_path_and_no_path() {
    let g = synthetic_graph();
    let cfg = ProjectConfig::default();
    let rank = synthetic_rank();

    let routed = match trace_with(
        &g,
        &cfg,
        &rank,
        "a",
        &TraceOptions {
            dst: Some("m.py:c"),
            ..TraceOptions::new()
        },
    ) {
        TraceOutcome::Traced(r) => r,
        e => panic!("expected traced, got {e:?}"),
    };
    assert_eq!(routed.dst.as_deref(), Some("m.py:c"));
    assert_eq!(
        routed.en_algun_camino,
        Some(3),
        "a, b and c lie on a path to c"
    );
    assert_eq!(routed.tree.off_path, Some(1), "d is off the route from a");
    let names: Vec<&str> = routed.tree.steps.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["b", "c"], "only on-path calls narrated");
    let text = report(&g, &cfg, &TraceOutcome::Traced(routed));
    assert!(
        text.contains("(1 calls from a that do not llevan al target_node)"),
        "off-path line (Python's mixed-language string, verbatim):\n{text}"
    );

    let no_path = trace_with(
        &g,
        &cfg,
        &rank,
        "a",
        &TraceOptions {
            dst: Some("e"),
            ..TraceOptions::new()
        },
    );
    assert_eq!(
        no_path,
        TraceOutcome::Error(
            "no path from «a» to «e»: «a» reaches 4 symbols. If there has to be one, the junction is probably a seam that is not declared in the `.toml` of the project that uses it."
                .to_owned()
        )
    );
}

#[test]
fn synthetic_reach_counts() {
    let g = synthetic_graph();
    let cfg = ProjectConfig::default();
    let obs: BTreeSet<String> = ["m.py:1:a".to_owned(), "m.py:2:b".to_owned()]
        .into_iter()
        .collect();
    let narrated: BTreeSet<String> = ["m.py:1:a".to_owned(), "m.py:3:c".to_owned()]
        .into_iter()
        .collect();
    match reach_all(&g, &cfg, "c", None, None, false) {
        ReachOutcome::Reached(r) => assert_eq!(r.entries, 1, "a symbol name is that symbol"),
        e => panic!("expected reached, got {e:?}"),
    }
    let reached = match reach_all(&g, &cfg, "m.py", Some(&obs), Some(&narrated), false) {
        ReachOutcome::Reached(r) => r,
        e => panic!("expected reached, got {e:?}"),
    };
    assert_eq!(reached.entries, 4, "a file widens to its symbols");
    assert_eq!(reached.reachable, 4, "m.py closure; e.py isolated");
    assert_eq!(reached.unambiguous, 4);
    assert_eq!(reached.edges, 5, "a×3 + b×2 inside the set");
    assert_eq!(reached.of_project, 5);
    assert!(reached.weighted);
    assert_eq!(reached.executed, Some(2));
    assert_eq!(reached.narrated, Some(2));
    assert_eq!(reached.lines.len(), 1);
    assert_eq!(reached.lines[0].line, "m.py");
    assert_eq!(reached.lines[0].executed, 2);
    assert_eq!(reached.symbols.len(), 4, "every entry starts at 1.0 visits");
    assert_eq!(reached.not_listed, 0);
    let text = report_reach(&ReachOutcome::Reached(reached));
    assert!(text.contains("executed"), "executed column shown:\n{text}");
    assert!(
        text.contains("2 of them were seen executing"),
        "executed footer:\n{text}"
    );

    assert_eq!(
        reach_all(&g, &cfg, "nope", None, None, false),
        ReachOutcome::Error("did not resolve: nope".to_owned())
    );
}

#[test]
fn synthetic_mermaid_id() {
    assert_eq!(mermaid_id("a b/c-d"), "a_b_c_d");
    assert_eq!(
        mermaid_id("Extracción"),
        "Extracción",
        "unicode alphanumerics kept"
    );
    assert_eq!(
        mermaid_id(&"x".repeat(30)).chars().count(),
        24,
        "first 24 chars"
    );
}
