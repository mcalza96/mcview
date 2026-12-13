//! T-RUST-04Q4 (lado extractor, apoyo de la medición): tres clases que
//! dejaban falsos DEAD en el binario Rust y que el grafo no puede ver
//! porque nacen en los hechos por archivo.
//!
//! * locales de guarda: en tree-sitter-rust 0.23 el nodo `match_pattern`
//!   incluye la guarda (`pat if expr`); `own_bound` la recorría como
//!   patrón y ligaba los identificadores de la guarda (`CLAVES` en
//!   `Some(et) if CLAVES.contains(&et)`), con lo que el grafo recortaba
//!   el sitio de la constante como si fuera un local.
//! * `lexico` en llamada por receptor: `reloj.registrar()` es una llamada
//!   a método, no una lectura de local; como en la fila Python (atributo
//!   ⇒ `lexico=false`), el sitio no debe quedar sujeto al recorte por
//!   locales del llamante (`let registrar = reloj.registrar()` liga un
//!   local `registrar` y hoy suprime la llamada).
//! * interpolación `format!`: `{ETIQUETA}` dentro del literal de formato
//!   es un uso de la constante del mismo archivo; el barrido de macros
//!   borra los strings y no emitía sitio. Solo interpola quien resuelve
//!   en el mismo archivo o vía `use`: el texto plano de un string nunca
//!   es sitio (candado `finales`-style incluido).
//!
//! Nombres inventados (tema invernadero); en main cada clase cae por
//! aserción sobre el resultado, nunca por excepción ni error de import.

use mcview_extract::extract_rust;

fn sites_named<'a>(
    facts: &'a mcview_facts::FileFacts,
    name: &str,
) -> Vec<&'a mcview_facts::RefSite> {
    facts.ref_sites.iter().filter(|r| r.name == name).collect()
}

const INVERNADERO_Q4: &str = r#"pub const CLAVES_T: &[&str] = &["a", "b"];
pub const ETIQUETA_T: &str = "invern";

pub fn es_clave_t(x: &str) -> bool {
    match Some(x) {
        Some(et) if CLAVES_T.contains(&et) => true,
        _ => false,
    }
}

pub struct RelojT {
    pub marcas: u32,
}

impl RelojT {
    pub fn registrar(&self) -> u32 {
        self.marcas
    }
}

pub fn toma_registro(r: &RelojT) -> u32 {
    let registrar = r.registrar();
    registrar
}

pub fn saludo_t() -> String {
    format!("turno {ETIQUETA_T} listo")
}

pub fn texto_plano_t() -> &'static str {
    "ETIQUETA_T sin llaves"
}
"#;

#[test]
fn la_guarda_no_liga_locales() {
    let facts = extract_rust(INVERNADERO_Q4).expect("invernadero q4 parsea");
    let es_clave = facts
        .locales
        .iter()
        .find(|l| l.name == "es_clave_t")
        .expect("scope de es_clave_t");
    assert!(
        !es_clave.names.iter().any(|n| n == "CLAVES_T"),
        "la guarda no liga la constante: {:?}",
        es_clave.names
    );
    assert!(
        es_clave.names.iter().any(|n| n == "et"),
        "el patrón sí liga su variable: {:?}",
        es_clave.names
    );
}

#[test]
fn la_llamada_por_receptor_no_es_lectura_de_local() {
    let facts = extract_rust(INVERNADERO_Q4).expect("invernadero q4 parsea");
    let sitios = sites_named(&facts, "registrar");
    assert!(
        sitios.iter().any(|s| !s.lexico),
        "registrar() por receptor no es lectura léxica de local: {sitios:?}"
    );
    assert!(
        sitios.iter().any(|s| s.lexico),
        "la lectura pelada del local sigue léxica (candado): {sitios:?}"
    );
}

#[test]
fn la_interpolacion_de_format_es_sitio() {
    let facts = extract_rust(INVERNADERO_Q4).expect("invernadero q4 parsea");
    let sitios = sites_named(&facts, "ETIQUETA_T");
    assert_eq!(
        sitios.len(),
        1,
        "solo la interpolación cuenta, el texto plano no: {sitios:?}"
    );
    assert!(
        !sitios[0].path.is_empty(),
        "la constante del mismo archivo resuelve: {sitios:?}"
    );
}
