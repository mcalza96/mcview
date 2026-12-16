//! Candados T-RUST-19N (nivel grafo): la API pública de una librería vive
//! por su re-export, y los especificadores con sufijo compilado (`.js`)
//! resuelven a su fuente. Los hechos entran por el extractor real
//! (`extract_typescript`) y el grafo se arma con `build`: en main caen por
//! aserción, no por compilación.

use std::collections::{BTreeMap, BTreeSet};

use mcview_facts::Config;
use mcview_graph::build;

fn config(root_dirs: Vec<&str>, product_dirs: Vec<&str>) -> Config {
    Config {
        name: "fixture".to_owned(),
        root: std::path::PathBuf::from("."),
        language: "typescript".to_owned(),
        root_decorators: BTreeSet::new(),
        route_methods: BTreeSet::new(),
        route_objects: BTreeSet::new(),
        route_object_prefixes: Vec::new(),
        plugin_entrypoints: Default::default(),
        root_dirs: root_dirs.into_iter().map(|s| s.to_owned()).collect(),
        product_dirs: product_dirs.into_iter().map(|s| s.to_owned()).collect(),
        external_dirs: Vec::new(),
        excluded_patterns: Vec::new(),
        ignored_dirs: BTreeSet::new(),
        areas: BTreeMap::from([("test".to_owned(), vec!["tests/".to_owned()])]),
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

fn hechos(ficheros: Vec<(&str, &str)>) -> BTreeMap<String, mcview_facts::FileFacts> {
    ficheros
        .into_iter()
        .map(|(rel, src)| {
            let f = mcview_extract::extract_typescript(src)
                .unwrap_or_else(|| panic!("{rel}: el extractor no dio hechos"));
            (rel.to_owned(), f)
        })
        .collect()
}

fn dead(g: &mcview_graph::Graph) -> BTreeSet<String> {
    g.levels()
        .get("DEAD_CANDIDATE")
        .cloned()
        .unwrap_or_default()
}

// T-RUST-19N: el re-export nominal desde un archivo de producto cuenta
// como uso (la librería se consume por nombre desde fuera): `f` vive.
#[test]
fn reexport_nombrado_desde_producto_mantiene_vivo() {
    let g = build(
        &hechos(vec![
            ("a.ts", "export function f(): number {\n\treturn 1;\n}\n"),
            ("idx.ts", "export { f } from \"./a\";\n"),
        ]),
        &config(vec!["idx.ts"], vec!["idx.ts"]),
    );
    let fe = "a.ts:1:f";
    assert!(
        g.module_refs.get("idx.ts").is_some_and(|v| v.contains(fe)),
        "el re-export cuenta como uso desde la raíz, module_refs de idx: {:?}",
        g.module_refs.get("idx.ts")
    );
    assert!(
        !dead(&g).contains(fe),
        "`f` no muere tras el re-export de producto, DEAD trae {:?}",
        dead(&g)
    );
}

// T-RUST-19N: el especificador con sufijo compilado (`./a.js` vive en
// `./a.ts`, convención ESM de TS) resuelve: el import + uso enlaza.
#[test]
fn especificador_js_resuelve_a_su_fuente_ts() {
    let g = build(
        &hechos(vec![
            ("a.ts", "export function f(): number {\n\treturn 1;\n}\n"),
            (
                "app.ts",
                "import { f } from \"./a.js\";\nexport function run(): number {\n\treturn f();\n}\n",
            ),
        ]),
        &config(vec!["app.ts"], vec!["app.ts"]),
    );
    let fe = "a.ts:1:f";
    let run = "app.ts:2:run";
    assert!(
        g.edges.get(run).is_some_and(|v| v.contains(fe)),
        "el import con `.js` enlaza a la fuente, aristas de {run}: {:?}",
        g.edges.get(run)
    );
    assert!(
        !dead(&g).contains(fe),
        "`f` no muere tras el import `.js`, DEAD trae {:?}",
        dead(&g)
    );
}

// T-RUST-19N: `export type { T } from './a.js'` (el caso de
// sandbox-runtime: `NetworkConfig` y demás tipos vía `types`) mantiene
// vivo al tipo.
#[test]
fn reexport_type_desde_producto_mantiene_vivo_al_tipo() {
    let g = build(
        &hechos(vec![
            ("a.ts", "export type T = { x: number };\n"),
            ("idx.ts", "export type { T } from \"./a.js\";\n"),
        ]),
        &config(vec!["idx.ts"], vec!["idx.ts"]),
    );
    let te = "a.ts:1:T";
    assert!(
        !dead(&g).contains(te),
        "el tipo no muere tras el re-export `type`, DEAD trae {:?}",
        dead(&g)
    );
}

// T-RUST-19N: el re-export desde un archivo que NO es producto no revive
// (un barrel muerto no publica nada).
#[test]
fn reexport_desde_no_producto_no_revive() {
    let g = build(
        &hechos(vec![
            ("a.ts", "export function f(): number {\n\treturn 1;\n}\n"),
            ("cov/bar.ts", "export { f } from \"../a\";\n"),
        ]),
        &config(vec![], vec![]),
    );
    let fe = "a.ts:1:f";
    assert!(
        dead(&g).contains(fe),
        "`f` sigue muerta sin raíz de producto, DEAD trae {:?}",
        dead(&g)
    );
}
