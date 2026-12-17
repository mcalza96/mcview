//! T-RUST-19CO (lado extractor): el tipo del receptor de una variable local
//! se infiere de su constructor, de su anotación o de un parámetro, y una
//! llamada `x.m()` viaja como la ruta calificada `T::m` que el grafo ya
//! despacha por dueño (19BF) y módulo (19CI). Lo que no se sabe (reasignación,
//! sombra, genéricos, closures, tipos externos) sigue como hoy: sin ruta.
//!
//! Candados:
//! (a) `let ix = Store::open()?; ix.snapshot()` con un `snapshot` homónimo en
//!     otro tipo: el sitio nombra `Store::snapshot` y no al homónimo;
//! (b) igual con parámetro `ix: &Store` y con `let ix: Store = ..`;
//! (c) `let v = Vec::new(); v.push(1)` no tipa `v`: ningún sitio `Vec::push`;
//! (d) una variable reasignada con otro tipo no se tipa: sigue sin ruta.
//!
//! Nombres sintéticos (`_co`); nada de este archivo compila un crate real.

use mcview_extract::extract_rust;
use mcview_facts::{FileFacts, RefSite};

fn facts(src: &str) -> FileFacts {
    extract_rust(src).expect("the fixture parses")
}

fn sites<'a>(facts: &'a FileFacts, name: &str) -> Vec<&'a RefSite> {
    facts.ref_sites.iter().filter(|r| r.name == name).collect()
}

const CANDADO_A: &str = r#"
pub struct Store;
impl Store {
    pub fn open() -> Result<Store, String> { Ok(Store) }
    pub fn snapshot(&self) {}
}
pub struct Otra;
impl Otra {
    pub fn snapshot(&self) {}
}
pub fn usa() -> Result<(), String> {
    let ix = Store::open()?;
    ix.snapshot();
    Ok(())
}
"#;

#[test]
fn candado_a_constructor_tipa_el_receptor_y_no_al_homonimo() {
    let f = facts(CANDADO_A);
    let snaps = sites(&f, "snapshot");
    assert_eq!(snaps.len(), 1, "un solo sitio snapshot: {snaps:?}");
    assert_eq!(snaps[0].path, "Store::snapshot");
    assert!(
        !snaps[0].lexico,
        "el receptor tipado sigue siendo despacho, no lectura de local (04Q4)"
    );
}

const CANDADO_B: &str = r#"
pub struct Store;
impl Store {
    pub fn snapshot(&self) {}
}
pub fn por_parametro(ix: &Store) {
    ix.snapshot();
}
pub fn por_anotacion() {
    let ix: Store = Store;
    ix.snapshot();
}
pub fn por_parametro_mut(ix: &mut Store) {
    ix.snapshot();
}
"#;

#[test]
fn candado_b_parametro_y_anotacion_tipan_el_receptor() {
    let f = facts(CANDADO_B);
    let snaps = sites(&f, "snapshot");
    assert_eq!(snaps.len(), 3, "tres sitios snapshot: {snaps:?}");
    for s in snaps {
        assert_eq!(s.path, "Store::snapshot", "línea {}", s.line);
    }
}

const CANDADO_C: &str = r#"
pub struct Cosa;
impl Cosa {
    pub fn push(&self) {}
}
pub fn usa() {
    let v = Vec::new();
    v.push(1);
}
"#;

#[test]
fn candado_c_tipo_externo_no_tipa_el_receptor() {
    let f = facts(CANDADO_C);
    for s in sites(&f, "push") {
        assert!(
            s.path.is_empty(),
            "Vec::push no es una ruta del proyecto: {}",
            s.path
        );
    }
}

const CANDADO_D: &str = r#"
pub struct Store;
impl Store {
    pub fn open() -> Store { Store }
    pub fn snapshot(&self) {}
}
pub struct Otra;
impl Otra {
    pub fn open() -> Otra { Otra }
    pub fn snapshot(&self) {}
}
pub fn usa() {
    let mut ix = Store::open();
    ix = Otra::open();
    ix.snapshot();
}
"#;

#[test]
fn candado_d_reasignacion_no_tipa_el_receptor() {
    let f = facts(CANDADO_D);
    let snaps = sites(&f, "snapshot");
    assert_eq!(snaps.len(), 1, "un solo sitio snapshot: {snaps:?}");
    assert_eq!(
        snaps[0].path, "",
        "una variable reasignada con otro tipo sigue débil"
    );
}

const FUNCION_LIBRE: &str = r#"
pub struct Store;
impl Store {
    pub fn snapshot(&self) {}
}
pub fn fabrica() -> Result<Store, String> { Ok(Store) }
pub fn usa() -> Result<(), String> {
    let ix = fabrica()?;
    ix.snapshot();
    Ok(())
}
"#;

#[test]
fn funcion_libre_con_retorno_declarado_tipa_el_receptor() {
    let f = facts(FUNCION_LIBRE);
    let snaps = sites(&f, "snapshot");
    assert_eq!(snaps.len(), 1, "un solo sitio snapshot: {snaps:?}");
    assert_eq!(snaps[0].path, "Store::snapshot");
}

const MUT_LOCAL: &str = r#"
pub struct Store;
impl Store {
    pub fn open() -> Store { Store }
    pub fn snapshot(&self) {}
}
pub fn usa() {
    let mut ix = Store::open();
    ix.snapshot();
}
"#;

#[test]
fn mut_local_tambien_se_tipa() {
    let f = facts(MUT_LOCAL);
    let snaps = sites(&f, "snapshot");
    assert_eq!(snaps.len(), 1, "un solo sitio snapshot: {snaps:?}");
    assert_eq!(snaps[0].path, "Store::snapshot");
}

const CLOSURE_SOMBRA_FN: &str = r#"
pub struct Store;
impl Store {
    pub fn snapshot(&self) {}
}
pub fn fabrica() -> Store { Store }
pub fn usa() {
    let fabrica = || Store;
    let ix = fabrica();
    ix.snapshot();
}
"#;

#[test]
fn un_closure_que_sombra_la_funcion_no_tipa() {
    let f = facts(CLOSURE_SOMBRA_FN);
    let snaps = sites(&f, "snapshot");
    assert_eq!(snaps.len(), 1, "un solo sitio snapshot: {snaps:?}");
    assert_eq!(
        snaps[0].path, "",
        "la llamada a un closure no prueba el retorno de la fn homónima"
    );
}
