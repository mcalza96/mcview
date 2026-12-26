//! `x.m()` never calls a free function: being the only `m` of the project does
//! not make it the target. The method of a type mcview cannot see (another
//! crate's) leaves weak evidence, whether or not the receiver's type is
//! written, and whether or not some other type owns an `m`. A plain call stays
//! firm, and so does the default method of a trait. Invented names.

mod common;
use common::*;

use std::collections::{BTreeMap, BTreeSet};

use mcview_graph::{build, Graph};

fn grafo(files: &[(&str, &str)]) -> Graph {
    let map: BTreeMap<_, _> = files
        .iter()
        .map(|(rel, src)| ((*rel).to_owned(), hechos_rust(rel, src)))
        .collect();
    let mut cfg = config(vec![("bin", vec!["src/main.rs:main".to_owned()])]);
    cfg.language = "rust".to_owned();
    build(&map, &cfg)
}

/// Names of the functions with a firm edge to the symbol `name` of `file`.
fn firmes(g: &Graph, file: &str, name: &str) -> BTreeSet<String> {
    let es = |id: &str| id.starts_with(&format!("{file}:")) && id.ends_with(&format!(":{name}"));
    g.strong_edges
        .iter()
        .filter(|(_, ds)| ds.iter().any(|d| es(d)))
        .map(|(o, _)| o.rsplit(':').next().unwrap_or_default().to_owned())
        .collect()
}

fn debiles(g: &Graph, file: &str, name: &str) -> usize {
    let es = |id: &str| id.starts_with(&format!("{file}:")) && id.ends_with(&format!(":{name}"));
    g.edges.values().filter(|ds| ds.iter().any(|d| es(d))).count()
}

const MAIN: &str = "mod riego;\nmod tanque;\nfn main() {\n    riego::vaciar();\n    tanque::usa();\n}\n";
const RIEGO: &str = "pub fn vaciar() {}\n";

fn solo(s: &str) -> BTreeSet<String> {
    BTreeSet::from([s.to_owned()])
}

#[test]
fn metodo_de_un_tipo_externo_no_es_uso_firme_de_la_funcion_libre() {
    let g = grafo(&[
        ("src/main.rs", MAIN),
        ("src/riego.rs", RIEGO),
        (
            "src/tanque.rs",
            "use bodega::Bomba;\npub fn usa() {}\npub fn abre(b: &Bomba) {\n    b.vaciar();\n}\n",
        ),
    ]);
    assert_eq!(firmes(&g, "src/riego.rs", "vaciar"), solo("main"));
    assert_eq!(debiles(&g, "src/riego.rs", "vaciar"), 2, "the call stays as weak evidence");
}

#[test]
fn tampoco_cuando_ese_tipo_externo_tiene_un_impl_propio() {
    let g = grafo(&[
        ("src/main.rs", MAIN),
        ("src/riego.rs", RIEGO),
        (
            "src/tanque.rs",
            "use bodega::Bomba;\npub fn usa() {}\ntrait Medir { fn medir(&self); }\nimpl Medir for Bomba { fn medir(&self) {} }\npub fn abre(b: &Bomba) {\n    b.vaciar();\n}\n",
        ),
    ]);
    assert_eq!(firmes(&g, "src/riego.rs", "vaciar"), solo("main"));
}

#[test]
fn metodo_por_defecto_de_un_trait_sigue_firme() {
    let g = grafo(&[
        (
            "src/main.rs",
            "mod tanque;\nfn main() {\n    tanque::usa(&tanque::Pozo);\n}\n",
        ),
        (
            "src/tanque.rs",
            "pub trait Nivel {\n    fn altura(&self) -> u8 { 1 }\n}\npub struct Pozo;\nimpl Nivel for Pozo {}\npub fn usa(p: &Pozo) {\n    p.altura();\n}\n",
        ),
    ]);
    assert!(firmes(&g, "src/tanque.rs", "altura").contains("usa"));
}
