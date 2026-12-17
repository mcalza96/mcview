//! Parity tests for services, route and locks against the versioned goldens.
//!
//! Provenance: instantáneas de mcview; se regeneran con
//! `MCVIEW_BLESS=1 cargo test -p mcview-views --test services_route_locks_parity`; todo cambio se
//! revisa en el diff del PR.

use mcview_golden::Golden;
use mcview_views::{
    Graph, ProjectConfig, RouteOutcome, RouteSeam, locks_verify, pagerank, propose, read_rows,
    route_report, route_trace, services_from_files, services_reach, services_shared,
};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn graph() -> Graph {
    let path = repo_root().join("crates/facts/tests/golden/graph.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing golden {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("graph.json deserialize: {e}"))
}

fn golden() -> Golden<Value> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/services_route_locks.json");
    Golden::open(path)
}

fn config(g: &Value) -> ProjectConfig {
    serde_json::from_value(g["config"].clone()).expect("corpus config")
}

fn as_value_route(outcome: &RouteOutcome) -> Value {
    match outcome {
        RouteOutcome::Error(e) => json!({"error": e}),
        RouteOutcome::Trace(t) => serde_json::to_value(t).expect("trace serialize"),
    }
}

fn sets_value(m: &[(String, BTreeSet<String>)]) -> Value {
    Value::Object(
        m.iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    Value::Array(v.iter().cloned().map(Value::String).collect()),
                )
            })
            .collect(),
    )
}

