//! Helpers compartidos por los tests de `golden` (T-RUST-19CM y
//! T-RUST-19ES): una sola definición por helper; cada test lo trae con
//! `mod common; use common::*;`.
#![allow(dead_code)]

/// La guarda vive una sola vez en `mcview_golden::tmp_test` (T-RUST-19ES
/// rework ronda 2); acá solo se reexporta y se fija el prefijo de carpeta
/// de esta crate.
pub use mcview_golden::tmp_test::Dir;

pub fn fixture(name: &str) -> Dir {
    mcview_golden::tmp_test::fixture(&format!("golden-{name}"))
}
