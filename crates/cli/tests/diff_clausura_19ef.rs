//! Candado de T-RUST-19EF: `--diff` responde `review` y lista
//! `lost_last_product_use` cuando se borra el último uso real de
//! `Attribution::name` y en el archivo queda una clausura `|name|` que
//! no usa nada (su parámetro y su lectura ligan la variable local).
//!
//! Fixture real (git + el binario), espejo de `diff_patron_19eb`.

mod common;
use common::*;

use serde_json::Value;
use std::path::Path;
use std::process::Command;

const TOML: &str = "[project]\nname = \"fx\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
     [roots]\ndirs = [\"src/main.rs\"]\nproduct_dirs = [\"src/main.rs\"]\n\n\
     [modules]\n\"Caja\" = [\"src/\"]\n\n\
     [areas]\ntest = [\"tests/\"]\n";

const CARGO: &str = "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";

const TIPOS: &str = "pub struct Attribution;\n\n\
impl Attribution {\n    \
    pub fn name(&self) {}\n\
}\n";

const USO_BASE: &str = "use crate::tipos::Attribution;\n\n\
pub fn legit(added: &[String], w: &[&str]) -> bool {\n    \
    added.iter().any(|name| w.contains(&name.as_str()))\n\
}\n\n\
pub fn por_clausura(a: &Attribution) {\n    \
    a.name();\n\
}\n\n\
pub fn llamada() {\n    \
    let _ = legit(&[], &[]);\n    \
    por_clausura(&Attribution);\n\
}\n";

const USO_SIN_USO: &str = "use crate::tipos::Attribution;\n\n\
pub fn legit(added: &[String], w: &[&str]) -> bool {\n    \
    added.iter().any(|name| w.contains(&name.as_str()))\n\
}\n\n\
pub fn llamada() {\n    \
    let _ = legit(&[], &[]);\n    \
    let _ = Attribution;\n\
}\n";

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn run_json(dir: &Path, args: &[&str]) -> Value {
    let (code, out, err) = run(dir, args);
    assert_eq!(code, 0, "stderr: {err}\nstdout: {out}");
    serde_json::from_str(&out).expect("JSON válido")
}

#[test]
fn borrar_el_uso_real_quedando_la_clausura_es_review_no_clean() {
    let dir = fixture("clausura-19ef");
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "dev@example.com"]);
    git(&dir, &["config", "user.name", "dev"]);
    write(&dir, "mcview.toml", TOML);
    write(&dir, "Cargo.toml", CARGO);
    write(&dir, "src/main.rs", "fn main() {}\n");
    write(&dir, "src/lib.rs", "pub mod tipos;\npub mod uso;\n");
    write(&dir, "src/tipos.rs", TIPOS);
    write(&dir, "src/uso.rs", USO_BASE);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "base"]);

    // Sin cambios: lista vacía y `clean`.
    let v = run_json(&dir, &["--diff", "HEAD", "--json"]);
    assert_eq!(v["lost_last_product_use"], serde_json::json!([]), "{v}");
    assert_eq!(v["verdict"], "clean", "{v}");

    // El retiro: el único uso real de `Attribution::name` era el de
    // `por_clausura`; queda la clausura `|name|`, que no usa nada.
    write(&dir, "src/uso.rs", USO_SIN_USO);
    let v = run_json(&dir, &["--diff", "HEAD", "--json"]);
    assert_eq!(v["verdict"], "review", "{v}");
    let lost: Vec<(&str, &str)> = v["lost_last_product_use"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["symbol"].as_str().unwrap(),
                p["path"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(lost, [("name", "src/tipos.rs")], "{v}");
    let entrada = &v["lost_last_product_use"][0];
    assert_eq!(entrada["base_uses"], 1, "un uso firme de producto en la base: {v}");
    assert_eq!(entrada["head_uses"], 0, "{v}");
    assert!(
        entrada["evidence_lines"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l.as_str().unwrap().starts_with("src/uso.rs:")),
        "la evidencia es el uso real de la base: {v}"
    );
}
