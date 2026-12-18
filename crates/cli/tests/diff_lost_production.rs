//! Candado de T-RUST-19CQ: `--diff` lista lo que un retiro deja vivo solo
//! por tests, de punta a punta sobre un fixture git real.
//!
//! En `main` la prueba compila y falla con una aserción sobre
//! `perdieron_produccion` (la clave no existe), no con un error de import.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-diff-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn git(dir: &Path, args: &[&str]) -> String {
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
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn run(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(bin())
        .args(args)
        .current_dir(dir)
        .output()
        .expect("mcview binary runs");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn run_json(dir: &Path, args: &[&str]) -> Value {
    let (code, out, err) = run(dir, args);
    assert_eq!(code, 0, "stderr: {err}\nstdout: {out}");
    serde_json::from_str(&out).expect("JSON válido")
}

/// `app/main.py` es la única raíz de producto; `tests/` es raíz pero no
/// producto: lo que solo llama un test queda `ALIVE_NOT_PRODUCT`.
const TOML: &str = "[project]\nname = \"mini\"\nroot = \".\"\n\n\
     [roots]\ndirs = [\"app/main.py\", \"tests/\"]\nproduct_dirs = [\"app/\"]\n\n\
     [modules]\n\"App\" = [\"app/\", \"tests/\"]\n";

const CORE: &str = "def usada():\n    return 1\n\n\
def huerfana():\n    return 2\n\n\
def borrada():\n    return 3\n";

const MAIN: &str = "from core import borrada, huerfana, usada\n\n\
def main():\n    usada()\n    huerfana()\n    borrada()\n    return 0\n";

const TEST: &str = "from core import usada\n\n\
def test_usa():\n    return usada()\n";

#[test]
fn a_retirement_that_leaves_code_alive_only_by_tests_is_listed() {
    let dir = fixture("lost-production");
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "dev@example.com"]);
    git(&dir, &["config", "user.name", "dev"]);
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::create_dir_all(dir.join("tests")).unwrap();
    fs::write(dir.join("mcview.toml"), TOML).unwrap();
    fs::write(dir.join("app/core.py"), CORE).unwrap();
    fs::write(dir.join("app/main.py"), MAIN).unwrap();
    fs::write(dir.join("tests/test_core.py"), TEST).unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "base"]);

    // El retiro: main deja de llamar a usada, huerfana y borrada; borrada
    // se borra entera. El test sigue llamando a usada.
    fs::write(
        dir.join("app/core.py"),
        "def usada():\n    return 1\n\ndef huerfana():\n    return 2\n",
    )
    .unwrap();
    fs::write(dir.join("app/main.py"), "def main():\n    return 0\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "retiro"]);

    let v = run_json(&dir, &["--diff", "HEAD~1", "--json"]);
    assert!(
        v["perdieron_produccion"].is_array(),
        "perdieron_produccion: {v}"
    );
    let losses = v["perdieron_produccion"].as_array().unwrap();
    let names: Vec<&str> = losses.iter().map(|p| p["name"].as_str().unwrap()).collect();
    let usada = losses
        .iter()
        .find(|p| p["name"] == "usada")
        .unwrap_or_else(|| panic!("usada quedó viva solo por el test: {v}"));
    assert_eq!(usada["file"], "app/core.py");
    assert_eq!(usada["antes"], "ALIVE_PRODUCT");
    assert_eq!(usada["ahora"], "ALIVE_NOT_PRODUCT");

    // Lock (b): la que se borró entera no aparece; la que pasó a
    // DEAD_CANDIDATE sigue solo en huerfanos_nuevos.
    assert!(!names.contains(&"borrada"), "{v}");
    assert!(!names.contains(&"huerfana"), "{v}");
    let huerfanos: Vec<&str> = v["huerfanos_nuevos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["name"].as_str().unwrap())
        .collect();
    assert!(huerfanos.contains(&"huerfana"), "{v}");

    // La señal del veredicto y el texto de la CLI también la nombran.
    let signals = v["signals"].as_array().unwrap();
    assert!(
        signals
            .iter()
            .any(|s| s.as_str().unwrap().contains("usada (app/core.py)")),
        "{v}"
    );
    let (code, out, err) = run(&dir, &["--diff", "HEAD~1"]);
    assert_eq!(code, 0, "stderr: {err}");
    assert!(out.contains("quedaron vivos solo por tests"), "{out}");
    assert!(out.contains("usada"), "{out}");
}
