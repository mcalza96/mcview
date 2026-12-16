//! Métodos de `impl <TraitExterno> for T` vivos mientras T viva (T-RUST-18E).
//!
//! Los traits definidos fuera del workspace (std/core y crates externos:
//! `Display::fmt`, `Deref::deref`, `PartialOrd::partial_cmp`, `log::Log::log`…)
//! no tienen sitio de llamada por su nombre en el repo: a `fmt` lo llama el
//! formateo, a `deref` el compilador, a `log` el despacho del logger. El 16C
//! solo cubre traits con sitio dentro del repo, así que estos métodos salían
//! DEAD aunque su tipo viva. La regla: un método con nombre de trait externo
//! vive si el tipo que lo precede en el mismo archivo vive.
//!
//! Candados: (a) el `fmt`/`deref` de un tipo vivo pasa a ALIVE; (b) el de un
//! tipo muerto sigue DEAD_CANDIDATE.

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
        product_dirs: vec!["vivo.rs".to_owned(), "bin.rs".to_owned()],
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
        // T-RUST-18U: la config real siempre trae los defectos (load
        // los suma); el helper de tests los replica a mano.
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
fn impl_de_trait_externo_vive_mientras_el_tipo_viva() {
    // `arrancar` (raíz de producto) usa el tipo `Vivo`: el tipo vive, así
    // que su `impl` externa (`fmt`, `deref` —sin sitio de llamada por su
    // nombre en el repo) vive con él. `Muerto` no lo usa nadie: su `impl`
    // externa sigue DEAD (candado b).
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 10)],
        ref_sites: vec![site(3, "Vivo", "vivo::Vivo")],
        ..Default::default()
    };
    let vivo = FileFacts {
        symbols: vec![
            sym("Vivo", "type", 1, 5),
            sym("fmt", "function", 7, 12),
            sym("deref", "function", 14, 19),
        ],
        ..Default::default()
    };
    let muerto = FileFacts {
        symbols: vec![
            sym("Muerto", "type", 1, 5),
            sym("fmt", "function", 7, 12),
            sym("deref", "function", 14, 19),
        ],
        ..Default::default()
    };
    let mut map = BTreeMap::new();
    map.insert("bin.rs".to_owned(), bin);
    map.insert("vivo.rs".to_owned(), vivo);
    map.insert("muerto.rs".to_owned(), muerto);
    let g = build(&map, &config());

    assert!(
        !nivel(&g, "vivo.rs:7:fmt").contains(&"DEAD_CANDIDATE"),
        "el fmt del tipo vivo no debe ser DEAD: {:?}",
        nivel(&g, "vivo.rs:7:fmt")
    );
    assert!(
        nivel(&g, "vivo.rs:7:fmt").contains(&"ALIVE_PRODUCT"),
        "el fmt del tipo vivo es ALIVE firme: {:?}",
        nivel(&g, "vivo.rs:7:fmt")
    );
    assert!(
        !nivel(&g, "vivo.rs:14:deref").contains(&"DEAD_CANDIDATE"),
        "el deref del tipo vivo no debe ser DEAD: {:?}",
        nivel(&g, "vivo.rs:14:deref")
    );
    // Candado (b): el tipo muerto no rescata a su impl externa.
    assert!(
        nivel(&g, "muerto.rs:7:fmt").contains(&"DEAD_CANDIDATE"),
        "el fmt del tipo muerto sigue DEAD: {:?}",
        nivel(&g, "muerto.rs:7:fmt")
    );
    assert!(
        nivel(&g, "muerto.rs:14:deref").contains(&"DEAD_CANDIDATE"),
        "el deref del tipo muerto sigue DEAD: {:?}",
        nivel(&g, "muerto.rs:14:deref")
    );
}
