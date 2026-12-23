//! Parity tests for `decisions` and `workshop` against the versioned goldens.
//!
//! Provenance: instantáneas de mcview; se regeneran con
//! `MCVIEW_BLESS=1 cargo test -p mcview-views --test it composed_parity`; todo cambio se
//! revisa en el diff del PR.
//!
//! Workshop is the one declared exception: node/edge list order
//! follows the tempdir walk in Python, so both sides are sorted by
//! id/extremes before comparing (el golden exporta su nivel esperado ordenado también). Every value — levels, columns, percentages, weights,
//! the `seam` marks — is compared exact.

use mcview_golden::Golden;
use mcview_views::{
    decisions_build, decisions_report, workshop_combine, DecisionsOutcome, Graph, ProjectConfig,
    RouteSeam, WeaveInput, WorkshopProject,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn golden() -> Golden<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/composed/fixture.json");
    Golden::open(path)
}

fn weave_input(g: &Value) -> (WeaveInput, BTreeMap<String, String>, String, String) {
    let w = &g["weave"];
    let graph: Graph = serde_json::from_value(w["graph"].clone()).expect("weave graph");
    let cfgs: BTreeMap<String, ProjectConfig> =
        serde_json::from_value(w["cfgs"].clone()).expect("weave cfgs");
    let applied_seams: Vec<RouteSeam> =
        serde_json::from_value(w["applied_seams"].clone()).expect("applied seams");
    let statuses: BTreeMap<String, String> =
        serde_json::from_value(w["statuses"].clone()).expect("statuses");
    (
        WeaveInput {
            graph,
            cfgs,
            applied_seams,
        },
        statuses,
        w["src"].as_str().expect("src").to_string(),
        w["dst"].as_str().expect("dst").to_string(),
    )
}

fn outcome_value(o: &DecisionsOutcome) -> Value {
    match o {
        DecisionsOutcome::Error(e) => json!({"error": e}),
        DecisionsOutcome::Model(m) => serde_json::to_value(m).expect("model serialize"),
    }
}

fn obs_map(g: &Value, key: &str) -> BTreeMap<String, i64> {
    serde_json::from_value(g["weave"][key].clone()).expect("obs map")
}

#[test]
fn decisions_main_collapsed_matches_oracle_byte_for_byte() {
    let mut g = golden();
    assert!(
        g.value()["provenance"]["oracle"]
            .as_str()
            .is_some_and(|s| s.contains("oracle_composed")),
        "fixture carries its provenance"
    );
    let (weave, statuses, src, dst) = weave_input(g.value());
    let out = decisions_build(&weave, &src, &dst, &statuses, None, true);
    g.check_ptr(
        "/decisions/main/model",
        outcome_value(&out),
        "decisions.build main",
    );
    g.check_ptr(
        "/decisions/main/report",
        Value::String(decisions_report(&out)),
        "decisions.report main (byte for byte)",
    );
    // Determinism between runs over the same export.
    let again = decisions_build(&weave, &src, &dst, &statuses, None, true);
    assert_eq!(again, out, "deterministic main");
}

#[test]
fn decisions_no_collapse_matches_oracle() {
    let mut g = golden();
    let (weave, statuses, src, dst) = weave_input(g.value());
    let out = decisions_build(&weave, &src, &dst, &statuses, None, false);
    g.check_ptr(
        "/decisions/no_collapse/model",
        outcome_value(&out),
        "decisions.build no_collapse",
    );
    g.check_ptr(
        "/decisions/no_collapse/report",
        Value::String(decisions_report(&out)),
        "decisions.report no_collapse",
    );
}

