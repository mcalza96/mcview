//! T-RUST-18G (lado extractor): las funciones que serde nombra en strings
//! de atributos (`default`, `skip_serializing_if`, `serialize_with`,
//! `deserialize_with`, `with`, `getter`) son usos reales con la ruta
//! `Tipo::f` resuelta — sin esto salen DEAD y la limpieza borraría código
//! vivo (medido en `midulive@9922901`: `yes`, `Effects::is_default`,
//! `version_before_whats_new`).
//!
//! Candados: una función nombrada SOLO en `#[serde(default = "f")]` vive;
//! un string cualquiera con el mismo nombre fuera de un atributo serde
//! NO la revive.
//!
//! Nombres inventados salvo el bloque `MIDULIVE_18G`, que reproduce los 3
//! casos de `src/config.rs@9922901` (solo lectura, sin compilarlo).

use mcview_extract::extract_rust;

fn sites_named<'a>(
    facts: &'a mcview_facts::FileFacts,
    name: &str,
) -> Vec<&'a mcview_facts::RefSite> {
    facts.ref_sites.iter().filter(|r| r.name == name).collect()
}

const SERDE_HUERFANA: &str = r#"use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct FuenteHuerfana {
    #[serde(default = "enciende_huerfana")]
    pub visible: bool,
}

fn enciende_huerfana() -> bool {
    true
}
"#;

const SERDE_SENUELO: &str = r#"use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct CajaSenuelo {
    #[serde(default)]
    pub alto: u32,
}

/// enciende_senuelo en prosa y en otro atributo: no es uso.
#[doc = "enciende_senuelo"]
pub fn enciende_senuelo() -> bool {
    let etiqueta = "enciende_senuelo";
    let _ = etiqueta;
    true
}
"#;

const SERDE_MIDULIVE_18G: &str = r#"use serde::{Deserialize, Serialize};

fn si_midulive() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EfectosMidulive {
    pub recorta: bool,
}

impl EfectosMidulive {
    pub fn es_predeterminado(&self) -> bool {
        *self == EfectosMidulive::default()
    }
}

impl Default for EfectosMidulive {
    fn default() -> Self {
        Self { recorta: false }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FuenteMidulive {
    #[serde(default = "si_midulive")]
    pub visible: bool,
    #[serde(default, skip_serializing_if = "EfectosMidulive::es_predeterminado")]
    pub efectos: EfectosMidulive,
    #[serde(default = "version_anterior_midulive")]
    pub ultima: String,
}

fn version_anterior_midulive() -> String {
    "0.4.0".into()
}
"#;

const SERDE_LLAVES: &str = r#"use serde::{Deserialize, Serialize};

fn defecto_llave() -> u32 {
    0
}

fn guarda_llave() {}

fn carga_llave() {}

fn lee_llave() -> u32 {
    0
}

mod ayuda_llave {}

#[derive(Serialize, Deserialize)]
pub struct Llaves {
    #[serde(
        default = "defecto_llave",
        serialize_with = "guarda_llave",
        deserialize_with = "carga_llave",
        with = "ayuda_llave",
        getter = "lee_llave"
    )]
    pub campo: u32,
}
"#;

#[test]
fn la_nombrada_solo_en_serde_default_vive() {
    let facts = extract_rust(SERDE_HUERFANA).expect("serde huerfana parsea");
    let sitios = sites_named(&facts, "enciende_huerfana");
    assert_eq!(
        sitios.len(),
        1,
        "solo el default la nombra y basta: {sitios:?}"
    );
    assert!(
        !sitios[0].path.is_empty(),
        "la ruta resuelve en el mismo archivo: {sitios:?}"
    );
}

#[test]
fn el_string_fuera_de_serde_no_revive() {
    let facts = extract_rust(SERDE_SENUELO).expect("serde senuelo parsea");
    let sitios = sites_named(&facts, "enciende_senuelo");
    assert!(
        sitios.is_empty(),
        "ni el doc ni el literal ni el default pelado la reviven: {sitios:?}"
    );
}

#[test]
fn los_tres_casos_midulive_viven() {
    let facts = extract_rust(SERDE_MIDULIVE_18G).expect("serde midulive parsea");
    let si = sites_named(&facts, "si_midulive");
    assert_eq!(si.len(), 1, "default = \"si\": {si:?}");
    assert!(!si[0].path.is_empty(), "si resuelve: {si:?}");
    let pred = sites_named(&facts, "es_predeterminado");
    assert_eq!(
        pred.len(),
        1,
        "skip_serializing_if Tipo::f: {pred:?}"
    );
    assert_eq!(
        pred[0].path, "EfectosMidulive::es_predeterminado",
        "la ruta Tipo::f queda resuelta: {pred:?}"
    );
    let ver = sites_named(&facts, "version_anterior_midulive");
    assert_eq!(ver.len(), 1, "default con f bajo el atributo: {ver:?}");
    assert!(!ver[0].path.is_empty(), "version resuelve: {ver:?}");
}

#[test]
fn las_seis_llaves_serde_emiten() {
    let facts = extract_rust(SERDE_LLAVES).expect("serde llaves parsea");
    for nombre in [
        "defecto_llave",
        "guarda_llave",
        "carga_llave",
        "lee_llave",
        "ayuda_llave",
    ] {
        let sitios = sites_named(&facts, nombre);
        assert_eq!(sitios.len(), 1, "{nombre} emite un sitio: {sitios:?}");
    }
    let guarda = sites_named(&facts, "guarda_llave");
    assert!(
        !guarda[0].path.is_empty(),
        "serialize_with resuelve: {guarda:?}"
    );
}
