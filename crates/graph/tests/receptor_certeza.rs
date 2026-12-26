//! What decides the target of a call is what the code writes, not where a
//! homonym happens to live. `x.m()` goes by the type of `x`: with several `m`
//! and no known type, sharing the file is not evidence. `f()` calls a
//! function, never a method. And the parameter of an anonymous function has
//! the type that the function receiving it declares. Invented names.

mod common;
use common::*;

use std::collections::{BTreeMap, BTreeSet};

use mcview_graph::{build, Graph};

fn grafo(lang: &str, files: &[(&str, &str)]) -> Graph {
    let map = match lang {
        "rust" => files.iter().map(|(r, s)| ((*r).to_owned(), hechos_rust(r, s))).collect(),
        "python" => hechos_python(files.to_vec()),
        _ => hechos(files.to_vec()),
    };
    let mut cfg = config(vec![("bin", vec![])]);
    cfg.language = lang.to_owned();
    build(&map, &cfg)
}

fn rust(files: &[(&str, &str)]) -> Graph {
    grafo("rust", files)
}

/// Names of the functions linked to the symbol `name` of `file`.
fn quienes(
    aristas: &BTreeMap<String, BTreeSet<String>>,
    file: &str,
    name: &str,
) -> BTreeSet<String> {
    let es = |id: &str| id.starts_with(&format!("{file}:")) && id.ends_with(&format!(":{name}"));
    aristas
        .iter()
        .filter(|(_, ds)| ds.iter().any(|d| es(d)))
        .map(|(o, _)| o.rsplit(':').next().unwrap_or_default().to_owned())
        .collect()
}

fn firmes(g: &Graph, file: &str, name: &str) -> BTreeSet<String> {
    quienes(&g.strong_edges, file, name)
}

fn todos(g: &Graph, file: &str, name: &str) -> BTreeSet<String> {
    quienes(&g.edges, file, name)
}

fn son(ns: &[&str]) -> BTreeSet<String> {
    ns.iter().map(|s| (*s).to_owned()).collect()
}

const HORNO: &str = "pub struct Horno;\nimpl Horno { pub fn cuece(&self) {} }\n\
pub fn con_horno(n: u8, f: impl FnOnce(&Horno)) { f(&Horno); let _ = n; }\n\
pub fn con_donde<F>(f: F) where F: Fn(&Horno) { f(&Horno); }\n";
const OLLA: &str = "pub struct Olla;\nimpl Olla { pub fn cuece(&self) {} }\n";

#[test]
fn estar_en_el_mismo_archivo_no_decide_un_receptor_desconocido() {
    let g = rust(&[
        ("src/lib.rs", "mod horno;\nmod mesa;\n"),
        ("src/horno.rs", HORNO),
        (
            "src/mesa.rs",
            "use bodega::saca;\npub struct Mesa;\nimpl Mesa { pub fn cuece(&self) {} }\n\
             pub fn duda() { let x = saca(); x.cuece(); }\n\
             pub fn sabe(m: &Mesa) { m.cuece(); }\n",
        ),
    ]);
    assert_eq!(firmes(&g, "src/mesa.rs", "cuece"), son(&["sabe"]));
    assert_eq!(todos(&g, "src/mesa.rs", "cuece"), son(&["duda", "sabe"]), "stays in doubt");
    assert!(todos(&g, "src/horno.rs", "cuece").contains("duda"), "for every candidate");
}

