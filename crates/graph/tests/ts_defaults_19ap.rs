//! Candados T-RUST-19AP (nivel grafo, valores por defecto): la referencia
//! en el valor por defecto de un parámetro es un uso y mantiene viva a la
//! función referenciada. Los hechos entran por el extractor real y el grafo
//! se arma con `build`: solo API previa al fix, así que en main caen por
//! aserción sobre DEAD/aristas, no por compilación.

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

// (a) `function f({ g = h } = {})`, con h sin otro uso ⇒ h viva.
#[test]
fn defecto_destructurado_mantiene_viva_a_h() {
    let g = build(
        &hechos(vec![(
            "src/a.ts",
            "export function h() {\n\treturn 1;\n}\n\
             export function f({ g = h } = {}) {\n\treturn g;\n}\n",
        )]),
        &config(vec![("bin", vec!["src/a.ts:f".to_owned()])]),
    );
    let h = "src/a.ts:1:h";
    let muertos = dead(&g);
    assert!(
        !muertos.contains(h),
        "`h` vive por el defecto de f, DEAD trae {muertos:?}"
    );
}

// (b) `const f = ({ x = mk({ a }) }) => x`, con `mk` solo llamada ahí ⇒
// `mk` viva.
#[test]
fn defecto_con_llamada_mantiene_vivo_a_mk() {
    let g = build(
        &hechos(vec![(
            "src/a.ts",
            "export function mk(o) {\n\treturn o;\n}\n\
             export const f = ({ x = mk({ a }) }) => x;\n",
        )]),
        &config(vec![("bin", vec!["src/a.ts:f".to_owned()])]),
    );
    let mk = "src/a.ts:1:mk";
    let muertos = dead(&g);
    assert!(
        !muertos.contains(mk),
        "`mk` vive por el defecto de f, DEAD trae {muertos:?}"
    );
}

// (c) parámetro por defecto en arrow ⇒ igual (el método va en el
// siguiente: la arrow aquí es símbolo directo).
#[test]
fn defecto_en_arrow_mantiene_vivo_al_referido() {
    let g = build(
        &hechos(vec![(
            "src/a.ts",
            "export function z() {\n\treturn 2;\n}\n\
             export const g = (w = z) => w;\n",
        )]),
        &config(vec![("bin", vec!["src/a.ts:g".to_owned()])]),
    );
    let z = "src/a.ts:1:z";
    let muertos = dead(&g);
    assert!(
        !muertos.contains(z),
        "`z` vive por el defecto de g, DEAD trae {muertos:?}"
    );
}

// (g) una función sin ningún uso, ni siquiera como valor por defecto ⇒
// sigue DEAD (el fix no revive de más).
#[test]
fn sin_ningun_uso_sigue_dead() {
    let g = build(
        &hechos(vec![(
            "src/a.ts",
            "export function sola() {\n\treturn 1;\n}\n\
             export function f(a) {\n\treturn a;\n}\n",
        )]),
        &config(vec![("bin", vec!["src/a.ts:f".to_owned()])]),
    );
    let muertos = dead(&g);
    assert!(
        muertos.contains("src/a.ts:1:sola"),
        "`sola` sin usos sigue DEAD, DEAD trae {muertos:?}"
    );
}
