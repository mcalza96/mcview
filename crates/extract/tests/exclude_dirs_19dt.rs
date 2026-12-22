//! T-RUST-19DT: el binario `mcview-extract` poda `[exclude].dirs` con las
//! mismas reglas que el índice (nombre simple, nombre con barra final, ruta),
//! avisa por stderr de la entrada que no calza y no cambia stdout ni el
//! código de salida.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

mod common;
use common::*;

struct TempRoot(PathBuf);

impl TempRoot {
    fn new(tag: &str) -> TempRoot {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "mcview-extract-exclude-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp root");
        TempRoot(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("parent");
    }
    std::fs::write(&path, body).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
}

/// (código, stdout, stderr) del binario sobre `root` con la config dada.
fn correr_binario(root: &Path, config: &Path) -> (i32, Vec<u8>, String) {
    let out = Command::new(bin())
        .arg(root)
        .arg(config)
        .output()
        .expect("run mcview-extract");
    (
        out.status.code().unwrap_or(-1),
        out.stdout,
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn keys(stdout: &[u8]) -> Vec<String> {
    let map: BTreeMap<String, serde_json::Value> =
        serde_json::from_slice(stdout).expect("stdout es un mapa JSON");
    map.keys().cloned().collect()
}

fn proyecto_formas(root: &Path) {
    write(root, "src/a.rs", "pub fn alfa() -> i32 { 1 }\n");
    write(root, "generado/gen.rs", "pub fn basura() -> i32 { 0 }\n");
    write(
        root,
        "sub/generado/gen.rs",
        "pub fn basura2() -> i32 { 0 }\n",
    );
    write(root, "modulo/basura/b.rs", "pub fn simple() -> i32 { 2 }\n");
    write(
        root,
        "crates/views/tests/golden/g.rs",
        "pub fn golden() -> i32 { 3 }\n",
    );
    write(
        root,
        "otro/crates/views/tests/golden/h.rs",
        "pub fn otro() -> i32 { 4 }\n",
    );
}

#[test]
fn poda_las_tres_formas_y_avisa_una_vez_sin_tocar_stdout() {
    let root = TempRoot::new("formas");
    proyecto_formas(root.path());
    let config = root.path().join("mcview.toml");
    std::fs::write(
        &config,
        "[project]\nname = \"t\"\nroot = \".\"\n\n\
         [exclude]\ndirs = [\"basura\", \"generado/\", \"crates/views/tests/golden/\", \"no-existe/\"]\n",
    )
    .expect("config");

    let (code, stdout, stderr) = correr_binario(root.path(), &config);
    assert_eq!(code, 0, "exit 0 (stderr: {stderr})");
    assert_eq!(
        keys(&stdout),
        vec![
            "otro/crates/views/tests/golden/h.rs".to_owned(),
            "src/a.rs".to_owned(),
        ],
        "el nombre simple, el nombre con barra y la ruta exacta salen; la copia en otro/ queda"
    );
    let avisos = stderr.matches("no-existe/").count();
    assert_eq!(
        avisos, 1,
        "una entrada que no calza avisa una vez: {stderr}"
    );
    assert!(
        stderr.contains("no calza"),
        "el aviso dice que no calzó: {stderr}"
    );

    // Sin la entrada que sobra, stdout es idéntico byte a byte.
    std::fs::write(
        &config,
        "[project]\nname = \"t\"\nroot = \".\"\n\n\
         [exclude]\ndirs = [\"basura\", \"generado/\", \"crates/views/tests/golden/\"]\n",
    )
    .expect("config sin sobrantes");
    let (code2, stdout2, stderr2) = correr_binario(root.path(), &config);
    assert_eq!(code2, 0, "exit 0 (stderr: {stderr2})");
    assert_eq!(stdout, stdout2, "el aviso no cambia stdout");
}
