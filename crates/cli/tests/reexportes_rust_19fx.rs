//! T-RUST-19FX: el tipo de `x` en `x.m()` se resuelve aunque llegue
//! por un reexporte, un módulo de comodín o el paquete de la raíz.
//! Filas 0 a 7 de la tabla del ticket, por `Tipo::fabrica()`,
//! `r.sostiene()` con `let` y con parámetro, y un caso contrario por
//! regla: visibilidad, lo escrito gana, dos destinos, el mismo
//! destino, un ciclo y lo externo. Nombres inventados.

mod common;
use common::*;
use serde_json::Value;
use std::path::Path;

const TIPO_A: &str = "pub struct Troquel;\n\
impl Troquel {\n    \
pub fn fabrica() -> Result<Self, String> { Ok(Self) }\n    \
pub fn sostiene(&self) -> i32 { 1 }\n\
}\n";

const TIPO_B: &str = "pub struct Gavia;\n\
impl Gavia {\n    \
pub fn fabrica() -> Result<Self, String> { Ok(Self) }\n    \
pub fn sostiene(&self) -> i32 { 2 }\n\
}\n";

const TIPO_C: &str = "pub struct Paleta;\n\
impl Paleta {\n    \
pub fn fabrica() -> Result<Self, String> { Ok(Self) }\n    \
pub fn sostiene(&self) -> i32 { 3 }\n\
}\n";

fn caso_let(tipo: &str) -> String {
    format!(
        "pub fn caso() -> i32 {{\n    \
         let r = {tipo}::fabrica().unwrap();\n    \
         r.sostiene()\n\
         }}\n\
         pub fn param(r: &{tipo}) -> i32 {{ r.sostiene() }}\n"
    )
}

