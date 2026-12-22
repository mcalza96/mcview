//! Medición del corpus externo de DEAD (T-RUST-18Q, P-18 mejora 6).
//!
//! Cada test afirma sobre el RESULTADO (métricas exactas / error claro),
//! nunca sobre "corrió": el motor vive en `xtask corpus` y estos tests lo
//! llaman como biblioteca, en proceso, con el manifiesto de ejemplo (sin
//! `cargo run` anidado: T-RUST-19CY).

mod common;
use common::*;

use std::fs;
use std::path::PathBuf;

fn raiz() -> PathBuf {
    let mut r = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    r.pop();
    r.pop();
    r
}

fn ejemplo() -> PathBuf {
    raiz().join("scripts").join("corpus_ejemplo.toml")
}

fn corre(manifiesto: &std::path::Path) -> (i32, String, String) {
    let args: Vec<String> = vec![
        "--manifiesto".to_owned(),
        manifiesto.to_string_lossy().into_owned(),
        "--mcview-bin".to_owned(),
        bin().to_string_lossy().into_owned(),
    ];
    let mut salida = Vec::new();
    let mut errores = Vec::new();
    let codigo = xtask::corpus::run_io(&args, &mut salida, &mut errores);
    (
        codigo,
        String::from_utf8_lossy(&salida).into_owned(),
        String::from_utf8_lossy(&errores).into_owned(),
    )
}

#[test]
fn ejemplo_sintetico_da_precision_y_recall_exactos() {
    let man = ejemplo();
    assert!(man.is_file(), "falta el manifiesto de ejemplo: {}", man.display());
    let (codigo, salida, errores) = corre(&man);
    assert_eq!(codigo, 0, "el ejemplo sintético sale 0; stderr: {errores}");
    let linea = salida
        .lines()
        .find(|l| l.starts_with("RESULTADO sintetico "))
        .unwrap_or_else(|| panic!("sin línea RESULTADO en:\n{salida}"));
    assert!(
        linea.contains("candidatos=2"),
        "2 candidatos (muerta + api_publica): {linea}"
    );
    assert!(linea.contains("reales=1/1"), "la real hallada: {linea}");
    assert!(linea.contains("precision=0.50"), "precisión exacta 0.50: {linea}");
    assert!(linea.contains("recall=1.00"), "recall exacto 1.00: {linea}");
    assert!(linea.contains("falsos=1/1"), "el falso conocido explica el 0.50: {linea}");
    assert!(linea.contains("dups=2/2"), "gemelas halladas en el grupo: {linea}");
}

#[test]
fn repo_inaccesible_da_error_claro_sin_metricas() {
    let dir = std::env::temp_dir().join(format!("mcview-corpus-roto-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let man = dir.join("roto.toml");
    fs::write(
        &man,
        "[[repos]]\nnombre = \"roto\"\nrepo = \"file:///no/existe/tal-repo\"\n\
         commit = \"HEAD\"\nroots = [\"src/\"]\n",
    )
    .unwrap();
    let (codigo, salida, errores) = corre(&man);
    let _ = fs::remove_dir_all(&dir);
    assert_ne!(codigo, 0, "repo inaccesible no sale 0");
    assert!(
        errores.contains("no se pudo clonar"),
        "error claro con el repo: {errores:?}"
    );
    assert!(
        !salida.contains("RESULTADO"),
        "sin métricas ante el error: {salida:?}"
    );
}
