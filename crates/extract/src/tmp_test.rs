//! Ayudante de temporales para los tests de `src` de esta crate
//! (T-RUST-19ES): la guarda vive una sola vez en
//! `mcview_golden::tmp_test` (rework ronda 2); acá solo se reexporta y
//! se fija el prefijo de carpeta de esta crate.
#![allow(dead_code)]

pub use mcview_golden::tmp_test::Dir;

pub fn fixture(name: &str) -> Dir {
    mcview_golden::tmp_test::fixture(&format!("extract-{name}"))
}
