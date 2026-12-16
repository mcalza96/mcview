//! Candados T-RUST-18J (nivel grafo, PEP 562): `__getattr__`/`__dir__`
//! definidos a nivel de módulo los llama el sistema de importaciones al
//! fallar un acceso a atributo, así que cuentan como vivos aunque ningún
//! nombre los referencie. Dentro de una clase la semántica es distinta y
//! no aplica. Los hechos entran por el extractor real (`extract_python`)
//! y el grafo se arma con `build`: solo API previa al fix, así que en main
//! cae por aserción sobre DEAD, no por compilación.
//!
//! Fixture con nombres inventados que replica el patrón guía
//! (`scrapling/__init__.py:26` y `:35`, carga diferida a nivel de módulo).

use std::collections::{BTreeMap, BTreeSet};

use mcview_facts::Config;
use mcview_graph::build;

fn config() -> Config {
    Config {
        name: "fixture".to_owned(),
        root: std::path::PathBuf::from("."),
        language: "python".to_owned(),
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
        .map(|(rel, src)| (rel.to_owned(), mcview_extract::extract_python(src)))
        .collect()
}

fn dead(g: &mcview_graph::Graph) -> BTreeSet<String> {
    g.levels()
        .get("DEAD_CANDIDATE")
        .cloned()
        .unwrap_or_default()
}

const PAQ_INIT: &str = "def __getattr__(nombre):\n    if nombre == \"diferido\":\n        return 1\n    raise AttributeError(nombre)\n\n\ndef __dir__():\n    return [\"diferido\"]\n\n\ndef getattr_ayuda(nombre):\n    return None\n";

#[test]
fn getattr_y_dir_de_modulo_viven() {
    // En main ambas caen en DEAD (ningún nombre las referencia): rojo por
    // aserción sobre el resultado. Con el fix viven por la PEP 562.
    let g = build(&hechos(vec![("paq/__init__.py", PAQ_INIT)]), &config());
    let muertos = dead(&g);
    for id in ["paq/__init__.py:1:__getattr__", "paq/__init__.py:7:__dir__"] {
        assert!(
            !muertos.contains(id),
            "{id} vive por la PEP 562, DEAD trae {muertos:?}"
        );
    }
}

#[test]
fn funcion_con_nombre_parecido_no_revive() {
    // Candado de no-empeora: `getattr_ayuda` es una función normal sin
    // referencias; el parecido de nombre no la revive (vale en main y con
    // el fix; fija lo que el grafo NO debe revivir).
    let g = build(&hechos(vec![("paq/__init__.py", PAQ_INIT)]), &config());
    let muertos = dead(&g);
    assert!(
        muertos.contains("paq/__init__.py:11:getattr_ayuda"),
        "getattr_ayuda sigue DEAD, DEAD trae {muertos:?}"
    );
}

#[test]
fn getattr_como_metodo_de_clase_no_revive_por_esto() {
    // Dentro de una clase `__getattr__` es descriptor de instancia, no
    // puerta del módulo: sin referencias sigue DEAD (vale en main y con
    // el fix).
    let g = build(
        &hechos(vec![(
            "paq/modelo.py",
            "class Caja:\n    def __getattr__(self, nombre):\n        return None\n",
        )]),
        &config(),
    );
    let muertos = dead(&g);
    assert!(
        muertos.contains("paq/modelo.py:2:__getattr__"),
        "el método no revive por la PEP 562, DEAD trae {muertos:?}"
    );
}
