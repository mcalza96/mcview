//! T-RUST-19AE retorno (M-722, lado grafo extremo a extremo):
//! la invocación `nombre!` en sus 3 formas cuenta como uso del símbolo
//! `nombre` definido por `macro_rules!` en el crate —resuelve por nombre;
//! la sombra de std no importa: si el crate la invoca, vive—.
//!
//! Candados (rojos en main por aserción: en main la invocación de otro
//! archivo no emite nada y la macro queda DEAD). Solo API previa
//! (`extract_rust_for_path`, `build`, `levels`): en main compilan y caen
//! por la aserción, no por error. Nombres sintéticos (`_qx`); ningún
//! fixture compila un crate real.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mcview_extract::extract_rust_for_path;
use mcview_facts::{Config, FileFacts};
use mcview_graph::Graph;

fn config(producto: Vec<String>, superficies: Vec<(&str, &str)>) -> Config {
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
        product_dirs: producto,
        go_packages: Vec::new(),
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
        surfaces: superficies
            .into_iter()
            .map(|(bin, objetivo)| (bin.to_owned(), vec![objetivo.to_owned()]))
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
        latency_sinks: Default::default(),
        ..Default::default()
    }
}

fn hechos(rel: &str, src: &str) -> FileFacts {
    extract_rust_for_path(rel, src)
        .unwrap_or_else(|| panic!("{rel}: el fixture parsea"))
}

fn id_de(g: &Graph, rel: &str, nombre: &str) -> String {
    g.symbols
        .values()
        .find(|s| s.file == rel && s.name == nombre)
        .unwrap_or_else(|| panic!("sin símbolo {nombre} en {rel}"))
        .id()
}

fn muerta(g: &Graph, id: &str) -> bool {
    g.levels()
        .get("DEAD_CANDIDATE")
        .map(|ids| ids.contains(id))
        .unwrap_or(false)
}

fn producto(g: &Graph, id: &str) -> bool {
    ["ALIVE_PRODUCT", "ALIVE_PRODUCT_WEAK"]
        .iter()
        .any(|nivel| {
            g.levels()
                .get(*nivel)
                .map(|ids| ids.contains(id))
                .unwrap_or(false)
        })
}

// 1. `macro_rules! m` en `a` e invocación `m!(1)` en `b` del mismo crate
// ⇒ `m` viva.
#[test]
fn la_macro_invocada_de_otro_modulo_vive() {
    let a = hechos(
        "src/a_uno_qx.rs",
        "macro_rules! m_uno_qx {\n    ($x:expr) => { $x };\n}\n",
    );
    let b = hechos(
        "src/b_uno_qx.rs",
        "pub fn usa_uno_qx() -> u32 {\n    m_uno_qx!(1)\n}\n",
    );
    let bin = hechos(
        "src/bin_uno_qx.rs",
        "pub fn arrancar() -> u32 {\n    usa_uno_qx()\n}\n",
    );
    let mut map = BTreeMap::new();
    map.insert("src/a_uno_qx.rs".to_owned(), a);
    map.insert("src/b_uno_qx.rs".to_owned(), b);
    map.insert("src/bin_uno_qx.rs".to_owned(), bin);
    let g = mcview_graph::build(
        &map,
        &config(
            vec![
                "src/a_uno_qx.rs".to_owned(),
                "src/b_uno_qx.rs".to_owned(),
                "src/bin_uno_qx.rs".to_owned(),
            ],
            vec![("bin", "src/bin_uno_qx.rs:arrancar")],
        ),
    );
    let id = id_de(&g, "src/a_uno_qx.rs", "m_uno_qx");
    assert!(
        !muerta(&g, &id),
        "la macro invocada de otro módulo no es DEAD: {:?}",
        g.levels()
    );
}

// 2. Macro con nombre de std (`macro_rules! println`) invocada en el
// crate ⇒ viva (la sombra no importa).
#[test]
fn la_macro_que_sombrea_a_std_vive_si_el_crate_la_invoca() {
    let a = hechos(
        "src/a_dos_qx.rs",
        "macro_rules! println {\n    ($x:expr) => { $x };\n}\n",
    );
    let b = hechos(
        "src/b_dos_qx.rs",
        "pub fn usa_dos_qx() -> u32 {\n    println!(\"hola {}\", 1)\n}\n",
    );
    let bin = hechos(
        "src/bin_dos_qx.rs",
        "pub fn arrancar() -> u32 {\n    usa_dos_qx()\n}\n",
    );
    let mut map = BTreeMap::new();
    map.insert("src/a_dos_qx.rs".to_owned(), a);
    map.insert("src/b_dos_qx.rs".to_owned(), b);
    map.insert("src/bin_dos_qx.rs".to_owned(), bin);
    let g = mcview_graph::build(
        &map,
        &config(
            vec![
                "src/a_dos_qx.rs".to_owned(),
                "src/b_dos_qx.rs".to_owned(),
                "src/bin_dos_qx.rs".to_owned(),
            ],
            vec![("bin", "src/bin_dos_qx.rs:arrancar")],
        ),
    );
    let id = id_de(&g, "src/a_dos_qx.rs", "println");
    assert!(
        !muerta(&g, &id),
        "la sombra de std invocada no es DEAD: {:?}",
        g.levels()
    );
}

