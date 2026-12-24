//! Candados T-RUST-19BW: determinismo del grafo con distinto paralelismo.

use mcview_facts::Config;
use mcview_graph::build;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

fn mini_cfg() -> Config {
    Config {
        name: "bw".to_owned(),
        root: PathBuf::from("."),
        language: "rust".to_owned(),
        root_decorators: BTreeSet::new(),
        route_methods: BTreeSet::new(),
        route_objects: BTreeSet::new(),
        route_object_prefixes: Vec::new(),
        plugin_entrypoints: Default::default(),
        root_dirs: vec![".".to_owned()],
        product_dirs: vec![".".to_owned()],
        go_packages: Vec::new(),
        external_dirs: Vec::new(),
        excluded_patterns: Vec::new(),
        ignored_dirs: BTreeSet::new(),
        areas: BTreeMap::new(),
        modules: BTreeMap::new(),
        crosscutting_modules: Vec::new(),
        exclude_duplicates: Vec::new(),
        seams: toml::Value::Table(Default::default()),
        services: toml::Value::Table(Default::default()),
        observability: Vec::new(),
        transport: Vec::new(),
        locks: Vec::new(),
        surfaces: BTreeMap::new(),
        dispatch: toml::Value::Table(Default::default()),
        min_statements: 4,
        min_statements_block: 3,
        jaccard_threshold: 0.80,
        primitives: Default::default(),
        generated_dirs: mcview_facts::generated::DEFAULT_GENERATED_DIRS
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
        generated_files: Vec::new(),
        latency_sinks: Vec::new(),
        ..Default::default()
    }
}

fn mini_facts() -> BTreeMap<String, mcview_facts::FileFacts> {
    let raw = json!({
        "symbols": [["f", "function", 1, 2, ""], ["g", "function", 3, 4, ""]],
        "ref_sites": [[2, "g", 1.0, false, ""]],
        "decorators": [],
        "locales": [],
        "branches": [],
        "alias": {},
        "imports": {},
        "macro_uses": [],
        "method_owners": [],
        "impl_methods": [],
        "reexports": [],
        "ambient": [],
        "default_exports": [],
        "named_exports": [],
        "is_module": false
    });
    let ff: mcview_facts::FileFacts = serde_json::from_value(raw).expect("facts");
    let mut m = BTreeMap::new();
    m.insert("a.rs".to_string(), ff);
    m
}

fn digest(g: &mcview_graph::Graph) -> String {
    use sha2::{Digest, Sha256};
    let mut payload = String::new();
    for (k, v) in &g.edges {
        payload.push_str(k);
        for t in v {
            payload.push_str(t);
        }
    }
    for (k, v) in &g.strong_edges {
        payload.push_str(k);
        for t in v {
            payload.push_str(t);
        }
    }
    for ((a, b), w) in &g.weights {
        payload.push_str(&format!("{a}{b}{w}"));
    }
    format!("{:x}", Sha256::digest(payload.as_bytes()))
}

#[test]
fn dos_rayon_threads_dan_el_mismo_grafo() {
    let cfg = mini_cfg();
    let facts = mini_facts();
    let run = |threads: &str| {
        std::env::set_var("RAYON_NUM_THREADS", threads);
        digest(&build(&facts, &cfg))
    };
    let a = run("1");
    let b = run("8");
    std::env::remove_var("RAYON_NUM_THREADS");
    assert_eq!(a, b, "determinismo con RAYON_NUM_THREADS 1 vs 8");
}