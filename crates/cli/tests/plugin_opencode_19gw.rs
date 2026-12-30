//! Candados T-RUST-19GW: `skill --refresh-installed --json` (lo que
//! invoca `mcview update` con el binario nuevo) renueva el plugin global
//! de opencode solo si es de una versión publicada anterior; el actual
//! (con o sin cabecera) no se menciona y el modificado no se toca.

mod common;
use common::*;

use std::path::Path;
use std::process::Command;

const PLUGIN_V070: &str = include_str!("fixtures/plugin_opencode_v0.7.0.js");
const PLUGIN_ACTUAL: &str = include_str!("../src/hook_opencode.js");
const CABECERA: &str = "// Save as ~/.config/opencode/plugin/mcview.js (every project) or\n\
                        // <project>/.opencode/plugin/mcview.js (one project).\n";

/// Corre el binario con un HOME temporal (jamás el real) y sin las
/// variables que mueven las carpetas de los agentes.
fn refrescar(dir: &Path, home: &Path) -> (bool, serde_json::Value) {
    let out = Command::new(bin())
        .args(["skill", "--refresh-installed", "--json"])
        .current_dir(dir)
        .env("HOME", home)
        .env("USERPROFILE", "")
        .env("CLAUDE_CONFIG_DIR", "")
        .env("CODEX_HOME", "")
        .env("XDG_CONFIG_HOME", "")
        .env("GROK_HOME", "")
        .output()
        .expect("mcview corre");
    let texto = String::from_utf8_lossy(&out.stdout).into_owned();
    let v: serde_json::Value =
        serde_json::from_str(texto.trim()).unwrap_or_else(|e| panic!("JSON {e}: {texto}"));
    (out.status.success(), v)
}

/// Parte por parte: en Windows la ruta que imprime mcview va con `\`.
fn destino(home: &Path) -> std::path::PathBuf {
    [".config", "opencode", "plugin", "mcview.js"].iter().fold(home.to_path_buf(), |p, x| p.join(x))
}

fn plugin(destino: &Path, contenido: &str) {
    std::fs::create_dir_all(destino.parent().unwrap()).unwrap();
    std::fs::write(destino, contenido).unwrap();
}

#[test]
fn refresh_no_existe_no_menciona_el_plugin() {
    let d = fixture("19gw-ausente");
    let home = d.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let (ok, v) = refrescar(&d.0, &home);
    assert!(ok, "{v}");
    assert!(v["refreshed"].as_array().unwrap().is_empty(), "{v}");
    assert!(v["pending"].as_array().unwrap().is_empty(), "{v}");
    assert!(!destino(&home).exists());
}

#[test]
fn refresh_actual_con_cabecera_no_menciona_ni_toca() {
    let d = fixture("19gw-actual");
    let home = d.join("home");
    let dest = destino(&home);
    let contenido = format!("{CABECERA}{PLUGIN_ACTUAL}");
    plugin(&dest, &contenido);
    let (ok, v) = refrescar(&d.0, &home);
    assert!(ok, "{v}");
    let texto = v.to_string();
    assert!(!texto.contains("mcview.js"), "actual con cabecera: {v}");
    assert_eq!(std::fs::read_to_string(&dest).unwrap(), contenido);
    assert!(!home.join(".config/opencode/plugin/mcview.js.mcview-bak").exists());
}

#[test]
fn refresh_version_anterior_respaldar_y_escribe_el_actual() {
    let d = fixture("19gw-anterior");
    let home = d.join("home");
    let dest = destino(&home);
    plugin(&dest, PLUGIN_V070);
    let (ok, v) = refrescar(&d.0, &home);
    assert!(ok, "{v}");
    let refrescadas = v["refreshed"].as_array().unwrap();
    assert!(
        refrescadas.iter().any(|x| x.as_str() == Some(dest.to_str().unwrap())),
        "el plugin va en refreshed: {v}"
    );
    assert_eq!(std::fs::read_to_string(&dest).unwrap(), PLUGIN_ACTUAL);
    assert_eq!(
        std::fs::read_to_string(home.join(".config/opencode/plugin/mcview.js.mcview-bak")).unwrap(),
        PLUGIN_V070,
        "el respaldo es el plugin anterior byte a byte"
    );
}

#[test]
fn refresh_anterior_con_crlf_tambien_se_renueva() {
    let d = fixture("19gw-anterior-crlf");
    let home = d.join("home");
    let dest = destino(&home);
    plugin(&dest, &PLUGIN_V070.replace('\n', "\r\n"));
    let (ok, v) = refrescar(&d.0, &home);
    assert!(ok, "{v}");
    assert!(
        v["refreshed"].as_array().unwrap()
            .iter().any(|x| x.as_str() == Some(dest.to_str().unwrap())),
        "{v}"
    );
    assert_eq!(std::fs::read_to_string(&dest).unwrap(), PLUGIN_ACTUAL);
}

#[test]
fn refresh_modificado_no_se_toca_y_va_en_pending() {
    let d = fixture("19gw-modificado");
    let home = d.join("home");
    let dest = destino(&home);
    let modificado = format!("{PLUGIN_ACTUAL}// nota a mano\n");
    plugin(&dest, &modificado);
    let (ok, v) = refrescar(&d.0, &home);
    assert!(ok, "{v}");
    assert_eq!(std::fs::read_to_string(&dest).unwrap(), modificado);
    let pendientes = v["pending"].as_array().unwrap();
    let entrada = pendientes.iter().find(|x| {
        x.as_str().is_some_and(|s| s.contains("mcview.js"))
    }).unwrap_or_else(|| panic!("el plugin va en pending: {v}"));
    let texto = entrada.as_str().unwrap();
    assert!(texto.contains(dest.to_str().unwrap()), "{texto}");
    assert!(
        texto.contains("mcview setup") || texto.contains("mcview hook --setup opencode"),
        "el comando que lo reemplaza: {texto}"
    );
    assert!(!home.join(".config/opencode/plugin/mcview.js.mcview-bak").exists());
}
