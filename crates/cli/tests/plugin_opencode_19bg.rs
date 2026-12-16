//! Candado (a) de T-RUST-19BG: el plugin de opencode versionado en
//! `.opencode/plugin/mcview.js` es exactamente lo que imprime
//! `mcview hook --setup opencode` sin sus dos líneas de comentario iniciales
//! (las instrucciones de dónde guardarlo). Si alguien cambia el plugin
//! embebido, este test rompe y el versionado no queda viejo en silencio.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn el_plugin_versionado_es_la_salida_de_setup_opencode() {
    let out = Command::new(env!("CARGO_BIN_EXE_mcview"))
        .args(["hook", "--setup", "opencode"])
        .output()
        .expect("mcview corre");
    assert!(out.status.success(), "hook --setup opencode sale 0");
    let setup = String::from_utf8(out.stdout).expect("salida utf8");
    // Sin las dos primeras líneas: los comentarios que dicen dónde guardarlo.
    let esperado: String = setup.lines().skip(2).map(|l| format!("{l}\n")).collect();

    let ruta =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.opencode/plugin/mcview.js");
    let versionado =
        std::fs::read_to_string(&ruta).unwrap_or_else(|e| panic!("falta {}: {e}", ruta.display()));
    assert_eq!(
        versionado,
        esperado,
        "{} quedó viejo: regenéralo con `mcview hook --setup opencode` (sin las 2 primeras líneas)",
        ruta.display()
    );
}
