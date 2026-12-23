//! T-RUST-19EB (lado grafo): el receptor diferido que el extractor deja
//! cuando el enum vive en otro archivo se resuelve contra los campos
//! declarados ya recogidos: `use` decide entre dos enums homónimos en
//! módulos distintos; sin esa decisión no hay arista firme.

use std::collections::{BTreeMap, BTreeSet};

use mcview_extract::extract_rust_for_path;
use mcview_facts::{Config, FileFacts};
use mcview_graph::{build, Graph};

mod common;
use common::*;

fn config_rust() -> Config {
    let mut c = config(vec![("bin", vec!["crates/fx/src/uso.rs:arrancar".to_owned()])]);
    c.language = "rust".to_owned();
    c
}

fn grafo(files: &[(&str, &str)]) -> Graph {
    let map: BTreeMap<String, FileFacts> = files
        .iter()
        .map(|(rel, src)| {
            (
                (*rel).to_owned(),
                extract_rust_for_path(rel, src).expect("el fixture parsea"),
            )
        })
        .collect();
    build(&map, &config_rust())
}

fn firmes(g: &Graph, src: &str) -> BTreeSet<String> {
    g.strong_edges.get(src).cloned().unwrap_or_default()
}

const ARRANCAR: &str = "crates/fx/src/uso.rs:3:arrancar";

const TIPOS: &str = "pub struct Attribution;\n\
impl Attribution {\n    \
    pub fn name(&self) {}\n\
}\n\
pub struct Otro;\n\
impl Otro {\n    \
    pub fn name(&self) {}\n\
}\n\
pub enum Verdict {\n    \
    Red { attribution: Attribution },\n    \
    Tupla(Attribution),\n\
}\n";

#[test]
fn el_use_decide_y_el_campo_importado_despacha_firme() {
    let uso = "use crate::tipos::Verdict;\n\
\n\
pub fn arrancar(v: Verdict) {\n    \
    match v {\n        \
        Verdict::Red { attribution, .. } => attribution.name(),\n        \
        Verdict::Tupla(x) => x.name(),\n        \
        _ => {}\n    \
    }\n\
}\n";
    let g = grafo(&[
        ("crates/fx/src/tipos.rs", TIPOS),
        ("crates/fx/src/uso.rs", uso),
    ]);
    let f = firmes(&g, ARRANCAR);
    assert!(
        f.contains("crates/fx/src/tipos.rs:3:name"),
        "Attribution::name firme: {f:?} débiles {:?}",
        g.edges.get(ARRANCAR)
    );
    assert!(
        !g.edges
            .get(ARRANCAR)
            .is_some_and(|e| e.contains("crates/fx/src/tipos.rs:7:name")),
        "el homónimo Otro::name no recibe arista: {:?}",
        g.edges.get(ARRANCAR)
    );
}

const MODULO_A: &str = "pub struct Attribution;\n\
impl Attribution {\n    \
    pub fn name(&self) {}\n\
}\n\
pub enum Verdict {\n    \
    Red { attribution: Attribution },\n\
}\n";

const MODULO_B: &str = "pub struct Attribution;\n\
impl Attribution {\n    \
    pub fn name(&self) {}\n\
}\n\
pub enum Verdict {\n    \
    Red { attribution: Attribution },\n\
}\n";

#[test]
fn dos_verdict_el_use_decide() {
    let uso = "use crate::a::Verdict;\n\
\n\
pub fn arrancar(v: Verdict) {\n    \
    match v {\n        \
        Verdict::Red { attribution, .. } => attribution.name(),\n        \
        _ => {}\n    \
    }\n\
}\n";
    let g = grafo(&[
        ("crates/fx/src/a.rs", MODULO_A),
        ("crates/fx/src/b.rs", MODULO_B),
        ("crates/fx/src/uso.rs", uso),
    ]);
    let f = firmes(&g, ARRANCAR);
    assert!(
        f.contains("crates/fx/src/a.rs:3:name") && !f.contains("crates/fx/src/b.rs:3:name"),
        "decide el `use`: {f:?}"
    );
}

#[test]
fn dos_verdict_sin_use_no_hay_arista_firme() {
    let uso = "pub fn arrancar(v: Verdict) {\n    \
    match v {\n        \
        Verdict::Red { attribution, .. } => attribution.name(),\n        \
        _ => {}\n    \
    }\n\
}\n\
pub fn _otra() {}\n";
    // `arrancar` queda en la línea 1 con esta fuente; se ajusta la config
    // vía un grafo construido con la superficie real abajo.
    let mut cfg = config_rust();
    cfg.surfaces = [(
        "bin".to_owned(),
        vec!["crates/fx/src/uso.rs:arrancar".to_owned()],
    )]
    .into_iter()
    .collect();
    let map: BTreeMap<String, FileFacts> = [
        ("crates/fx/src/a.rs", MODULO_A),
        ("crates/fx/src/b.rs", MODULO_B),
        ("crates/fx/src/uso.rs", uso),
    ]
    .iter()
    .map(|(rel, src)| ((*rel).to_owned(), extract_rust_for_path(rel, src).unwrap()))
    .collect();
    let g = build(&map, &cfg);
    let f = firmes(&g, "crates/fx/src/uso.rs:1:arrancar");
    assert!(
        !f.contains("crates/fx/src/a.rs:3:name") && !f.contains("crates/fx/src/b.rs:3:name"),
        "sin `use` que decida no hay firme a ningún homónimo: {f:?}"
    );
}

#[test]
fn un_solo_verdict_en_el_crate_resuelve_aun_sin_ruta_qualificada() {
    let uso = "pub fn arrancar(v: Verdict) {\n    \
    match v {\n        \
        Verdict::Red { attribution, .. } => attribution.name(),\n        \
        _ => {}\n    \
    }\n\
}\n";
    let mut cfg = config_rust();
    cfg.surfaces = [(
        "bin".to_owned(),
        vec!["crates/fx/src/uso.rs:arrancar".to_owned()],
    )]
    .into_iter()
    .collect();
    let map: BTreeMap<String, FileFacts> = [
        ("crates/fx/src/a.rs", MODULO_A),
        ("crates/fx/src/uso.rs", uso),
    ]
    .iter()
    .map(|(rel, src)| ((*rel).to_owned(), extract_rust_for_path(rel, src).unwrap()))
    .collect();
    let g = build(&map, &cfg);
    let f = firmes(&g, "crates/fx/src/uso.rs:1:arrancar");
    assert!(
        f.contains("crates/fx/src/a.rs:3:name"),
        "un solo Verdict: el campo decide sin ambigüedad: {f:?} débiles {:?}",
        g.edges.get("crates/fx/src/uso.rs:1:arrancar")
    );
}
