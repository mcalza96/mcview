//! T-RUST-19DF: `--orient` counts firm users.
//!
//! Lock fixture: one symbol used by 2 production files and 1 test file
//! (firm) plus 1 weak homonym => `firm_users: 3`, `firm_users_production: 2`.
//! The weak homonym is an incoming file too, but with no firm reference,
//! so it must not enter the count.

use std::collections::{BTreeMap, BTreeSet};

use mcview_views::graph::{Graph, Symbol, Weight};
use mcview_views::orient::{orient, DEFAULT_TOP};
use mcview_views::ProjectConfig;

fn simbolo(id: &str, file: &str, name: &str) -> Symbol {
    Symbol {
        id: id.to_owned(),
        name: name.to_owned(),
        kind: "function".to_owned(),
        file: file.to_owned(),
        line: 1,
        end: 3,
    }
}

fn arista(origin: &str, target: &str, weight: f64) -> Weight {
    Weight {
        origin: origin.to_owned(),
        target: target.to_owned(),
        weight,
    }
}

fn grafo_fixture() -> Graph {
    let objetivo = "objetivo.rs:1:usada";
    let symbols = vec![
        simbolo(objetivo, "objetivo.rs", "usada"),
        simbolo("prod1.rs:1:uno", "prod1.rs", "uno"),
        simbolo("prod2.rs:1:dos", "prod2.rs", "dos"),
        simbolo("tests/t.rs:1:t", "tests/t.rs", "t"),
        simbolo("homonimo.rs:1:h", "homonimo.rs", "h"),
    ];
    // The homonym edge exists (weight 0.5) but is not firm.
    let weights = vec![
        arista("prod1.rs:1:uno", objetivo, 1.0),
        arista("prod2.rs:1:dos", objetivo, 1.0),
        arista("tests/t.rs:1:t", objetivo, 1.0),
        arista("homonimo.rs:1:h", objetivo, 0.5),
    ];
    let strong_edges = [
        ("prod1.rs:1:uno".to_owned(), vec![objetivo.to_owned()]),
        ("prod2.rs:1:dos".to_owned(), vec![objetivo.to_owned()]),
        ("tests/t.rs:1:t".to_owned(), vec![objetivo.to_owned()]),
    ]
    .into_iter()
    .collect();
    Graph {
        symbols,
        strong_edges,
        weights,
        ..Default::default()
    }
}

fn cfg_orient() -> ProjectConfig {
    ProjectConfig {
        areas: [("test".to_owned(), vec!["tests/".to_owned()])]
            .into_iter()
            .collect(),
        ..Default::default()
    }
}

#[test]
fn firm_users_counts_firm_files_and_the_production_tally_drops_tests() {
    let graph = grafo_fixture();
    let rank: BTreeMap<String, f64> = graph.symbols.iter().map(|s| (s.id.clone(), 1.0)).collect();
    let brief = orient(
        &graph,
        &cfg_orient(),
        &rank,
        &BTreeMap::new(),
        None,
        &BTreeSet::new(),
        &|_: &str, _: u32, _: &str| false,
        "objetivo.rs",
        DEFAULT_TOP,
    )
    .expect("orient resolves");
    let v = serde_json::to_value(&brief).expect("brief serializes");
    assert_eq!(v["firm_users"], 3, "2 production + 1 test: {v}");
    assert_eq!(
        v["firm_users_production"], 2,
        "the test file is not production: {v}"
    );
    assert_eq!(
        v["incoming_total"], 3,
        "the weak homonym is not a firm row: {v}"
    );
    assert_eq!(
        v["incoming_ambiguous"], 1,
        "the homonym stays counted as weak: {v}"
    );
}
