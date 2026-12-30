//! T-RUST-19BO: integración de `neighbors` / `--orient` sobre el candado
//! genérico (a)-(b) del ticket.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mcview_facts::{Config, FileFacts, MethodOwner, RefSite, SymbolFact};
use mcview_graph::build;
use mcview_views::graph::{Graph, Symbol, Weight};
use mcview_views::neighbors;

fn config() -> Config {
    Config {
        name: "fixture".to_owned(),
        root: PathBuf::from("."),
        language: "rust".to_owned(),
        root_decorators: BTreeSet::new(),
        route_methods: BTreeSet::new(),
        route_objects: BTreeSet::new(),
        route_object_prefixes: Vec::new(),
        plugin_entrypoints: Default::default(),
        root_dirs: Vec::new(),
        product_dirs: Vec::new(),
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
        surfaces: [("bin".to_owned(), vec!["bin.rs:arrancar".to_owned()])]
            .into_iter()
            .collect(),
        dispatch: toml::Value::Table(Default::default()),
        min_statements: 4,
        min_statements_block: 3,
        jaccard_threshold: 0.80,
        primitives: Default::default(),
        generated_dirs: mcview_facts::generated::DEFAULT_GENERATED_DIRS
            .iter()
            .map(|s| s.to_string())
            .collect(),
        generated_files: mcview_facts::generated::DEFAULT_GENERATED_FILES
            .iter()
            .map(|s| s.to_string())
            .collect(),
        latency_sinks: Default::default(),
        ..Default::default()
    }
}

fn sym(name: &str, kind: &str, line: u32, end: u32) -> SymbolFact {
    SymbolFact {
        name: name.to_owned(),
        kind: kind.to_owned(),
        line,
        end,
        module: String::new(),
    }
}

fn site(line: u32, name: &str, path: &str) -> RefSite {
    RefSite { is_call: false,
        line,
        name: name.to_owned(),
        fuerza: 1.0,
        lexico: true,
        path: path.to_owned(),
        origin: String::new(),
    }
}

fn dueno(line: u32, name: &str, owner: &str) -> MethodOwner {
    MethodOwner {
        line,
        name: name.to_owned(),
        owner: owner.to_owned(),
    }
}

fn a_views_graph() -> Graph {
    let a = FileFacts {
        symbols: vec![
            sym("Tipo", "type", 1, 10),
            sym("new", "function", 2, 5),
            sym("run", "function", 6, 10),
        ],
        method_owners: vec![dueno(2, "new", "Tipo"), dueno(6, "run", "Tipo")],
        ..Default::default()
    };
    let b = FileFacts {
        symbols: vec![
            sym("Otro", "type", 1, 10),
            sym("new", "function", 2, 5),
            sym("run", "function", 6, 10),
            sym("arrancar", "function", 12, 20),
        ],
        ref_sites: vec![
            site(13, "new", "Otro::new"),
            site(14, "run", "Otro::run"),
        ],
        method_owners: vec![dueno(2, "new", "Otro"), dueno(6, "run", "Otro")],
        ..Default::default()
    };
    let c = FileFacts {
        symbols: vec![sym("usar", "function", 1, 15)],
        ref_sites: vec![
            site(3, "new", "Tipo::new"),
            site(4, "run", "Tipo::run"),
        ],
        ..Default::default()
    };
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 3)],
        ref_sites: vec![site(2, "usar", "usar")],
        ..Default::default()
    };
    let map: BTreeMap<String, FileFacts> = [("a.rs", a), ("b.rs", b), ("c.rs", c), ("bin.rs", bin)]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
    let g = build(&map, &config());
    let set_to_vec = |set: &BTreeSet<String>| -> Vec<String> { set.iter().cloned().collect() };
    let mut symbols: Vec<Symbol> = g
        .symbols
        .values()
        .map(|s| Symbol {
            id: s.id(),
            name: s.name.clone(),
            kind: s.kind.clone(),
            file: s.file.clone(),
            line: s.line as u32,
            end: s.end as u32,
        })
        .collect();
    symbols.sort_by(|a, b| a.id.cmp(&b.id));
    Graph {
        symbols,
        edges: g
            .edges
            .iter()
            .map(|(k, v)| (k.clone(), set_to_vec(v)))
            .collect(),
        strong_edges: g
            .strong_edges
            .iter()
            .map(|(k, v)| (k.clone(), set_to_vec(v)))
            .collect(),
        weights: g
            .weights
            .iter()
            .map(|((o, t), w)| Weight {
                origin: o.clone(),
                target: t.clone(),
                weight: *w,
            })
            .collect(),
        call_order: Default::default(),
        synthetic_call_order: Default::default(),
        call_sites: Default::default(),
        import_sites: g.import_sites.clone(),
        branches: Default::default(),
        module_refs: g
            .module_refs
            .iter()
            .map(|(k, v)| (k.clone(), set_to_vec(v)))
            .collect(),
        strong_module_refs: g
            .strong_module_refs
            .iter()
            .map(|(k, v)| (k.clone(), set_to_vec(v)))
            .collect(),
        roots: set_to_vec(&g.roots),
        product_roots: set_to_vec(&g.product_roots),
        reasons: g.reasons.clone(),
        roots_by_reason: g
            .roots_by_reason
            .iter()
            .map(|(k, v)| (k.clone(), set_to_vec(v)))
            .collect(),
        levels: g
            .levels()
            .into_iter()
            .map(|(k, v)| (k, set_to_vec(&v)))
            .collect(),
        via_uses: g
            .via_uses
            .iter()
            .map(|(k, filas)| {
                (
                    k.clone(),
                    filas
                        .iter()
                        .map(|f| mcview_views::graph::ViaUse {
                            origin: f.origin.clone(),
                            symbol: f.symbol.clone(),
                            file: f.file.clone(),
                            line: f.line,
                            via: f.via.clone(),
                        })
                        .collect(),
                )
            })
            .collect(),
        const_member_lines: g.const_member_lines.clone(),
        dueno: g.dueno.clone(),
        impl_traits: g
            .impl_traits
            .iter()
            .map(|(k, v)| (k.clone(), set_to_vec(v)))
            .collect(),
        // T-RUST-19GY devolución 1: la herencia real, como en
        // `to_views_graph`.
        bases_directas: g
            .bases_directas
            .iter()
            .map(|(k, v)| (k.clone(), set_to_vec(v)))
            .collect(),
        symmod: g.symmod.clone(),
        crate_names: g.crate_names.clone(),
        analyzed_files: g.analyzed_files.iter().cloned().collect(),
        file_refs: g
            .file_refs
            .iter()
            .map(|(k, v)| (k.clone(), set_to_vec(v)))
            .collect(),
        file_reexports: g
            .file_reexports
            .iter()
            .map(|(k, v)| (k.clone(), set_to_vec(v)))
            .collect(),
        pagerank: Vec::new(),
    }
}

