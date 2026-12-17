//! Candado de T-RUST-19CC: `--diff` muestra solo las aristas firmes NUEVAS
//! hacia símbolos que la base ya llamaba desde varios lugares, con
//! `--fan-in` moviendo el umbral.
//!
//! Fixture real (git + el binario): la rama agrega una llamada a una función
//! con 6 llamadores y otra a una con 1. En `main` la prueba compila y falla
//! con una aserción sobre `new_edges` (la clave no existe), no con un error
//! de import.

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

const CORE: &str = "def shared():\n    return 1\n\n\
def lonely():\n    return 2\n\n\
def c1():\n    return shared()\n\n\
def c2():\n    return shared()\n\n\
def c3():\n    return shared()\n\n\
def c4():\n    return shared()\n\n\
def c5():\n    return shared()\n\n\
def c6():\n    return shared()\n\n\
def l1():\n    return lonely()\n";

const NUEVO: &str = "from core import lonely, shared\n\n\
def caller_shared():\n    return shared()\n\n\
def caller_lonely():\n    return lonely()\n";

#[test]
fn diff_lists_only_new_edges_into_shared_symbols() {
    let dir = fixture("new-edges");
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "dev@example.com"]);
    git(&dir, &["config", "user.name", "dev"]);
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    fs::write(dir.join("app/core.py"), CORE).unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    let base = git(&dir, &["rev-parse", "HEAD"]);

    // La rama: una llamada a `shared` (6 llamadores) y otra a `lonely` (1).
    fs::write(dir.join("app/nuevo.py"), NUEVO).unwrap();

    // Por defecto (--fan-in 5) solo aparece la de 6 llamadores.
    let v = run_json(&dir, &["--diff", &base, "--json"]);
    let edges = v["new_edges"].as_array();
    assert_eq!(edges.map(Vec::len), Some(1), "new_edges: {v}");
    let edge = &edges.unwrap()[0];
    assert_eq!(edge["callers"], 6, "fan-in de la base: {edge}");
    assert!(
        edge["target"].as_str().unwrap().ends_with(":shared"),
        "destino: {edge}"
    );

    // La sección de texto existe y no nombra a `lonely`.
    let (code, out, err) = run(&dir, &["--diff", &base]);
    assert_eq!(code, 0, "stderr: {err}");
    assert!(out.contains("NEW EDGES INTO SHARED SYMBOLS"), "{out}");
    assert!(!out.contains(":lonely"), "{out}");

    // --fan-in 1: entran las dos, ordenadas por llamadores.
    let v = run_json(&dir, &["--diff", &base, "--fan-in", "1", "--json"]);
    let edges = v["new_edges"].as_array().expect("new_edges array");
    assert_eq!(edges.len(), 2, "new_edges: {v}");
    assert_eq!(edges[0]["callers"], 6, "{v}");
    assert_eq!(edges[1]["callers"], 1, "{v}");

    // Lock (b): sin aristas nuevas no aparece la sección.
    fs::remove_file(dir.join("app/nuevo.py")).unwrap();
    let (code, out, err) = run(&dir, &["--diff", &base]);
    assert_eq!(code, 0, "stderr: {err}");
    assert!(!out.contains("NEW EDGES INTO SHARED SYMBOLS"), "{out}");
    let v = run_json(&dir, &["--diff", &base, "--json"]);
    assert_eq!(v["new_edges"], serde_json::json!([]), "{v}");
}
