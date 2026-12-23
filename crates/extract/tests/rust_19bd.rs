//! T-RUST-19BD (lado extractor): el tipo del receptor declarado en
//! otro archivo viaja como cadena diferida (`deferred_receivers`) y el
//! archivo definidor exporta sus retornos (`fn_returns`); el grafo los
//! completa donde ve todo el crate. Nombres sintéticos con sufijo
//! `_bd`; nada compila un crate real.

use mcview_extract::extract_rust_for_path;
use mcview_facts::{FileFacts, ReceiverStep};

fn facts(rel: &str, src: &str) -> FileFacts {
    extract_rust_for_path(rel, src).expect("the fixture parses")
}

const DEFINICIONES: &str = "pub struct Arca { pub n: i32 }\n\
impl Arca {\n    \
    pub fn nueva() -> Self { Arca { n: 0 } }\n    \
    pub fn meter(&self) -> i32 { self.n }\n    \
    pub fn balde(&self) -> Balde { Balde { n: 1 } }\n\
}\n\
pub struct Balde { pub n: i32 }\n\
impl Balde {\n    \
    pub fn meter(&self) -> i32 { self.n + 1 }\n\
}\n\
pub fn hacer_balde() -> Balde { Balde { n: 2 } }\n";

const CAJA: &str = "use crate::definiciones::Arca;\n\
pub struct CajaArca { pub arca: Arca }\n\
pub struct DobleArca { pub caja: CajaArca }\n";

fn uso(extra: &str) -> String {
    format!(
        "use crate::definiciones::{{Arca, hacer_balde}};\n\
         use crate::caja::{{CajaArca, DobleArca}};\n{extra}"
    )
}

#[test]
fn los_retornos_declarados_viajan_con_dueno_y_tipo_qualificado() {
    let f = facts("crates/fx/src/definiciones.rs", DEFINICIONES);
    let nueva = f
        .fn_returns
        .iter()
        .find(|r| r.name == "nueva")
        .expect("`nueva` exporta su retorno");
    assert_eq!(nueva.owner, "Arca", "{:?}", f.fn_returns);
    assert_eq!(nueva.owner_path, "fx::definiciones::Arca");
    assert_eq!(nueva.type_name, "Arca");
    assert_eq!(nueva.type_path, "fx::definiciones::Arca");
    assert!(!nueva.wrapped);
    let libre = f
        .fn_returns
        .iter()
        .find(|r| r.name == "hacer_balde")
        .expect("`hacer_balde` exporta su retorno");
    assert_eq!(libre.owner, "");
    assert_eq!(libre.type_name, "Balde");
    assert_eq!(libre.type_path, "fx::definiciones::Balde");
    let balde = f
        .fn_returns
        .iter()
        .find(|r| r.name == "balde")
        .expect("`balde` exporta su retorno");
    assert_eq!(balde.owner, "Arca");
    assert_eq!(balde.type_path, "fx::definiciones::Balde");
    assert!(
        f.fn_returns.iter().all(|r| r.name != "meter"),
        "un retorno `i32` no tipa a ningún receptor: {:?}",
        f.fn_returns
    );
}

#[test]
fn constructor_importado_deja_cadena_asociada() {
    let f = facts(
        "crates/fx/src/uso.rs",
        &uso("pub fn b_ctor() -> i32 { let x = Arca::nueva(); x.meter() }\n"),
    );
    assert_eq!(f.deferred_receivers.len(), 1, "{:?}", f.deferred_receivers);
    let d = &f.deferred_receivers[0];
    assert_eq!(d.method, "meter");
    assert_eq!(d.receiver, "x");
    assert_eq!(
        d.steps,
        vec![ReceiverStep::AssocReturn {
            owner: "Arca".to_owned(),
            owner_path: "fx::definiciones::Arca".to_owned(),
            method: "nueva".to_owned(),
            unwrapped: false,
        }],
        "{d:?}"
    );
}

#[test]
fn la_sombra_deja_la_cadena_de_la_ultima_ligadura() {
    let f = facts(
        "crates/fx/src/uso.rs",
        &uso(
            "pub fn c_sombra() -> i32 {\n    \
             let x = Arca::nueva();\n    \
             let _n = x.n;\n    \
             let x = hacer_balde();\n    \
             x.meter()\n}\n",
        ),
    );
    assert_eq!(f.deferred_receivers.len(), 1, "{:?}", f.deferred_receivers);
    assert_eq!(
        f.deferred_receivers[0].steps,
        vec![ReceiverStep::FreeReturn {
            name: "hacer_balde".to_owned(),
            module: "fx::definiciones".to_owned(),
            unwrapped: false,
        }],
        "{:?}",
        f.deferred_receivers[0]
    );
}

