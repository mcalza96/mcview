//! Candados de T-RUST-19V: `--status` avisa por stderr cuando el
//! `mcview.toml` declara menos raíces de convención que las que `--init`
//! detecta hoy, sin tocar el JSON de stdout.
//!
//! - Config vieja (declara 1 de 3 archivos de convención) ⇒ avisa en
//!   stderr y el stdout sigue siendo un array JSON parseable, sin la
//!   línea del aviso.
//! - Config al día (la que escribe `--init` hoy) ⇒ no avisa.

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

const AVISO: &str = "raíces de convención";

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
        err.contains("mcview.toml declara 1 raíces de convención, hoy se detectan 3"),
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