#[test]
fn decisions_annotate_with_runtime_empty_and_fixture_match_oracle() {
    let mut g = golden();
    let (weave, statuses, src, dst) = weave_input(g.value());

    let empty: BTreeMap<String, i64> = BTreeMap::new();
    let out = decisions_build(&weave, &src, &dst, &statuses, Some(&empty), true);
    g.check_ptr(
        "/decisions/obs_empty/model",
        outcome_value(&out),
        "obs empty (annotate_with_runtime)",
    );
    g.check_ptr(
        "/decisions/obs_empty/report",
        Value::String(decisions_report(&out)),
        "obs empty report",
    );

    let fixture_obs = obs_map(g.value(), "obs_fixture");
    let out = decisions_build(&weave, &src, &dst, &statuses, Some(&fixture_obs), true);
    g.check_ptr("/decisions/obs_fixture/model", outcome_value(&out), "obs fixture");
    g.check_ptr(
        "/decisions/obs_fixture/report",
        Value::String(decisions_report(&out)),
        "obs fixture report",
    );

    let both = obs_map(g.value(), "obs_both");
    let out = decisions_build(&weave, &src, &dst, &statuses, Some(&both), true);
    g.check_ptr(
        "/decisions/obs_both/model",
        outcome_value(&out),
        "obs both branches",
    );
    g.check_ptr(
        "/decisions/obs_both/report",
        Value::String(decisions_report(&out)),
        "obs both report",
    );
}

#[test]
fn decisions_no_path_is_an_error_in_the_result() {
    let mut g = golden();
    let (weave, statuses, src, _) = weave_input(g.value());
    let dst = g.value()["weave"]["dst_no_path"]
        .as_str()
        .unwrap()
        .to_owned();
    let out = decisions_build(&weave, &src, &dst, &statuses, None, true);
    g.check_ptr(
        "/decisions/error/model",
        outcome_value(&out),
        "no-path error dict",
    );
    g.check_ptr(
        "/decisions/error/report",
        Value::String(decisions_report(&out)),
        "no-path error report",
    );
}

/// Sorts the composed level's nodes/edges so the comparison does not
/// depend on the tempdir walk order (see the module header).
fn canonical(mut v: Value) -> Value {
    if let Some(level) = v.get_mut("levels").and_then(|l| l.get_mut("module")) {
        if let Some(nodes) = level.get_mut("nodes").and_then(Value::as_array_mut) {
            nodes.sort_by(|a, b| {
                a["id"]
                    .as_str()
                    .cmp(&b["id"].as_str())
                    .then_with(|| a.to_string().cmp(&b.to_string()))
            });
        }
        if let Some(edges) = level.get_mut("edges").and_then(Value::as_array_mut) {
            edges.sort_by(|a, b| {
                (
                    a["from"].as_str(),
                    a["to"].as_str(),
                    a["weight"].to_string(),
                )
                    .cmp(&(
                        b["from"].as_str(),
                        b["to"].as_str(),
                        b["weight"].to_string(),
                    ))
                    .then_with(|| a.to_string().cmp(&b.to_string()))
            });
        }
    }
    v
}

#[test]
fn workshop_combine_matches_oracle() {
    let mut g = golden();
    let projects: BTreeMap<String, WorkshopProject> =
        serde_json::from_value(g.value()["workshop"]["projects"].clone())
            .expect("workshop projects");
    // The dedup decoy is part of the input: alphacopy shares alpha's
    // root and declares no seams, so it must lose.
    assert!(
        projects.contains_key("alphacopy"),
        "fixture includes the decoy"
    );

    let model = workshop_combine(&projects);
    assert_eq!(
        model.workspace,
        vec!["alpha".to_string(), "beta".to_string()]
    );
    assert_eq!(model.project, "alpha + beta");
    assert_eq!(model.seams, 3, "seam edges are marked as such");
    assert_eq!(
        model.shared_resources.len(),
        2,
        "shared table+rpc, never edges"
    );
    let got = serde_json::to_value(&model).expect("workshop serialize");
    g.check_ptr(
        "/workshop/expected",
        canonical(got),
        "workshop.combine composed model",
    );

    // Determinism between runs over the same inputs.
    assert_eq!(workshop_combine(&projects), model, "deterministic workshop");
}
