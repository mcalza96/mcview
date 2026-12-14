//! Candados T-RUST-18N a nivel CLI (fallan en main por ASERCIÓN):
//!
//! Tres archivos con `isRecord` (dos iguales, una distinta) rinden un
//! grupo con dos variantes en `orient --json` bajo la clave nueva
//! `homonyms`, sin tocar las claves existentes; tres copias idénticas
//! de una sentencia (`tiny`) no aparecen. En main la clave no existe,
//! así que cada `assert` sobre el JSON cae como aserción sobre el
//! resultado — nunca como excepción ni error de import (patrón
//! T-RUST-18L `ts_dup.rs`: todo se lee como `serde_json::Value`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-cli-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_toml(dir: &Path) {
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("app")).unwrap();
}

const IGUAL: &str = "def isRecord(x):\n    if x is None:\n        return False\n    return isinstance(x, dict)\n\ndef tiny():\n    return 1\n";
const DISTINTA: &str =
    "def isRecord(x):\n    return type(x) is dict\n\ndef tiny():\n    return 1\n";

fn write_app(dir: &Path) {
    write_toml(dir);
    fs::write(dir.join("app").join("a.py"), IGUAL).unwrap();
    fs::write(dir.join("app").join("b.py"), IGUAL).unwrap();
    fs::write(dir.join("app").join("c.py"), DISTINTA).unwrap();
    fs::write(
        dir.join("app").join("main.py"),
        "from a import isRecord\nfrom b import isRecord as r2\nfrom c import isRecord as r3\nprint(isRecord(1), r2(1), r3(1))\n",
    )
    .unwrap();
}

fn orient_json(dir: &Path) -> serde_json::Value {
    let out = Command::new(bin())
        .args(["--orient", "App", "--json"])
        .current_dir(dir)
        .output()
        .expect("mcview binary runs");
    assert!(
        out.status.success(),
        "orient sale 0, stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("stdout es JSON")
}

#[test]
fn isrecord_rinde_un_grupo_con_dos_variantes_divergentes() {
    let dir = fixture("homonyms");
    write_app(&dir);
    let v = orient_json(&dir);
    let grupos = v
        .get("homonyms")
        .unwrap_or_else(|| panic!("orient --json trae la clave nueva homonyms, fue: {v}"));
    let grupos = grupos.as_array().expect("homonyms es lista");
    let g = grupos
        .iter()
        .find(|g| g.get("name").and_then(|n| n.as_str()) == Some("isRecord"));
    let g = g.unwrap_or_else(|| panic!("isRecord homonima, fue: {grupos:?}"));
    assert_eq!(
        g.get("variants").and_then(|x| x.as_array()).map(Vec::len),
        Some(2),
        "dos variantes de cuerpo, fue: {g}"
    );
    assert_eq!(
        g.get("divergent").and_then(|x| x.as_bool()),
        Some(true),
        "más de una variante se marca, fue: {g}"
    );
}

#[test]
fn tres_copias_identicas_de_una_linea_no_homoniman() {
    let dir = fixture("homonyms-trivial");
    write_app(&dir);
    let v = orient_json(&dir);
    let grupos = v
        .get("homonyms")
        .unwrap_or_else(|| panic!("orient --json trae la clave nueva homonyms, fue: {v}"));
    let nombres: Vec<&str> = grupos
        .as_array()
        .expect("homonyms es lista")
        .iter()
        .filter_map(|g| g.get("name").and_then(|n| n.as_str()))
        .collect();
    assert!(
        !nombres.contains(&"tiny"),
        "trivial idéntico no aparece, fue: {nombres:?}"
    );
}

#[test]
fn claves_existentes_de_orient_siguen_intactas() {
    let dir = fixture("homonyms-keys");
    write_app(&dir);
    let v = orient_json(&dir);
    for clave in [
        "target",
        "kind",
        "files",
        "symbols",
        "mass_pct",
        "cohesion",
        "temperatura",
        "calientes",
        "incoming",
        "outgoing",
        "duplicates",
    ] {
        assert!(
            v.get(clave).is_some(),
            "la clave existente {clave} sigue, fue: {v}"
        );
    }
}