#[test]
fn vecino_impl_entra_por_el_trait_en_inside_no_por_su_archivo() {
    // T-RUST-19GO rework (punto 5): la fila por implementación de
    // `neighbors` se decide por el trait en `inside`, no por el archivo
    // del trait en `files`.
    let rasgo = "base.rs:1:RasgoVecino";
    let graph = Graph {
        symbols: vec![
            Symbol {
                id: rasgo.to_owned(),
                name: "RasgoVecino".to_owned(),
                kind: "type".to_owned(),
                file: "base.rs".to_owned(),
                line: 1,
                end: 2,
            },
            Symbol {
                id: "impl.rs:1:CosaVecina".to_owned(),
                name: "CosaVecina".to_owned(),
                kind: "type".to_owned(),
                file: "impl.rs".to_owned(),
                line: 1,
                end: 4,
            },
        ],
        via_uses: BTreeMap::from([(
            rasgo.to_owned(),
            vec![mcview_views::graph::ViaUse {
                origin: String::new(),
                symbol: String::new(),
                file: "impl.rs".to_owned(),
                line: 3,
                via: "impl:CosaVecina".to_owned(),
            }],
        )]),
        ..Graph::default()
    };
    let con_trait: BTreeSet<String> = [rasgo.to_owned()].into_iter().collect();
    let n = neighbors(
        &graph,
        &con_trait,
        &BTreeSet::new(),
        &BTreeMap::new(),
    );
    let entrantes: Vec<&str> = n.incoming.iter().map(|r| r.file.as_str()).collect();
    assert!(
        entrantes.contains(&"impl.rs"),
        "con el trait en inside entra el impl aunque su archivo no esté en files: {entrantes:?}"
    );
    let n = neighbors(
        &graph,
        &BTreeSet::new(),
        &["base.rs".to_owned()].into_iter().collect(),
        &BTreeMap::new(),
    );
    let entrantes: Vec<&str> = n.incoming.iter().map(|r| r.file.as_str()).collect();
    assert!(
        !entrantes.contains(&"impl.rs"),
        "con solo el archivo en files (trait fuera de inside) no entra: {entrantes:?}"
    );
}

#[test]
fn candado_orient_vecinos_de_a() {
    let graph = a_views_graph();
    let files: BTreeSet<String> = ["a.rs".to_owned()].into_iter().collect();
    let inside: BTreeSet<String> = graph
        .symbols
        .iter()
        .filter(|s| s.file == "a.rs")
        .map(|s| s.id.clone())
        .collect();
    let file_mass: BTreeMap<String, f64> = graph
        .symbols
        .iter()
        .map(|s| (s.file.clone(), 1.0))
        .collect();
    let n = neighbors(&graph, &inside, &files, &file_mass);
    let incoming: BTreeSet<&str> = n.incoming.iter().map(|r| r.file.as_str()).collect();
    assert!(
        !incoming.contains("b.rs"),
        "b.rs no debe figurar en WHO USES de a.rs: {incoming:?}"
    );
    assert!(
        incoming.contains("c.rs"),
        "c.rs sí debe figurar en WHO USES de a.rs: {incoming:?}"
    );
}