//! Candado espejo T-RUST-19AG (nivel grafo, precisión M-686 del PM):
//! `import { X }` (valor) + `type X` local son símbolos distintos: el uso
//! de valor revive el valor foráneo y el uso de tipo revive el tipo local,
//! sin cruces. Los hechos entran por el extractor real
//! (`extract_typescript`) y el grafo se arma con `build`: solo API previa
//! al fix, así que en main cae por aserción sobre aristas, no por
//! compilación.

use std::collections::{BTreeMap, BTreeSet};

use mcview_facts::Config;
use mcview_graph::build;

fn config() -> Config {
    Config {
        name: "fixture".to_owned(),
        root: std::path::PathBuf::from("."),
        language: "typescript".to_owned(),
        root_decorators: BTreeSet::new(),
        route_methods: BTreeSet::new(),
        route_objects: BTreeSet::new(),
        route_object_prefixes: Vec::new(),
        plugin_entrypoints: Default::default(),
        root_dirs: Vec::new(),
        product_dirs: Vec::new(),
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

fn aristas_de(g: &mcview_graph::Graph, id: &str) -> BTreeSet<String> {
    g.edges.get(id).cloned().unwrap_or_default()
}

// Espejo de (a): import de valores vs tipo local, en ambas direcciones.
// El uso de valor (`X()`) revive el valor foráneo; el uso de tipo
// (`let y: X`) revive el tipo local. En main el uso de tipo sigue el
// enlace de valor al archivo foráneo: rojo por aserción.
#[test]
fn valor_importado_y_tipo_local_no_se_cruzan() {
    let g = build(
        &hechos(vec![
            ("x.ts", "export function X(): number {\n\treturn 1;\n}\n"),
            (
                "main.ts",
                "import { X } from \"./x\";\n\
                 type X = string;\n\
                 export function pick(): X {\n\
                 \tlet y: X;\n\
                 \treturn y;\n\
                 }\n\
                 export function run(): number {\n\
                 \treturn X();\n\
                 }\n",
            ),
        ]),
        &config(),
    );
    let usa_valor = aristas_de(&g, "main.ts:7:run");
    assert!(
        usa_valor.contains("x.ts:1:X"),
        "el uso de valor revive el valor foráneo, aristas de run: {usa_valor:?}"
    );
    assert!(
        !usa_valor.contains("main.ts:2:X"),
        "el uso de valor no revive el tipo local, aristas de run: {usa_valor:?}"
    );
    let usa_tipo = aristas_de(&g, "main.ts:3:pick");
    assert!(
        usa_tipo.contains("main.ts:2:X"),
        "el uso de tipo revive el tipo local, aristas de pick: {usa_tipo:?}"
    );
    assert!(
        !usa_tipo.contains("x.ts:1:X"),
        "el uso de tipo no revive el valor foráneo, aristas de pick: {usa_tipo:?}"
    );
}
