//! Helpers compartidos por los tests de `facts` (T-RUST-19CM): una
//! sola definición por helper; cada test lo trae con
//! `mod common; use common::*;`.
#![allow(dead_code)]

use std::path::{Component, PathBuf};

/// La guarda vive una sola vez en `mcview_golden::tmp_test` (T-RUST-19ES
/// rework ronda 2); acá solo se reexporta y se fija el prefijo de carpeta
/// de esta crate.
pub use mcview_golden::tmp_test::Dir;

pub fn fixture(name: &str) -> Dir {
    mcview_golden::tmp_test::fixture(&format!("facts-{name}"))
}

/// Raíz del repo, normalizada igual que el `root` que resuelve el lector
/// de config: `crates/facts/../..` se colapsa sin tocar el disco.
pub fn repo_root() -> PathBuf {
    let mut out = PathBuf::new();
    for component in PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}


