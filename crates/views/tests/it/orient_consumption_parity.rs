//! Parity tests for `orient` and `consumption` against the versioned goldens.
//!
//! Provenance: instantáneas de mcview; se regeneran con
//! `MCVIEW_BLESS=1 cargo test -p mcview-views --test it orient_consumption_parity`; todo cambio se
//! revisa en el diff del PR.
//!
//! Measured on this repository: `mcview.toml` declares no `[consumption]`
//! and no `[seams]`, so `no_consumer` over the real graph is the legitimately
//! empty list, and `resolve`'s seam step finds nothing on either side. The
//! consumption fixture below is synthetic (invented names) with
//! `observability`/`transport` declared and three findings.
//!
//! Float comparison: structure, strings, ints and bools must match
//! exactly. Float leaves must match within the tolerance measured at
//! generation time (`FLOAT_TOL`, printed by the test): the golden sums
//! `target_mass` over a set and `serde_json`'s decimal parse differs by
//! 1 ulp from Python's on some literals (see `heatmap_parity.rs`), so a
//! bit-exact text comparison would be measuring the harness, not the
//! view. The views' own rounded outputs (refs 1dp, cohesion 3dp, jaccard
//! 2dp) differ from the golden by whole rounding steps when wrong —
//! orders of magnitude above this tolerance.

use crate::common::*;
use mcview_golden::{bless, Golden};
use mcview_views::{
    no_consumer, orient, pagerank, resolve, resolve_with_seams, Duplicates, Graph, NoConsumerFinding,
    OrientBrief, OrientError, ProjectConfig, ResolveOutcome, SeamCatalog,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Absolute float tolerance for leaf comparison (see module note).
/// Measured max deviation against the oracle: 5.6e-17 (1 ulp). This is
/// ~4 orders above that and ~9 orders below cohesion's 0.001 rounding
/// step, so a wrong view still fails loudly.
const FLOAT_TOL: f64 = 1e-12;

/// Every `"key": <number>` literal of `text`, in document order, parsed
/// with the std parser (the 1-ulp caveat of `heatmap_parity.rs`).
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
    g
}

#[derive(Clone, Deserialize, Serialize)]
struct TargetPair {
    none: Value,
    with_dups: Value,
}

#[derive(Deserialize, Serialize)]
struct OrientOracle {
    config: ProjectConfig,
    targets: BTreeMap<String, TargetPair>,
    nonexistent: Value,
    dups: Duplicates,
    no_consumer_real: Vec<NoConsumerFinding>,
}

fn orient_oracle() -> Golden<OrientOracle> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/orient.json");
    Golden::open(path)
}

#[derive(Deserialize, Serialize)]
struct FixtureOracle {
    config: ProjectConfig,
    graph: Graph,
    no_consumer: Vec<NoConsumerFinding>,
}

fn fixture_oracle() -> Golden<FixtureOracle> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/consumption_fixture.json");
    Golden::open(path)
}

/// Recursive Value comparison: exact everywhere except float leaves,
/// which must agree within `FLOAT_TOL`. Records every mismatch with its
/// path; floats also feed `max_float_diff`.
fn collect_diffs(
    path: &str,
    expected: &Value,
    actual: &Value,
    diffs: &mut Vec<String>,
    max_float_diff: &mut f64,
) {
    match (expected, actual) {
        (Value::Object(e), Value::Object(a)) => {
            let ekeys: std::collections::BTreeSet<&String> = e.keys().collect();
            let akeys: std::collections::BTreeSet<&String> = a.keys().collect();
            if ekeys != akeys {
                diffs.push(format!("{path}: keys differ {ekeys:?} vs {akeys:?}"));
                return;
            }
            for k in ekeys {
                collect_diffs(&format!("{path}.{k}"), &e[k], &a[k], diffs, max_float_diff);
            }
        }
        (Value::Array(e), Value::Array(a)) => {
            if e.len() != a.len() {
                diffs.push(format!("{path}: len {} vs {}", e.len(), a.len()));
                return;
            }
            for (i, (x, y)) in e.iter().zip(a.iter()).enumerate() {
                collect_diffs(&format!("{path}[{i}]"), x, y, diffs, max_float_diff);
            }
        }
        (Value::Number(e), Value::Number(a)) => {
            let (Some(ef), Some(af)) = (e.as_f64(), a.as_f64()) else {
                diffs.push(format!("{path}: {e} vs {a}"));
                return;
            };
            let d = (ef - af).abs();
            if d > *max_float_diff {
                *max_float_diff = d;
            }
            if d > FLOAT_TOL {
                diffs.push(format!("{path}: {ef} vs {af} (diff {d:e})"));
            }
        }
        _ => {
            if expected != actual {
                diffs.push(format!("{path}: {expected} vs {actual}"));
            }
        }
    }
}

