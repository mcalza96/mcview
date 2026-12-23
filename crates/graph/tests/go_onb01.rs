//! Candados T-ONB-01 (nivel grafo, extractor real): un `main.go`
//! declarado exacto siembra solo `main` (espejo de T-RUST-19EG en
//! Rust), una carpeta declarada no cambia; `func init()` en un archivo
//! que no es de test es raíz de producto; y la API exportada de los
//! paquetes declarados en `[roots] go_packages` —métodos incluidos, sin
//! recursión y sin `internal/`— es producto. Nombres sintéticos.

mod common;
use common::*;

use mcview_graph::build;
use std::collections::{BTreeMap, BTreeSet};

fn cfg_go(
    root_dirs: Vec<&str>,
    product_dirs: Vec<&str>,
    go_packages: Vec<&str>,
) -> mcview_facts::Config {
    let mut cfg = config(vec![]);
    cfg.language = "go".to_owned();
    cfg.root_dirs = root_dirs.iter().map(|s| s.to_string()).collect();
    cfg.product_dirs = product_dirs.iter().map(|s| s.to_string()).collect();
    cfg.go_packages = go_packages.iter().map(|s| s.to_string()).collect();
    cfg
}

fn mapa_go(files: &[(&str, &str)]) -> BTreeMap<String, mcview_facts::FileFacts> {
    files
        .iter()
        .map(|(rel, src)| {
            let f = mcview_extract::extract_go(src)
                .unwrap_or_else(|| panic!("{rel}: el extractor Go no dio hechos"));
            (rel.to_string(), f)
        })
        .collect()
}

fn id_de(g: &mcview_graph::Graph, archivo: &str, nombre: &str) -> String {
    g.symbols
        .values()
        .find(|s| s.file == archivo && s.name == nombre)
        .map(|s| s.id())
        .unwrap_or_else(|| panic!("{archivo}: sin {nombre}"))
}

fn nombres_muertos(g: &mcview_graph::Graph) -> BTreeSet<String> {
    dead(g)
        .iter()
        .map(|id| g.symbols[id].name.clone())
        .collect()
}

fn en_nivel(g: &mcview_graph::Graph, nivel: &str, id: &str) -> bool {
    g.levels()
        .get(nivel)
        .is_some_and(|ids| ids.contains(id))
}

#[test]
fn main_go_exacto_solo_siembra_main_y_lo_suelto_muere() {
    let src = "package main\n\nfunc main() { usadaOnb() }\n\nfunc usadaOnb() {}\n\nfunc sinUsoOnb() {}\n\nfunc ExportadaSinUsoOnb() {}\n";
    let mapa = mapa_go(&[("main.go", src)]);
    let cfg = cfg_go(vec!["main.go"], vec!["main.go"], vec![]);
    let g = build(&mapa, &cfg);
    let main = id_de(&g, "main.go", "main");
    let usada = id_de(&g, "main.go", "usadaOnb");
    assert!(g.product_roots.contains(&main), "main es raíz de producto");
    assert!(en_nivel(&g, "ALIVE_PRODUCT", &main), "main ALIVE_PRODUCT");
    assert!(
        en_nivel(&g, "ALIVE_PRODUCT", &usada),
        "lo que main llama es producto: {:?}",
        g.levels()
    );
    assert_eq!(
        nombres_muertos(&g),
        BTreeSet::from(["sinUsoOnb".to_owned(), "ExportadaSinUsoOnb".to_owned()]),
        "solo las dos sueltas de verdad: {:?}",
        g.levels()
    );
}

#[test]
fn carpeta_declarada_no_angosta_el_main_go() {
    let src = "package main\n\nfunc main() {}\n\nfunc sueltaOnb() {}\n";
    let mapa = mapa_go(&[("app/main.go", src)]);
    let cfg = cfg_go(vec!["app/"], vec!["app/"], vec![]);
    let g = build(&mapa, &cfg);
    assert!(
        !nombres_muertos(&g).contains("sueltaOnb"),
        "la carpeta declarada siembra todo su archivo como antes: {:?}",
        g.levels()
    );
}

#[test]
fn init_es_producto_y_el_de_un_test_no() {
    let srv = "package srv\n\nfunc init() { preparaOnb() }\n\nfunc preparaOnb() {}\n\nfunc PublicaOnb() {}\n";
    let srv_test = "package srv\n\nfunc init() {}\n";
    let mapa = mapa_go(&[("pkg/srv.go", srv), ("pkg/srv_test.go", srv_test)]);
    let cfg = cfg_go(vec![], vec![], vec![]);
    let g = build(&mapa, &cfg);
    let inicio = id_de(&g, "pkg/srv.go", "init");
    let prepara = id_de(&g, "pkg/srv.go", "preparaOnb");
    let publica = id_de(&g, "pkg/srv.go", "PublicaOnb");
    assert!(
        g.product_roots.contains(&inicio),
        "init sin declarar es raíz de producto"
    );
    assert!(
        en_nivel(&g, "ALIVE_PRODUCT", &prepara),
        "lo que init llama es producto: {:?}",
        g.levels()
    );
    assert!(
        !g.product_roots.contains(&publica),
        "la API no declarada sigue sin productizar"
    );
    let inicio_test = id_de(&g, "pkg/srv_test.go", "init");
    assert!(
        !g.product_roots.contains(&inicio_test),
        "el init de un archivo de test no es producto"
    );
}

#[test]
fn biblioteca_go_packages_productiza_sin_recursion_ni_internal() {
    let lib = "package demo\n\nfunc ExteriorOnb() {}\n";
    let doc = "package doc\n\ntype LectorOnb struct{}\n\nfunc (l LectorOnb) LeerOnb() string { return \"\" }\n\nfunc privadaMuertaOnb() {}\n";
    let sub = "package sub\n\nfunc ProfundaOnb() {}\n";
    let priv_ = "package priv\n\nfunc SecretaOnb() string { return \"s\" }\n";
    let mapa = mapa_go(&[
        ("lib.go", lib),
        ("doc/doc.go", doc),
        ("pkg/sub/sub.go", sub),
        ("internal/priv/priv.go", priv_),
    ]);
    let cfg = cfg_go(vec![], vec![], vec![".", "doc"]);
    let g = build(&mapa, &cfg);
    let exterior = id_de(&g, "lib.go", "ExteriorOnb");
    let leer = id_de(&g, "doc/doc.go", "LeerOnb");
    let profunda = id_de(&g, "pkg/sub/sub.go", "ProfundaOnb");
    assert!(
        en_nivel(&g, "ALIVE_PRODUCT", &exterior),
        "el exportado de la raíz declarada es producto: {:?}",
        g.levels()
    );
    assert!(
        en_nivel(&g, "ALIVE_PRODUCT", &leer),
        "el método exportado del paquete declarado es producto: {:?}",
        g.levels()
    );
    assert!(
        !g.product_roots.contains(&profunda),
        "sin recursión: pkg/sub no está declarado"
    );
    assert!(
        en_nivel(&g, "ALIVE_NOT_PRODUCT", &profunda),
        "pero su exportado vive como API no producto: {:?}",
        g.levels()
    );
    let muertos = nombres_muertos(&g);
    assert!(
        muertos.contains("privadaMuertaOnb"),
        "la privada sin uso sigue muerta: {muertos:?}"
    );
    assert!(
        muertos.contains("SecretaOnb"),
        "internal/ nunca es API: {muertos:?}"
    );
}
