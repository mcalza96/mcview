//! Helpers compartidos por los tests de `facts` (T-RUST-19CM): una
//! sola definición por helper; cada test lo trae con
//! `mod common; use common::*;`.
#![allow(dead_code)]

use std::path::{Component, PathBuf};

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