#[test]
fn una_funcion_suelta_no_se_confunde_con_un_metodo_del_mismo_nombre() {
    let g = rust(&[
        ("src/lib.rs", "mod pan;\nmod usos;\n"),
        (
            "src/pan.rs",
            "pub struct Bandeja;\nimpl Bandeja { pub fn dora(self) {} }\npub fn dora(n: u8) -> u8 { n }\n",
        ),
        (
            "src/usos.rs",
            "use crate::pan::{self, dora};\npub fn por_ruta() -> u8 { pan::dora(1) }\n\
             pub fn por_import() -> u8 { dora(1) }\n",
        ),
    ]);
    let hacia = |linea: i64| {
        let id = format!("src/pan.rs:{linea}:dora");
        g.strong_edges
            .iter()
            .filter(|(_, ds)| ds.iter().any(|d| *d == id))
            .map(|(o, _)| o.rsplit(':').next().unwrap_or_default().to_owned())
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(hacia(3), son(&["por_ruta", "por_import"]));
    assert_eq!(hacia(2), son(&[]));
}

/// Inside a macro only the word is seen (`dora`), and it may be `x.dora()`.
#[test]
fn dentro_de_una_macro_el_metodo_no_se_descarta() {
    let g = rust(&[
        ("src/lib.rs", "mod pan;\nmod masa;\nmod usos;\n"),
        ("src/pan.rs", "pub fn dora(n: u8) -> u8 { n }\n"),
        ("src/masa.rs", "pub struct Masa;\nimpl Masa { pub fn dora(&self) -> u8 { 1 } }\n"),
        (
            "src/usos.rs",
            "use crate::masa::Masa;\npub fn cuenta(m: &Masa) { println!(\"{}\", m.dora()); }\n",
        ),
    ]);
    assert!(todos(&g, "src/masa.rs", "dora").contains("cuenta"));
}

#[test]
fn una_funcion_escrita_dentro_de_un_metodo_no_es_un_metodo() {
    let g = rust(&[
        ("src/lib.rs", "mod pan;\nmod masa;\n"),
        ("src/pan.rs", "pub fn revisa(n: u8) -> u8 { n }\n"),
        (
            "src/masa.rs",
            "pub struct Masa;\nimpl Masa {\n    pub fn amasa(&self) -> u8 {\n        \
             fn revisa(n: u8) -> u8 { n }\n        revisa(2)\n    }\n}\n",
        ),
    ]);
    assert_eq!(firmes(&g, "src/masa.rs", "revisa"), son(&["amasa"]));
}

/// The type of a closure parameter is written in the function that calls it.
#[test]
fn el_parametro_de_una_funcion_anonima_toma_el_tipo_declarado() {
    let g = rust(&[
        ("src/lib.rs", "mod horno;\nmod olla;\nmod usos;\n"),
        ("src/horno.rs", HORNO),
        ("src/olla.rs", OLLA),
        (
            "src/usos.rs",
            "use crate::horno::{con_donde, con_horno};\n\
             pub fn en_linea() { con_horno(1, |h| h.cuece()); }\n\
             pub fn en_donde() { con_donde(|h| h.cuece()); }\n",
        ),
    ]);
    assert_eq!(firmes(&g, "src/horno.rs", "cuece"), son(&["en_linea", "en_donde"]));
    assert_eq!(todos(&g, "src/olla.rs", "cuece"), son(&[]));

    let g = grafo(
        "typescript",
        &[
            (
                "src/horno.ts",
                "export class Horno { cuece() {} }\n\
                 export function conHorno(n: number, f: (h: Horno) => void) { f(new Horno()); }\n",
            ),
            ("src/olla.ts", "export class Olla { cuece() {} }\n"),
            (
                "src/usos.ts",
                "import { conHorno } from './horno';\n\
                 export function flecha() { conHorno(1, (h) => h.cuece()); }\n",
            ),
        ],
    );
    // A class is linked to its own methods.
    assert_eq!(firmes(&g, "src/horno.ts", "cuece"), son(&["Horno", "flecha"]));
    assert_eq!(todos(&g, "src/olla.ts", "cuece"), son(&["Olla"]));

    let g = grafo(
        "python",
        &[
            (
                "horno.py",
                "from typing import Callable\n\nclass Horno:\n    def cuece(self):\n        pass\n\n\
                 def con_horno(n: int, f: Callable[[Horno], None]):\n    f(Horno())\n",
            ),
            ("olla.py", "class Olla:\n    def cuece(self):\n        pass\n"),
            (
                "usos.py",
                "from horno import con_horno\n\ndef lamb():\n    con_horno(1, lambda h: h.cuece())\n\n\
                 def nombrado():\n    con_horno(n=1, f=lambda h: h.cuece())\n",
            ),
        ],
    );
    assert_eq!(firmes(&g, "horno.py", "cuece"), son(&["lamb", "nombrado"]));
    assert_eq!(todos(&g, "olla.py", "cuece"), son(&[]));
}

/// A type written by a macro has no declaration to read, but its `impl` does;
/// and `<Tipo>::nueva()` names `Tipo`.
#[test]
fn el_tipo_escrito_por_una_macro_y_el_entre_angulos_se_reconocen() {
    let g = rust(&[
        ("src/lib.rs", "mod modo;\nmod olla;\nmod usos;\n"),
        (
            "src/modo.rs",
            "marcas! { pub struct Modo: u32 { const LENTO = 1; } }\nimpl Modo { pub fn cuece(self) {} }\n",
        ),
        (
            "src/olla.rs",
            "pub struct Olla;\nimpl Olla { pub fn nueva() -> Olla { Olla } pub fn cuece(&self) {} }\n",
        ),
        (
            "src/usos.rs",
            "use crate::modo::Modo;\nuse crate::olla::Olla;\npub struct Cocina { modo: Modo }\n\
             impl Cocina { pub fn enciende(&self) { self.modo.cuece(); } }\n\
             pub fn angulos() { let o = <Olla>::nueva(); o.cuece(); }\n",
        ),
    ]);
    assert_eq!(firmes(&g, "src/modo.rs", "cuece"), son(&["enciende"]));
    assert_eq!(firmes(&g, "src/olla.rs", "cuece"), son(&["angulos"]));
}
