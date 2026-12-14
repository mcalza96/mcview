//! Candados de T-RUST-18O: las dos señales que ordenan DEAD_CANDIDATE.
//!
//! Cada test corre el binario sobre un fixture sintético mínimo (patrón
//! de `parity.rs`: hermético, sin procesos salvo el propio binario).
//! Python porque el extracte resuelve `from sub.lib import …` sin
//! `__init__` (ver `write_dead_tree` en `parity.rs`).

use std::fs;
use std::path::PathBuf;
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

fn write_file(dir: &std::path::Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn write_toml(dir: &std::path::Path) {
    write_file(
        dir,
        "mcview.toml",
        "[project]\nname = \"mini\"\nroot = \".\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    );
}

fn run(dir: &std::path::Path, args: &[&str]) -> (i32, String, String) {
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

/// Filas de `--status DEAD_CANDIDATE --json` como (nombre, señal).
fn dead_rows(dir: &std::path::Path) -> Vec<(String, Option<String>)> {
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    v.as_array()
        .expect("arreglo")
        .iter()
        .map(|r| {
            (
                r["name"].as_str().unwrap().to_owned(),
                r["señal"].as_str().map(str::to_owned),
            )
        })
        .collect()
}

/// Cuerpos gemelos con ≥4 statements (el mínimo de duplicados): mismos
/// shapes, nombres y literales distintos.
const VIVA: &str = "def live_fn(items):\n    total = compute(items)\n    checked = verify(total)\n    if checked:\n        return total\n    return checked\n";
const MUERTA: &str = "def dead_copy(things):\n    suma = compute(things)\n    lista = verify(suma)\n    if lista:\n        return suma\n    return lista\n";

#[test]
fn copia_muerta_de_viva_senala_resto() {
    let dir = fixture("senal-resto");
    write_toml(&dir);
    write_file(
        &dir,
        "app/main.py",
        "from sub.lib import live_fn\ndef main():\n    live_fn()\n",
    );
    write_file(&dir, "sub/lib.py", &format!("{VIVA}\n{MUERTA}"));
    let rows = dead_rows(&dir);
    assert!(
        !rows.iter().any(|(n, _)| n == "live_fn"),
        "la viva no es candidata: {rows:?}"
    );
    let resto = rows.iter().find(|(n, _)| n == "dead_copy");
    assert_eq!(
        resto.map(|(_, s)| s.clone()),
        Some(Some("resto".to_owned())),
        "copia muerta de viva ⇒ resto: {rows:?}"
    );
}

#[test]
fn check_algo_sin_llamadas_senala_chequeo() {
    let dir = fixture("senal-chequeo");
    write_toml(&dir);
    write_file(&dir, "app/main.py", "def main():\n    return 1\n");
    write_file(
        &dir,
        "sub/val.py",
        "def check_algo(valor):\n    if valor:\n        return valor\n    return valor\n",
    );
    let rows = dead_rows(&dir);
    let chequeo = rows.iter().find(|(n, _)| n == "check_algo");
    assert_eq!(
        chequeo.map(|(_, s)| s.clone()),
        Some(Some("chequeo".to_owned())),
        "check_algo sin llamadas ⇒ chequeo: {rows:?}"
    );
}

#[test]
fn comun_sin_senal_no_cambia_de_orden_relativo() {
    let dir = fixture("senal-orden");
    write_toml(&dir);
    write_file(
        &dir,
        "app/main.py",
        "from sub.lib import live_fn\ndef main():\n    live_fn()\n",
    );
    write_file(&dir, "sub/lib.py", &format!("{VIVA}\n{MUERTA}"));
    write_file(
        &dir,
        "sub/val.py",
        "def check_algo(valor):\n    if valor:\n        return valor\n    return valor\n",
    );
    // Planas en archivos distintos: cuerpos únicos de 1 statement (bajo
    // el mínimo, nunca resto) y nombres neutros (nunca chequeo).
    write_file(&dir, "sub/a_plana.py", "def tarea_uno(x):\n    return x\n");
    write_file(&dir, "sub/z_plana.py", "def tarea_dos(x):\n    return x\n");
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    let filas: Vec<(String, Option<String>)> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["name"].as_str().unwrap().to_owned(),
                r["señal"].as_str().map(str::to_owned),
            )
        })
        .collect();
    let orden: Vec<&str> = filas.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        orden,
        vec!["dead_copy", "check_algo", "tarea_uno", "tarea_dos"],
        "resto y chequeo primero; las planas en orden de archivo: {filas:?}"
    );
    // Texto también marca (misma rama, mismo orden).
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("[resto]"), "marca resto en texto: {out}");
    assert!(out.contains("[chequeo]"), "marca chequeo en texto: {out}");
}

