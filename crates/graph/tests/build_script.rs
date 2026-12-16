//! El `main` de `build.rs` es raíz implícita (T-RUST-19S): Cargo lo
//! ejecuta aunque ningún `dirs` lo declare. Solo `main` siembra raíz —
//! una suelta sin uso en el mismo archivo sigue DEAD — y lo que `main`
//! llama entra por aristas normales.
//!
//! Candados: (1) con `build.rs` por defecto, su `main` es raíz (producto)
//! sin nada declarado; (4) la suelta sin uso sigue DEAD_CANDIDATE.
//! (Los candados 2 y 3 —`[package] build` propio y `[[bin]]` con `path`—
//! viven en `crates/cli/tests/init.rs`, del lado que declara.)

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
        // Vacío a propósito: la raíz NO viene de la config.
        root_dirs: Vec::new(),
        product_dirs: Vec::new(),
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

fn mapa() -> BTreeMap<String, FileFacts> {
    let script = FileFacts {
        symbols: vec![
            sym("main", "function", 1, 10),
            sym("ayuda", "function", 12, 20),
            sym("suelta", "function", 22, 30),
        ],
        ref_sites: vec![RefSite {
            line: 3,
            name: "ayuda".to_owned(),
            fuerza: 1.0,
            lexico: true,
            path: String::new(),
        }],
        ..Default::default()
    };
    let mut map = BTreeMap::new();
    map.insert("build.rs".to_owned(), script);
    map
}

#[test]
fn build_rs_por_defecto_su_main_es_raiz_y_alcanza() {
    let g = build(&mapa(), &config());
    assert!(
        g.roots.contains("build.rs:1:main"),
        "el main del build script es raíz sin dirs: {:?}",
        g.roots
    );
    assert!(
        g.product_roots.contains("build.rs:1:main"),
        "es raíz de producto, como las de `[surfaces]`"
    );
    assert_eq!(
        g.reasons.get("build_script"),
        Some(&1),
        "una sola siembra, con razón propia: {:?}",
        g.reasons
    );
    assert!(
        g.edges
            .get("build.rs:1:main")
            .is_some_and(|ds| ds.contains("build.rs:12:ayuda")),
        "lo que main llama entra por arista normal: {:?}",
        g.edges
    );
    assert!(
        !g.roots.contains("build.rs:12:ayuda"),
        "ayuda vive por alcance, no por siembra: {:?}",
        g.roots
    );
}

#[test]
fn build_rs_suelta_sin_uso_sigue_muerta() {
    let g = build(&mapa(), &config());
    let por_nivel = g.levels();
    let niveles: Vec<&str> = por_nivel
        .iter()
        .filter(|(_, ids)| ids.contains("build.rs:22:suelta"))
        .map(|(k, _)| k.as_str())
        .collect();
    assert_eq!(
        niveles,
        vec!["DEAD_CANDIDATE"],
        "la suelta no la alcanza nadie: {niveles:?}"
    );
    assert!(
        !g.roots.contains("build.rs:22:suelta"),
        "ni se siembra como raíz: {:?}",
        g.roots
    );
}
