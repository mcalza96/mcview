//! Candados T-RUST-19AC retorno M-571 (nivel grafo): con el comodín `./*`
//! el módulo de primer nivel es raíz de producto (eso lo declara `--init`
//! en `tests_19ac`), y lo que solo él reexporta vive por ese re-export.
//! Los hechos entran por el extractor real (`extract_typescript`) y el
//! grafo se arma con `build`.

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

// Retorno M-571.1 (segunda mitad): `src/b.ts` es raíz por el comodín `./*`
// y reexporta `hola` desde el módulo anidado `./nested/impl.ts` (que el
// comodín NO publica): `hola` vive por ese re-export de producto.
#[test]
fn reexport_solo_desde_raiz_comodin_mantiene_vivo() {
    let g = build(
        &hechos(vec![
            (
                "src/nested/impl.ts",
                "export function hola(): number {\n\treturn 1;\n}\n",
            ),
            ("src/b.ts", "export { hola } from \"./nested/impl.ts\";\n"),
        ]),
        &config(vec!["src/b.ts"], vec!["src/b.ts"]),
    );
    let fe = "src/nested/impl.ts:1:hola";
    assert!(
        !dead(&g).contains(fe),
        "`hola` no muere tras el re-export de la raíz ./*, DEAD trae {:?}",
        dead(&g)
    );
}
