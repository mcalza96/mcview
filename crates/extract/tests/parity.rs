//! T2 parity harness as a test: the Rust extractor over every `.py` file the
//! T-RUST-01 golden exports (`crates/facts/tests/golden/facts.json`), facts
//! compared field by field per file and in aggregate. Run it alone with:
//!
//! ```text
//! cargo test -p mcview-extract --test parity -- --nocapture
//! ```
//!
//! T-RUST-03C: el golden vive sobre el corpus congelado; los textos se leen
//! de ahí, no del árbol vivo: un cambio en un `.py` fuera del corpus no
//! mueve este test. T-RUST-12C: el corpus se mudó a `tests/corpus/` de este
//! crate cuando se borró el oráculo (`selfcheck/oracle/`).

mod common;
use common::*;

use mcview_extract::extract_for_path;
use mcview_facts::FileFacts;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn counts(f: &FileFacts) -> [usize; 6] {
    [
        f.symbols.len(),
        f.locales.len(),
        f.alias.len(),
        f.branches.len(),
        f.ref_sites.len(),
        f.decorators.len(),
    ]
}

#[test]
fn rust_facts_match_golden_exactly_per_file_and_in_aggregate() {
    let root = repo_root();
    let text = std::fs::read_to_string(root.join("crates/facts/tests/golden/facts.json"))
        .expect("golden facts.json from T-RUST-01");
    let golden: BTreeMap<String, FileFacts> =
        serde_json::from_str(&text).expect("golden parses as FileFacts");

    // T-RUST-03C: el golden vive sobre el corpus congelado, no sobre el
    // árbol vivo; el extractor se mide contra esos mismos textos.
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/corpus");
    let mut tot_golden = [0usize; 6];
    let mut tot_rust = [0usize; 6];
    for (file, want) in &golden {
        // T-RUST-14C (D-18): en disco el corpus va como `.py.txt`; la clave
        // del golden declara el lenguaje Python (la ruta `.py` que se pasa
        // al extractor), nunca la extensión del archivo local.
        let src = std::fs::read_to_string(corpus.join(format!("{file}.txt")))
            .unwrap_or_else(|e| panic!("read corpus file {file}: {e}"));
        let mut got = extract_for_path(file, &src)
            .unwrap_or_else(|| panic!("{file}: .py must dispatch"));
        // Determinism: a second run over the same text is identical.
        let again = extract_for_path(file, &src).expect("dispatch again");
        assert_eq!(got, again, "{file}: extraction is not deterministic");
        // T-RUST-19BE: el oráculo congelado no conoce la marca de llamada;
        // la cubren `python_facts.rs` y `calls_19be.rs`.
        for r in &mut got.ref_sites {
            r.is_call = false;
        }
        // T-RUST-19FG: el oráculo congelado tampoco conoce las marcas de
        // receptor (módulo ligado, conocido o desconocido) en `path`;
        // las cubren los candados de `valor_nombre_19fg.rs`. Los demás
        // campos del sitio se comparan exactos, como siempre.
        // T-RUST-19FJ: la marca del enlace de import tampoco está en el
        // oráculo; la cubren los candados de `import_explicito_19fj.rs`.
        // T-RUST-19GT: la marca de la sentencia de import dentro de una
        // función tampoco; la cubre `import_local_19gt.rs` (cli).
        for r in &mut got.ref_sites {
            if r.origin == mcview_facts::PY_IMPORT_STMT_ORIGIN
                || r.origin.starts_with("import+")
                || r.origin.starts_with("import~")
            {
                r.origin.clear();
            }
            if r.path.starts_with(mcview_facts::PY_MODULE_PATH_PREFIX)
                || r.path.starts_with(mcview_facts::PY_IMPORT_PATH_PREFIX)
                || r.path.starts_with(mcview_facts::KNOWN_RECEIVER_PATH_PREFIX)
                || r.path.starts_with(mcview_facts::UNKNOWN_RECEIVER_PATH_PREFIX)
            {
                r.path.clear();
            }
        }

        for i in 0..6 {
            tot_golden[i] += counts(want)[i];
            tot_rust[i] += counts(&got)[i];
        }
        assert_eq!(got.symbols, want.symbols, "{file}: symbols");
        assert_eq!(got.locales, want.locales, "{file}: locales");
        assert_eq!(got.alias, want.alias, "{file}: alias");
        assert_eq!(got.branches, want.branches, "{file}: branches");
        assert_eq!(got.ref_sites, want.ref_sites, "{file}: ref_sites");
        assert_eq!(got.decorators, want.decorators, "{file}: decorators");
    }
    eprintln!(
        "parity files={} golden symbols={} locales={} alias={} branches={} ref_sites={} decorators={}",
        golden.len(), tot_golden[0], tot_golden[1], tot_golden[2], tot_golden[3], tot_golden[4], tot_golden[5]
    );
    eprintln!(
        "parity files={} rust   symbols={} locales={} alias={} branches={} ref_sites={} decorators={}",
        golden.len(), tot_rust[0], tot_rust[1], tot_rust[2], tot_rust[3], tot_rust[4], tot_rust[5]
    );
    assert_eq!(tot_rust, tot_golden, "aggregate counts");
}
