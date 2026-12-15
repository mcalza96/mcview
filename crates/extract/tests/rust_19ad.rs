//! T-RUST-19AD (lado extractor): rutas peladas en posición de valor
//! dentro de los argumentos de atributos cuentan como uso, a cualquier
//! profundidad y en cualquier atributo (regla general del lenguaje, sin
//! listas por framework).
//!
//! Candados (rojos en main por aserción salvo 4-6, que fijan lo que ya
//! andaba y el antifalso-positivo):
//! (1) `#[arg(value_parser = parse_nivel_ad)]` pelado deja viva a la
//! función; un flag pelado (`#[arg(corto_ad)]`) no revive;
//! (2) `#[arg(add = CompletadorAd::nuevo(TipoAd::metodo_ad))]` deja vivos
//! al método, a su tipo y al completador;
//! (3) `#[command(help_heading = Self::ENCABEZADO_AD)]` deja viva a la
//! asociada; otra asociada no citada sigue DEAD;
//! (4) `#[serde(with = "ayuda_ad")]` (string) deja vivo al módulo;
//! (5) `#[serde(default = "enciende_ad")]` (string) deja viva a la función;
//! (6) señuelos: `doc`, string suelto, `cfg(feature = "..")` y flags de
//! `allow` no reviven aunque nombren al símbolo.
//!
//! Nombres sintéticos (`_ad`); nada de este archivo compila un crate real.

use mcview_extract::extract_rust;

fn sites_named<'a>(
    facts: &'a mcview_facts::FileFacts,
    name: &str,
) -> Vec<&'a mcview_facts::RefSite> {
    facts.ref_sites.iter().filter(|r| r.name == name).collect()
}

const FORMA_PARSER_PELADO: &str = r#"pub struct ArgsAd {
    #[arg(value_parser = parse_nivel_ad)]
    pub nivel: String,
    #[arg(corto_ad)]
    pub corto: bool,
}

fn parse_nivel_ad(s: &str) -> Result<String, String> {
    Ok(s.to_owned())
}

/// corto_ad en prosa: no es uso.
pub fn corto_ad() {}
"#;

const FORMA_ADD_ANIDADO: &str = r#"pub struct TipoAd {
    pub n: u32,
}

impl TipoAd {
    pub fn metodo_ad(&self) -> u32 {
        self.n
    }

    pub fn metodo_senuelo_ad(&self) -> u32 {
        0
    }
}

pub struct CompletadorAd;

impl CompletadorAd {
    pub fn nuevo(t: TipoAd) -> CompletadorAd {
        let _ = t.n;
        CompletadorAd
    }
}

pub struct ArgsAd {
    #[arg(add = CompletadorAd::nuevo(TipoAd::metodo_ad))]
    pub resto: Vec<String>,
}
"#;

const FORMA_SELF_HEADING: &str = r#"#[command(help_heading = Self::ENCABEZADO_AD)]
pub struct OrdenAd {
    pub verboso: bool,
}

impl OrdenAd {
    pub const ENCABEZADO_AD: &'static str = "ayuda";
    pub const OTRO_AD: &'static str = "otro";
}
"#;

const FORMA_SERDE_WITH: &str = r#"use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct FuenteAd {
    #[serde(with = "ayuda_ad")]
    pub campo: u32,
}

mod ayuda_ad {
    pub fn guarda(v: &u32) -> u32 {
        *v
    }
}

pub fn ayuda_senuelo_ad() {}
"#;

const FORMA_SERDE_DEFAULT: &str = r#"use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct CajaAd {
    #[serde(default = "enciende_ad")]
    pub visible: bool,
}

fn enciende_ad() -> bool {
    true
}

pub fn apaga_senuelo_ad() -> bool {
    false
}
"#;

const SENUEL0_GENERAL: &str = r#"/// senuelo_cfg_ad en prosa: no es uso.
#[doc = "senuelo_cfg_ad"]
#[cfg(feature = "senuelo_cfg_ad")]
#[allow(senuelo_lint_ad)]
pub fn senuelo_cfg_ad() {}

pub fn senuelo_lint_ad() {}

pub fn usa_nada() -> bool {
    let etiqueta = "senuelo_cfg_ad";
    let _ = etiqueta;
    true
}
"#;