fn proyecto19fx(name: &str) -> Dir {
    let d = fixture(name);
    let ajeno = format!(
        "{}\n{}{}{}",
        TIPO_A.replace(" 1 }", " 10 }"),
        TIPO_B.replace(" 2 }", " 20 }"),
        TIPO_C.replace(" 3 }", " 30 }"),
        ""
    );
    let files: Vec<(&str, String)> = vec![
        (
            "Cargo.toml".into(),
            "[workspace]\nmembers = [\"enlace19\", \"vuelo19\", \"tercero19\"]\nresolver = \"2\"\n".into(),
        ),
        (
            "enlace19/Cargo.toml".into(),
            "[package]\nname = \"enlace19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n".into(),
        ),
        ("enlace19/src/lib.rs".into(), TIPO_A.into()),
        (
            "vuelo19/Cargo.toml".into(),
            "[package]\nname = \"vuelo19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nenlace19 = { path = \"../enlace19\" }\n"
                .into(),
        ),
        (
            "tercero19/Cargo.toml".into(),
            "[package]\nname = \"tercero19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nvuelo19 = { path = \"../vuelo19\" }\n"
                .into(),
        ),
        (
            "vuelo19/src/lib.rs".into(),
            "pub use enlace19;\npub mod util19;\nmod hondo19;\n\
             pub use hondo19::piezas19::Paleta;\npub mod ajeno19;\npub mod secreto19;\n\
             pub mod fachada19;\npub mod cicloa19;\npub mod ciclob19;\npub use cable19;\n\
             pub mod control0_19;\npub mod via_crate19;\npub mod via_util19;\n\
             pub mod via_globo19;\npub mod via_secreto19;\npub mod via_fachada19;\n\
             pub mod via_doble19;\npub mod via_ciclo19;\npub mod via_externo19;\n\
             pub mod tapa_globo19;\n"
                .into(),
        ),
        ("vuelo19/src/util19.rs".into(), TIPO_B.into()),
        ("vuelo19/src/hondo19/mod.rs".into(), "pub mod piezas19;\n".into()),
        ("vuelo19/src/hondo19/piezas19.rs".into(), TIPO_C.into()),
        ("vuelo19/src/ajeno19.rs".into(), ajeno),
        (
            "vuelo19/src/secreto19.rs".into(),
            "use enlace19::Troquel;\n\npub fn marca19() -> i32 { 0 }\n".into(),
        ),
        (
            "vuelo19/src/fachada19.rs".into(),
            "#[cfg(feature = \"uno19\")]\npub use enlace19::Troquel;\n\
             #[cfg(not(feature = \"uno19\"))]\npub use crate::ajeno19::Troquel;\n\
             #[cfg(feature = \"dos19\")]\npub use crate::util19::Gavia;\n\
             #[cfg(not(feature = \"dos19\"))]\npub use vuelo19::util19::Gavia;\n"
                .into(),
        ),
        (
            "vuelo19/src/cicloa19.rs".into(),
            "pub use crate::ciclob19::Troquel;\n".into(),
        ),
        (
            "vuelo19/src/ciclob19.rs".into(),
            "pub use crate::cicloa19::Troquel;\n".into(),
        ),
        // Fila 0 (control): nada importado, el crate por su nombre.
        ("vuelo19/src/control0_19.rs".into(), caso_let("enlace19::Troquel")),
        // Fila 1: `use crate::enlace19` (el crate reexportado por la raíz).
        (
            "vuelo19/src/via_crate19.rs".into(),
            format!("use crate::enlace19;\n{}", caso_let("enlace19::Troquel")),
        ),
        // Fila 5 (control): `use crate::util19`, módulo propio.
        (
            "vuelo19/src/via_util19.rs".into(),
            format!("use crate::util19;\n{}", caso_let("util19::Gavia")),
        ),
        // Fila 6: `use super::*` trae también el módulo `util19`.
        (
            "vuelo19/src/via_globo19.rs".into(),
            format!("use super::*;\n{}", caso_let("util19::Gavia")),
        ),
        // Visibilidad dentro del paquete: el `use` pelado de `secreto19`.
        (
            "vuelo19/src/via_secreto19.rs".into(),
            format!("use crate::secreto19;\n{}", caso_let("secreto19::Troquel")),
        ),
        // Dos `pub use` bajo `cfg` que llegan al mismo tipo: firme.
        (
            "vuelo19/src/via_fachada19.rs".into(),
            format!("use crate::fachada19;\n{}", caso_let("fachada19::Gavia")),
        ),
        // Dos `pub use` bajo `cfg` a tipos distintos: dudoso.
        (
            "vuelo19/src/via_doble19.rs".into(),
            format!("use crate::fachada19;\n{}", caso_let("fachada19::Troquel")),
        ),
        // Ciclo de reexportes: termina y no afirma.
        (
            "vuelo19/src/via_ciclo19.rs".into(),
            format!("use crate::cicloa19;\n{}", caso_let("cicloa19::Troquel")),
        ),
        // Lo externo sigue externo: `cable19` no es del proyecto.
        (
            "vuelo19/src/via_externo19.rs".into(),
            caso_let("cable19::Paleta"),
        ),
        // Lo escrito gana: el `mod util19` propio tapa al del comodín.
        (
            "vuelo19/src/tapa_globo19.rs".into(),
            format!(
                "use super::*;\n\npub mod util19 {{\n    \
                 pub struct Gavia;\n    \
                 impl Gavia {{\n        \
                 pub fn fabrica() -> Result<Self, String> {{ Ok(Self) }}\n        \
                 pub fn sostiene(&self) -> i32 {{ 5 }}\n    \
                 }}\n\
                 }}\n\n{}",
                caso_let("util19::Gavia")
            ),
        ),
        // Fila 2: `use vuelo19::enlace19` desde las pruebas.
        (
            "vuelo19/tests/via_vuelo19.rs".into(),
            format!("use vuelo19::enlace19;\n{}", caso_let("enlace19::Troquel")),
        ),
        // Fila 3: el tipo reexportado por la raíz, por nombre pelado.
        (
            "vuelo19/tests/via_reexport19.rs".into(),
            format!("use vuelo19::Paleta;\n{}", caso_let("Paleta")),
        ),
        (
            "vuelo19/src/bin/reexport19.rs".into(),
            format!("use vuelo19::Paleta;\n{}\nfn main() {{}}\n", caso_let("Paleta")),
        ),
        // Fila 4: nada importado, la ruta del paquete reexportador.
        ("vuelo19/tests/directo19.rs".into(), caso_let("vuelo19::Paleta")),
        // Visibilidad fuera del paquete: el mismo `use` pelado de
        // `secreto19` no vale desde otro crate.
        (
            "tercero19/tests/privado19.rs".into(),
            caso_let("vuelo19::secreto19::Troquel"),
        ),
        (
            "tercero19/src/lib.rs".into(),
            "pub fn marca19() -> i32 { 0 }\n".into(),
        ),
    ];
    for (p, t) in files {
        write(&d.0, &p, &t);
    }
    let (code, out, err) = run(&d.0, &["--init"]);
    assert_eq!(code, 0, "--init: {out} {err}");
    d
}

