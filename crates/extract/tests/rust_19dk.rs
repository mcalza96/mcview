//! T-RUST-19DK (lado extractor): `self.m()` dentro de `impl T` o
//! `impl Trait for T` viaja como `T::m`, igual que el receptor tipado de
//! 19CO, para que el grafo despache por dueño aunque el `impl` que define
//! `m` esté en otro archivo del crate.
//!
//! Candados:
//! (a) `impl T` inherente: `self.m()` nombra `T::m`, también con
//!     `(&self).m()`, `(*self).m()` y `(self).m()`;
//! (b) `impl Trait for T`: nombra `T::m`, no `Trait::m`;
//! (c) un `self.m()` dentro del cuerpo por defecto de un `trait` sigue
//!     nombrando el trait: ahí no hay tipo dueño.
//!
//! Nombres sintéticos (`_dk`); nada de este archivo compila un crate real.

use mcview_extract::extract_rust;
use mcview_facts::{FileFacts, RefSite};

fn facts(src: &str) -> FileFacts {
    extract_rust(src).expect("the fixture parses")
}

fn sites<'a>(facts: &'a FileFacts, name: &str) -> Vec<&'a RefSite> {
    facts.ref_sites.iter().filter(|r| r.name == name).collect()
}

const IMPL_INHERENTE: &str = r#"
pub struct Workbench_dk;
impl Workbench_dk {
    pub fn reemplazar(&self) {
        self.replace_text_dk();
    }
}
"#;

#[test]
fn candado_a_self_en_impl_inherente_nombra_el_tipo_del_impl() {
    let f = facts(IMPL_INHERENTE);
    let s = sites(&f, "replace_text_dk");
    assert_eq!(s.len(), 1, "un solo sitio: {s:?}");
    assert_eq!(
        s[0].path, "Workbench_dk::replace_text_dk",
        "el dueño sale del impl que contiene la llamada"
    );
    assert!(
        !s[0].lexico,
        "sigue siendo una llamada por receptor (04Q4)"
    );
}

const IMPL_ENVOLTORIOS: &str = r#"
pub struct Workbench_dk;
impl Workbench_dk {
    pub fn a(&self) {
        (&self).replace_text_dk();
    }
    pub fn b(&self) {
        (*self).replace_text_dk();
    }
    pub fn c(&self) {
        (self).replace_text_dk();
    }
}
"#;

#[test]
fn candado_a_referencia_desreferencia_y_parentesis_son_transparentes() {
    let f = facts(IMPL_ENVOLTORIOS);
    let s = sites(&f, "replace_text_dk");
    assert_eq!(s.len(), 3, "tres sitios: {s:?}");
    for site in s {
        assert_eq!(
            site.path, "Workbench_dk::replace_text_dk",
            "línea {}",
            site.line
        );
    }
}

const IMPL_TRAIT: &str = r#"
pub trait Editable_dk {
    fn editar_dk(&self);
}
pub struct Workbench_dk;
impl Editable_dk for Workbench_dk {
    fn editar_dk(&self) {
        self.replace_text_dk();
    }
}
"#;

#[test]
fn candado_b_self_en_impl_trait_nombra_el_tipo_no_el_trait() {
    let f = facts(IMPL_TRAIT);
    let s = sites(&f, "replace_text_dk");
    assert_eq!(s.len(), 1, "un solo sitio: {s:?}");
    assert_eq!(
        s[0].path, "Workbench_dk::replace_text_dk",
        "el dueño es el tipo del impl, no el trait"
    );
}

const TRAIT_POR_DEFECTO: &str = r#"
pub trait Editable_dk {
    fn editar_dk(&self) {
        self.replace_text_dk();
    }
}
"#;

#[test]
fn candado_c_self_en_un_trait_sigue_nombrando_el_trait() {
    let f = facts(TRAIT_POR_DEFECTO);
    let s = sites(&f, "replace_text_dk");
    assert_eq!(s.len(), 1, "un solo sitio: {s:?}");
    assert_eq!(
        s[0].path, "Editable_dk::replace_text_dk",
        "sin tipo dueño se conserva la conducta del trait"
    );
}
