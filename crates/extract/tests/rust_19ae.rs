//! T-RUST-19AE (lado extractor):
//! (a) las rutas en el cuerpo de un `macro_rules!` cuentan como uso cuando
//! la macro se invoca; sin invocación no hay sitios.
//! (b) una macro definida e invocada emite su símbolo y un sitio que
//! resuelve, aunque viva en un archivo de apoyo a tests (`tests/`).
//! (d-ext) los items asociados de un `impl Trait for T` (fns y tipos)
//! quedan registrados en `impl_methods` con su trait.
//!
//! Candados (rojos en main por aserción: sin el 19AE no hay ni sitios de
//! cuerpo, ni símbolo/sitio de macro, ni tipos asociados registrados).
//! Nombres sintéticos (`_ae`); nada de este archivo compila un crate real.

use mcview_extract::{extract_rust, extract_rust_for_path};

fn sites_named<'a>(
    facts: &'a mcview_facts::FileFacts,
    name: &str,
) -> Vec<&'a mcview_facts::RefSite> {
    facts.ref_sites.iter().filter(|r| r.name == name).collect()
}

const FORMA_MACRO_RUTA_AE: &str = r#"macro_rules! envuelve_ae {
    ($x:expr) => { $crate::ayuda_ae::SendaAe::emite_ae($x) };
}

pub mod ayuda_ae {
    pub struct SendaAe;
    impl SendaAe {
        pub fn emite_ae(v: u32) -> u32 {
            v
        }
        pub fn senuelo_ae(v: u32) -> u32 {
            v
        }
    }
}

pub fn dispara_ae() -> u32 {
    envuelve_ae!(1)
}
"#;

const FORMA_MACRO_SIN_INVOCAR_AE: &str = r#"macro_rules! envuelve_quieta_ae {
    ($x:expr) => { $crate::ayuda_ae::SendaAe::emite_ae($x) };
}

pub mod ayuda_ae {
    pub struct SendaAe;
    impl SendaAe {
        pub fn emite_ae(v: u32) -> u32 {
            v
        }
    }
}
"#;

const FORMA_MACRO_APOYO_AE: &str = r#"macro_rules! arma_ae {
    () => { 1 };
}

pub fn usa_arma_ae() -> u32 {
    arma_ae!()
}
"#;

const FORMA_IMPL_ASOCIADOS_AE: &str = r#"pub struct TipoAe {
    pub n: u32,
}

pub trait RasgoAe {
    type ProductoAe;
    fn rinde_ae(&self) -> u32;
}

impl RasgoAe for TipoAe {
    type ProductoAe = u32;
    fn rinde_ae(&self) -> u32 {
        self.n
    }
}
"#;

#[test]
fn la_ruta_del_cuerpo_cuenta_al_invocar() {
    let facts = extract_rust(FORMA_MACRO_RUTA_AE).expect("macro con ruta parsea");
    let sitios = sites_named(&facts, "emite_ae");
    assert!(
        !sitios.is_empty(),
        "el cuerpo invocado nombra a la asociada: {sitios:?}"
    );
    assert!(
        sitios.iter().all(|s| !s.path.is_empty()),
        "la ruta del cuerpo resuelve en el archivo: {sitios:?}"
    );
    let tipo = sites_named(&facts, "SendaAe");
    assert!(
        !tipo.is_empty() && tipo.iter().any(|s| !s.path.is_empty()),
        "el calificador del cuerpo deja vivo al tipo: {tipo:?}"
    );
    let senuelo = sites_named(&facts, "senuelo_ae");
    assert!(
        senuelo.is_empty(),
        "una asociada nunca citada sigue DEAD: {senuelo:?}"
    );
}

#[test]
fn el_cuerpo_sin_invocar_no_cuenta() {
    let facts =
        extract_rust(FORMA_MACRO_SIN_INVOCAR_AE).expect("macro quieta parsea");
    let sitios = sites_named(&facts, "emite_ae");
    assert!(
        sitios.is_empty(),
        "definida y nunca invocada no emite nada: {sitios:?}"
    );
}

#[test]
fn la_macro_definida_e_invocada_vive_en_apoyo_a_tests() {
    let facts = extract_rust_for_path("tests/apoyo_ae.rs", FORMA_MACRO_APOYO_AE)
        .expect("apoyo a tests parsea");
    assert!(
        facts.symbols.iter().any(|s| s.name == "arma_ae"),
        "la definición es símbolo aunque viva en tests/: {:?}",
        facts.symbols
    );
    let sitios = sites_named(&facts, "arma_ae");
    assert_eq!(
        sitios.len(),
        1,
        "la invocación nombra a la macro una vez: {sitios:?}"
    );
    assert!(
        !sitios[0].path.is_empty(),
        "el sitio resuelve en el mismo archivo: {sitios:?}"
    );
}

#[test]
fn los_asociados_del_impl_quedan_registrados() {
    let facts =
        extract_rust(FORMA_IMPL_ASOCIADOS_AE).expect("impl con tipo parsea");
    let nombres: Vec<&str> = facts
        .impl_methods
        .iter()
        .map(|m| m.name.as_str())
        .collect();
    assert!(
        nombres.contains(&"rinde_ae"),
        "la fn asociada queda registrada: {nombres:?}"
    );
    assert!(
        nombres.contains(&"ProductoAe"),
        "el tipo asociado queda registrado: {nombres:?}"
    );
    assert!(
        facts.impl_methods.iter().all(|m| m.trait_name == "RasgoAe"),
        "ambos cuelgan del mismo trait: {:?}",
        facts.impl_methods
    );
}