fn raiz19fx(name: &str, paquete: &str, biblioteca: Option<&str>, tipo: &str) -> Dir {
    let d = fixture(name);
    let lib_extra = biblioteca.map(|b| format!("\n[lib]\nname = \"{b}\"\n")).unwrap_or_default();
    let por_defecto = paquete.replace('-', "_");
    let escrito = biblioteca.unwrap_or(&por_defecto);
    let decl = format!(
        "pub struct {tipo};\n\
         impl {tipo} {{\n    \
         pub fn fabrica() -> Result<Self, String> {{ Ok(Self) }}\n    \
         pub fn sostiene(&self) -> i32 {{ 7 }}\n\
         }}\n"
    );
    let files: Vec<(&str, String)> = vec![
        (
            "Cargo.toml".into(),
            format!(
                "[package]\nname = \"{paquete}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{lib_extra}"
            ),
        ),
        (
            "src/lib.rs".into(),
            format!(
                "mod nucleo19;\npub use nucleo19::estado19::{tipo};\n\
                 pub struct Martillo19;\n\
                 impl Martillo19 {{\n    \
                 pub fn sostiene(&self) -> i32 {{ 99 }}\n\
                 }}\n"
            ),
        ),
        (
            "src/nucleo19/mod.rs".into(),
            "pub mod estado19;\n".into(),
        ),
        ("src/nucleo19/estado19.rs".into(), decl),
        // Fila 7: el nombre del paquete raíz, desde cada orilla.
        (
            "examples/caso19.rs".into(),
            format!("use {escrito}::{tipo};\n{}\nfn main() {{}}\n", caso_let(tipo)),
        ),
        (
            "tests/caso19.rs".into(),
            format!("use {escrito}::{tipo};\n{}", caso_let(tipo)),
        ),
        (
            "src/bin/caso19.rs".into(),
            format!("use {escrito}::{tipo};\n{}\nfn main() {{}}\n", caso_let(tipo)),
        ),
    ];
    for (p, t) in files {
        write(&d.0, &p, &t);
    }
    let (code, out, err) = run(&d.0, &["--init"]);
    assert_eq!(code, 0, "--init: {out} {err}");
    d
}

/// La llamada `nombre` del `--calls` de `spec`.
fn llamada19fx(dir: &Path, spec: &str, nombre: &str) -> Value {
    let v = json(dir, &["--calls", spec]);
    v["calls"]
        .as_array()
        .expect("calls")
        .iter()
        .find(|c| c["name"] == nombre)
        .unwrap_or_else(|| panic!("sin llamada {nombre} en {spec}: {v}"))
        .clone()
}

/// Firme, un solo destino, bajo `destino`.
fn firme19fx(dir: &Path, spec: &str, nombre: &str, destino: &str) {
    let c = llamada19fx(dir, spec, nombre);
    assert_eq!(c["strong"], true, "{spec} {nombre}: {c}");
    assert_eq!(c["target_count"], 1, "{spec} {nombre}: {c}");
    let target = c["targets"][0].as_str().expect("target");
    assert!(
        target.starts_with(destino),
        "{spec} {nombre} -> {target}, se esperaba bajo {destino}"
    );
}

/// Las tres columnas firmes: `Tipo::fabrica()`, `r.sostiene()` con
/// `let` (en `caso`) y con parámetro (en `param`).
fn tres_firmes19fx(dir: &Path, archivo: &str, destino: &str) {
    let caso = format!("{archivo}:caso");
    firme19fx(dir, &caso, "fabrica", destino);
    firme19fx(dir, &caso, "sostiene", destino);
    firme19fx(dir, &format!("{archivo}:param"), "sostiene", destino);
}

