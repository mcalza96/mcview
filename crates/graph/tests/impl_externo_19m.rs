//! T-RUST-19M (lado grafo): métodos de `impl TraitExterno for T` vivos
//! como raíz implícita; métodos de trait propio solo con trait vivo.
//!
//! Regla documentada (vale para el reporte):
//! - Trait NO definido en el workspace (ningún símbolo `type` homónimo):
//!   cada método del `impl` es raíz implícita (lo invoca la crate dueña
//!   del trait: syn/clap/serde…), igual que `Drop`/`Display`. Sus callees
//!   dejan de morir en cascada por el fixpoint normal.
//! - Trait propio (algún `type` homónimo en el workspace): el método vive
//!   solo si el trait tiene algún uso vivo (arista trait → método; el
//!   trait se vuelve vivo por sus usos `dyn`/`impl Trait`/cotas).
//!
//! Candados (rojos en main por aserción):
//! (a) `visit_expr` de trait externo (fuera de la lista mínima del 18E)
//! vive y su callee `match_arms` vive (fin de la cascada);
//! (b) el método de un trait propio nunca usado sigue DEAD;
//! (c) el método de un trait propio usado (`dyn`) vive;
//! (d) una función privada sin uso real sigue DEAD (no-regresión).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mcview_facts::{Config, FileFacts, ImplMethod, RefSite, SymbolFact};
use mcview_graph::build;

fn config(producto: Vec<String>) -> Config {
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
        product_dirs: producto,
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
    RefSite {
        line,
        name: name.to_owned(),
        fuerza: 1.0,
        lexico: true,
        path: path.to_owned(),
    }
}

fn metodo(linea: u32, nombre: &str, rasgo: &str) -> ImplMethod {
    ImplMethod {
        line: linea,
        name: nombre.to_owned(),
        trait_name: rasgo.to_owned(),
        trait_path: rasgo.to_owned(),
    }
}

fn nivel(g: &mcview_graph::Graph, id: &str) -> Vec<&'static str> {
    g.levels()
        .iter()
        .filter(|(_, ids)| ids.contains(id))
        .map(|(k, _)| match k.as_str() {
            "ALIVE_PRODUCT_WEAK" => "ALIVE_PRODUCT_WEAK",
            "ALIVE_PRODUCT" => "ALIVE_PRODUCT",
            "ALIVE_NOT_PRODUCT" => "ALIVE_NOT_PRODUCT",
            "ALIVE_BY_NESTING" => "ALIVE_BY_NESTING",
            _ => "DEAD_CANDIDATE",
        })
        .collect()
}

#[test]
fn el_visit_de_trait_externo_vive_con_su_callee() {
    // `visit_expr` NO está en la lista mínima del 18E (deref/fmt/log…):
    // en main sale DEAD y arrastra a `match_arms`. Con 19M el trait
    // `Visit` no se define en el workspace, así que el método es raíz
    // implícita y su callee vive por el fixpoint (fin de la cascada).
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 10)],
        ..Default::default()
    };
    let colector = FileFacts {
        symbols: vec![
            sym("Colector", "type", 1, 5),
            sym("visit_expr", "function", 7, 14),
            sym("match_arms", "function", 16, 22),
        ],
        ref_sites: vec![site(9, "match_arms", "match_arms")],
        impl_methods: vec![metodo(7, "visit_expr", "Visit")],
        ..Default::default()
    };
    let mut map = BTreeMap::new();
    map.insert("bin.rs".to_owned(), bin);
    map.insert("colector.rs".to_owned(), colector);
    let g = build(
        &map,
        &config(vec!["bin.rs".to_owned(), "colector.rs".to_owned()]),
    );

    assert!(
        !nivel(&g, "colector.rs:7:visit_expr").contains(&"DEAD_CANDIDATE"),
        "el visit de trait externo no debe ser DEAD: {:?}",
        nivel(&g, "colector.rs:7:visit_expr")
    );
    assert!(
        !nivel(&g, "colector.rs:16:match_arms").contains(&"DEAD_CANDIDATE"),
        "el callee del visit no muere en cascada: {:?}",
        nivel(&g, "colector.rs:16:match_arms")
    );
}

#[test]
fn el_impl_de_trait_propio_sin_uso_sigue_muerto() {
    // `MiTrait` se define en el workspace (símbolo `type`) y nadie lo
    // nombra: su método no se vuelve vivo (candado contra el "todo vivo").
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 10)],
        ..Default::default()
    };
    let propio = FileFacts {
        symbols: vec![
            sym("MiTrait", "type", 1, 6),
            sym("reglar", "function", 8, 12),
        ],
        impl_methods: vec![metodo(8, "reglar", "MiTrait")],
        ..Default::default()
    };
    let mut map = BTreeMap::new();
    map.insert("bin.rs".to_owned(), bin);
    map.insert("propio.rs".to_owned(), propio);
    let g = build(&map, &config(vec!["bin.rs".to_owned()]));

    assert!(
        nivel(&g, "propio.rs:8:reglar").contains(&"DEAD_CANDIDATE"),
        "el metodo de trait propio sin uso sigue DEAD: {:?}",
        nivel(&g, "propio.rs:8:reglar")
    );
}

#[test]
fn el_impl_de_trait_propio_usado_vive() {
    // El mismo `MiTrait`, pero `arrancar` lo nombra por `dyn`: el trait
    // vive y arrastra a su `reglar` (arista trait → método).
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 10)],
        ref_sites: vec![site(3, "MiTrait", "propio::MiTrait")],
        ..Default::default()
    };
    let propio = FileFacts {
        symbols: vec![
            sym("MiTrait", "type", 1, 6),
            sym("reglar", "function", 8, 12),
        ],
        impl_methods: vec![metodo(8, "reglar", "MiTrait")],
        ..Default::default()
    };
    let mut map = BTreeMap::new();
    map.insert("bin.rs".to_owned(), bin);
    map.insert("propio.rs".to_owned(), propio);
    let g = build(
        &map,
        &config(vec!["bin.rs".to_owned(), "propio.rs".to_owned()]),
    );

    assert!(
        !nivel(&g, "propio.rs:8:reglar").contains(&"DEAD_CANDIDATE"),
        "el metodo de trait propio usado no debe ser DEAD: {:?}",
        nivel(&g, "propio.rs:8:reglar")
    );
}

#[test]
fn la_privada_sin_uso_sigue_morta() {
    // No-regresión: una función libre sin llamadas ni atributo sigue DEAD.
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 10)],
        ..Default::default()
    };
    let ayuda = FileFacts {
        symbols: vec![sym("ayuda_muerta", "function", 1, 5)],
        ..Default::default()
    };
    let mut map = BTreeMap::new();
    map.insert("bin.rs".to_owned(), bin);
    map.insert("ayuda.rs".to_owned(), ayuda);
    let g = build(&map, &config(vec!["bin.rs".to_owned()]));

    assert!(
        nivel(&g, "ayuda.rs:1:ayuda_muerta").contains(&"DEAD_CANDIDATE"),
        "la privada sin uso sigue DEAD: {:?}",
        nivel(&g, "ayuda.rs:1:ayuda_muerta")
    );
}