/// The oracle predates `incoming_rest` (T-RUST-19GO): it is checked here
/// against the totals and the shown rows, then left out so every other
/// field is still compared exactly.
fn brief_value(brief: &OrientBrief) -> Value {
    let faltan = brief.incoming_total.saturating_sub(brief.incoming.len());
    assert_eq!(
        brief.incoming_rest.len(),
        faltan.min(mcview_views::orient::MAX_INCOMING_REST),
        "incoming_rest names exactly the users past the shown rows"
    );
    let mut vistos: std::collections::BTreeSet<&str> =
        brief.incoming.iter().map(|r| r.file.as_str()).collect();
    for f in &brief.incoming_rest {
        assert!(vistos.insert(f), "incoming_rest repeats {f}");
    }
    let mut v = serde_json::to_value(brief).expect("brief serializes");
    v.as_object_mut().expect("brief is an object").remove("incoming_rest");
    v
}

#[test]
fn orient_matches_oracle_for_both_targets_with_and_without_dups() {
    let g = graph();
    let mut gold = orient_oracle();
    let cfg = gold.value().config.clone();
    let dups = gold.value().dups.clone();
    let rank = pagerank(&g, &cfg);
    let mut diffs: Vec<String> = Vec::new();
    let mut max_float_diff = 0.0f64;
    let names: Vec<String> = gold.value().targets.keys().cloned().collect();
    for name in names {
        let pair = gold.value().targets[&name].clone();
        let none = orient(&g, &cfg, &rank, &g.levels, None, &std::collections::BTreeSet::new(), &|_: &str, _: u32, _: &str| false, &name, 8)
            .unwrap_or_else(|e| panic!("orient({name}) errored: {e:?}"));
        let mut pair_diffs: Vec<String> = Vec::new();
        collect_diffs(
            &format!("{name}.none"),
            &pair.none,
            &brief_value(&none),
            &mut pair_diffs,
            &mut max_float_diff,
        );
        if !pair_diffs.is_empty() && bless() {
            gold.set(|o| &mut o.targets.get_mut(&name).unwrap().none, brief_value(&none));
            pair_diffs.clear();
        }
        diffs.append(&mut pair_diffs);

        let with = orient(&g, &cfg, &rank, &g.levels, Some(&dups), &std::collections::BTreeSet::new(), &|_: &str, _: u32, _: &str| false, &name, 8)
            .unwrap_or_else(|e| panic!("orient({name}, dups) errored: {e:?}"));
        let mut pair_diffs: Vec<String> = Vec::new();
        collect_diffs(
            &format!("{name}.with_dups"),
            &pair.with_dups,
            &brief_value(&with),
            &mut pair_diffs,
            &mut max_float_diff,
        );
        if !pair_diffs.is_empty() && bless() {
            gold.set(
                |o| &mut o.targets.get_mut(&name).unwrap().with_dups,
                brief_value(&with),
            );
            pair_diffs.clear();
        }
        diffs.append(&mut pair_diffs);
    }
    println!("orient max float-leaf deviation vs oracle: {max_float_diff:e}");
    assert!(
        diffs.is_empty(),
        "orient differs from the oracle:\n{}",
        diffs.join("\n")
    );
}

#[test]
fn nonexistent_target_returns_the_same_error() {
    let g = graph();
    let mut gold = orient_oracle();
    let cfg = gold.value().config.clone();
    let outcome = resolve(&g, &cfg, "this-target-does-not-exist-xyz");
    let value = serde_json::to_value(&outcome).expect("resolve outcome serializes");
    gold.check(|o| &mut o.nonexistent, value, "resolve error vs oracle");

    let rank = pagerank(&g, &cfg);
    let err = orient(&g, &cfg, &rank, &g.levels, None, &std::collections::BTreeSet::new(), &|_: &str, _: u32, _: &str| false, "this-target-does-not-exist-xyz", 8)
        .expect_err("orient of a nonexistent target must error");
    assert!(matches!(err, OrientError::Resolve { .. }));
    let value = serde_json::to_value(&err).expect("orient error serializes");
    gold.check(
        |o| &mut o.nonexistent,
        value,
        "orient returns resolve's error untouched",
    );
}

