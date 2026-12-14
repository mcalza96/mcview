//! Medición del corpus externo de DEAD (T-RUST-18Q, P-18 mejora 6).
//!
//! Cada test afirma sobre el RESULTADO (métricas exactas / error claro),
//! nunca sobre "corrió": en main no existe el script y estos tests caen
//! por aserción, no por excepción.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn raiz() -> PathBuf {
    let mut r = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    r.pop();
    r.pop();
    r
}

fn script() -> PathBuf {
    raiz().join("scripts").join("medir_corpus_dead.sh")
}

fn ejemplo() -> PathBuf {
    raiz().join("scripts").join("corpus_ejemplo.toml")
}

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

fn corre(manifiesto: &std::path::Path) -> (i32, String, String) {
    let guion = script();
    assert!(
        guion.is_file(),
        "falta el script de medición: {}",
        guion.display()
    );
    let salida = Command::new("sh")
        .arg(&guion)
        .arg("--manifiesto")
        .arg(manifiesto)
        .env("MCVIEW_BIN", bin())
        .output();
    assert!(
        salida.is_ok(),
        "no se pudo lanzar el script de medición con sh"
    );
    let salida = salida.unwrap();
    (
        salida.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&salida.stdout).into_owned(),
        String::from_utf8_lossy(&salida.stderr).into_owned(),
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
