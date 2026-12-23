//! Golden tests for the facts contract.
//!
//! Provenance: instantáneas de mcview; se regeneran con
//! `MCVIEW_BLESS=1 cargo test -p mcview-facts --test facts_golden`; todo cambio se
//! revisa en el diff del PR.
//!
//! using Python 3.14.9 with `tree_sitter` 0.27.0 /
//! `tree_sitter_typescript` 0.23.2 installed (the TS pair needs them; without
//! them the script reports the delta and regenerates only the repo pair).
//! Two consecutive runs were byte-identical (`diff -r` empty, equal sha256);
//! see the T-RUST-01 report.

mod common;
use common::*;

use mcview_facts::{FileFacts, RefSite, SymbolFact};
use mcview_golden::bless;
use std::collections::BTreeMap;

fn golden(name: &str) -> String {
    let path = repo_root().join("crates/facts/tests/golden").join(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing golden {}: {e}", path.display()))
}

fn check_sorted_invariants(facts: &BTreeMap<String, FileFacts>) {
    for (file, entry) in facts {
        for pair in entry.locales.windows(2) {
            assert!(
                (pair[0].line, &pair[0].name) <= (pair[1].line, &pair[1].name),
                "{file}: locales not sorted by (line, name)"
            );
        }
        for scope in &entry.locales {
            assert!(
                scope.names.windows(2).all(|w| w[0] < w[1]),
                "{file}: locale names not strictly sorted"
            );
        }
        for pair in entry.branches.windows(2) {
            assert!(
                pair[0].line < pair[1].line,
                "{file}: branches not strictly sorted by line"
            );
        }
        for pair in entry.decorators.windows(2) {
            assert!(
                (pair[0].line, &pair[0].name) <= (pair[1].line, &pair[1].name),
                "{file}: decorators not sorted by (line, name)"
            );
        }
    }
}

fn round_trip(name: &str) -> BTreeMap<String, FileFacts> {
    let path = repo_root().join("crates/facts/tests/golden").join(name);
    let text = &golden(name);
    let label = name;
    let parsed: BTreeMap<String, FileFacts> =
        serde_json::from_str(text).unwrap_or_else(|e| panic!("{label}: deserialize: {e}"));
    let once = serde_json::to_string(&parsed).expect("serialize round 1");
    let reparsed: BTreeMap<String, FileFacts> =
        serde_json::from_str(&once).unwrap_or_else(|e| panic!("{label}: re-deserialize: {e}"));
    let twice = serde_json::to_string(&reparsed).expect("serialize round 2");
    assert_eq!(once, twice, "{label}: second round-trip changed the text");
    let original_value: serde_json::Value =
        serde_json::from_str(text).unwrap_or_else(|e| panic!("{label}: value parse: {e}"));
    let round_value = serde_json::to_value(&parsed).expect("to value");
    if original_value != round_value {
        if !bless() {
            panic!("{label}: round-trip lost or changed data");
        }
        // La salida actual de Rust reemplaza la instantánea.
        let mut bytes = serde_json::to_vec_pretty(&round_value).expect("bless serialize");
        bytes.push(b'\n');
        mcview_golden::write_if_changed(&path, &bytes);
    }
    assert_eq!(
        parsed, reparsed,
        "{label}: typed values differ after round-trip"
    );
    parsed
}

#[test]
fn repo_facts_golden_round_trips_without_loss() {
    let facts = round_trip("facts.json");
    check_sorted_invariants(&facts);

    let core = &facts["extraction/core.py"];
    let extract = core
        .symbols
        .iter()
        .find(|s| s.name == "_extract")
        .expect("_extract in extraction/core.py facts");
    assert_eq!(
        *extract,
        SymbolFact {
            name: "_extract".to_owned(),
            kind: "function".to_owned(),
            line: 87,
            end: 183,
            // T-RUST-04Q: only the Rust row resolves modules.
            module: String::new(),
        }
    );

    let pagerank = facts["views/heatmap.py"]
        .symbols
        .iter()
        .find(|s| s.name == "pagerank")
        .expect("pagerank in views/heatmap.py facts");
    assert_eq!((pagerank.line, pagerank.end), (58, 107));
}

#[test]
fn ts_fixture_facts_golden_round_trips_without_loss() {
    let facts = round_trip("ts_fixture_facts.json");
    check_sorted_invariants(&facts);

    let keys: Vec<&String> = facts.keys().collect();
    assert_eq!(keys, vec!["src/main.ts", "src/util.ts"], "fixture files");

    let util = &facts["src/util.ts"];
    assert_eq!(
        util.symbols,
        vec![
            SymbolFact {
                name: "Label".to_owned(),
                kind: "type".to_owned(),
                line: 1,
                end: 3,
                // T-RUST-04Q: only the Rust row resolves modules.
                module: String::new(),
            },
            SymbolFact {
                name: "helper".to_owned(),
                kind: "function".to_owned(),
                line: 5,
                end: 7,
                // T-RUST-04Q: only the Rust row resolves modules.
                module: String::new(),
            },
            SymbolFact {
                name: "Greeter".to_owned(),
                kind: "class".to_owned(),
                line: 9,
                end: 13,
                // T-RUST-04Q: only the Rust row resolves modules.
                module: String::new(),
            },
        ]
    );
    assert!(
        util.ref_sites.contains(&RefSite {
            is_call: false,
            origin: String::new(),
            line: 10,
            name: "Label".to_owned(),
            fuerza: 1.0,
            lexico: true,
            // T-RUST-04Q: only the Rust row resolves paths.
            path: String::new(),
        }),
        "type annotation site for Label"
    );
    assert!(
        util.ref_sites.contains(&RefSite {
            is_call: false,
            origin: String::new(),
            line: 10,
            name: "greet".to_owned(),
            fuerza: 0.25,
            lexico: false,
            // T-RUST-04Q: only the Rust row resolves paths.
            path: String::new(),
        }),
        "attribute site for greet (method definition)"
    );

    let main = &facts["src/main.ts"];
    let names: Vec<&str> = main.symbols.iter().map(|s| s.name.as_str()).collect();
    assert!(
        names.contains(&"run") && names.contains(&"doubled"),
        "{names:?}"
    );
    assert!(
        main.ref_sites.contains(&RefSite {
            is_call: true,
            origin: String::new(),
            line: 5,
            name: "greet".to_owned(),
            fuerza: 0.25,
            lexico: false,
            // T-RUST-04Q: only the Rust row resolves paths.
            path: String::new(),
        }),
        "attribute site greeter.greet"
    );
    assert!(
        main.ref_sites.contains(&RefSite {
            is_call: true,
            origin: String::new(),
            line: 6,
            name: "helper".to_owned(),
            fuerza: 1.0,
            lexico: true,
            // T-RUST-04Q: only the Rust row resolves paths.
            path: String::new(),
        }),
        "lexical site helper(...) in run"
    );
}

#[test]
fn graph_golden_has_the_contract_shape() {
    let graph: serde_json::Value =
        serde_json::from_str(&golden("graph.json")).expect("graph.json parses");
    let obj = graph.as_object().expect("graph is an object");
    for key in [
        "symbols",
        "edges",
        "strong_edges",
        "weights",
        "call_order",
        "branches",
        "module_refs",
        "roots",
        "reasons",
        "roots_by_reason",
        "levels",
        "pagerank",
    ] {
        assert!(obj.contains_key(key), "graph.json missing {key}");
    }

    let symbols = obj["symbols"].as_array().expect("symbols array");
    assert!(
        symbols
            .iter()
            .any(|s| s["id"] == "extraction/core.py:87:_extract"),
        "graph contains _extract symbol"
    );

    let pagerank = obj["pagerank"].as_array().expect("pagerank array");
    assert!(!pagerank.is_empty(), "pagerank non-empty");
    for pair in pagerank.windows(2) {
        let (a, b) = (
            pair[0]["mass"].as_f64().expect("mass a"),
            pair[1]["mass"].as_f64().expect("mass b"),
        );
        assert!(a >= b, "pagerank not in descending mass order");
    }

    let levels = obj["levels"].as_object().expect("levels object");
    for level in [
        "ALIVE_PRODUCT",
        "ALIVE_PRODUCT_WEAK",
        "ALIVE_NOT_PRODUCT",
        "ALIVE_BY_NESTING",
        "DEAD_CANDIDATE",
    ] {
        assert!(levels.contains_key(level), "levels missing {level}");
    }
}

#[test]
fn ts_fixture_graph_golden_has_the_contract_shape() {
    let graph: serde_json::Value =
        serde_json::from_str(&golden("ts_fixture_graph.json")).expect("ts graph parses");
    let obj = graph.as_object().expect("ts graph is an object");

    let ids: Vec<&str> = obj["symbols"]
        .as_array()
        .expect("symbols array")
        .iter()
        .map(|s| s["id"].as_str().expect("symbol id"))
        .collect();
    assert_eq!(
        ids,
        vec![
            "src/main.ts:3:run",
            "src/main.ts:9:doubled",
            "src/util.ts:1:Label",
            "src/util.ts:5:helper",
            "src/util.ts:9:Greeter",
        ]
    );

    let roots: Vec<&str> = obj["roots"]
        .as_array()
        .expect("roots array")
        .iter()
        .map(|r| r.as_str().expect("root id"))
        .collect();
    assert_eq!(roots, vec!["src/main.ts:3:run", "src/main.ts:9:doubled"]);

    let strong_run: Vec<&str> = obj["strong_edges"]["src/main.ts:3:run"]
        .as_array()
        .expect("strong edges of run")
        .iter()
        .map(|t| t.as_str().expect("target id"))
        .collect();
    assert!(strong_run.contains(&"src/util.ts:5:helper"));
    assert!(strong_run.contains(&"src/util.ts:9:Greeter"));

    assert_eq!(
        obj["levels"]["ALIVE_PRODUCT"]
            .as_array()
            .expect("alive")
            .len(),
        5
    );
    assert!(
        obj["levels"]["DEAD_CANDIDATE"]
            .as_array()
            .expect("dead")
            .is_empty(),
        "fixture has no dead candidates"
    );
}