#[test]
fn no_consumer_in_this_repo_is_empty_because_nothing_is_declared() {
    let g = graph();
    let mut gold = orient_oracle();
    // The measured case: mcview.toml declares no [consumption], so the
    // oracle returns [] and so must the port — no invented default.
    assert!(gold.value().config.observability.is_empty(), "obs undeclared in this repo");
    assert!(gold.value().config.transport.is_empty(), "transport undeclared in this repo");
    let got = no_consumer(&g, &gold.value().config);
    gold.check(|o| &mut o.no_consumer_real, got, "no_consumer real");
    assert!(gold.value().no_consumer_real.is_empty(), "oracle's own answer is empty here");
}

#[test]
fn consumption_fixture_matches_oracle_exactly() {
    let mut fx = fixture_oracle();
    assert!(!fx.value().config.observability.is_empty() && !fx.value().config.transport.is_empty());
    assert_eq!(fx.value().no_consumer.len(), 3, "fixture has three findings (golden)");
    let got = no_consumer(&fx.value().graph, &fx.value().config);
    fx.check(
        |f| &mut f.no_consumer,
        got,
        "no_consumer vs oracle on the synthetic fixture",
    );
    // Layer precedence: observability wins when a file matches both.
    assert_eq!(
        mcview_views::classify("plain.py", &fx.value().config.observability, &fx.value().config.transport),
        "decide",
        "no declared substring matches -> decide"
    );
    assert_eq!(
        mcview_views::classify("x/telemetry.py", &fx.value().config.observability, &fx.value().config.transport),
        "observa"
    );
    assert_eq!(
        mcview_views::classify("telemetry.py+relay.py", &fx.value().config.observability, &fx.value().config.transport),
        "observa",
        "both substrings match: observability is checked first"
    );
}

#[test]
fn seam_literal_resolves_through_a_supplied_catalog() {
    let fx = fixture_oracle();
    let catalog: SeamCatalog = serde_json::from_value(serde_json::json!({
        "touches": {"table": {"platform_access_grants": ["db.py:30", "db.py:12"]}}
    }))
    .expect("catalog deserializes");
    match resolve_with_seams(&fx.value().graph, &fx.value().config, "platform_access_grants", &catalog) {
        ResolveOutcome::Target(t) => {
            assert_eq!(t.kind, "seam");
            assert_eq!(t.files, vec!["db.py".to_string()]);
            let seam = t.seam.expect("seam hits present");
            assert_eq!(seam.len(), 1);
            assert_eq!(seam[0].side, "touches");
            assert_eq!(seam[0].kind, "table");
            assert_eq!(seam[0].where_, vec!["db.py:12".to_string(), "db.py:30".to_string()]);
        }
        other => panic!("seam literal did not resolve: {other:?}"),
    }
    // Without a catalog (orient's path) the same target does not resolve:
    // seams.detect is not ported in this ticket (see orient's module doc).
    assert!(matches!(
        resolve(&fx.value().graph, &fx.value().config, "platform_access_grants"),
        ResolveOutcome::Error(_)
    ));
}

#[test]
fn orient_and_no_consumer_are_deterministic() {
    let g = graph();
    let o = orient_oracle();
    let rank = pagerank(&g, &o.value().config);
    for name in o.value().targets.keys() {
        let a = orient(&g, &o.value().config, &rank, &g.levels, Some(&o.value().dups), &std::collections::BTreeSet::new(), &|_: &str, _: u32, _: &str| false, name, 8);
        let b = orient(&g, &o.value().config, &rank, &g.levels, Some(&o.value().dups), &std::collections::BTreeSet::new(), &|_: &str, _: u32, _: &str| false, name, 8);
        assert_eq!(a, b, "orient({name}) differs between runs");
    }
    let fx = fixture_oracle();
    assert_eq!(
        no_consumer(&fx.value().graph, &fx.value().config),
        no_consumer(&fx.value().graph, &fx.value().config),
        "no_consumer differs between runs"
    );
}
