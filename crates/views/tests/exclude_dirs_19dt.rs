//! T-RUST-19DT: el recorrido de `scan_mentions` (la vista `--reach`) poda con
//! la misma regla de `[exclude].dirs` que el índice.

use mcview_facts::DirExcludes;
use mcview_views::seams::{scan_mentions, DEFAULT_TOPE_BYTES};
use std::path::{Path, PathBuf};

mod common;
use common::*;

struct TempRoot(PathBuf);

impl TempRoot {
    fn new(tag: &str) -> TempRoot {
        let path = temp_base().join(format!(
            "mcview-views-exclude-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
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

#[test]
fn scan_mentions_poda_nombre_con_barra_y_ruta() {
    let root = TempRoot::new("seams");
    write(root.path(), "docs/guia.md", "usa alfa\n");
    write(root.path(), "generado/nota.md", "usa alfa\n");
    write(root.path(), "sub/generado/nota.md", "usa alfa\n");
    write(root.path(), "pkg/otro/nota.md", "usa alfa\n");
    write(root.path(), "otro/pkg/otro/nota.md", "usa alfa\n");

    let mut excludes = DirExcludes::new();
    excludes.declare("generado/");
    excludes.declare("pkg/otro/");
    let dirs = vec![root.path().display().to_string()];
    let mentions = scan_mentions(
        &["alfa".to_owned()],
        root.path(),
        &dirs,
        &mut excludes,
        DEFAULT_TOPE_BYTES,
    );

    let got: Vec<String> = mentions["alfa"].iter().cloned().collect();
    let colas: Vec<&str> = got
        .iter()
        .map(|p| {
            p.rsplit_once("mcview-views-exclude")
                .map(|(_, t)| t)
                .unwrap_or(p)
        })
        .collect();
    assert_eq!(
        got.len(),
        2,
        "solo quedan docs/guia.md y otro/pkg/otro/nota.md: {colas:?}"
    );
    assert!(
        got.iter().any(|p| p.ends_with("docs/guia.md")),
        "docs queda: {colas:?}"
    );
    assert!(
        got.iter().any(|p| p.ends_with("otro/pkg/otro/nota.md")),
        "la ruta exacta no poda una copia de la cola en otro lugar: {colas:?}"
    );
}
