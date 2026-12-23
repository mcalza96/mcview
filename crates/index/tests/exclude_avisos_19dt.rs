//! T-RUST-19DT: el índice poda `[exclude].dirs` en sus tres formas a la vez
//! (nombre simple, nombre con barra final, ruta), avisa por stderr de la
//! entrada que no calza y el aviso no cambia los hechos.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

mod common;
use common::hechos_y_avisos;

struct TempRoot(PathBuf);

impl TempRoot {
    fn new(tag: &str) -> TempRoot {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "mcview-index-exclude-{tag}-{}-{nanos}",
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

fn keys(facts: &[u8]) -> Vec<String> {
    let map: BTreeMap<String, serde_json::Value> =
        serde_json::from_slice(facts).expect("los hechos son un mapa JSON");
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
fn poda_las_tres_formas_y_avisa_una_vez_sin_tocar_los_hechos() {
    let root = TempRoot::new("formas");
    proyecto_formas(root.path());
    let config = root.path().join("mcview.toml");
    std::fs::write(
        &config,
        "[project]\nname = \"t\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [exclude]\ndirs = [\"basura\", \"generado/\", \"crates/views/tests/golden/\", \"no-existe/\"]\n",
    )
    .expect("config");

    let (facts, stderr) = hechos_y_avisos(root.path(), &[]);
    assert_eq!(
        keys(&facts),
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
        stderr.contains("warning: [exclude].dirs: \"no-existe/\" matches no folder"),
        "el aviso dice que no calzó en inglés: {stderr}"
    );

    // Sin la entrada que sobra, los hechos son idénticos byte a byte.
    std::fs::write(
        &config,
        "[project]\nname = \"t\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [exclude]\ndirs = [\"basura\", \"generado/\", \"crates/views/tests/golden/\"]\n",
    )
    .expect("config sin sobrantes");
    let (facts2, _) = hechos_y_avisos(root.path(), &[]);
    assert_eq!(facts, facts2, "el aviso no cambia los hechos");
}
