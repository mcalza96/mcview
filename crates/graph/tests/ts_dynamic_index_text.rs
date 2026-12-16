//! Candados T-RUST-18V (nivel grafo): handlers resueltos por nombre en texto.
//! `controlador[nombre]` + el literal `"verDominio"` revive el export del
//! módulo importado (el patrón openship de `accounts.routes.ts` +
//! `admin.controller.ts`, con nombres inventados). Los hechos entran por el
//! extractor real (`extract_typescript`) y el grafo se arma con `build`:
//! solo API previa al fix, así que en main caen por aserción sobre DEAD,
//! no por compilación.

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
fn texto_con_indice_dinamico_revive_export() {
    // El patrón del ticket: `await import("./admin")` + `controlador[nombre]()`
    // + el texto `"verDominio"` ⇒ `verDominio` vive. En main el texto no deja
    // sitio y el import() solo busca defaults: rojo por aserción sobre DEAD.
    let g = build(
        &hechos(vec![
            (
                "rutas.ts",
                "export async function despachar(nombre: string) {\n\
                 \tconst controlador = await import(\"./admin\");\n\
                 \tcuenta(\"get\", \"/x\", \"verDominio\");\n\
                 \treturn controlador[nombre]();\n\
                 }\n",
            ),
            (
                "admin.ts",
                "export function verDominio() {\n\
                 \treturn 1;\n\
                 }\n\
                 export function otro() {\n\
                 \treturn 2;\n\
                 }\n",
            ),
        ]),
        &config(vec![("raiz", vec!["rutas.ts:despachar".to_owned()])]),
    );
    let niveles = g.levels();
    let muertos = niveles.get("DEAD_CANDIDATE").cloned().unwrap_or_default();
    assert!(
        !muertos.contains("admin.ts:1:verDominio"),
        "verDominio vive por el texto con índice dinámico, DEAD trae {muertos:?}"
    );
    assert!(
        niveles
            .get("ALIVE_PRODUCT")
            .is_some_and(|v| v.contains("admin.ts:1:verDominio")),
        "verDominio es ALIVE_PRODUCT vía la raíz despachar, niveles {niveles:?}"
    );
    // …pero el export que ningún texto nombra sigue muerto: la regla no abre
    // la puerta a todo el módulo.
    assert!(
        muertos.contains("admin.ts:4:otro"),
        "otro sigue DEAD (ningún texto lo nombra), DEAD trae {muertos:?}"
    );
}

#[test]
fn texto_sin_indice_dinamico_no_revive() {
    // Candado de no-regresión: el mismo texto sin `controlador[nombre]` no
    // revive nada (vale en main y con el fix; fija lo que el grafo NO debe
    // revivir).
    let g = build(
        &hechos(vec![
            (
                "rutas.ts",
                "export async function despachar(nombre: string) {\n\
                 \tconst controlador = await import(\"./admin\");\n\
                 \tcuenta(\"get\", \"/x\", \"verDominio\");\n\
                 \treturn nombre;\n\
                 }\n",
            ),
            (
                "admin.ts",
                "export function verDominio() {\n\
                 \treturn 1;\n\
                 }\n",
            ),
        ]),
        &config(vec![("raiz", vec!["rutas.ts:despachar".to_owned()])]),
    );
    let muertos = dead(&g);
    assert!(
        muertos.contains("admin.ts:1:verDominio"),
        "sin índice dinámico el texto no revive, DEAD trae {muertos:?}"
    );
}

#[test]
fn indice_literal_es_paridad_con_punto() {
    // `admin["verDominio"]` revive igual que `admin.verDominio`. En main el
    // índice literal no deja ningún sitio: rojo por aserción sobre DEAD.
    let g = build(
        &hechos(vec![
            (
                "rutas.ts",
                "import * as admin from \"./admin\";\n\
                 export function traer() {\n\
                 \treturn admin[\"verDominio\"]();\n\
                 }\n",
            ),
            (
                "admin.ts",
                "export function verDominio() {\n\
                 \treturn 1;\n\
                 }\n",
            ),
        ]),
        &config(vec![("raiz", vec!["rutas.ts:traer".to_owned()])]),
    );
    let muertos = dead(&g);
    assert!(
        !muertos.contains("admin.ts:1:verDominio"),
        "verDominio vive por el índice literal, DEAD trae {muertos:?}"
    );
}

#[test]
fn indice_dinamico_sobre_import_estatico_revive() {
    // La T0 cubre el módulo estático también: `import * as admin` +
    // `admin[nombre]()` + el texto `"verDominio"` ⇒ vivo. En main, rojo por
    // aserción sobre DEAD.
    let g = build(
        &hechos(vec![
            (
                "rutas.ts",
                "import * as admin from \"./admin\";\n\
                 export function despachar(nombre: string) {\n\
                 \tcuenta(\"get\", \"/x\", \"verDominio\");\n\
                 \treturn admin[nombre]();\n\
                 }\n",
            ),
            (
                "admin.ts",
                "export function verDominio() {\n\
                 \treturn 1;\n\
                 }\n",
            ),
        ]),
        &config(vec![("raiz", vec!["rutas.ts:despachar".to_owned()])]),
    );
    let muertos = dead(&g);
    assert!(
        !muertos.contains("admin.ts:1:verDominio"),
        "verDominio vive por el texto con índice dinámico estático, DEAD trae {muertos:?}"
    );
}
