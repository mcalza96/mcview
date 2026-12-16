//! Llamada por receptor con homónimo libre en el mismo archivo (T-RUST-18F,
//! grupo a): `s.calentar()` es una llamada a método —nunca a la función
//! libre `calentar` definida en el archivo del llamante— pero `refer_rust`
//! prefería el mismo archivo y se quedaba solo con él: el método real (de
//! otro crate) no recibía ninguna arista y salía DEAD, con su cadena
//! (`terminar`, llamado solo desde `calentar`) en cascada. El candado es
//! que la función libre sigue viva (su llamante pelado no se mueve).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mcview_facts::{Config, FileFacts, RefSite, SymbolFact};
use mcview_graph::build;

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
        product_dirs: vec!["bin.rs".to_owned()],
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
    RefSite {
        line,
        name: name.to_owned(),
        fuerza: 1.0,
        lexico: true,
        path: path.to_owned(),
    }
}

fn site_receptor(line: u32, name: &str) -> RefSite {
    // Llamada por receptor sobre un receptor concreto (`s.calentar()`): el
    // extractor la marca no léxica y sin ruta (T-RUST-04Q4).
    RefSite {
        line,
        name: name.to_owned(),
        fuerza: 1.0,
        lexico: false,
        path: String::new(),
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
fn receptor_con_homonimo_libre_no_esconde_el_metodo_real() {
    // `arrancar` (raíz de producto) llama a la libre `calentar` por su
    // nombre pelado; la libre llama `s.calentar()` por receptor. `vt.rs`
    // define el tipo `Sesion` con el método `calentar`, que a su vez llama
    // `self.terminar()` por receptor. Sin el fix, el sitio receptor cae
    // entero en la libre del mismo archivo: el método real queda DEAD y
    // `terminar` cae en cascada (su único llamante está muerto).
    let bin = FileFacts {
        symbols: vec![
            sym("arrancar", "function", 1, 30),
            sym("calentar", "function", 32, 45),
        ],
        ref_sites: vec![site(5, "calentar", ""), site_receptor(40, "calentar")],
        ..Default::default()
    };
    let vt = FileFacts {
        symbols: vec![
            sym("Sesion", "type", 1, 8),
            sym("calentar", "function", 10, 20),
            sym("terminar", "function", 22, 28),
        ],
        ref_sites: vec![site_receptor(15, "terminar")],
        ..Default::default()
    };
    let mut map = BTreeMap::new();
    map.insert("bin.rs".to_owned(), bin);
    map.insert("vt.rs".to_owned(), vt);
    let g = build(&map, &config());

    assert!(
        !nivel(&g, "vt.rs:10:calentar").contains(&"DEAD_CANDIDATE"),
        "el método real no debe ser DEAD: {:?}",
        nivel(&g, "vt.rs:10:calentar")
    );
    assert!(
        !nivel(&g, "vt.rs:22:terminar").contains(&"DEAD_CANDIDATE"),
        "terminar no debe caer en cascada: {:?}",
        nivel(&g, "vt.rs:22:terminar")
    );
    // Candado: la libre del mismo archivo sigue viva (su sitio pelado no
    // se toca).
    assert!(
        !nivel(&g, "bin.rs:32:calentar").contains(&"DEAD_CANDIDATE"),
        "la libre homónima sigue viva: {:?}",
        nivel(&g, "bin.rs:32:calentar")
    );
}
