//! T-RUST-19FW: un nombre que entra por `use …::*` se resuelve como si
//! estuviera escrito. Las tres filas por comodín de la tabla del
//! ticket (directo, vía reexporte por nombre y vía `super::*`) deben
//! quedar como la fila escrita, por las tres columnas: la función
//! libre, el método sobre un receptor tipado y `Tipo::fn`. Y un caso
//! contrario por regla: visibilidad, tapados, dos comodines, `mod
//! tests`, el método tras un punto, un comodín externo, el enum y el
//! ciclo que termina.

mod common;
use common::*;
use serde_json::Value;
use std::path::Path;

const MARCO: &str = "pub struct Polea { pub n: i32 }\n\
impl Polea {\n    \
pub fn forja() -> Polea { Polea { n: 0 } }\n    \
pub fn vuelve(&self) -> i32 { self.n }\n\
}\n\
pub fn lubrica(x: i32) -> i32 { x + 1 }\n\
pub fn recoge(n: u32) -> u32 { n }\n\
fn oculta(x: i32) -> i32 { x + 10 }\n\
pub mod adentro;\n";

const SEGUNDO: &str = "pub struct Polea { pub n: i32 }\n\
impl Polea {\n    \
pub fn forja() -> Polea { Polea { n: 0 } }\n    \
pub fn vuelve(&self) -> i32 { self.n }\n\
}\n\
pub fn lubrica(x: i32) -> i32 { x + 2 }\n\
pub fn recoge(n: u32) -> u32 { n + 1 }\n\
pub fn oculta(x: i32) -> i32 { x + 20 }\n\
pub fn hay_color() -> i32 { 2 }\n";

const CASO_TRES: &str = "pub fn caso() -> i32 {\n    \
let r: &Polea = &Polea::forja();\n    \
lubrica(3) + r.vuelve()\n\
}\n";

