//! Candado de T-RUST-19EB: `--diff` responde `review` y lista
//! `lost_last_product_use` cuando el último uso de un método se hacía
//! sobre una variable salida de un `match` (issue 228), aunque un
//! homónimo `Otro::name` siga vivo en otro archivo.
//!
//! Fixture real (git + el binario), espejo de `diff_lost_product_use`.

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
}\n\n\
pub enum Verdict {\n    \
    Red { attribution: Attribution, tests: Vec<String> },\n    \
    Tupla(Attribution),\n\
}\n";

const OTRO: &str = "pub struct Otro;\n\n\
impl Otro {\n    \
    pub fn name(&self) {}\n\
}\n\n\
pub fn usa_otro(o: &Otro) {\n    \
    o.name();\n\
}\n";

const USO_BASE: &str = "use crate::tipos::Verdict;\n\n\
pub fn por_match(v: Verdict) {\n    \
    match v {\n        \
        Verdict::Red { attribution, .. } => attribution.name(),\n        \
        _ => {}\n    \
    }\n\
}\n\n\
pub fn llamada(v: Verdict) {\n    \
    por_match(v);\n\
}\n";

const USO_SIN_USO: &str = "use crate::tipos::Verdict;\n\n\
pub fn por_match(v: Verdict) {\n    \
    match v {\n        \
        Verdict::Red { attribution, .. } => { let _ = attribution; }\n        \
        _ => {}\n    \
    }\n\
}\n\n\
pub fn llamada(v: Verdict) {\n    \
    por_match(v);\n\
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
fn borrar_el_uso_desde_un_match_es_review_no_clean() {
    let dir = fixture("patron-19eb");
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "dev@example.com"]);
    git(&dir, &["config", "user.name", "dev"]);
    write(&dir, "mcview.toml", TOML);
    write(&dir, "Cargo.toml", CARGO);
    write(&dir, "src/main.rs", "fn main() {}\n");
    write(&dir, "src/lib.rs", "pub mod otro;\npub mod tipos;\npub mod uso;\n");
    write(&dir, "src/tipos.rs", TIPOS);
    write(&dir, "src/otro.rs", OTRO);
    write(&dir, "src/uso.rs", USO_BASE);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "base"]);

    // Sin cambios: lista vacía y `clean`.
    let v = run_json(&dir, &["--diff", "HEAD", "--json"]);
    assert_eq!(v["lost_last_product_use"], serde_json::json!([]), "{v}");
    assert_eq!(v["verdict"], "clean", "{v}");

    // El retiro: el único uso de `Attribution::name` era el del `match`.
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
        "la evidencia es el `match` de la base: {v}"
    );
}
