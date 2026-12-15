//! Candados de T-RUST-19AA (sigue a 19V): `--status` avisa por stderr
//! cuando el `mcview.toml` declara menos raíces de las que `--init`
//! detecta hoy — convención (19V), API pública Python (19O) y
//! `build.rs`/bins de Rust (19S) — sin tocar el JSON de stdout.
//!
//! - Config vieja Next (declara 1 de 3 archivos de convención) ⇒ avisa
//!   en stderr y el stdout sigue siendo un array JSON parseable, sin la
//!   línea del aviso.
//! - Config vieja Python (1 raíz) con paquete de 3 `__init__` públicos
//!   ⇒ avisa.
//! - Rust con `build.rs` no declarado ⇒ avisa.
//! - Config al día (la que escribe `--init` hoy) ⇒ no avisa.
//! - El aviso nunca contamina stdout (JSON intacto, candado 4).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-cli-19v-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, rel: &str, content: &str) {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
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

/// Mini-Next: 3 archivos que el framework carga por convención.
fn write_next(dir: &Path) {
    write(
        dir,
        "package.json",
        "{\"name\": \"mini\", \"dependencies\": {\"next\": \"14.0.0\"}}",
    );
    for rel in [
        "app/page.tsx",
        "app/layout.tsx",
        "app/dashboard/page.tsx",
    ] {
        write(
            dir,
            rel,
            "export default function X() { return null; }\n",
        );
    }
}

/// Paquete Python con 3 `__init__.py` públicos: `pkg` reexporta
/// `foo`/`bar`, `pkg.sub1` reexporta `bar`, `pkg.sub2` reexporta `baz`.
/// `--init` deriva 9 raíces (archivos + superficies `archivo:Nombre`).
fn write_py_pkg(dir: &Path) {
    write(dir, "pyproject.toml", "[project]\nname = \"pkg\"\n");
    write(
        dir,
        "pkg/__init__.py",
        "from .a import foo\nfrom .sub1 import bar\n__all__ = [\"foo\", \"bar\"]\n",
    );
    write(dir, "pkg/a.py", "foo = 1\n");
    write(
        dir,
        "pkg/sub1/__init__.py",
        "from .b import bar\n__all__ = [\"bar\"]\n",
    );
    write(dir, "pkg/sub1/b.py", "bar = 2\n");
    write(
        dir,
        "pkg/sub2/__init__.py",
        "from .c import baz\n__all__ = [\"baz\"]\n",
    );
    write(dir, "pkg/sub2/c.py", "baz = 3\n");
}

/// Crate Rust con `build.rs`: `--init` deriva `src/main.rs` (bin) y
/// `build.rs:main` (el script ejecuta su `main` aunque no esté en `dirs`).
fn write_rs_crate(dir: &Path) {
    write(
        dir,
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    );
    write(dir, "src/main.rs", "fn main() {\n    println!(\"hi\");\n}\n");
    write(
        dir,
        "build.rs",
        "fn main() {\n    println!(\"cargo:rerun-if-changed=build.rs\");\n}\n",
    );
}

const AVISO: &str = "hoy se detectan";

#[test]
fn config_vieja_avisa_y_json_queda_intacto() {
    let dir = fixture("vieja");
    write_next(&dir);
    // Solo `app/dashboard/` declarado: 1 de 3 archivos de convención.
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"vieja\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"app/dashboard/\"]\nproduct_dirs = [\"app/dashboard/\"]\n",
    );
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "sale 0: {out} {err}");
    assert!(
        err.contains("mcview.toml declara 1 raíces, hoy se detectan 3"),
        "el aviso por stderr: {err:?}"
    );
    assert!(
        err.contains("mcview --init --json"),
        "sugiere la vista previa existente: {err:?}"
    );
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout sigue siendo JSON");
    assert!(v.is_array(), "stdout es el array de siempre: {out}");
    assert!(
        !out.contains(AVISO),
        "el aviso no contamina stdout: {out}"
    );
}

#[test]
fn config_vieja_python_avisa() {
    let dir = fixture("py-vieja");
    write_py_pkg(&dir);
    // 1 raíz declarada contra 9 derivadas (3 `__init__` públicos).
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"pkg\"\nroot = \".\"\n\n\
         [roots]\ndirs = [\"pkg/a.py\"]\nproduct_dirs = [\"pkg/a.py\"]\n",
    );
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "sale 0: {out} {err}");
    assert!(
        err.contains("mcview.toml declara 1 raíces, hoy se detectan 9"),
        "el aviso por stderr: {err:?}"
    );
    assert!(
        err.contains("mcview --init --json"),
        "sugiere la vista previa existente: {err:?}"
    );
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout sigue siendo JSON");
    assert!(v.is_array(), "stdout es el array de siempre: {out}");
    assert!(
        !out.contains(AVISO),
        "el aviso no contamina stdout: {out}"
    );
}

#[test]
fn config_vieja_rust_avisa() {
    let dir = fixture("rs-vieja");
    write_rs_crate(&dir);
    // `src/main.rs` declarado, `build.rs` fuera: 1 de 2.
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"src/main.rs\"]\nproduct_dirs = [\"src/main.rs\"]\n",
    );
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "sale 0: {out} {err}");
    assert!(
        err.contains("mcview.toml declara 1 raíces, hoy se detectan 2"),
        "el aviso por stderr: {err:?}"
    );
    assert!(
        err.contains("mcview --init --json"),
        "sugiere la vista previa existente: {err:?}"
    );
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout sigue siendo JSON");
    assert!(v.is_array(), "stdout es el array de siempre: {out}");
    assert!(
        !out.contains(AVISO),
        "el aviso no contamina stdout: {out}"
    );
}

#[test]
fn config_al_dia_no_avisa() {
    let dir = fixture("aldia");
    write_next(&dir);
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "sale 0: {out} {err}");
    assert!(
        !err.contains(AVISO),
        "con la config de hoy no hay aviso: {err:?}"
    );
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout sigue siendo JSON");
    assert!(v.is_array(), "stdout es el array de siempre: {out}");
}

#[test]
fn config_al_dia_rust_no_avisa() {
    let dir = fixture("rs-aldia");
    write_rs_crate(&dir);
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "sale 0: {out} {err}");
    assert!(
        !err.contains(AVISO),
        "con la config de hoy no hay aviso: {err:?}"
    );
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout sigue siendo JSON");
    assert!(v.is_array(), "stdout es el array de siempre: {out}");
}

#[test]
fn config_al_dia_python_no_avisa() {
    let dir = fixture("py-aldia");
    write_py_pkg(&dir);
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "sale 0: {out} {err}");
    assert!(
        !err.contains(AVISO),
        "con la config de hoy no hay aviso: {err:?}"
    );
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout sigue siendo JSON");
    assert!(v.is_array(), "stdout es el array de siempre: {out}");
}
