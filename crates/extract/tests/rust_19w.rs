//! T-RUST-19W (lado extractor): una `const` usada en una expresión
//! cuenta como uso y su símbolo no sale DEAD.
//!
//! Candados de extracción (deterministas, sin red):
//! 1. `const` en un rango (`0..LIM`) ⇒ sitio.
//! 2. `const` en una comparación (`x < UMBRAL`) ⇒ sitio.
//! 3. `const` como argumento (`toma(LIM)`) y como índice (`v[LIM]`) ⇒ sitio.
//! 4. `const` vía ruta calificada (`cfg::MODO`, `Self::TOP`) ⇒ sitio que
//!    resuelve al mismo archivo.
//! 5. `const` sin ningún uso ⇒ ningún sitio (sigue DEAD).
//!
//! Nombres inventados (tema taller); cada candado cae por aserción.

use mcview_extract::extract_rust_for_path;

fn sites_named<'a>(
    facts: &'a mcview_facts::FileFacts,
    name: &str,
) -> Vec<&'a mcview_facts::RefSite> {
    facts.ref_sites.iter().filter(|r| r.name == name).collect()
}

const REL: &str = "crates/taller/src/pieza.rs";

const TALLER: &str = r#"pub const LIM: usize = 4;
pub const UMBRAL: f64 = 0.5;

pub mod cfg {
    pub const MODO: u8 = 1;
}

pub struct Pieza;

impl Pieza {
    pub const TOPE: usize = 8;

    pub fn arma(&self) -> usize {
        let v = vec![10, 20, 30, 40, 50];
        let por_indice = v[LIM];
        let por_argumento = toma(LIM);
        let calificada = cfg::MODO as usize + Self::TOPE;
        let chica = 0.1;
        let por_comparacion = if chica < UMBRAL { 1 } else { 2 };
        let mut n = 0;
        for _ in 0..LIM {
            n += 1;
        }
        por_indice + por_argumento + calificada + por_comparacion + n
    }
}

pub fn toma(x: usize) -> usize {
    x
}

pub const SOLA: u8 = 9;
"#;

fn hechos() -> mcview_facts::FileFacts {
    extract_rust_for_path(REL, TALLER).expect("taller parsea")
}

#[test]
fn la_constante_en_rango_es_sitio() {
    let f = hechos();
    let sitios = sites_named(&f, "LIM");
    assert!(
        sitios.iter().any(|s| s.line == 21),
        "`0..LIM` cuenta como uso: {sitios:?}"
    );
}

#[test]
fn la_constante_en_comparacion_es_sitio() {
    let f = hechos();
    let sitios = sites_named(&f, "UMBRAL");
    assert!(
        sitios.iter().any(|s| s.line == 19),
        "`chica < UMBRAL` cuenta como uso: {sitios:?}"
    );
}

#[test]
fn la_constante_como_argumento_e_indice_es_sitio() {
    let f = hechos();
    let sitios = sites_named(&f, "LIM");
    assert!(
        sitios.iter().any(|s| s.line == 15),
        "`v[LIM]` cuenta como uso: {sitios:?}"
    );
    assert!(
        sitios.iter().any(|s| s.line == 16),
        "`toma(LIM)` cuenta como uso: {sitios:?}"
    );
}

#[test]
fn la_constante_por_ruta_calificada_resuelve() {
    let f = hechos();
    let modo = sites_named(&f, "MODO");
    assert!(
        modo.iter().any(|s| !s.path.is_empty()),
        "`cfg::MODO` resuelve al mismo archivo: {modo:?}"
    );
    let f = hechos();
    let tope = sites_named(&f, "TOPE");
    assert!(
        tope.iter().any(|s| !s.path.is_empty()),
        "`Self::TOPE` resuelve al mismo archivo: {tope:?}"
    );
}

#[test]
fn la_constante_sin_uso_no_deja_sitios() {
    let f = hechos();
    let sitios = sites_named(&f, "SOLA");
    assert!(
        sitios.is_empty(),
        "sin uso no hay sitio (sigue DEAD): {sitios:?}"
    );
}
