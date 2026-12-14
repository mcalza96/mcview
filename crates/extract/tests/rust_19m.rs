//! T-RUST-19M (lado extractor): `impl Trait for T` registra el trait y
//! clap `value_parser` nombra una función viva.
//!
//! Candados de extracción (rojos en main por aserción):
//! (a) un método de `impl syn::visit::Visit for T` deja `impl_methods` con
//! `trait_name = "Visit"`; (b) un `impl` inherente no registra nada;
//! (c) `#[arg(value_parser = "valida")]` emite un sitio que resuelve;
//! (d) un string cualquiera con el mismo nombre fuera de un atributo no
//! revive (paridad con el candado 2 del 18G).

use mcview_extract::extract_rust;

fn sites_named<'a>(
    facts: &'a mcview_facts::FileFacts,
    name: &str,
) -> Vec<&'a mcview_facts::RefSite> {
    facts.ref_sites.iter().filter(|r| r.name == name).collect()
}

const IMPL_EXTERNO: &str = r#"use syn::visit::Visit;

pub struct Colector {
    pub vistos: u32,
}

impl<'ast> Visit<'ast> for Colector {
    fn visit_expr(&mut self, nodo: &'ast syn::Expr) {
        self.vistos += 1;
        let _ = nodo;
    }
}
"#;

const IMPL_INHERENTE: &str = r#"pub struct Caja {
    pub n: u32,
}

impl Caja {
    pub fn doblar(&mut self) {
        self.n *= 2;
    }
}
"#;

const CLAP_PARSER: &str = r#"use clap::Parser;

fn valida_nivel(s: &str) -> Result<String, String> {
    Ok(s.to_owned())
}

#[derive(Parser)]
pub struct Args {
    #[arg(value_parser = "valida_nivel")]
    pub nivel: String,
}
"#;

const CLAP_SENUEL0: &str = r#"use clap::Parser;

#[derive(Parser)]
pub struct CajaSenuelo {
    #[arg(default_value = "alto")]
    pub alto: String,
}

/// valida_senuelo en prosa y en otro atributo: no es uso.
#[doc = "valida_senuelo"]
pub fn valida_senuelo(s: &str) -> Result<String, String> {
    let etiqueta = "valida_senuelo";
    let _ = etiqueta;
    Ok(s.to_owned())
}
"#;

#[test]
fn el_impl_externo_registra_el_trait() {
    let facts = extract_rust(IMPL_EXTERNO).expect("impl externo parsea");
    assert_eq!(
        facts.impl_methods.len(),
        1,
        "el metodo de impl Trait deja un registro: {:?}",
        facts.impl_methods
    );
    let m = &facts.impl_methods[0];
    assert_eq!(m.name, "visit_expr", "el metodo es visit_expr: {m:?}");
    assert_eq!(m.trait_name, "Visit", "el trait es Visit: {m:?}");
    assert!(
        !m.trait_path.is_empty(),
        "la ruta del trait no queda vacia: {m:?}"
    );
}

#[test]
fn el_impl_inherente_no_registra_nada() {
    let facts = extract_rust(IMPL_INHERENTE).expect("impl inherente parsea");
    assert!(
        facts.impl_methods.is_empty(),
        "el inherente no es impl de trait: {:?}",
        facts.impl_methods
    );
}

#[test]
fn el_value_parser_de_clap_emite_sitio() {
    let facts = extract_rust(CLAP_PARSER).expect("clap parsea");
    let sitios = sites_named(&facts, "valida_nivel");
    assert_eq!(
        sitios.len(),
        1,
        "solo el value_parser la nombra y basta: {sitios:?}"
    );
    assert!(
        !sitios[0].path.is_empty(),
        "la ruta resuelve en el mismo archivo: {sitios:?}"
    );
}

#[test]
fn el_string_fuera_de_clap_no_revive() {
    let facts = extract_rust(CLAP_SENUEL0).expect("clap senuelo parsea");
    let sitios = sites_named(&facts, "valida_senuelo");
    assert!(
        sitios.is_empty(),
        "ni el doc ni el literal ni el default_value la reviven: {sitios:?}"
    );
}