// Era-index signatures (main): `reach` takes the declared `[services]`
// pairs in declaration order instead of the config, and there is no
// `strong` flag — it closes over `strong_edges`. Python's `strong=False`
// closes over the complete graph, so the weak bound feeds that graph
// through the same field, reusing the same production `reach`.
fn declared(cfg: &ProjectConfig) -> Vec<(String, String)> {
    cfg.services
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn reach_weak(g: &Graph, declared: &[(String, String)]) -> Vec<(String, BTreeSet<String>)> {
    let mut complete = g.clone();
    complete.strong_edges = complete.edges.clone();
    services_reach(&complete, declared)
}

fn counts_value(v: Vec<(String, usize)>) -> Value {
    Value::Object(
        v.into_iter()
            .map(|(k, n)| (k, Value::from(n)))
            .collect(),
    )
}

#[test]
fn services_real_matches_oracle() {
    let (g, mut gold) = (graph(), golden());
    let cfg = config(gold.value());
    let declared = declared(&cfg);
    gold.check_ptr(
        "/services_real/strong",
        sets_value(&services_reach(&g, &declared)),
        "strong reach",
    );
    gold.check_ptr(
        "/services_real/weak",
        sets_value(&reach_weak(&g, &declared)),
        "weak reach (conservative bound)",
    );
    let strong = services_reach(&g, &declared);
    let weak = reach_weak(&g, &declared);
    let sorted =
        |s: &BTreeSet<String>| Value::Array(s.iter().cloned().map(Value::String).collect());
    gold.check_ptr(
        "/services_real/shared_strong",
        sorted(&services_shared(&strong)),
        "shared strong",
    );
    gold.check_ptr(
        "/services_real/shared_weak",
        sorted(&services_shared(&weak)),
        "shared weak",
    );
    let probe: BTreeSet<String> = ["views/route.py", "graph/contracts.py", "nope.py"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    gold.check_ptr(
        "/services_real/from_files",
        counts_value(services_from_files(&strong, &probe)),
        "from_files",
    );
    // Determinism: a second run over the same export is identical.
    assert_eq!(services_reach(&g, &declared), strong);
}

#[test]
fn services_synthetic_two_entrypoints_sharing_code() {
    let mut gold = golden();
    let section = gold.value()["synth_services"].clone();
    let g: Graph = serde_json::from_value(section["graph"].clone()).expect("synth graph");
    let cfg = ProjectConfig {
        services: serde_json::from_value(section["services"].clone()).expect("synth services"),
        ..Default::default()
    };
    let declared = declared(&cfg);
    gold.check_ptr(
        "/synth_services/strong",
        sets_value(&services_reach(&g, &declared)),
        "synth strong",
    );
    gold.check_ptr(
        "/synth_services/weak",
        sets_value(&reach_weak(&g, &declared)),
        "synth weak",
    );
    let m = services_reach(&g, &declared);
    gold.check_ptr(
        "/synth_services/shared",
        Value::Array(
            services_shared(&m)
                .iter()
                .cloned()
                .map(Value::String)
                .collect(),
        ),
        "synth shared",
    );
    let probe: BTreeSet<String> = ["shared.py", "deep.py", "zzz.py"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    gold.check_ptr(
        "/synth_services/from_files",
        counts_value(services_from_files(&m, &probe)),
        "synth from_files",
    );
}

#[test]
fn route_real_matches_oracle_including_report_text() {
    let (g, mut gold) = (graph(), golden());
    let cfg = config(gold.value());
    for key in ["main", "no_choke", "no_path"] {
        let sec = gold.value()["route_real"][key].clone();
        let (src, dst) = (
            sec["src"].as_str().unwrap().to_owned(),
            sec["dst"].as_str().unwrap().to_owned(),
        );
        let out = route_trace(&g, &cfg, &src, &dst, &[]);
        gold.check_ptr(
            &format!("/route_real/{key}/trace"),
            as_value_route(&out),
            &format!("trace {key}"),
        );
        gold.check_ptr(
            &format!("/route_real/{key}/report"),
            Value::String(route_report(&g, &out)),
            &format!("report {key}"),
        );
        assert_eq!(
            route_trace(&g, &cfg, &src, &dst, &[]),
            out,
            "deterministic {key}"
        );
    }
}

#[test]
fn locks_real_config_has_no_declared_locks() {
    let (g, mut gold) = (graph(), golden());
    let cfg = config(gold.value());
    assert!(read_rows(&cfg).is_empty(), "corpus declares no [[locks]]");
    gold.check_ptr("/locks_real", locks_verify(&g, &cfg), "locks_real");
}

#[test]
fn locks_synthetic_verdicts_and_propose_match_oracle() {
    let mut gold = golden();
    let section = gold.value()["synth_locks"].clone();
    let g: Graph = serde_json::from_value(section["graph"].clone()).expect("synth graph");
    let mut cfg = config(gold.value());
    cfg.name = "synth".to_owned();
    cfg.locks = section["locks"].as_array().expect("lock rows").clone();

    // read_rows normalization alone, row by row.
    let expected_rows = read_rows(&cfg);
    assert_eq!(expected_rows.len(), cfg.locks.len());
    assert_eq!(expected_rows[8]["name"], json!("lock 9"));
    assert_eq!(
        expected_rows[8]["error"],
        json!("must declare exactly one of requires, crosses, cannot_reach; it has 0")
    );
    assert_eq!(
        expected_rows[9]["error"],
        json!("must declare exactly one of requires, crosses, cannot_reach; it has 2")
    );
    assert_eq!(expected_rows[5]["guarantee"], Value::Null);

    gold.check_ptr("/synth_locks/verify", locks_verify(&g, &cfg), "synth verify");

    let rank: BTreeMap<String, f64> = [
        ("mid.py:5:choke", 0.123456),
        ("guard.py:3:guard", 0.05),
        ("entry.py:10:start", 0.01),
        ("alt.py:5:detour", 0.02),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), *v))
    .collect();
    gold.check_ptr(
        "/synth_locks/propose",
        propose(&g, &cfg, &rank, "entry.py:start", "sink.py:finish", 10),
        "synth propose",
    );
    gold.check_ptr(
        "/synth_locks/propose_error",
        propose(&g, &cfg, &rank, "entry.py:start", "alt.py:detour", 10),
        "synth propose error",
    );
}

#[test]
fn route_synthetic_with_seam_and_propose_without_candidates() {
    let mut gold = golden();
    let section = gold.value()["synth_locks"].clone();
    let g: Graph = serde_json::from_value(section["graph"].clone()).expect("synth graph");
    let mut cfg = config(gold.value());
    cfg.name = "synth".to_owned();
    cfg.locks = section["locks"].as_array().expect("lock rows").clone();

    let seams: Vec<RouteSeam> = serde_json::from_value(json!([{
        "kind": "rpc", "literal": "/finish",
        "from": "entry.py:10:start", "to": "sink.py:7:finish"
    }]))
    .expect("seam");
    let sec = section["route"].clone();
    let (src, dst) = (
        sec["src"].as_str().unwrap().to_owned(),
        sec["dst"].as_str().unwrap().to_owned(),
    );
    let out = route_trace(&g, &cfg, &src, &dst, &seams);
    gold.check_ptr("/synth_locks/route/trace", as_value_route(&out), "route trace");
    gold.check_ptr(
        "/synth_locks/route/report",
        Value::String(route_report(&g, &out)),
        "route report",
    );

    // No node interposes on a.py → b.py:bb: the "nothing to lock" branch,
    // with its direct path as evidence.
    let none = gold.value()["synth_none"].clone();
    let g2: Graph = serde_json::from_value(none["graph"].clone()).expect("none graph");
    let rank2: BTreeMap<String, f64> = [("m.py:1:mm".to_string(), 0.5)].into_iter().collect();
    gold.check_ptr(
        "/synth_none/propose",
        propose(&g2, &cfg, &rank2, "a.py", "b.py:bb", 10),
        "synth none propose",
    );
}

#[test]
fn propose_real_finds_no_candidates_and_says_so() {
    let (g, mut gold) = (graph(), golden());
    let cfg = config(gold.value());
    let rank = pagerank(&g, &cfg);
    let got = propose(
        &g,
        &cfg,
        &rank,
        "views/route.py:trace",
        "graph/contracts.py:reaches",
        10,
    );
    let obj: &Map<String, Value> = got.as_object().expect("propose object");
    assert_eq!(obj["candidates"], json!([]));
    assert!(obj.contains_key("no_candidates"));
    gold.check_ptr("/propose_real", got, "propose_real");
}
