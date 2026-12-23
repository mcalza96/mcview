//! T-RUST-19EQ (C) extremo a extremo (extractor real + grafo): dos
//! `#[test]` homónimos con `cfg` opuestos en el mismo `mod tests` son
//! ambos raíz de prueba; una función sin `#[test]` que nadie llama
//! sigue DEAD. Nombre sintético (`19eq`); ningún fixture compila un
//! crate real, todo pasa por `extract_rust_for_path` + `build`.

mod common;
use common::*;

use mcview_graph::build;
use std::collections::{BTreeMap, BTreeSet};

fn config_rust(root_dirs: Vec<&str>) -> mcview_facts::Config {
    let mut cfg = config(vec![]);
    cfg.language = "rust".to_owned();
    cfg.root_dirs = root_dirs.iter().map(|s| s.to_string()).collect();
    cfg
}

fn muertos_por_nombre(g: &mcview_graph::Graph) -> BTreeSet<String> {
    dead(g)
        .iter()
        .map(|id| g.symbols[id].name.clone())
        .collect()
}

#[test]
fn dos_test_homonimos_son_ambos_raiz_y_la_suelta_sigue_muerta() {
    // El índice por nombre guardaba solo el último `raiz19eq`; cada
    // `#[test]` debe sembrar el suyo aunque compartan nombre, y una
    // función sin `#[test]` ni llamadas sigue muerta.
    let src = "fn suelta19eq() {}\n\n#[cfg(test)]\nmod tests19eq {\n    #[test]\n    #[cfg(windows)]\n    fn raiz19eq() {}\n    #[test]\n    #[cfg(not(windows))]\n    fn raiz19eq() {}\n}\n";
    let mut map = BTreeMap::new();
    map.insert("src/lib.rs".to_owned(), hechos_rust("src/lib.rs", src));
    let cfg = config_rust(vec![]);
    let g = build(&map, &cfg);
    let raices: Vec<&String> = g
        .symbols
        .iter()
        .filter(|(_, s)| s.file == "src/lib.rs" && s.name == "raiz19eq")
        .map(|(id, _)| id)
        .collect();
    assert_eq!(raices.len(), 2, "hay dos raiz19eq en el fixture: {raices:?}");
    for id in &raices {
        assert!(
            g.roots.contains(id.as_str()),
            "cada #[test] homónimo siembra su raíz: {id} en {:?}",
            g.roots
        );
        assert!(
            !dead(&g).contains(id.as_str()),
            "ningún #[test] homónimo es DEAD_CANDIDATE: {id} en {:?}",
            dead(&g)
        );
    }
    assert!(
        muertos_por_nombre(&g).contains("suelta19eq"),
        "sin #[test] y sin llamadas sigue DEAD: {:?}",
        g.levels()
    );
}