fn dudoso19fx(dir: &Path, spec: &str, nombre: &str) {
    let c = llamada19fx(dir, spec, nombre);
    assert_eq!(c["strong"], false, "{spec} {nombre}: {c}");
}

#[test]
fn las_filas_de_reexporte_y_comodin_quedan_firmes() {
    let p = proyecto19fx("filas19fx");
    // 0: control, el crate por su nombre sin importar nada.
    tres_firmes19fx(&p.0, "vuelo19/src/control0_19.rs", "enlace19/src/lib.rs");
    // 1: `use crate::enlace19`, el crate reexportado por la raíz.
    tres_firmes19fx(&p.0, "vuelo19/src/via_crate19.rs", "enlace19/src/lib.rs");
    // 2: `use vuelo19::enlace19` desde las pruebas de otro paquete.
    tres_firmes19fx(&p.0, "vuelo19/tests/via_vuelo19.rs", "enlace19/src/lib.rs");
    // 3: el tipo reexportado por la raíz, en pruebas y en un binario.
    tres_firmes19fx(
        &p.0,
        "vuelo19/tests/via_reexport19.rs",
        "vuelo19/src/hondo19/piezas19.rs",
    );
    tres_firmes19fx(
        &p.0,
        "vuelo19/src/bin/reexport19.rs",
        "vuelo19/src/hondo19/piezas19.rs",
    );
    // 4: nada importado, la ruta del paquete reexportador.
    tres_firmes19fx(
        &p.0,
        "vuelo19/tests/directo19.rs",
        "vuelo19/src/hondo19/piezas19.rs",
    );
    // 5: control, `use crate::util19`, módulo propio.
    tres_firmes19fx(&p.0, "vuelo19/src/via_util19.rs", "vuelo19/src/util19.rs");
    // 6: `use super::*` trae también el módulo `util19`.
    tres_firmes19fx(&p.0, "vuelo19/src/via_globo19.rs", "vuelo19/src/util19.rs");
}

#[test]
fn los_casos_contrarios_quedan_como_hoy() {
    let p = proyecto19fx("contra19fx");
    // Visibilidad: el `use` pelado vale dentro de su paquete…
    tres_firmes19fx(&p.0, "vuelo19/src/via_secreto19.rs", "enlace19/src/lib.rs");
    // …y no desde otro crate.
    dudoso19fx(&p.0, "tercero19/tests/privado19.rs:caso", "fabrica");
    dudoso19fx(&p.0, "tercero19/tests/privado19.rs:caso", "sostiene");
    dudoso19fx(&p.0, "tercero19/tests/privado19.rs:param", "sostiene");
    // Lo escrito gana: el `mod util19` propio tapa al del comodín.
    tres_firmes19fx(&p.0, "vuelo19/src/tapa_globo19.rs", "vuelo19/src/tapa_globo19.rs");
    // Dos destinos distintos bajo `cfg` opuestos: dudoso.
    dudoso19fx(&p.0, "vuelo19/src/via_doble19.rs:caso", "fabrica");
    dudoso19fx(&p.0, "vuelo19/src/via_doble19.rs:caso", "sostiene");
    dudoso19fx(&p.0, "vuelo19/src/via_doble19.rs:param", "sostiene");
    // Dos caminos al mismo tipo: firme.
    tres_firmes19fx(&p.0, "vuelo19/src/via_fachada19.rs", "vuelo19/src/util19.rs");
    // El ciclo de reexportes termina sin afirmar.
    dudoso19fx(&p.0, "vuelo19/src/via_ciclo19.rs:caso", "fabrica");
    dudoso19fx(&p.0, "vuelo19/src/via_ciclo19.rs:caso", "sostiene");
    dudoso19fx(&p.0, "vuelo19/src/via_ciclo19.rs:param", "sostiene");
    // Lo externo sigue externo: no apunta al homónimo propio.
    dudoso19fx(&p.0, "vuelo19/src/via_externo19.rs:caso", "fabrica");
    dudoso19fx(&p.0, "vuelo19/src/via_externo19.rs:caso", "sostiene");
    dudoso19fx(&p.0, "vuelo19/src/via_externo19.rs:param", "sostiene");
}

