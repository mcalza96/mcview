//! Candado de T-RUST-19DM: `--diff` lista lo que perdió su último uso directo
//! de producto aunque el símbolo siga vivo por un homónimo, por un test, por
//! un `use` o por el `impl` de su propio tipo.
//!
//! Fixture real (git + el binario). En `main` la prueba compila y falla con
//! una aserción sobre `lost_last_product_use` (la clave no existe), no con un
//! error de import.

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

const A: &str = "pub fn f() {}\n\n\
pub fn g() {}\n\n\
pub fn h() {}\n\n\
pub fn rec() {\n    rec();\n}\n\n\
pub struct T;\n\n\
impl T {\n    \
    pub fn a(&self) {\n        self.b();\n    }\n\n    \
    pub fn b(&self) {}\n}\n\n\
pub fn llama_b(t: &T) {\n    t.b();\n}\n\n\
#[cfg(test)]\nmod tests {\n    use super::*;\n\n    fn t() {\n        f();\n        g();\n        crate::c::arranque();\n    }\n}\n";

const B: &str = "pub fn f() {}\n";

// `arranque` es de producto pero solo la alcanzan los tests (el caso #2060):
// llama a `f`, a `llama_b` (que llama a `b`) y a `h`; el homónimo `b::f` sigue
// vivo desde producto.
const C: &str = "use crate::a::h;\n\n\
pub fn arranque() {\n    \
    crate::a::f();\n    \
    crate::a::llama_b(&crate::a::T);\n    \
    crate::b::f();\n    \
    h();\n}\n";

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
fn a_last_product_use_lost_is_listed_even_with_a_live_homonym() {
    let dir = fixture("lost-product-use");
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "dev@example.com"]);
    git(&dir, &["config", "user.name", "dev"]);
    write(&dir, "mcview.toml", TOML);
    write(&dir, "Cargo.toml", CARGO);
    write(&dir, "src/main.rs", "fn main() {}\n");
    write(&dir, "src/lib.rs", "pub mod a;\npub mod b;\npub mod c;\n");
    write(&dir, "src/a.rs", A);
    write(&dir, "src/b.rs", B);
    write(&dir, "src/c.rs", C);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "base"]);

    // El retiro: producto deja de llamar a `f` y a `h`, y `llama_b` deja de
    // llamar a `b`. El homónimo `b::f` sigue llamado; el `use` de `h` sigue;
    // el test sigue llamando a `f` y `g`; `a` sigue llamando a `b` desde su
    // propio impl.
    write(
        &dir,
        "src/c.rs",
        "use crate::a::h;\n\npub fn arranque() {\n    crate::a::llama_b(&crate::a::T);\n    crate::b::f();\n}\n",
    );
    write(
        &dir,
        "src/a.rs",
        &A.replace("pub fn llama_b(t: &T) {\n    t.b();\n}", "pub fn llama_b(t: &T) {\n    let _ = t;\n}")
            .replace("pub fn rec() {\n    rec();\n}", "pub fn rec() {}"),
    );

    let v = run_json(&dir, &["--diff", "HEAD", "--json"]);
    assert!(
        v["lost_last_product_use"].is_array(),
        "lost_last_product_use: {v}"
    );
    let mut lost: Vec<(&str, &str)> = v["lost_last_product_use"]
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
    lost.sort();
    // `f` y `h` de a.rs (el `b::f` homónimo sigue vivo) y `b` (solo lo llama
    // el impl de su propio tipo). Ni `g` (solo test), ni `T` (solo tipo), ni
    // `rec` (solo se llama a sí misma).
    assert_eq!(
        lost,
        [("b", "src/a.rs"), ("f", "src/a.rs"), ("h", "src/a.rs")],
        "{v}"
    );
    let b = v["lost_last_product_use"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["symbol"] == "b")
        .unwrap();
    assert_eq!(b["base_uses"], 1, "un uso firme de producto en la base: {v}");
    assert_eq!(b["head_uses"], 0, "{v}");
    assert!(
        b["evidence_lines"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l.as_str().unwrap().starts_with("src/a.rs:")),
        "la evidencia es archivo:línea de la base: {v}"
    );

    // No queda `clean`.
    assert_eq!(v["verdict"], "review", "{v}");
    assert!(
        v["signals"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s.as_str().unwrap().contains("last direct product use")),
        "{v}"
    );

    // Sin pérdidas: la misma base otra vez ⇒ lista vacía y `clean`.
    git(&dir, &["checkout", "--", "."]);
    let v = run_json(&dir, &["--diff", "HEAD", "--json"]);
    assert_eq!(v["lost_last_product_use"], serde_json::json!([]), "{v}");
    assert_eq!(v["verdict"], "clean", "{v}");
}
