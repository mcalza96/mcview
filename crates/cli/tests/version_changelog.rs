//! Candado T-RUST-19AO: la versión que `mcview --version` imprime es la
//! del workspace, y `CHANGELOG.md` (Keep a Changelog) trae su sección.
//!
//! - (a) `mcview --version` imprime la versión del workspace.
//! - (b) el CHANGELOG cubre esa versión: si falta el archivo o la sección,
//!   la prueba falla en la aserción sobre el resultado esperado.

use std::path::PathBuf;
use std::process::Command;

/// Raíz del workspace, relativa al crate (`crates/cli`).
fn raiz_workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// El CHANGELOG tal cual está en el árbol; ausente ⇒ cadena vacía y la
/// aserción sobre el resultado esperado decide (nunca un error de E/S).
fn leer_changelog() -> String {
    std::fs::read_to_string(raiz_workspace().join("CHANGELOG.md")).unwrap_or_default()
}

// (b) el CHANGELOG tiene sección `## [<versión>]` para la versión del workspace.
#[test]
fn changelog_cubre_la_version_del_workspace() {
    let version = env!("CARGO_PKG_VERSION");
    let esperada = format!("## [{version}]");
    let texto = leer_changelog();
    assert!(
        texto.contains(&esperada),
        "CHANGELOG.md debe tener sección `{esperada}` para la versión del workspace ({version})"
    );
}

// (a) `mcview --version` imprime la versión del workspace y sale 0.
#[test]
fn mcview_version_imprime_la_version_del_workspace() {
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_mcview"));
    let salida = Command::new(&bin)
        .arg("--version")
        .output()
        .expect("mcview --version corre");
    assert!(
        salida.status.success(),
        "mcview --version sale 0 (código {:?})",
        salida.status.code()
    );
    let impresa = String::from_utf8_lossy(&salida.stdout).trim().to_owned();
    assert_eq!(
        impresa,
        env!("CARGO_PKG_VERSION"),
        "mcview --version imprime la versión del workspace"
    );
}
