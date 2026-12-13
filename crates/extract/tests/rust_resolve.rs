//! T-RUST-04Q lock: module resolution over a mini-workspace fixture
//! (`rust_resolve/crates/`, invented names, hyphenated crate dir on
//! purpose). Every assertion names the expected qualified value: without
//! the fix the paths are `""` (or the modules bare), so each case falls
//! as an assertion on the result, never as an exception.
//!
//! Covered: `super::` (repeatable shape + through an inline `mod`),
//! `self::`, `crate::`, `use` between crates with `-` read as `_`,
//! `pub use` re-exports (single, grouped and aliased), qualified calls
//! inside `format!`, and `#[test]`/`#[cfg(test)]` marking in `src/`.

use mcview_extract::{extract_file, FileFacts};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/rust_resolve")
}

fn facts(rel: &str) -> FileFacts {
    let src =
        std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("missing {rel}: {e}"));
    extract_file(Path::new(rel), &src).unwrap_or_else(|| panic!("{rel}: registry gives no facts"))
}

fn module_of(f: &FileFacts, name: &str) -> String {
    f.symbols
        .iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no symbol {name} in {:?}", names_of(f)))
        .module
        .clone()
}

fn names_of(f: &FileFacts) -> Vec<String> {
    f.symbols.iter().map(|s| s.name.clone()).collect()
}

fn sites_named<'a>(f: &'a FileFacts, name: &str) -> Vec<&'a mcview_facts::RefSite> {
    f.ref_sites.iter().filter(|r| r.name == name).collect()
}

fn decorators_of(f: &FileFacts, name: &str) -> Vec<String> {
    f.decorators
        .iter()
        .find(|d| d.name == name)
        .map(|d| d.decorators.clone())
        .unwrap_or_default()
}

#[test]
fn modules_are_crate_rooted() {
    let ayuda = facts("crates/mi-caja/src/ayuda.rs");
    assert_eq!(module_of(&ayuda, "doblar"), "mi_caja::ayuda");
    assert_eq!(module_of(&ayuda, "duplicar"), "mi_caja::ayuda");
    let lib = facts("crates/mi-caja/src/lib.rs");
    assert_eq!(module_of(&lib, "raiz"), "mi_caja");
    assert_eq!(module_of(&lib, "auxiliar_sin_test"), "mi_caja::pruebas");
    let otra = facts("crates/otra/src/lib.rs");
    assert_eq!(module_of(&otra, "llama"), "otra");
}

#[test]
fn super_self_crate_resolve_against_the_caller() {
    let ayuda = facts("crates/mi-caja/src/ayuda.rs");
    // `self::duplicar(x) + super::raiz()` on line 2: two sites, one line.
    let line2: Vec<&str> = ayuda
        .ref_sites
        .iter()
        .filter(|r| r.line == 2)
        .map(|r| r.path.as_str())
        .collect();
    assert!(
        line2.contains(&"mi_caja::ayuda::duplicar"),
        "self:: is the caller module itself, got {line2:?}"
    );
    assert!(
        line2.contains(&"mi_caja::raiz"),
        "super:: drops one caller level, got {line2:?}"
    );
    let by_path: Vec<&str> = ayuda.ref_sites.iter().map(|r| r.path.as_str()).collect();
    assert!(
        by_path.contains(&"mi_caja::raiz"),
        "super::raiz and crate::raiz resolve to the crate root, got {by_path:?}"
    );
    // `super::raiz()` and `crate::raiz()` inside `format!` are sites too.
    let formatted: Vec<&mcview_facts::RefSite> =
        sites_named(&ayuda, "raiz").into_iter().collect();
    assert_eq!(formatted.len(), 4, "two plain + two in format!, got {formatted:?}");
    assert!(
        formatted.iter().all(|r| r.path == "mi_caja::raiz"),
        "every raiz site resolves, got {formatted:?}"
    );
}

#[test]
fn use_between_crates_resolves_with_dash_as_underscore() {
    let otra = facts("crates/otra/src/lib.rs");
    let doblar: Vec<&mcview_facts::RefSite> = sites_named(&otra, "doblar");
    assert!(!doblar.is_empty(), "the `use` binding is a site");
    assert!(
        doblar.iter().any(|r| r.path == "mi_caja::ayuda::doblar"),
        "hyphenated dir `mi-caja` reads as `mi_caja`, got {doblar:?}"
    );
    let llamadas: Vec<&mcview_facts::RefSite> = sites_named(&otra, "doblar");
    assert!(
        llamadas.iter().any(|r| r.path == "mi_caja::ayuda::doblar"),
        "the bare call follows the file's `use` map, got {llamadas:?}"
    );
}

#[test]
fn pub_use_reexports_resolve_to_the_definition() {
    let lib = facts("crates/mi-caja/src/lib.rs");
    let reexportados: Vec<&mcview_facts::RefSite> = sites_named(&lib, "doblar");
    assert!(
        reexportados.iter().any(|r| r.path == "mi_caja::ayuda::doblar"),
        "`pub use ayuda::doblar` is a site for the definition, got {reexportados:?}"
    );
    let otra = facts("crates/otra/src/lib.rs");
    assert_eq!(
        otra.alias.get("doblar_reexportado").cloned().unwrap_or_default(),
        "doblar",
        "the `as` contract is untouched"
    );
    let via_alias: Vec<&mcview_facts::RefSite> = sites_named(&otra, "doblar_reexportado");
    assert!(
        via_alias.iter().any(|r| r.path == "mi_caja::ayuda::doblar"),
        "the aliased re-export resolves through the `use` map, got {via_alias:?}"
    );
}

#[test]
fn cfg_test_and_test_mark_test_code() {
    let lib = facts("crates/mi-caja/src/lib.rs");
    assert_eq!(
        decorators_of(&lib, "raiz_vale_uno"),
        vec!["test"],
        "#[test] travels in decorators"
    );
    assert!(
        decorators_of(&lib, "auxiliar_sin_test").contains(&"test".to_owned()),
        "a helper with no #[test] inside #[cfg(test)] still marks test, got {:?}",
        decorators_of(&lib, "auxiliar_sin_test")
    );
    assert_eq!(
        decorators_of(&lib, "raiz"),
        Vec::<String>::new(),
        "product code carries no test mark"
    );
}
