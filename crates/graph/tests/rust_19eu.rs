//! T-RUST-19EU: un módulo declarado con `#[path]` resuelve a su archivo y
//! una ruta escrita calificada no la recorta un local homónimo del llamante.
//!
//! Filas del Why (nombres sintéticos `_eu`; extractor real + grafo, sin
//! compilar crates: todo pasa por `extract_rust_for_path` + `build`):
//! `crate::a::probar_eu` con parámetro homónimo, vía `use`, con archivo de
//! otro nombre que el módulo, con `super::`, con variable de otro nombre y
//! con módulos normales. Trampas: el nombre pelado que sí es la variable
//! (`let` o parámetro, también con `use` del módulo y en el mismo archivo) sigue
//! recortado; `#[path]` desde un `mod.rs`, desde un archivo que no es raíz
//! ni `mod.rs`, dentro de un `mod x { … }` en línea y con `cfg_attr`;
//! un `#[path]` inexistente o fuera de la raíz no rompe nada.

mod common;
use common::*;

use mcview_graph::build;
use std::collections::{BTreeMap, BTreeSet};

fn armar(files: &[(&str, &str)]) -> (Dir, mcview_graph::Graph) {
    let dir = fixture("19eu");
    let mut map = BTreeMap::new();
    for (rel, src) in files {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, src).unwrap();
        map.insert((*rel).to_owned(), hechos_rust(rel, src));
    }
    let mut cfg = config(vec![]);
    cfg.language = "rust".to_owned();
    cfg.root = dir.to_path_buf();
    cfg.root_dirs = vec!["src/main.rs".to_owned()];
    cfg.product_dirs = vec!["src/main.rs".to_owned()];
    let g = build(&map, &cfg);
    (dir, g)
}

fn nombres_muertos(g: &mcview_graph::Graph) -> BTreeSet<String> {
    dead(g)
        .iter()
        .map(|id| g.symbols[id].name.clone())
        .collect()
}

fn id_de(g: &mcview_graph::Graph, rel: &str, nombre: &str) -> String {
    g.symbols
        .values()
        .find(|s| s.file == rel && s.name == nombre)
        .unwrap_or_else(|| panic!("sin símbolo {nombre} en {rel}"))
        .id()
}

fn assert_firme(g: &mcview_graph::Graph, src_rel: &str, src: &str, dst_rel: &str, dst: &str) {
    let s = id_de(g, src_rel, src);
    let d = id_de(g, dst_rel, dst);
    assert!(
        g.strong_edges.get(&s).is_some_and(|e| e.contains(&d)),
        "{src} -> {dst} es firme: chosen={:?} strong={:?}",
        g.edges.get(&s),
        g.strong_edges.get(&s)
    );
}

const MAIN_PATH: &str = "#[path = \"cmd/a.rs\"]\nmod a;\n#[path = \"cmd/b.rs\"]\nmod b;\nfn main() { b::correr_eu(true); }\n";
const A_EU: &str = "pub(crate) fn probar_eu() -> i32 { 1 }\nfn muerta_real_eu() {}\n";
const B_CRATE: &str =
    "pub fn correr_eu(probar_eu: bool) { if probar_eu { crate::a::probar_eu(); } }\n";

#[test]
fn fila_crate_con_parametro_homonimo() {
    let (_d, g) = armar(&[
        ("src/main.rs", MAIN_PATH),
        ("src/cmd/a.rs", A_EU),
        ("src/cmd/b.rs", B_CRATE),
    ]);
    let muertos = nombres_muertos(&g);
    assert!(
        !muertos.contains("probar_eu"),
        "probar_eu sigue viva por crate::a: {muertos:?}"
    );
    assert!(muertos.contains("muerta_real_eu"), "muerta_real_eu sigue muerta: {muertos:?}");
    assert_firme(&g, "src/cmd/b.rs", "correr_eu", "src/cmd/a.rs", "probar_eu");
}

#[test]
fn fila_use_crate_con_parametro_homonimo() {
    let b = "use crate::a;\npub fn correr_eu(probar_eu: bool) { if probar_eu { a::probar_eu(); } }\n";
    let (_d, g) = armar(&[
        ("src/main.rs", MAIN_PATH),
        ("src/cmd/a.rs", A_EU),
        ("src/cmd/b.rs", b),
    ]);
    let muertos = nombres_muertos(&g);
    assert!(!muertos.contains("probar_eu"), "probar_eu viva por a:: tras use: {muertos:?}");
    assert!(muertos.contains("muerta_real_eu"), "muerta_real_eu sigue muerta: {muertos:?}");
    assert_firme(&g, "src/cmd/b.rs", "correr_eu", "src/cmd/a.rs", "probar_eu");
}

