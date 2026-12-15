//! Candado T-RUST-19F: mismo árbol TS, tres corridas (frío, caliente,
//! sin caché) ⇒ `--orient` idéntico byte a byte.
//!
//! El árbol es sensible al puente que el caché tibio rompía: `formatData`
//! vive como `export default` en un archivo y como `export` nombrado en
//! otro (cuerpos distintos, varias sentencias). En frío el default queda
//! fuera por regla 2 y no hay grupo; con el bug el HIT perdía
//! `default_exports`/`named_exports` y el grupo fantasma aparecía en
//! caliente. `stableDup` (nombrado en ambos, cuerpos distintos) rinde un
//! grupo en todas las corridas para que el candado no sea vacío==vacío.
//!
//! Solo binario + sistema de archivos (`CARGO_BIN_EXE_mcview`): en main
//! falla por `o1 != o2` (fantasma en caliente).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

fn fixture() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mcview-cli-19f-homonyms-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("a.ts"),
        "export default function formatData(x: string): string {\n\
         \u{20} const y = x.trim();\n\
         \u{20} const z = y.toUpperCase();\n\
         \u{20} return z;\n\
         }\n\
         export function stableDup(x: string): string {\n\
         \u{20} const y = x.trim();\n\
         \u{20} const z = y.toUpperCase();\n\
         \u{20} return z;\n\
         }\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("b.ts"),
        "export function formatData(x: string): string {\n\
         \u{20} const y = x.toLowerCase();\n\
         \u{20} const z = y.trim();\n\
         \u{20} return z + \"!\";\n\
         }\n\
         export function stableDup(x: string): string {\n\
         \u{20} const y = x.toLowerCase();\n\
         \u{20} const z = y.trim();\n\
         \u{20} return z + \"!\";\n\
         }\n",
    )
    .unwrap();
    dir
}

fn run(dir: &Path, args: &[&str], no_cache: bool) -> Vec<u8> {
    let mut cmd = Command::new(bin());
    cmd.args(args).current_dir(dir);
    if no_cache {
        cmd.env("MCVIEW_EXTRACT_NO_CACHE", "1");
    }
    let out = cmd.output().expect("mcview binary runs");
    assert_eq!(
        out.status.code(),
        Some(0),
        "mcview {args:?} fails: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

#[test]
fn orient_homonyms_byte_identical_frio_caliente_sin_cache() {
    let dir = fixture();
    let args = ["--orient", "App", "--json"];
    let frio = run(&dir, &args, false);
    let caliente = run(&dir, &args, false);
    assert_eq!(frio, caliente, "frío != caliente: el caché tibio cambia homónimos");
    let sin_cache = run(&dir, &args, true);
    assert_eq!(
        frio, sin_cache,
        "caché != MCVIEW_EXTRACT_NO_CACHE=1: el HIT pierde filas"
    );
    // El candado no es vacío==vacío: el grupo control vive en las tres.
    let v: serde_json::Value =
        serde_json::from_slice(&frio).expect("stdout es JSON");
    let grupos = v
        .get("homonyms")
        .and_then(|h| h.as_array())
        .unwrap_or_else(|| panic!("orient --json trae homonyms, fue: {v}"));
    assert!(
        grupos
            .iter()
            .any(|g| g.get("name").and_then(|n| n.as_str()) == Some("stableDup")),
        "stableDup homonima en todas las corridas, fue: {grupos:?}"
    );
    assert!(
        grupos
            .iter()
            .all(|g| g.get("name").and_then(|n| n.as_str()) != Some("formatData")),
        "formatData con default no forma grupo, fue: {grupos:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}