/// T-RUST-18S candado 1: `const` con doc 'must' ⇒ sin señal (regla 1:
/// solo funciones y métodos). Sigue siendo candidata, solo sin marca.
#[test]
fn const_con_doc_must_sin_senal() {
    // Fixture Rust mínimo (patrón `rust07e` en `parity.rs`): sin
    // `language = "rust"` los `.rs` ni se extraen.
    let dir = fixture("senal-const");
    write_file(
        &dir,
        "mcview.toml",
        "[project]\nname = \"fix18s\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"app/src/main.rs\"]\nproduct_dirs = [\"app/src/main.rs\"]\n",
    );
    write_file(
        &dir,
        "app/Cargo.toml",
        "[package]\nname = \"fix18s\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write_file(&dir, "app/src/main.rs", "mod limits;\nfn main() {\n}\n");
    write_file(
        &dir,
        "app/src/limits.rs",
        "/// must be configured before start.\npub const MAX_RETRIES: u32 = 5;\n",
    );
    let rows = dead_rows(&dir);
    let fila = rows.iter().find(|(n, _)| n == "MAX_RETRIES");
    assert!(fila.is_some(), "la const sigue candidata: {rows:?}");
    assert_eq!(
        fila.map(|(_, s)| s.clone()),
        Some(None),
        "const con doc 'must' sin señal: {rows:?}"
    );
}

/// T-RUST-18S candado 2: `test_rejects_x` ⇒ sin señal (regla 2: nombre
/// `test_*`, aunque su docstring diga 'must reject').
#[test]
fn test_rejects_x_sin_senal() {
    let dir = fixture("senal-test");
    write_toml(&dir);
    write_file(&dir, "app/main.py", "def main():\n    return 1\n");
    write_file(
        &dir,
        "sub/val.py",
        "def test_rejects_x(y):\n    \"\"\"must reject bad values.\"\"\"\n    if y:\n        return y\n    return None\n",
    );
    let rows = dead_rows(&dir);
    let fila = rows.iter().find(|(n, _)| n == "test_rejects_x");
    assert!(fila.is_some(), "el test sigue candidato: {rows:?}");
    assert_eq!(
        fila.map(|(_, s)| s.clone()),
        Some(None),
        "test_rejects_x sin señal: {rows:?}"
    );
}

/// T-RUST-18S candado 3: `check_x` sin llamadas ⇒ chequeo (el verdadero
/// se conserva).
#[test]
fn check_x_sin_llamadas_senala_chequeo() {
    let dir = fixture("senal-checkx");
    write_toml(&dir);
    write_file(&dir, "app/main.py", "def main():\n    return 1\n");
    write_file(
        &dir,
        "sub/val.py",
        "def check_x(valor):\n    if valor:\n        return valor\n    return valor\n",
    );
    let rows = dead_rows(&dir);
    let chequeo = rows.iter().find(|(n, _)| n == "check_x");
    assert_eq!(
        chequeo.map(|(_, s)| s.clone()),
        Some(Some("chequeo".to_owned())),
        "check_x sin llamadas ⇒ chequeo: {rows:?}"
    );
}
