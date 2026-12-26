//! `--sequence` without destination: a type is not a step, and the calls the
//! entry itself makes are shown whole.

use std::collections::BTreeMap;

use mcview_views::sequence::{
    report, trace_with, types_left_out, TraceOptions, TraceOutcome, TraceResult, TOPE_POR_NIVEL,
};
use mcview_views::{Graph, ProjectConfig};
use serde_json::{json, Map, Value};

/// `entry` names two heavy types and calls `calls` functions; the first of
/// them, `f0`, calls as many again (`g0`…).
fn graph(calls: usize) -> Graph {
    let mut symbols = Vec::new();
    let mut order: Map<String, Value> = Map::new();
    let mut add = |name: &str, kind: &str, line: usize, to: Vec<(usize, String)>| {
        let id = format!("m.ts:{line}:{name}");
        symbols.push(json!({"id": id, "name": name, "kind": kind, "file": "m.ts",
                            "line": line, "end": line}));
        order.insert(id, json!(to));
    };
    let ids = |p: &str, base: usize| -> Vec<(usize, String)> {
        (0..calls).map(|i| (10 + i, format!("m.ts:{}:{p}{i}", base + i))).collect()
    };
    let mut from_entry = vec![(2, "m.ts:900:T0".to_owned()), (3, "m.ts:901:T1".to_owned())];
    from_entry.extend(ids("f", 100));
    add("entry", "function", 1, from_entry);
    add("T0", "type", 900, vec![]);
    add("T1", "type", 901, vec![]);
    for i in 0..calls {
        let to = if i == 0 { ids("g", 500) } else { vec![] };
        add(&format!("f{i}"), "function", 100 + i, to);
        add(&format!("g{i}"), "function", 500 + i, vec![]);
    }
    let edges: Map<String, Value> = order
        .iter()
        .map(|(k, v)| {
            let to: Vec<Value> = v.as_array().unwrap().iter().map(|p| p[1].clone()).collect();
            (k.clone(), Value::Array(to))
        })
        .collect();
    serde_json::from_value(json!({
        "symbols": symbols, "edges": edges, "strong_edges": edges, "weights": [],
        "call_order": order, "branches": {}, "module_refs": {}, "strong_module_refs": {},
        "roots": [], "product_roots": [], "reasons": {}, "roots_by_reason": {},
        "levels": {}, "pagerank": []
    }))
    .expect("graph deserializes")
}

fn walk(g: &Graph, opts: TraceOptions<'_>) -> TraceResult {
    // The types outweigh every call, as shared types do in real projects.
    let rank = BTreeMap::from([("m.ts:900:T0".to_owned(), 9.0), ("m.ts:901:T1".to_owned(), 9.0)]);
    match trace_with(g, &ProjectConfig::default(), &rank, "entry", &opts) {
        TraceOutcome::Traced(r) => *r,
        e => panic!("expected traced, got {e:?}"),
    }
}

#[test]
fn a_type_is_counted_and_is_not_a_step() {
    let g = graph(3);
    let r = walk(&g, TraceOptions::new());
    let names: Vec<&str> = r.tree.steps.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["f0", "f1", "f2"]);
    assert_eq!(types_left_out(&g, &r), 2);
    let text = report(&g, &ProjectConfig::default(), &TraceOutcome::Traced(Box::new(r)));
    assert!(text.contains("2 types are named along the way"), "{text}");
}

#[test]
fn the_entry_shows_every_call_and_deeper_levels_keep_the_cap() {
    let g = graph(TOPE_POR_NIVEL + 4);
    let r = walk(&g, TraceOptions::new());
    assert_eq!(r.tree.steps.len(), TOPE_POR_NIVEL + 4);
    assert_eq!(r.tree.pruned, 0);
    assert_eq!(r.tree.steps[0].steps.len(), TOPE_POR_NIVEL);
    assert_eq!(r.tree.steps[0].pruned, 4);
}

#[test]
fn an_explicit_smaller_cap_is_obeyed_at_the_entry_too() {
    let g = graph(6);
    let r = walk(&g, TraceOptions { top: 2, ..TraceOptions::new() });
    assert_eq!(r.tree.steps.len(), 2);
    assert_eq!(r.tree.pruned, 4);
}

#[test]
fn a_walk_towards_a_type_still_reaches_it() {
    let g = graph(3);
    let r = walk(&g, TraceOptions { dst: Some("T0"), ..TraceOptions::new() });
    let names: Vec<&str> = r.tree.steps.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["T0"], "a type asked for as destination is not left out");
    assert_eq!(types_left_out(&g, &r), 0);
}
