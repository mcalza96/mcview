//! Helpers compartidos por los tests de `extract` (T-RUST-19CM): una
//! sola definición por helper; cada test lo trae con
//! `mod common; use common::*;`.
#![allow(dead_code)]

use mcview_extract::extract_typescript;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Ruta del binario `mcview-extract` bajo prueba: el harness deja los
/// ejecutables de test en `target/.../out/`, así que se sube hasta encontrarlo.
pub fn bin() -> PathBuf {
    let exe = std::env::current_exe().expect("test executable path");
    let mut dir: Option<&Path> = exe.parent();
    for _ in 0..8 {
        let Some(d) = dir else { break };
        let cand = d.join(format!("mcview-extract{}", std::env::consts::EXE_SUFFIX));
        if cand.is_file() {
            return cand;
        }
        dir = d.parent();
    }
    panic!("mcview-extract binary not found above {}", exe.display());
}

pub fn sites_named<'a>(
    facts: &'a mcview_facts::FileFacts,
    name: &str,
) -> Vec<&'a mcview_facts::RefSite> {
    facts.ref_sites.iter().filter(|r| r.name == name).collect()
}

pub fn hechos(src: &str) -> mcview_facts::FileFacts {
    extract_typescript(src).unwrap_or_else(|| panic!("no hubo hechos para el fixture"))
}

pub fn pasos(v: &Value, funcion: &str) -> Vec<Value> {
    let waits = v.get("waits").and_then(|w| w.as_array());
    assert!(waits.is_some(), "sin waits en {v}");
    let fila = waits.unwrap().iter().find(|w| w["name"] == funcion);
    assert!(fila.is_some(), "sin función {funcion} en {v}");
    fila.unwrap()["steps"].as_array().unwrap().clone()
}
