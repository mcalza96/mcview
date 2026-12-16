//! Candados T-RUST-18M (nivel grafo): `import("<relativa>")` crea arista
//! hacia el export default del módulo importado. Los hechos entran por el
//! extractor real (`extract_typescript`) y el grafo se arma con `build`:
//! solo API previa al fix, así que en main cae por aserción sobre DEAD,
//! no por compilación.
//!
//! Fixtures con nombres inventados que replican 1:1 el patrón guía
//! (`loadView: () => import("./View")` reviviendo a `export default
//! function CsvView`, cuyo nombre NO coincide con el archivo).

use std::collections::{BTreeMap, BTreeSet};

use mcview_facts::Config;
use mcview_graph::build;

fn config(surfaces: Vec<(&str, Vec<String>)>) -> Config {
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
        areas: BTreeMap::new(),
        modules: BTreeMap::new(),
        crosscutting_modules: Vec::new(),
        exclude_duplicates: Vec::new(),
        seams: toml::Value::Table(Default::default()),
        services: toml::Value::Table(Default::default()),
        observability: Vec::new(),
        transport: Vec::new(),
        locks: Vec::new(),
        surfaces: surfaces
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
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

#[test]
fn modulo_cargado_solo_por_import_dinamico_vive() {
    // `csv/index.ts` no declara ningún símbolo (el renderer es un objeto, no
    // una función): los sitios quedan a nivel de archivo (`module_refs`).
    let g = build(
        &hechos(vec![
            (
                "csv/index.ts",
                "export const csvRenderer = {\n\
                 \tloadView: () => import(\"./View\"),\n\
                 \tloadDiff: () => import(\"./Diff\"),\n\
                 };\n",
            ),
            (
                "csv/View.tsx",
                "export default function CsvView() {\n\
                 \treturn forma(\"x\");\n\
                 }\n\
                 function forma(s: string) {\n\
                 \treturn s;\n\
                 }\n",
            ),
            (
                "csv/Diff.tsx",
                "export default function CsvDiff() {\n\
                 \treturn 1;\n\
                 }\n",
            ),
        ]),
        &config(vec![]),
    );
    let muertos = dead(&g);
    // En main los tres caen en DEAD (el import() no crea arista): rojo por
    // aserción sobre el resultado. Con el fix viven, incluido el ayudante
    // local que solo CsvView usa.
    for id in [
        "csv/View.tsx:1:CsvView",
        "csv/View.tsx:4:forma",
        "csv/Diff.tsx:1:CsvDiff",
    ] {
        assert!(
            !muertos.contains(id),
            "{id} vive por el import() dinámico, DEAD trae {muertos:?}"
        );
    }
}

#[test]
fn import_con_ruta_no_literal_no_revive_nada() {
    // Candado de no-empeora: `import(n)` no resuelve a nada (vale en main y
    // con el fix; fija lo que el grafo NO debe revivir).
    let g = build(
        &hechos(vec![
            (
                "dyn/index.ts",
                "export const flojo = {\n\
                 \tload: (n: string) => import(n),\n\
                 };\n",
            ),
            (
                "dyn/Lazy.tsx",
                "export default function Lazy() {\n\
                 \treturn 2;\n\
                 }\n",
            ),
        ]),
        &config(vec![]),
    );
    let muertos = dead(&g);
    assert!(
        muertos.contains("dyn/Lazy.tsx:1:Lazy"),
        "import(n) no revive al default, DEAD trae {muertos:?}"
    );
}

#[test]
fn desestructuracion_simple_del_resultado_usa_el_export_nombrado() {
    // `const { A } = await import("./content")` dentro de una función raíz:
    // A (nombrado) y Box (default) viven. A está ligado en el scope del
    // llamante, así que el sitio debe ser no léxico o el recorte lo suprime.
    let g = build(
        &hechos(vec![
            (
                "box/open.ts",
                "export async function openBox() {\n\
                 \tconst { A } = await import(\"./content\");\n\
                 \treturn A;\n\
                 }\n",
            ),
            (
                "box/content.ts",
                "export function A() {\n\
                 \treturn 1;\n\
                 }\n\
                 export default function Box() {\n\
                 \treturn A();\n\
                 }\n",
            ),
        ]),
        &config(vec![("bin", vec!["box/open.ts:openBox".to_owned()])]),
    );
    let niveles = g.levels();
    let muertos = niveles.get("DEAD_CANDIDATE").cloned().unwrap_or_default();
    for id in ["box/content.ts:1:A", "box/content.ts:4:Box"] {
        assert!(
            !muertos.contains(id),
            "{id} vive por el import() dinámico, DEAD trae {muertos:?}"
        );
        assert!(
            niveles.get("ALIVE_PRODUCT").is_some_and(|v| v.contains(id)),
            "{id} es ALIVE_PRODUCT vía la raíz openBox, niveles {niveles:?}"
        );
    }
}
