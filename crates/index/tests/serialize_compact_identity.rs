//! T-RUST-19AY candado (a): el texto guardado por archivo no cambia.
//!
//! La recolección serializa ahora directo a la forma compacta. Este lock
//! recorre cada fuente de fixture bajo `crates/*/tests`, la extrae y exige
//! que la serialización nueva sea byte a byte igual a la de main:
//! `compact_value(to_string_pretty(..))`.

use mcview_extract::cache::compact_value;
use mcview_extract::{extract_for_path, facts_json};
use std::path::{Path, PathBuf};

fn fuentes(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut rutas: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    rutas.sort();
    for p in rutas {
        if p.is_dir() {
            fuentes(&p, out);
        } else if p.is_file() {
            out.push(p);
        }
    }
}

#[test]
fn direct_compact_is_byte_identical_to_pretty_then_compact() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut fixtures: Vec<PathBuf> = Vec::new();
    for entrada in std::fs::read_dir(raiz.join("crates")).expect("crates/") {
        let tests = entrada.expect("entrada").path().join("tests");
        if tests.is_dir() {
            fuentes(&tests, &mut fixtures);
        }
    }
    fixtures.sort();

    let mut revisados = 0usize;
    for path in fixtures {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(src) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let rel = path
            .strip_prefix(&raiz)
            .expect("fixture under the workspace")
            .to_string_lossy()
            .replace('\\', "/");
        let Some(facts) = extract_for_path(&rel, src) else {
            continue;
        };
        let value = facts_json(&facts);
        let via_main = compact_value(
            &serde_json::to_string_pretty(&value).expect("facts always serialize"),
        );
        let directo = serde_json::to_string(&value).expect("facts always serialize");
        assert_eq!(directo, via_main, "bytes distintos en {rel}");
        revisados += 1;
    }
    assert!(revisados > 0, "no se revisó ningún fixture");
    eprintln!("fixtures revisados: {revisados}");
}