#[test]
fn el_paquete_raiz_queda_firme() {
    // Fila 7: nombre del paquete con `-`, sin workspace.
    let p = raiz19fx("raiz19fx-a", "raiz-19fx", None, "Freno19");
    for archivo in ["examples/caso19.rs", "tests/caso19.rs", "src/bin/caso19.rs"] {
        tres_firmes19fx(&p.0, archivo, "src/nucleo19/estado19.rs");
    }
    // El nombre de `[lib]` manda sobre el del paquete.
    let q = raiz19fx("raiz19fx-b", "base19", Some("corazon19"), "Aro19");
    for archivo in ["examples/caso19.rs", "tests/caso19.rs", "src/bin/caso19.rs"] {
        tres_firmes19fx(&q.0, archivo, "src/nucleo19/estado19.rs");
    }
}

/// Un módulo y una función con el mismo nombre no se tapan: la llamada
/// es de la función y el primer tramo de una ruta es del módulo.
#[test]
fn un_modulo_y_una_funcion_homonimos_no_se_tapan() {
    let d = fixture("homonimo19fx");
    for (p, t) in [
        ("Cargo.toml", "[package]\nname = \"tren19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n".to_string()),
        ("src/lib.rs", "mod telar19;\nmod otro19;\n".to_string()),
        (
            "src/telar19/mod.rs",
            "mod lanza19;\nmod usa19;\npub use self::lanza19::lanza19;\n".to_string(),
        ),
        (
            "src/telar19/lanza19.rs",
            format!("pub fn lanza19(o: u8) -> u8 {{ o }}\n{TIPO_A}"),
        ),
        (
            "src/telar19/usa19.rs",
            format!(
                "use super::*;\npub fn llama() -> u8 {{ lanza19(2) }}\n{}",
                caso_let("lanza19::Troquel")
            ),
        ),
        (
            "src/otro19.rs",
            format!("pub fn lanza19(o: u8) -> u8 {{ o + 1 }}\n{TIPO_A}"),
        ),
    ] {
        write(&d.0, p, &t);
    }
    let (code, out, err) = run(&d.0, &["--init"]);
    assert_eq!(code, 0, "--init: {out} {err}");
    firme19fx(&d.0, "src/telar19/usa19.rs:llama", "lanza19", "src/telar19/lanza19.rs");
    tres_firmes19fx(&d.0, "src/telar19/usa19.rs", "src/telar19/lanza19.rs");
}

/// `x.m::<T>()` es una llamada por receptor, igual que `x.m()`: un
/// comodín cercano no la vuelve firme, y un receptor con tipo conocido sí.
#[test]
fn los_argumentos_de_tipo_no_cambian_la_llamada_a_un_metodo() {
    let d = fixture("tipoarg19fx");
    for (p, t) in [
        ("Cargo.toml", "[package]\nname = \"tren19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
        ("src/lib.rs", "pub mod rueda19;\npub mod freno19;\nmod usa19;\n"),
        (
            "src/rueda19.rs",
            "pub trait Rueda19: Sized { fn junta19<S>(self) -> i32 { 1 } }\n",
        ),
        (
            "src/freno19.rs",
            "pub struct Freno19;\nimpl Freno19 { pub fn aprieta19<S>(&self) -> i32 { 1 } }\n\
             pub struct Mordaza19;\nimpl Mordaza19 { pub fn aprieta19<S>(&self) -> i32 { 2 } }\n",
        ),
        (
            "src/usa19.rs",
            "use crate::rueda19::*;\nuse crate::freno19::Freno19;\n\
             pub fn ajeno() -> i32 { vec![1].iter().junta19::<i32>() }\n\
             pub fn propio(f: &Freno19) -> i32 { f.aprieta19::<i32>() }\n",
        ),
    ] {
        write(&d.0, p, t);
    }
    let (code, out, err) = run(&d.0, &["--init"]);
    assert_eq!(code, 0, "--init: {out} {err}");
    dudoso19fx(&d.0, "src/usa19.rs:ajeno", "junta19");
    firme19fx(&d.0, "src/usa19.rs:propio", "aprieta19", "src/freno19.rs:2");
}