fn proyecto19fw(name: &str) -> Dir {
    let d = fixture(name);
    let explicita_txt = format!("use crate::marco::{{lubrica, Polea}};\n\n{CASO_TRES}");
    let globo_txt = format!("use crate::marco::*;\n\n{CASO_TRES}");
    let encabezado_txt = format!("use crate::encabezado::*;\n\n{CASO_TRES}");
    let transitivo_txt = format!("use crate::encabezado_globo::*;\n\n{CASO_TRES}");
    let files: Vec<(&str, &str)> = vec![
        (
            "Cargo.toml",
            "[package]\nname = \"taller19fw\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        ),
        (
            "src/lib.rs",
            "pub mod marco;\npub mod segundo;\npub mod encabezado;\n\
             pub mod encabezado_alias;\npub mod encabezado_globo;\npub mod maquina;\n\
             pub mod explicita;\npub mod globo;\npub mod via_encabezado;\n\
             pub mod usa_alias;\npub mod usa_globo_transitivo;\npub mod usa_privado;\n\
             pub mod tapa_declarado;\npub mod tapa_importado;\npub mod tapa_local;\n\
             pub mod doble_globo;\npub mod con_tests;\npub mod usa_metodo_globo;\n\
             pub mod usa_externo;\npub mod marcas;\npub mod usa_enum;\n\
             pub mod ciclo_a;\npub mod ciclo_b;\npub mod ciclo_c;\n",
        ),
        ("src/marco.rs", MARCO),
        (
            "src/marco/adentro.rs",
            "use super::*;\n\npub fn caso() -> i32 { oculta(1) }\n",
        ),
        ("src/segundo/mod.rs", SEGUNDO),
        (
            "src/encabezado.rs",
            "pub use crate::marco::{Polea, lubrica};\n",
        ),
        (
            "src/encabezado_alias.rs",
            "pub use crate::marco::Polea as Disco;\n\
             pub use crate::marco::lubrica as engrasa;\n",
        ),
        ("src/encabezado_globo.rs", "pub use crate::marco::*;\n"),
        (
            "src/maquina/mod.rs",
            "use crate::marco::{lubrica, Polea};\n\npub mod hijo;\n\n\
             pub fn guarda() -> i32 { lubrica(1) }\n",
        ),
        (
            "src/maquina/hijo.rs",
            "use super::*;\n\npub fn por_super() -> i32 {\n    \
             let r: &Polea = &Polea::forja();\n    lubrica(3) + r.vuelve()\n}\n",
        ),
        ("src/explicita.rs", explicita_txt.as_str()),
        ("src/globo.rs", globo_txt.as_str()),
        ("src/via_encabezado.rs", encabezado_txt.as_str()),
        (
            "src/usa_alias.rs",
            "use crate::encabezado_alias::*;\n\npub fn caso() -> i32 {\n    \
             let r: &Disco = &Disco::forja();\n    engrasa(3) + r.vuelve()\n}\n",
        ),
        ("src/usa_globo_transitivo.rs", transitivo_txt.as_str()),
        (
            "src/usa_privado.rs",
            "use crate::marco::*;\n\npub fn caso() -> i32 { oculta(1) }\n",
        ),
        (
            "src/tapa_declarado.rs",
            "use crate::marco::*;\n\npub fn lubrica(x: i32) -> i32 { x + 100 }\n\n\
             pub fn caso() -> i32 { lubrica(1) }\n",
        ),
        (
            "src/tapa_importado.rs",
            "use crate::segundo::lubrica;\nuse crate::marco::*;\n\n\
             pub fn caso() -> i32 { lubrica(1) }\n",
        ),
        (
            "src/tapa_local.rs",
            "use crate::marco::*;\n\n\
             pub fn caso(lubrica: fn(i32) -> i32) -> i32 { lubrica(1) }\n",
        ),
        (
            "src/doble_globo.rs",
            "use crate::marco::*;\nuse crate::segundo::*;\n\n\
             pub fn caso() -> i32 { lubrica(1) }\n",
        ),
        (
            "src/con_tests.rs",
            "use crate::marco::lubrica;\n\npub fn usa() -> i32 { (0..3).recoge() as i32 }\n\n\
             #[cfg(test)]\nmod tests {\n    use super::*;\n\n    \
             #[test]\n    fn adentro() -> i32 { lubrica(1) }\n}\n",
        ),
        (
            "src/usa_metodo_globo.rs",
            "use crate::marco::*;\n\npub fn usa() -> u32 { (0..3).recoge() }\n",
        ),
        (
            "src/usa_externo.rs",
            "use rayon::prelude::*;\n\npub fn caso() -> i32 { lubrica(1) }\n",
        ),
        (
            "src/marcas.rs",
            "pub enum Color { Rojo, Azul }\n\npub fn hay_color() -> i32 { 1 }\n",
        ),
        (
            "src/usa_enum.rs",
            "use crate::marcas::Color::*;\n\npub fn caso() -> i32 { hay_color() }\n",
        ),
        (
            "src/ciclo_a.rs",
            "use crate::ciclo_b::*;\n\npub fn fa() -> i32 { fb() }\n",
        ),
        (
            "src/ciclo_b.rs",
            "use crate::ciclo_a::*;\n\npub fn fb() -> i32 { fa() }\n",
        ),
        ("src/ciclo_c.rs", "pub fn fb() -> i32 { 0 }\n"),
    ];
    for (p, t) in files {
        write(&d.0, p, t);
    }
    let (code, out, err) = run(&d.0, &["--init"]);
    assert_eq!(code, 0, "--init: {out} {err}");
    d
}

/// La llamada `nombre` del `--calls` de `spec`, o `None` si el sitio
/// no lleva llamada.
fn llamada(dir: &Path, spec: &str, nombre: &str) -> Option<Value> {
    let v = json(dir, &["--calls", spec]);
    v["calls"]
        .as_array()
        .expect("calls")
        .iter()
        .find(|c| c["name"] == nombre)
        .cloned()
}

/// Las tres columnas firmes con un único destino bajo `destino`.
fn tres_firmes(dir: &Path, spec: &str, libre: &str, destino: &str) {
    for nombre in [libre, "forja", "vuelve"] {
        let c = llamada(dir, spec, nombre)
            .unwrap_or_else(|| panic!("sin llamada {nombre} en {spec}"));
        assert_eq!(c["strong"], true, "{spec} {nombre}: {c}");
        assert_eq!(c["target_count"], 1, "{spec} {nombre}: {c}");
        let target = c["targets"][0].as_str().expect("target");
        assert!(
            target.starts_with(destino),
            "{spec} {nombre} -> {target}, se esperaba bajo {destino}"
        );
    }
}

#[test]
fn la_tabla_globo_encabezado_y_super_quedan_como_lo_escrito() {
    let p = proyecto19fw("tabla");
    tres_firmes(&p.0, "src/explicita.rs:caso", "lubrica", "src/marco.rs");
    tres_firmes(&p.0, "src/globo.rs:caso", "lubrica", "src/marco.rs");
    tres_firmes(&p.0, "src/via_encabezado.rs:caso", "lubrica", "src/marco.rs");
    tres_firmes(
        &p.0,
        "src/maquina/hijo.rs:por_super",
        "lubrica",
        "src/marco.rs",
    );
}

#[test]
fn un_alias_y_un_globo_transitivo_se_resuelven_por_el_comodin() {
    let p = proyecto19fw("alias");
    tres_firmes(&p.0, "src/usa_globo_transitivo.rs:caso", "lubrica", "src/marco.rs");
    for nombre in ["engrasa", "forja", "vuelve"] {
        let c = llamada(&p.0, "src/usa_alias.rs:caso", nombre)
            .unwrap_or_else(|| panic!("sin llamada {nombre}"));
        assert_eq!(c["strong"], true, "alias {nombre}: {c}");
        assert_eq!(c["target_count"], 1, "alias {nombre}: {c}");
        let target = c["targets"][0].as_str().expect("target");
        assert!(target.starts_with("src/marco.rs"), "alias {nombre} -> {target}");
    }
}

#[test]
fn lo_privado_no_entra_desde_fuera_y_si_desde_dentro() {
    let p = proyecto19fw("privado");
    let c = llamada(&p.0, "src/usa_privado.rs:caso", "oculta").expect("oculta");
    assert_eq!(c["strong"], false, "privado desde fuera: {c}");
    assert_eq!(c["target_count"], 2, "privado desde fuera: {c}");
    let adentro = llamada(&p.0, "src/marco/adentro.rs:caso", "oculta").expect("oculta");
    assert_eq!(adentro["strong"], true, "privado desde dentro: {adentro}");
    assert_eq!(adentro["target_count"], 1, "privado desde dentro: {adentro}");
    assert!(
        adentro["targets"][0]
            .as_str()
            .expect("target")
            .starts_with("src/marco.rs"),
        "desde dentro: {adentro}"
    );
}

#[test]
fn lo_escrito_y_el_local_tapan_al_comodin() {
    let p = proyecto19fw("tapados");
    let declarado = llamada(&p.0, "src/tapa_declarado.rs:caso", "lubrica").expect("lubrica");
    assert_eq!(declarado["strong"], true, "declarado: {declarado}");
    assert!(
        declarado["targets"][0]
            .as_str()
            .expect("target")
            .starts_with("src/tapa_declarado.rs"),
        "declarado: {declarado}"
    );
    let importado = llamada(&p.0, "src/tapa_importado.rs:caso", "lubrica").expect("lubrica");
    assert_eq!(importado["strong"], true, "importado: {importado}");
    assert!(
        importado["targets"][0]
            .as_str()
            .expect("target")
            .starts_with("src/segundo/mod.rs"),
        "importado: {importado}"
    );
    if let Some(local) = llamada(&p.0, "src/tapa_local.rs:caso", "lubrica") {
        let targets = local["targets"].as_array().expect("targets");
        assert!(
            targets
                .iter()
                .all(|t| !t.as_str().unwrap_or_default().starts_with("src/marco.rs")),
            "el local tapa al comodín: {local}"
        );
    }
}

#[test]
fn dos_comodines_con_distinto_destino_quedan_dudosos() {
    let p = proyecto19fw("doble");
    let c = llamada(&p.0, "src/doble_globo.rs:caso", "lubrica").expect("lubrica");
    assert_eq!(c["strong"], false, "{c}");
    assert!(
        c["target_count"].as_u64().expect("count") >= 2,
        "dos destinos en duda: {c}"
    );
}

#[test]
fn el_comodin_de_mod_tests_vale_solo_ahi() {
    let p = proyecto19fw("tests");
    let adentro = llamada(&p.0, "src/con_tests.rs:adentro", "lubrica").expect("lubrica");
    assert_eq!(adentro["strong"], true, "adentro: {adentro}");
    assert_eq!(adentro["target_count"], 1, "adentro: {adentro}");
    if let Some(c) = llamada(&p.0, "src/con_tests.rs:usa", "recoge") {
        assert_eq!(c["strong"], false, "fuera no cambia: {c}");
    }
    let firm_users = common::firm_users(&p.0, "src/marco.rs");
    assert!(
        firm_users.iter().any(|u| u == "src/con_tests.rs"),
        "adentro sí usa a marco: {firm_users:?}"
    );
}

#[test]
fn el_nombre_de_un_metodo_no_entra_por_comodin() {
    let p = proyecto19fw("metodo");
    if let Some(c) = llamada(&p.0, "src/usa_metodo_globo.rs:usa", "recoge") {
        assert_eq!(c["strong"], false, "x.recoge() no es la fn del proyecto: {c}");
    }
}

#[test]
fn un_comodin_externo_no_trae_nada_y_un_enum_tampoco() {
    let p = proyecto19fw("externo");
    let c = llamada(&p.0, "src/usa_externo.rs:caso", "lubrica").expect("lubrica");
    assert_eq!(c["strong"], false, "externo: {c}");
    assert!(
        c["target_count"].as_u64().expect("count") >= 2,
        "externo no decide: {c}"
    );
    let e = llamada(&p.0, "src/usa_enum.rs:caso", "hay_color").expect("hay_color");
    assert_eq!(e["strong"], false, "enum: {e}");
    assert_eq!(e["target_count"], 2, "enum: {e}");
}

#[test]
fn el_ciclo_de_comodines_termina_y_resuelve() {
    let p = proyecto19fw("ciclo");
    let fa = llamada(&p.0, "src/ciclo_a.rs:fa", "fb").expect("fb");
    assert_eq!(fa["strong"], true, "{fa}");
    assert_eq!(fa["target_count"], 1, "{fa}");
    assert!(
        fa["targets"][0]
            .as_str()
            .expect("target")
            .starts_with("src/ciclo_b.rs"),
        "{fa}"
    );
    let fb = llamada(&p.0, "src/ciclo_b.rs:fb", "fa").expect("fa");
    assert_eq!(fb["strong"], true, "{fb}");
    assert_eq!(fb["target_count"], 1, "{fb}");
}

#[test]
fn un_comodin_a_otro_paquete_del_workspace_resuelve() {
    let d = fixture("workspace");
    let uso_txt = format!("use dador::piezas::*;\n\n{CASO_TRES}");
    let files: Vec<(&str, &str)> = vec![
        ("Cargo.toml", "[workspace]\nmembers = [\"crates/dador\", \"crates/tomador\"]\n"),
        (
            "crates/dador/Cargo.toml",
            "[package]\nname = \"dador\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        ),
        ("crates/dador/src/lib.rs", "pub mod piezas;\n"),
        (
            "crates/dador/src/piezas.rs",
            "pub struct Polea { pub n: i32 }\n\
             impl Polea {\n    pub fn forja() -> Polea { Polea { n: 0 } }\n    \
             pub fn vuelve(&self) -> i32 { self.n }\n}\n\
             pub fn lubrica(x: i32) -> i32 { x + 1 }\n",
        ),
        (
            "crates/tomador/Cargo.toml",
            "[package]\nname = \"tomador\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\ndador = { path = \"../dador\" }\n",
        ),
        (
            "crates/tomador/src/lib.rs",
            "pub mod propio;\npub mod uso;\n",
        ),
        (
            "crates/tomador/src/propio.rs",
            "pub struct Polea { pub n: i32 }\n\
             impl Polea {\n    pub fn forja() -> Polea { Polea { n: 0 } }\n    \
             pub fn vuelve(&self) -> i32 { self.n }\n}\n\
             pub fn lubrica(x: i32) -> i32 { x + 2 }\n",
        ),
        ("crates/tomador/src/uso.rs", uso_txt.as_str()),
    ];
    for (p, t) in files {
        write(&d.0, p, t);
    }
    let (code, out, err) = run(&d.0, &["--init"]);
    assert_eq!(code, 0, "--init: {out} {err}");
    tres_firmes(
        &d.0,
        "crates/tomador/src/uso.rs:caso",
        "lubrica",
        "crates/dador/src/piezas.rs",
    );
}
