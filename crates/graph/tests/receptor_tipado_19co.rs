//! T-RUST-19CO (lado grafo): la ruta `T::m` que el extractor sintetiza desde
//! el tipo declarado de un local o parámetro angosta por dueño (19BF) aunque
//! el sitio NO sea léxico (04Q4): el receptor tipado es despacho, no lectura
//! de local. Sin tipo, el reparto entre homónimos sigue como hoy (débil).

use std::collections::{BTreeMap, BTreeSet};

use mcview_facts::{Config, FileFacts, MethodOwner, RefSite};
use mcview_graph::{build, Graph};

mod common;
use common::*;

/// La config de `common` con el lenguaje y la superficie de este fixture.
fn config_rust() -> Config {
    let mut c = config(vec![("bin", vec!["bin.rs:arrancar".to_owned()])]);
    c.language = "rust".to_owned();
    c
}



fn site(line: u32, name: &str, path: &str, lexico: bool) -> RefSite {
    RefSite { is_call: true,
        line,
        name: name.to_owned(),
        fuerza: 1.0,
        lexico,
        path: path.to_owned(),
        origin: String::new(),
    }
}

fn dueno(line: u32, name: &str, owner: &str) -> MethodOwner {
    MethodOwner {
        line,
        name: name.to_owned(),
        owner: owner.to_owned(),
    }
}

fn grafo(files: &[(&str, FileFacts)]) -> Graph {
    let map: BTreeMap<String, FileFacts> = files
        .iter()
        .map(|(rel, f)| ((*rel).to_owned(), f.clone()))
        .collect();
    build(&map, &config_rust())
}

fn firmes(g: &Graph, src: &str) -> BTreeSet<String> {
    g.strong_edges.get(src).cloned().unwrap_or_default()
}

fn aristas(g: &Graph, src: &str) -> BTreeSet<String> {
    g.edges.get(src).cloned().unwrap_or_default()
}

const BIN: &str = "bin.rs:1:arrancar";

fn archivos(linea_llamada: u32, path: &str, lexico: bool) -> Vec<(&'static str, FileFacts)> {
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 20)],
        ref_sites: vec![site(linea_llamada, "snapshot", path, lexico)],
        ..Default::default()
    };
    let store = FileFacts {
        symbols: vec![sym("Store", "type", 1, 10), sym("snapshot", "function", 2, 5)],
        method_owners: vec![dueno(2, "snapshot", "Store")],
        ..Default::default()
    };
    let otra = FileFacts {
        symbols: vec![sym("Otra", "type", 1, 10), sym("snapshot", "function", 2, 5)],
        method_owners: vec![dueno(2, "snapshot", "Otra")],
        ..Default::default()
    };
    vec![("bin.rs", bin), ("store.rs", store), ("otra.rs", otra)]
}

#[test]
fn receptor_tipado_angosta_por_dueno_sin_ser_lexico() {
    let g = grafo(&archivos(3, "Store::snapshot", false));
    assert_eq!(
        firmes(&g, BIN),
        BTreeSet::from(["store.rs:2:snapshot".to_owned()]),
        "la ruta del tipo del receptor deja una arista firme a Store::snapshot"
    );
    assert!(
        !aristas(&g, BIN).contains("otra.rs:2:snapshot"),
        "el homónimo de Otra no gana usuario: {:?}",
        aristas(&g, BIN)
    );
}

#[test]
fn receptor_sin_tipo_sigue_repartiendo_debil() {
    let g = grafo(&archivos(3, "", false));
    let e = aristas(&g, BIN);
    assert!(
        e.contains("store.rs:2:snapshot") && e.contains("otra.rs:2:snapshot"),
        "sin tipo conocido se reparte entre homónimos: {e:?}"
    );
    assert!(
        firmes(&g, BIN).is_empty(),
        "sin tipo no hay arista firme: {:?}",
        firmes(&g, BIN)
    );
}