#[test]
fn fila_archivo_de_otro_nombre_que_el_modulo() {
    let main = "#[path = \"cmd/a_x_eu.rs\"]\nmod a;\n#[path = \"cmd/b.rs\"]\nmod b;\nfn main() { b::correr_eu(true); }\n";
    let (_d, g) = armar(&[
        ("src/main.rs", main),
        ("src/cmd/a_x_eu.rs", A_EU),
        ("src/cmd/b.rs", B_CRATE),
    ]);
    let muertos = nombres_muertos(&g);
    assert!(!muertos.contains("probar_eu"), "probar_eu viva con archivo a_x_eu: {muertos:?}");
    assert_firme(&g, "src/cmd/b.rs", "correr_eu", "src/cmd/a_x_eu.rs", "probar_eu");
}

#[test]
fn fila_super_sigue_viva() {
    let b = "pub fn correr_eu(probar_eu: bool) { if probar_eu { super::a::probar_eu(); } }\n";
    let (_d, g) = armar(&[
        ("src/main.rs", MAIN_PATH),
        ("src/cmd/a.rs", A_EU),
        ("src/cmd/b.rs", b),
    ]);
    let muertos = nombres_muertos(&g);
    assert!(!muertos.contains("probar_eu"), "probar_eu viva por super::: {muertos:?}");
    assert!(muertos.contains("muerta_real_eu"), "muerta_real_eu sigue muerta: {muertos:?}");
    assert_firme(&g, "src/cmd/b.rs", "correr_eu", "src/cmd/a.rs", "probar_eu");
}

#[test]
fn fila_variable_con_otro_nombre_sigue_viva() {
    let b = "pub fn correr_eu(otra_eu: bool) { if otra_eu { crate::a::probar_eu(); } }\n";
    let (_d, g) = armar(&[
        ("src/main.rs", MAIN_PATH),
        ("src/cmd/a.rs", A_EU),
        ("src/cmd/b.rs", b),
    ]);
    assert!(!nombres_muertos(&g).contains("probar_eu"));
    assert_firme(&g, "src/cmd/b.rs", "correr_eu", "src/cmd/a.rs", "probar_eu");
}

#[test]
fn fila_modulos_normales_sigue_viva() {
    let main = "mod a;\nmod b;\nfn main() { b::correr_eu(true); }\n";
    let (_d, g) = armar(&[
        ("src/main.rs", main),
        ("src/a.rs", A_EU),
        ("src/b.rs", B_CRATE),
    ]);
    let muertos = nombres_muertos(&g);
    assert!(!muertos.contains("probar_eu"), "probar_eu viva con módulos normales: {muertos:?}");
    assert!(muertos.contains("muerta_real_eu"), "muerta_real_eu sigue muerta: {muertos:?}");
    assert_firme(&g, "src/b.rs", "correr_eu", "src/a.rs", "probar_eu");
}

#[test]
fn trampa_let_pelado_sigue_recortado() {
    let main = "#[path = \"cmd/a.rs\"]\nmod a;\n#[path = \"cmd/b.rs\"]\nmod b;\nfn main() { b::trampa_eu(); }\n";
    let b = "pub fn trampa_eu() { let probar_eu = || 3; probar_eu(); }\n";
    let (_d, g) = armar(&[
        ("src/main.rs", main),
        ("src/cmd/a.rs", A_EU),
        ("src/cmd/b.rs", b),
    ]);
    let muertos = nombres_muertos(&g);
    assert!(
        muertos.contains("probar_eu"),
        "el pelado con let es la variable, no un uso: {muertos:?}"
    );
}

#[test]
fn trampa_let_pelado_con_use_de_modulo_sigue_recortado() {
    let main = "#[path = \"cmd/a.rs\"]\nmod a;\n#[path = \"cmd/b.rs\"]\nmod b;\nfn main() { b::trampa_eu(); }\n";
    let b = "use crate::a;\npub fn trampa_eu() { let probar_eu = || 3; probar_eu(); }\n";
    let (_d, g) = armar(&[
        ("src/main.rs", main),
        ("src/cmd/a.rs", A_EU),
        ("src/cmd/b.rs", b),
    ]);
    let muertos = nombres_muertos(&g);
    assert!(
        muertos.contains("probar_eu"),
        "el pelado con use del módulo, sombreado por el let, no usa la función: {muertos:?}"
    );
}

