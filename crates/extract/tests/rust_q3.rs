//! T-RUST-04Q3: precision classes over one invented fixture (invernadero).
//!
//! Contract under test is the extractor's facts (`ref_sites`) read as
//! plain values: on main each class below falls as an assertion on the
//! result (missing site or `path == ""`), never as an exception. Classes:
//! * (a) types in type position / enum qualifier paths are sites;
//! * (b) an associated const as method receiver (`Self::CLAVES_T`) resolves;
//! * (c) trait-indicated receivers: `impl Trait` parameter, `for` over
//!   `&mut [&mut dyn Trait]`, `let` with `dyn Trait` annotation, and a
//!   `RefCell<dyn Trait>` field reached through `self.f.borrow()`;
//! * (d) an absolute cross-crate call in a file the grammar only partly
//!   parses still yields its site (an `ERROR` node must not discard the
//!   whole file), plus a clean-file lock for the same shape.
//!
//! Names are invented (invernadero theme); no production symbol appears.

use mcview_extract::{extract_rust, extract_rust_for_path};

fn sites_named<'a>(
    facts: &'a mcview_facts::FileFacts,
    name: &str,
) -> Vec<&'a mcview_facts::RefSite> {
    facts.ref_sites.iter().filter(|r| r.name == name).collect()
}

fn sites_on_line<'a>(
    facts: &'a mcview_facts::FileFacts,
    line: u32,
) -> Vec<&'a mcview_facts::RefSite> {
    facts.ref_sites.iter().filter(|r| r.line == line).collect()
}

const INVERNADERO: &str = r#"pub enum Temporal {
    Lluvia,
    Sol,
}

pub struct Medidor {
    pub clima: Temporal,
}

pub fn clima_de(t: &Temporal) -> Temporal {
    Temporal::Sol
}

pub fn clasifica(t: Temporal) -> u32 {
    match t {
        Temporal::Lluvia => 1,
        Temporal::Sol => 2,
    }
}

pub const CLAVES: &[&str] = &["a", "b"];

pub fn es_clave(x: &str) -> bool {
    match Some(x) {
        Some(et) if CLAVES.contains(&et) => true,
        _ => false,
    }
}

pub struct Riego {
    pub caudal: u32,
}

impl Riego {
    pub const CLAVES_R: &[&str] = &["r"];
    pub fn propia(&self, x: &str) -> bool {
        Self::CLAVES_R.contains(&x)
    }
}

pub trait Regable {
    fn regar(&self) -> u32;
}

pub fn ronda_impl(t: &mut impl Regable) -> u32 {
    t.regar()
}

pub fn ronda_todos(r: &mut [&mut dyn Regable]) -> u32 {
    let mut total = 0;
    for x in r.iter_mut() {
        total += x.regar();
    }
    total
}

pub fn con_let(r: &dyn Regable) -> u32 {
    let s: &dyn Regable = r;
    s.regar()
}

pub struct Caja<'a> {
    pub regante: &'a std::cell::RefCell<dyn Regable>,
}

impl Regable for Caja<'_> {
    fn regar(&self) -> u32 {
        self.regante.borrow().regar()
    }
}

pub struct Contexto {
    pub regante: Box<dyn Regable>,
}

pub fn via_contexto(ctx: &Contexto) -> u32 {
    ctx.regante.regar()
}
"#;

#[test]
fn type_positions_and_enum_qualifiers_are_sites() {
    let facts = extract_rust(INVERNADERO).expect("invernadero parses");
    // Field type `clima: Temporal` (line 7): the struct field names the type.
    let en_campo: Vec<&mcview_facts::RefSite> = sites_named(&facts, "Temporal")
        .into_iter()
        .filter(|r| r.line == 7)
        .collect();
    assert_eq!(en_campo.len(), 1, "field type site, got {en_campo:?}");
    assert_eq!(en_campo[0].path, "Temporal", "same-file type, got {:?}", en_campo[0]);
    // Signature line 10 carries two type uses: the parameter
    // `t: &Temporal` and the return type `-> Temporal`.
    let en_firma: Vec<&mcview_facts::RefSite> = sites_named(&facts, "Temporal")
        .into_iter()
        .filter(|r| r.line == 10)
        .collect();
    assert_eq!(en_firma.len(), 2, "signature type sites, got {en_firma:?}");
    assert!(
        en_firma.iter().all(|r| r.path == "Temporal"),
        "same-file type, got {en_firma:?}"
    );
    // Enum qualifier in expression `Temporal::Sol` (line 11).
    let en_variante: Vec<&mcview_facts::RefSite> = sites_named(&facts, "Temporal")
        .into_iter()
        .filter(|r| r.line == 11)
        .collect();
    assert_eq!(en_variante.len(), 1, "variant qualifier site, got {en_variante:?}");
    assert_eq!(en_variante[0].path, "Temporal", "got {:?}", en_variante[0]);
    // Enum qualifier in a match pattern `Temporal::Lluvia` (line 16).
    let en_patron: Vec<&mcview_facts::RefSite> = sites_named(&facts, "Temporal")
        .into_iter()
        .filter(|r| r.line == 16)
        .collect();
    assert_eq!(en_patron.len(), 1, "pattern qualifier site, got {en_patron:?}");
    assert_eq!(en_patron[0].path, "Temporal", "got {:?}", en_patron[0]);
}

