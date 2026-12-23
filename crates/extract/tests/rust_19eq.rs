//! T-RUST-19EQ (lado extractor, causa B): una ruta
//! `$crate::m::Trait::metodo(` dentro de una repetición de un
//! `macro_rules!` invocado cuenta como uso del trait y del método en el
//! sitio de invocación, en el mismo archivo; una macro definida y nunca
//! invocada no emite nada. Nombres sintéticos (`19eq`); nada de esto
//! compila un crate real.

mod common;
use common::*;

use mcview_extract::extract_rust;

const FORMA_MACRO_REPETICION_EQ: &str = r#"pub mod error19eq {
    pub trait Limpia19eq {
        fn limpia19eq(&self) -> u32;
    }
    pub struct Cosa19eq;
    impl Limpia19eq for Cosa19eq {
        fn limpia19eq(&self) -> u32 {
            1
        }
    }
}

macro_rules! imprime19eq {
    ($fmt:literal, $($arg:expr),*) => {
        eprintln!(concat!("[e]: ", $fmt), $($crate::error19eq::Limpia19eq::limpia19eq($arg)),*)
    };
}

pub fn dispara19eq(v: &error19eq::Cosa19eq) -> u32 {
    imprime19eq!("{}", v)
}
"#;

const FORMA_MACRO_REPETICION_SIN_INVOCAR_EQ: &str = r#"pub mod error19eq {
    pub trait Limpia19eq {
        fn limpia19eq(&self) -> u32;
    }
    pub struct Cosa19eq;
    impl Limpia19eq for Cosa19eq {
        fn limpia19eq(&self) -> u32 {
            1
        }
    }
}

macro_rules! imprime_quieta19eq {
    ($fmt:literal, $($arg:expr),*) => {
        eprintln!(concat!("[e]: ", $fmt), $($crate::error19eq::Limpia19eq::limpia19eq($arg)),*)
    };
}
"#;

#[test]
fn la_repeticion_invocada_cuenta_al_trait_y_al_metodo() {
    let facts =
        extract_rust(FORMA_MACRO_REPETICION_EQ).expect("macro con repetición parsea");
    let metodo = sites_named(&facts, "limpia19eq");
    assert!(
        !metodo.is_empty(),
        "el método de la repetición invocada nombra sitio: {:?}",
        facts.ref_sites
    );
    let rasgo = sites_named(&facts, "Limpia19eq");
    assert!(
        !rasgo.is_empty() && rasgo.iter().any(|s| !s.path.is_empty()),
        "el trait calificador de la repetición invocada deja sitio con ruta: {rasgo:?}"
    );
}

#[test]
fn la_repeticion_sin_invocar_no_cuenta() {
    let facts = extract_rust(FORMA_MACRO_REPETICION_SIN_INVOCAR_EQ)
        .expect("macro quieta con repetición parsea");
    let metodo = sites_named(&facts, "limpia19eq");
    assert!(
        metodo.is_empty(),
        "definida y nunca invocada no emite al método: {metodo:?}"
    );
    let rasgo = sites_named(&facts, "Limpia19eq");
    assert!(
        rasgo.iter().all(|s| s.path.is_empty()),
        "definida y nunca invocada no arraiga al trait: {rasgo:?}"
    );
}