#[test]
fn trampa_pelado_parametro_en_el_mismo_archivo() {
    let main = "mod b;\nfn main() { b::correr_eu(true); }\n";
    let b = "pub fn probar_eu() -> i32 { 1 }\npub fn correr_eu(probar_eu: bool) { if probar_eu { probar_eu(); } }\n";
    let (_d, g) = armar(&[("src/main.rs", main), ("src/b.rs", b)]);
    let muertos = nombres_muertos(&g);
    assert!(
        muertos.contains("probar_eu"),
        "el pelado con parámetro en el mismo archivo no usa la fn homónima: {muertos:?}"
    );
}

#[test]
fn path_desde_mod_rs() {
    let main = "mod cmd;\n#[path = \"cmd/b.rs\"]\nmod b;\nfn main() { b::correr_eu(true); }\n";
    let modrs = "#[path = \"extra/a.rs\"]\npub mod a;\n";
    let b = "pub fn correr_eu(probar_eu: bool) { if probar_eu { crate::cmd::a::probar_eu(); } }\n";
    let (_d, g) = armar(&[
        ("src/main.rs", main),
        ("src/cmd/mod.rs", modrs),
        ("src/cmd/extra/a.rs", A_EU),
        ("src/cmd/b.rs", b),
    ]);
    let muertos = nombres_muertos(&g);
    assert!(!muertos.contains("probar_eu"), "probar_eu viva vía mod.rs: {muertos:?}");
    assert!(muertos.contains("muerta_real_eu"), "muerta_real_eu sigue muerta: {muertos:?}");
    assert_firme(&g, "src/cmd/b.rs", "correr_eu", "src/cmd/extra/a.rs", "probar_eu");
}

#[test]
fn path_desde_archivo_no_raiz() {
    let main = "mod cmd;\nfn main() { cmd::b::correr_eu(true); }\n";
    let modrs = "pub mod b;\n";
    let b = "#[path = \"extra/c.rs\"]\npub mod c;\npub fn correr_eu(probar_eu: bool) { if probar_eu { crate::cmd::b::c::probar_eu(); } }\n";
    let (_d, g) = armar(&[
        ("src/main.rs", main),
        ("src/cmd/mod.rs", modrs),
        ("src/cmd/b.rs", b),
        ("src/cmd/extra/c.rs", A_EU),
    ]);
    let muertos = nombres_muertos(&g);
    assert!(!muertos.contains("probar_eu"), "probar_eu viva vía path desde b.rs: {muertos:?}");
    assert!(muertos.contains("muerta_real_eu"), "muerta_real_eu sigue muerta: {muertos:?}");
    assert_firme(&g, "src/cmd/b.rs", "correr_eu", "src/cmd/extra/c.rs", "probar_eu");
}

#[test]
fn hijo_convencional_de_archivo_path() {
    let main = "#[path = \"cmd/b.rs\"]\nmod b;\nfn main() { b::correr_eu(true); }\n";
    let b = "pub mod sub;\npub fn correr_eu(probar_eu: bool) { if probar_eu { sub::probar_eu(); } }\n";
    let (_d, g) = armar(&[
        ("src/main.rs", main),
        ("src/cmd/b.rs", b),
        ("src/cmd/sub.rs", "pub fn probar_eu() -> i32 { 1 }\nfn muerta_real_eu() {}\n"),
    ]);
    let muertos = nombres_muertos(&g);
    assert!(!muertos.contains("probar_eu"), "probar_eu viva en el hijo convencional: {muertos:?}");
    assert_firme(&g, "src/cmd/b.rs", "correr_eu", "src/cmd/sub.rs", "probar_eu");
}