#[test]
fn el_value_parser_pelado_deja_viva_a_la_funcion() {
    let facts = extract_rust(FORMA_PARSER_PELADO).expect("forma 1 parsea");
    let sitios = sites_named(&facts, "parse_nivel_ad");
    assert_eq!(
        sitios.len(),
        1,
        "el value_parser pelado la nombra una vez: {sitios:?}"
    );
    assert_eq!(
        sitios[0].path, "parse_nivel_ad",
        "la ruta resuelve en el mismo archivo: {sitios:?}"
    );
    let flag = sites_named(&facts, "corto_ad");
    assert!(
        flag.is_empty(),
        "un flag pelado sin `=` no cita: {flag:?}"
    );
}

#[test]
fn el_add_anidado_deja_vivos_metodo_tipo_y_completador() {
    let facts = extract_rust(FORMA_ADD_ANIDADO).expect("forma 2 parsea");
    let metodo = sites_named(&facts, "metodo_ad");
    assert_eq!(
        metodo.len(),
        1,
        "TipoAd::metodo_ad dentro de add emite un sitio: {metodo:?}"
    );
    assert_eq!(
        metodo[0].path, "TipoAd::metodo_ad",
        "la ruta Tipo::f queda resuelta: {metodo:?}"
    );
    let tipo = sites_named(&facts, "TipoAd");
    assert!(
        !tipo.is_empty() && tipo.iter().any(|s| !s.path.is_empty()),
        "el tipo citado por el calificador queda vivo: {tipo:?}"
    );
    let comp = sites_named(&facts, "CompletadorAd");
    assert!(
        !comp.is_empty() && comp.iter().any(|s| !s.path.is_empty()),
        "el completador de cabeza queda vivo: {comp:?}"
    );
    let senuelo = sites_named(&facts, "metodo_senuelo_ad");
    assert!(
        senuelo.is_empty(),
        "un método nunca citado sigue DEAD: {senuelo:?}"
    );
}

#[test]
fn el_help_heading_con_self_deja_viva_a_la_asociada() {
    let facts = extract_rust(FORMA_SELF_HEADING).expect("forma 3 parsea");
    let sitios = sites_named(&facts, "ENCABEZADO_AD");
    assert_eq!(
        sitios.len(),
        1,
        "Self::ENCABEZADO_AD emite un sitio: {sitios:?}"
    );
    assert_eq!(
        sitios[0].path, "ENCABEZADO_AD",
        "Self resuelve en el mismo archivo: {sitios:?}"
    );
    let otro = sites_named(&facts, "OTRO_AD");
    assert!(
        otro.is_empty(),
        "una asociada no citada por ningún atributo sigue DEAD: {otro:?}"
    );
}

#[test]
fn el_with_de_serde_deja_vivo_al_modulo() {
    let facts = extract_rust(FORMA_SERDE_WITH).expect("forma 4 parsea");
    let sitios = sites_named(&facts, "ayuda_ad");
    assert_eq!(sitios.len(), 1, "with la nombra una vez: {sitios:?}");
    // Sin path resuelto (convención 18G: el `with` a un módulo emite el
    // sitio y el grafo lo revive por nombre, igual que `ayuda_llave`).
    let senuelo = sites_named(&facts, "ayuda_senuelo_ad");
    assert!(
        senuelo.is_empty(),
        "una función no citada por ningún atributo sigue DEAD: {senuelo:?}"
    );
}

#[test]
fn el_default_de_serde_deja_viva_a_la_funcion() {
    let facts = extract_rust(FORMA_SERDE_DEFAULT).expect("forma 5 parsea");
    let sitios = sites_named(&facts, "enciende_ad");
    assert_eq!(
        sitios.len(),
        1,
        "el default la nombra una vez: {sitios:?}"
    );
    assert!(
        !sitios[0].path.is_empty(),
        "la ruta resuelve en el mismo archivo: {sitios:?}"
    );
    let senuelo = sites_named(&facts, "apaga_senuelo_ad");
    assert!(
        senuelo.is_empty(),
        "una función no citada por ningún atributo sigue DEAD: {senuelo:?}"
    );
}

#[test]
fn los_senuelos_fuera_de_valor_no_reviven() {
    let facts = extract_rust(SENUEL0_GENERAL).expect("señuelo parsea");
    for nombre in ["senuelo_cfg_ad", "senuelo_lint_ad"] {
        let sitios = sites_named(&facts, nombre);
        assert!(
            sitios.is_empty(),
            "ni doc ni string ni feature ni flag pelado reviven a {nombre}: {sitios:?}"
        );
    }
}
