//! T-RUST-19DK de punta a punta: `self.m()` dentro de `impl T` resuelve al
//! `impl` de `T` aunque esté en otro archivo del crate, y el homónimo de otro
//! tipo no recibe el sitio.
//!
//! La fixture es la del ticket: `Workbench` con `impl` en `wb/mod.rs` y en
//! `wb/edit.rs`, y `Pane` con los mismos nombres de método en otro archivo.

mod common;
use common::*;

fn workspace(name: &str) -> std::path::PathBuf {
    let d = fixture(&format!("19dk-{name}"));
    let files = [
        (
            "Cargo.toml",
            "[package]\nname = \"fx-dk\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        ),
        (
            "src/wb/mod.rs",
            "pub mod edit;\npub mod pane;\n\npub struct Workbench;\n\nimpl Workbench {\n    pub fn reemplazar(&self) {\n        self.replace_text();\n    }\n}\n",
        ),
        (
            "src/wb/edit.rs",
            "use super::Workbench;\n\nimpl Workbench {\n    pub fn replace_text(&self) {}\n}\n",
        ),
        (
            "src/wb/pane.rs",
            "pub struct Pane;\n\nimpl Pane {\n    pub fn replace_text(&self) {}\n}\n",
        ),
        (
            "src/main.rs",
            "mod wb;\n\nfn main() {\n    let w = wb::Workbench;\n    w.reemplazar();\n}\n",
        ),
    ];
    for (p, t) in files {
        write(&d, p, t);
    }
    let (code, _, err) = run(&d, &["--init"]);
    assert_eq!(code, 0, "--init: {err}");
    d
}

#[test]
fn el_llamador_de_replace_text_es_firme_y_pane_no_lo_recibe() {
    let w = workspace("fixture");
    let edit = firm_users(&w, "src/wb/edit.rs");
    assert!(
        edit.iter().any(|u| u == "src/wb/mod.rs"),
        "self.replace_text() es firme al impl de Workbench en otro archivo: {edit:?}"
    );
    let pane = firm_users(&w, "src/wb/pane.rs");
    assert!(
        !pane.iter().any(|u| u == "src/wb/mod.rs"),
        "el homónimo Pane no recibe el sitio: {pane:?}"
    );
}
