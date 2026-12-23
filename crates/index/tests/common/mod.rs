//! Corre el índice en un proceso hijo, para los tests que necesitan otro
//! entorno (`MCVIEW_EXTRACT_NO_CACHE`, `RAYON_NUM_THREADS`), una corrida
//! tibia de verdad (otro proceso) o leer el stderr. El hijo es el mismo
//! ejecutable de test, filtrado a [`proceso_hijo`].
#![allow(dead_code)]

use mcview_extract::facts_json;
use mcview_index::Index;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

const CONFIG_ENV: &str = "MCVIEW_TEST_CONFIG";
const SALIDA_ENV: &str = "MCVIEW_TEST_SALIDA";

/// No es una comprobación: sin las variables de [`hechos_y_avisos`] no hace
/// nada.
#[test]
fn proceso_hijo() {
    let (Ok(config), Ok(salida)) = (std::env::var(CONFIG_ENV), std::env::var(SALIDA_ENV)) else {
        return;
    };
    let idx = Index::open(Path::new(&config)).expect("index opens");
    let map: BTreeMap<&String, serde_json::Value> =
        idx.facts().iter().map(|(rel, f)| (rel, facts_json(f))).collect();
    let text = serde_json::to_string_pretty(&map).expect("facts serialize");
    std::fs::write(salida, text).expect("write facts");
}

/// La guarda vive una sola vez en `mcview_golden::tmp_test` (T-RUST-19ES
/// rework ronda 2); acá solo se reexporta y se fija el prefijo de carpeta
/// de esta crate.
pub use mcview_golden::tmp_test::Dir;

pub fn fixture(name: &str) -> Dir {
    mcview_golden::tmp_test::fixture(&format!("index-{name}"))
}

/// Los hechos por archivo que deja `Index::open` sobre `root/mcview.toml`
/// (JSON `ruta → hechos`) y el stderr de esa corrida.
pub fn hechos_y_avisos(root: &Path, envs: &[(&str, &str)]) -> (Vec<u8>, String) {
    // Fuera de `root`: un archivo suelto ahí cambiaría el árbol medido.
    let salida = root.with_extension("facts.json");
    let out = Command::new(std::env::current_exe().expect("test executable path"))
        .args(["--exact", "common::proceso_hijo", "--nocapture"])
        .env_remove("MCVIEW_EXTRACT_NO_CACHE")
        .env(CONFIG_ENV, root.join("mcview.toml"))
        .env(SALIDA_ENV, &salida)
        .envs(envs.iter().copied())
        .output()
        .expect("run the child test");
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(0), "the index run fails: {err}");
    let facts = std::fs::read(&salida).expect("the child wrote its facts");
    let _ = std::fs::remove_file(&salida);
    (facts, err)
}


