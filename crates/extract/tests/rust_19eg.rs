//! T-RUST-19EG (lado extractor): los atributos que el compilador o el
//! enlazador consumen solos llegan al grafo con su nombre real —también
//! en la forma `#[unsafe(...)]`— y una llamada pelada en el cuerpo de un
//! `macro_rules!` invocado es un sitio en la invocación; si la macro
//! nunca se invoca, no revive nada. Nombres sintéticos (`_eg`).

mod common;
use common::*;

use mcview_extract::extract_rust;

#[test]
fn atributos_intrinsecos_pelados_y_envueltos_en_unsafe() {
    let src = r#"
#[global_allocator]
static asignador_eg: u8 = 0;
#[panic_handler]
fn panica_eg() -> ! { loop {} }
#[no_mangle]
pub extern "C" fn expuesta_eg() {}
#[export_name = "exportada_eg"]
pub extern "C" fn exportada_eg() {}
#[unsafe(global_allocator)]
static asignador_seguro_eg: u8 = 0;
#[unsafe(panic_handler)]
fn panica_segura_eg() -> ! { loop {} }
#[unsafe(no_mangle)]
pub extern "C" fn expuesta_segura_eg() {}
#[unsafe(export_name = "exportada_segura_eg")]
pub extern "C" fn exportada_segura_eg() {}
"#;
    let f = extract_rust(src).expect("hechos");
    let decs = |nombre: &str| {
        f.decorators
            .iter()
            .find(|d| d.name == nombre)
            .map(|d| d.decorators.clone())
            .unwrap_or_else(|| panic!("sin decoradores para {nombre}: {:?}", f.decorators))
    };
    assert_eq!(decs("asignador_eg"), vec!["global_allocator"]);
    assert_eq!(decs("panica_eg"), vec!["panic_handler"]);
    assert_eq!(decs("expuesta_eg"), vec!["no_mangle"]);
    assert_eq!(decs("exportada_eg"), vec!["export_name"]);
    assert_eq!(decs("asignador_seguro_eg"), vec!["global_allocator"]);
    assert_eq!(decs("panica_segura_eg"), vec!["panic_handler"]);
    assert_eq!(decs("expuesta_segura_eg"), vec!["no_mangle"]);
    assert_eq!(decs("exportada_segura_eg"), vec!["export_name"]);
}

#[test]
fn llamada_pelada_en_cuerpo_de_macro_invocada_es_sitio() {
    let src = r#"
fn destino_eg() {}
macro_rules! invoca_eg {
    () => { destino_eg(); };
}
fn usa_eg() {
    invoca_eg!();
}
"#;
    let f = extract_rust(src).expect("hechos");
    let sitios = sites_named(&f, "destino_eg");
    assert!(
        sitios.iter().any(|s| s.fuerza == 1.0),
        "la llamada pelada del cuerpo invocado es sitio firme: {:?}",
        f.ref_sites
    );
    // El sitio vive en la línea de la invocación, no en la definición.
    let linea_invoca = src
        .lines()
        .position(|l| l.contains("invoca_eg!"))
        .map(|i| i as u32 + 1)
        .expect("la invocación está en el fixture");
    assert!(
        sitios.iter().any(|s| s.line == linea_invoca),
        "el sitio cae en la invocación (línea {linea_invoca}): {:?}",
        sitios
    );
}

#[test]
fn llamada_pelada_en_macro_nunca_invocada_no_es_sitio() {
    let src = r#"
fn destino_quieto_eg() {}
macro_rules! quieta_eg {
    () => { destino_quieto_eg(); };
}
fn usa_otra_eg() {}
"#;
    let f = extract_rust(src).expect("hechos");
    assert!(
        sites_named(&f, "destino_quieto_eg").is_empty(),
        "sin invocación no hay sitio del cuerpo: {:?}",
        f.ref_sites
    );
}

#[test]
fn metodo_en_cuerpo_de_macro_no_es_llamada_pelada() {
    let src = r#"
fn destino_metodo_eg() {}
macro_rules! invoca_metodo_eg {
    () => { objeto_eg.destino_metodo_eg(); };
}
fn usa_metodo_eg() {
    invoca_metodo_eg!();
}
"#;
    let f = extract_rust(src).expect("hechos");
    assert!(
        sites_named(&f, "destino_metodo_eg")
            .iter()
            .all(|s| s.fuerza != 1.0),
        "un método `x.f()` del cuerpo no siembra una llamada pelada firme: {:?}",
        f.ref_sites
    );
}