#[test]
fn el_campo_importado_y_el_doble_dejan_raiz_y_campos() {
    let f = facts(
        "crates/fx/src/uso.rs",
        &uso(
            "pub fn e_campo(c: &CajaArca) -> i32 { c.arca.meter() }\n\
             pub fn f_doble(d: &DobleArca) -> i32 { d.caja.arca.meter() }\n",
        ),
    );
    assert_eq!(f.deferred_receivers.len(), 2, "{:?}", f.deferred_receivers);
    assert_eq!(f.deferred_receivers[0].receiver, "");
    assert_eq!(
        f.deferred_receivers[0].steps,
        vec![
            ReceiverStep::Root {
                name: "CajaArca".to_owned(),
                path: "fx::caja::CajaArca".to_owned(),
            },
            ReceiverStep::Field { field: "arca".to_owned(), index: None },
        ],
        "{:?}",
        f.deferred_receivers[0]
    );
    assert_eq!(
        f.deferred_receivers[1].steps,
        vec![
            ReceiverStep::Root {
                name: "DobleArca".to_owned(),
                path: "fx::caja::DobleArca".to_owned(),
            },
            ReceiverStep::Field { field: "caja".to_owned(), index: None },
            ReceiverStep::Field { field: "arca".to_owned(), index: None },
        ],
        "{:?}",
        f.deferred_receivers[1]
    );
    let caja = facts("crates/fx/src/caja.rs", CAJA);
    assert!(
        caja.decl_fields.iter().any(|d| d.owner == "CajaArca"
            && d.module == "fx::caja"
            && d.field == "arca"
            && d.type_path == "fx::definiciones::Arca"),
        "el campo viaja declarado: {:?}",
        caja.decl_fields
    );
}

#[test]
fn el_retorno_de_metodo_y_la_cadena_directa_dejan_paso_de_metodo() {
    let f = facts(
        "crates/fx/src/uso.rs",
        &uso(
            "pub fn g_retorno(p: &Arca) -> i32 { let x = p.balde(); x.meter() }\n\
             pub fn h_cadena(p: &Arca) -> i32 { p.balde().meter() }\n",
        ),
    );
    assert_eq!(f.deferred_receivers.len(), 2, "{:?}", f.deferred_receivers);
    let esperado = vec![
        ReceiverStep::Root {
            name: "Arca".to_owned(),
            path: "fx::definiciones::Arca".to_owned(),
        },
        ReceiverStep::MethodReturn { method: "balde".to_owned(), unwrapped: false },
    ];
    assert_eq!(f.deferred_receivers[0].steps, esperado, "{:?}", f.deferred_receivers[0]);
    assert_eq!(f.deferred_receivers[0].receiver, "x");
    assert_eq!(f.deferred_receivers[1].steps, esperado, "{:?}", f.deferred_receivers[1]);
    assert_eq!(f.deferred_receivers[1].receiver, "");
}

#[test]
fn el_literal_importado_deja_raiz() {
    let f = facts(
        "crates/fx/src/uso.rs",
        &uso("pub fn i_literal() -> i32 { let x = Arca { n: 1 }; x.meter() }\n"),
    );
    assert_eq!(f.deferred_receivers.len(), 1, "{:?}", f.deferred_receivers);
    assert_eq!(
        f.deferred_receivers[0].steps,
        vec![ReceiverStep::Root {
            name: "Arca".to_owned(),
            path: "fx::definiciones::Arca".to_owned(),
        }],
        "{:?}",
        f.deferred_receivers[0]
    );
}

#[test]
fn vec_nuevo_no_difiere_y_la_clausura_sigue_sin_tipo() {
    let f = facts(
        "crates/fx/src/uso.rs",
        &uso(
            "pub fn con_vec() -> i32 { let v = Vec::new(); v.meter() }\n\
             pub fn con_clausura(cl: Vec<Arca>) -> i32 {\n    \
             cl.iter().map(|p| p.meter()).sum()\n}\n",
        ),
    );
    assert!(
        f.deferred_receivers.is_empty(),
        "`Vec::new` es externo y la clausura no tipa: {:?}",
        f.deferred_receivers
    );
}