#[test]
fn const_receiver_guards_and_self_assoc_const() {
    let facts = extract_rust(INVERNADERO).expect("invernadero parses");
    // Plain const receiver in a match guard `CLAVES.contains(&et)` (line 25):
    // already a site since 04Q2 T0 — this locks the (b) shape itself.
    let en_guarda: Vec<&mcview_facts::RefSite> = sites_named(&facts, "CLAVES")
        .into_iter()
        .filter(|r| r.line == 25)
        .collect();
    assert_eq!(en_guarda.len(), 1, "guard const receiver site, got {en_guarda:?}");
    assert_eq!(en_guarda[0].path, "CLAVES", "same-file const, got {:?}", en_guarda[0]);
    // Associated const as receiver `Self::CLAVES_R.contains(&x)` (line 37):
    // `Self::` must resolve to the bare associated const in the same file.
    let propia: Vec<&mcview_facts::RefSite> = sites_named(&facts, "CLAVES_R")
        .into_iter()
        .filter(|r| r.line == 37)
        .collect();
    assert_eq!(propia.len(), 1, "Self assoc-const receiver site, got {propia:?}");
    assert_eq!(propia[0].path, "CLAVES_R", "got {:?}", propia[0]);
}

#[test]
fn trait_receivers_impl_trait_for_let_and_fields() {
    let facts = extract_rust(INVERNADERO).expect("invernadero parses");
    // `t: &mut impl Regable` parameter (line 46).
    let en_impl: Vec<&mcview_facts::RefSite> = sites_named(&facts, "regar")
        .into_iter()
        .filter(|r| r.line == 46)
        .collect();
    assert_eq!(en_impl.len(), 1, "impl-Trait receiver site, got {en_impl:?}");
    assert_eq!(en_impl[0].path, "Regable::regar", "got {:?}", en_impl[0]);
    // `for x in r.iter_mut()` over `&mut [&mut dyn Regable]` (line 52).
    let en_for: Vec<&mcview_facts::RefSite> = sites_named(&facts, "regar")
        .into_iter()
        .filter(|r| r.line == 52)
        .collect();
    assert_eq!(en_for.len(), 1, "for-element receiver site, got {en_for:?}");
    assert_eq!(en_for[0].path, "Regable::regar", "got {:?}", en_for[0]);
    // `let s: &dyn Regable = r; s.regar()` (line 59).
    let en_let: Vec<&mcview_facts::RefSite> = sites_named(&facts, "regar")
        .into_iter()
        .filter(|r| r.line == 59)
        .collect();
    assert_eq!(en_let.len(), 1, "let-dyn receiver site, got {en_let:?}");
    assert_eq!(en_let[0].path, "Regable::regar", "got {:?}", en_let[0]);
    // `self.regante.borrow().regar()` over a `RefCell<Box<dyn Regable>>`
    // field (line 68).
    let en_caja: Vec<&mcview_facts::RefSite> = sites_named(&facts, "regar")
        .into_iter()
        .filter(|r| r.line == 68)
        .collect();
    assert_eq!(en_caja.len(), 1, "RefCell field receiver site, got {en_caja:?}");
    assert_eq!(en_caja[0].path, "Regable::regar", "got {:?}", en_caja[0]);
    // `ctx.regante.regar()` over a `Box<dyn Regable>` field (line 77).
    let en_ctx: Vec<&mcview_facts::RefSite> = sites_named(&facts, "regar")
        .into_iter()
        .filter(|r| r.line == 77)
        .collect();
    assert_eq!(en_ctx.len(), 1, "struct-field receiver site, got {en_ctx:?}");
    assert_eq!(en_ctx[0].path, "Regable::regar", "got {:?}", en_ctx[0]);
}

const ABSOLUTA_CON_ERROR: &str = r#"pub fn gota(_s: &String) -> String {
    String::new()
}

pub fn padre() -> bool {
    let raw = String::new();
    let _ = gota(&raw);
    otro_crate::modulo::freno_x()
}
"#;

const ABSOLUTA_LIMPIA: &str = r#"pub fn padre() -> bool {
    otro_crate::modulo::freno_x()
}
"#;

#[test]
fn absolute_call_survives_a_grammar_error_elsewhere() {
    let facts = extract_rust_for_path("crates/demo/src/uso.rs", ABSOLUTA_CON_ERROR)
        .expect("parses with an ERROR node");
    let sites: Vec<&mcview_facts::RefSite> = sites_named(&facts, "freno_x")
        .into_iter()
        .filter(|r| r.line == 8)
        .collect();
    assert_eq!(sites.len(), 1, "absolute call site survives, got {sites:?}");
    assert_eq!(
        sites[0].path, "otro_crate::modulo::freno_x",
        "cross-crate absolute path, got {:?}",
        sites[0]
    );
}

#[test]
fn absolute_call_in_a_clean_file_is_a_site() {
    let facts = extract_rust_for_path("crates/demo/src/uso.rs", ABSOLUTA_LIMPIA)
        .expect("clean file parses");
    let sites = sites_named(&facts, "freno_x");
    assert_eq!(sites.len(), 1, "one absolute call site, got {sites:?}");
    assert_eq!(sites[0].path, "otro_crate::modulo::freno_x", "got {:?}", sites[0]);
}

#[test]
fn finales_stays_dead_counterweight() {
    // `finales` appears only in a comment and as a string key: never a site.
    let src = "pub fn finales() -> u32 { 3 }\n\
               pub fn cuenta() -> usize { /* finales en comentario */ let clave = \"finales\"; clave.len() }\n";
    let facts = extract_rust(src).expect("counterweight parses");
    assert!(
        sites_named(&facts, "finales").is_empty(),
        "comment/string mentions are never sites, got {:?}",
        sites_named(&facts, "finales")
    );
    let _ = sites_on_line(&facts, 2);
}
