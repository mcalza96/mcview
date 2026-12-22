//! T-RUST-19DI at graph level: the trait→impl dispatch link is a synthetic
//! edge, marked in `synthetic_call_order`, and a real call from `c.rs` into
//! the production impl is not.

use std::collections::BTreeMap;
use std::path::PathBuf;
use mcview_facts::{Config, FileFacts};
use mcview_graph::{build, Graph};

fn fixture_config() -> Config {
    Config {
        name: "fixture".to_owned(),
        root: PathBuf::from("."),
        language: "rust".to_owned(),
        ..Default::default()
    }
}

const A: &str = "pub trait Ejecutor {\n    fn correr(&self);\n}\n";

const B: &str = "use crate::a::Ejecutor;\n\npub struct Produccion;\n\nimpl Ejecutor for Produccion {\n    fn correr(&self) {}\n}\n\nimpl Produccion {\n    pub fn ejecutar(&self) {\n        self.correr();\n    }\n}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    pub struct Falso;\n\n    impl Ejecutor for Falso {\n        fn correr(&self) {}\n    }\n}\n";

const C: &str = "use crate::b::Produccion;\n\npub fn usar(p: Produccion) {\n    p.ejecutar();\n}\n";

fn grafo() -> Graph {
    let mut map: BTreeMap<String, FileFacts> = BTreeMap::new();
    for (f, src) in [("a.rs", A), ("b.rs", B), ("c.rs", C)] {
        map.insert(f.to_owned(), mcview_extract::extract_for_path(f, src).unwrap());
    }
    build(&map, &fixture_config())
}

fn id(g: &Graph, file: &str, line: i64, name: &str) -> String {
    g.symbols
        .values()
        .find(|s| s.file == file && s.line == line && s.name == name)
        .unwrap_or_else(|| panic!("{file}:{line}:{name} no está en el grafo"))
        .id()
}

#[test]
fn trait_impl_links_are_synthetic_and_the_real_call_is_not() {
    let g = grafo();
    // The dispatch links hang off the trait TYPE (the `trait_item` is a
    // `type` symbol), not off its method declaration.
    let trait_t = id(&g, "a.rs", 1, "Ejecutor");
    let prod = id(&g, "b.rs", 6, "correr");
    let test = id(&g, "b.rs", 22, "correr");
    let ejecutar = id(&g, "b.rs", 10, "ejecutar");
    let call = id(&g, "c.rs", 3, "usar");

    let sint = |src: &str| g.synthetic_call_order.get(src).cloned().unwrap_or_default();
    assert!(
        sint(&trait_t).contains(&(6, prod.clone())) && sint(&trait_t).contains(&(22, test.clone())),
        "el despacho trait→impl queda marcado: {:?}",
        g.synthetic_call_order
    );
    // La arista de despacho hacia el impl de test no tiene sitio de llamada
    // real: su entrada de `call_order` es exactamente la sintética.
    let trait_sites: Vec<(i64, String)> = g.call_order.get(&trait_t).cloned().unwrap_or_default();
    assert!(trait_sites.contains(&(22, test.clone())), "{trait_sites:?}");
    assert!(
        trait_sites.iter().all(|(l, d)| *d != test || sint(&trait_t).contains(&(*l, d.clone()))),
        "sin sitio no sintético hacia el impl de test: {trait_sites:?}"
    );
    // La llamada real `p.ejecutar()` sí tiene sitio y no es sintética.
    let call_sites: Vec<(i64, String)> = g.call_order.get(&call).cloned().unwrap_or_default();
    assert!(call_sites.contains(&(4, ejecutar.clone())), "{call_sites:?}");
    assert!(
        !g.synthetic_call_order
            .get(&call)
            .is_some_and(|s| s.iter().any(|(_, t)| t == &ejecutar)),
        "la llamada real no está marcada como sintética"
    );
}