#[test]
fn path_dentro_de_mod_en_linea() {
    let main = "mod x { #[path = \"deep/a.rs\"] pub mod a; }\n#[path = \"cmd/b.rs\"]\nmod b;\nfn main() { b::correr_eu(true); }\n";
    let b = "pub fn correr_eu(probar_eu: bool) { if probar_eu { crate::x::a::probar_eu(); } }\n";
    let (_d, g) = armar(&[
        ("src/main.rs", main),
        ("src/x/deep/a.rs", A_EU),
        ("src/cmd/b.rs", b),
    ]);
    let muertos = nombres_muertos(&g);
    assert!(!muertos.contains("probar_eu"), "probar_eu viva vía mod en línea: {muertos:?}");
    assert_firme(&g, "src/cmd/b.rs", "correr_eu", "src/x/deep/a.rs", "probar_eu");
}

#[test]
fn path_fuera_de_la_raiz_o_inexistente_no_rompe() {
    let main = "#[path = \"../fuera_eu.rs\"]\nmod fuera;\n#[path = \"cmd/fantasma_eu.rs\"]\nmod fantasma;\n#[path = \"cmd/a.rs\"]\nmod a;\n#[path = \"cmd/b.rs\"]\nmod b;\nfn main() { b::correr_eu(true); }\n";
    let (_d, g) = armar(&[
        ("src/main.rs", main),
        ("src/cmd/a.rs", A_EU),
        ("src/cmd/b.rs", B_CRATE),
    ]);
    assert!(
        !nombres_muertos(&g).contains("probar_eu"),
        "el resto del grafo sigue resolviendo con paths imposibles declarados"
    );
}

#[test]
fn path_con_cfg_attr() {
    let main = "#[cfg_attr(unix, path = \"cmd/a.rs\")]\nmod a;\n#[path = \"cmd/b.rs\"]\nmod b;\nfn main() { b::correr_eu(true); }\n";
    let (_d, g) = armar(&[
        ("src/main.rs", main),
        ("src/cmd/a.rs", A_EU),
        ("src/cmd/b.rs", B_CRATE),
    ]);
    assert!(!nombres_muertos(&g).contains("probar_eu"), "probar_eu viva vía cfg_attr");
    assert_firme(&g, "src/cmd/b.rs", "correr_eu", "src/cmd/a.rs", "probar_eu");
}

#[test]
fn dos_path_por_plataforma_mismo_modulo() {
    let main = "#[cfg_attr(unix, path = \"cmd/a.rs\")]\n#[cfg_attr(windows, path = \"cmd/a_win.rs\")]\nmod a;\n#[path = \"cmd/b.rs\"]\nmod b;\nfn main() { b::correr_eu(true); }\n";
    let (_d, g) = armar(&[
        ("src/main.rs", main),
        ("src/cmd/a.rs", A_EU),
        ("src/cmd/a_win.rs", A_EU),
        ("src/cmd/b.rs", B_CRATE),
    ]);
    let muertos = dead(&g);
    assert!(
        !muertos.contains(&id_de(&g, "src/cmd/a.rs", "probar_eu")),
        "la variante unix vive"
    );
    assert!(
        !muertos.contains(&id_de(&g, "src/cmd/a_win.rs", "probar_eu")),
        "la variante windows vive"
    );
}

#[test]
fn lado_derecho_de_un_let_sigue_llamando_al_simbolo() {
    // `let probar_eu = probar_eu();`: el lado derecho todavía nombra a la
    // función; la ligadura rige recién desde el fin de la declaración.
    let main = "mod b;\nfn main() { b::correr_eu(); }\n";
    let b = "pub fn probar_eu() -> i32 { 1 }\npub fn correr_eu() -> i32 { let probar_eu = probar_eu(); probar_eu }\n";
    let (_d, g) = armar(&[("src/main.rs", main), ("src/b.rs", b)]);
    let muertos = nombres_muertos(&g);
    assert!(
        !muertos.contains("probar_eu"),
        "el lado derecho del let sí usa la función: {muertos:?}"
    );
}

#[test]
fn tipo_calificado_con_local_homonimo() {
    let a = "pub struct Tipo_eu;\nimpl Tipo_eu { pub fn nueva_eu() -> i32 { 7 } }\n";
    let b = "pub fn correr_eu(nueva_eu: bool) -> i32 { if nueva_eu { crate::a::Tipo_eu::nueva_eu() } else { 0 } }\n";
    let (_d, g) = armar(&[
        ("src/main.rs", MAIN_PATH),
        ("src/cmd/a.rs", a),
        ("src/cmd/b.rs", b),
    ]);
    assert!(
        !nombres_muertos(&g).contains("nueva_eu"),
        "Tipo_eu::nueva_eu no la recorta el parámetro homónimo"
    );
}