// 3. Invocación con llaves `m! { ... }` y con corchetes `m![...]` ⇒ viva.
#[test]
fn la_invocacion_con_llaves_y_corchetes_vive() {
    let a = hechos(
        "src/a_tres_qx.rs",
        "macro_rules! m_par_qx {\n    ($x:expr) => { $x };\n}\nmacro_rules! m_llave_qx {\n    ($x:expr) => { $x };\n}\nmacro_rules! m_corch_qx {\n    ($x:expr) => { $x };\n}\n",
    );
    let b = hechos(
        "src/b_tres_qx.rs",
        "pub fn usa_par_qx() -> u32 {\n    m_par_qx!(1)\n}\npub fn usa_llave_qx() -> u32 {\n    m_llave_qx! { 1 }\n}\npub fn usa_corch_qx() -> u32 {\n    m_corch_qx![1]\n}\n",
    );
    let bin = hechos(
        "src/bin_tres_qx.rs",
        "pub fn arrancar() -> u32 {\n    usa_par_qx() + usa_llave_qx() + usa_corch_qx()\n}\n",
    );
    let mut map = BTreeMap::new();
    map.insert("src/a_tres_qx.rs".to_owned(), a);
    map.insert("src/b_tres_qx.rs".to_owned(), b);
    map.insert("src/bin_tres_qx.rs".to_owned(), bin);
    let g = mcview_graph::build(
        &map,
        &config(
            vec![
                "src/a_tres_qx.rs".to_owned(),
                "src/b_tres_qx.rs".to_owned(),
                "src/bin_tres_qx.rs".to_owned(),
            ],
            vec![("bin", "src/bin_tres_qx.rs:arrancar")],
        ),
    );
    for nombre in ["m_par_qx", "m_llave_qx", "m_corch_qx"] {
        let id = id_de(&g, "src/a_tres_qx.rs", nombre);
        assert!(
            !muerta(&g, &id),
            "la macro invocada con otra forma ({nombre}) no es DEAD: {:?}",
            g.levels()
        );
    }
}

// 4. Macro solo invocada dentro de `#[cfg(test)]` ⇒ viva de área test
// (nunca DEAD de producto, nunca producto).
#[test]
fn la_macro_solo_invocada_en_test_no_es_dead() {
    let a = hechos(
        "src/a_cuatro_qx.rs",
        "macro_rules! m_cuatro_qx {\n    ($x:expr) => { $x };\n}\n",
    );
    let b = hechos(
        "src/b_cuatro_qx.rs",
        "#[cfg(test)]\nmod pruebas_cuatro_qx {\n    #[test]\n    fn revisa_cuatro_qx() {\n        m_cuatro_qx!(1);\n    }\n}\n",
    );
    let mut map = BTreeMap::new();
    map.insert("src/a_cuatro_qx.rs".to_owned(), a);
    map.insert("src/b_cuatro_qx.rs".to_owned(), b);
    let g = mcview_graph::build(
        &map,
        &config(
            vec![
                "src/a_cuatro_qx.rs".to_owned(),
                "src/b_cuatro_qx.rs".to_owned(),
            ],
            vec![],
        ),
    );
    let id = id_de(&g, "src/a_cuatro_qx.rs", "m_cuatro_qx");
    assert!(
        !muerta(&g, &id),
        "la macro solo invocada en test no es DEAD: {:?}",
        g.levels()
    );
    assert!(
        !producto(&g, &id),
        "el uso solo-test nunca productiza: {:?}",
        g.levels()
    );
}

// 5. Macro definida y nunca invocada ⇒ sigue DEAD (el arreglo no revive
// de más).
#[test]
fn la_macro_definida_y_nunca_invocada_sigue_dead() {
    let a = hechos(
        "src/a_cinco_qx.rs",
        "macro_rules! m_quieta_qx {\n    ($x:expr) => { $x };\n}\n",
    );
    let bin = hechos(
        "src/bin_cinco_qx.rs",
        "pub fn arrancar() -> u32 {\n    1\n}\n",
    );
    let mut map = BTreeMap::new();
    map.insert("src/a_cinco_qx.rs".to_owned(), a);
    map.insert("src/bin_cinco_qx.rs".to_owned(), bin);
    let g = mcview_graph::build(
        &map,
        &config(
            vec![
                "src/a_cinco_qx.rs".to_owned(),
                "src/bin_cinco_qx.rs".to_owned(),
            ],
            vec![("bin", "src/bin_cinco_qx.rs:arrancar")],
        ),
    );
    let id = id_de(&g, "src/a_cinco_qx.rs", "m_quieta_qx");
    assert!(
        muerta(&g, &id),
        "la macro nunca invocada sigue DEAD: {:?}",
        g.levels()
    );
}
