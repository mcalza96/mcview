//! T-RUST-19BD (lado grafo): el tipo del receptor declarado en otro
//! archivo se completa contra retornos y campos de todo el crate, y
//! despacha firme solo al método del tipo resuelto por el `use`. Un
//! caso por fila de la tabla del ticket, con nombres sintéticos.

use std::collections::{BTreeMap, BTreeSet};

use mcview_extract::extract_rust_for_path;
use mcview_facts::{Config, FileFacts};
use mcview_graph::{build, Graph};

mod common;
use common::*;

fn config_rust() -> Config {
    let mut c = config(vec![("bin", vec!["crates/fx/src/uso.rs:arrancar".to_owned()])]);
    c.language = "rust".to_owned();
    c
}

fn grafo(files: &[(&str, &str)]) -> Graph {
    let map: BTreeMap<String, FileFacts> = files
        .iter()
        .map(|(rel, src)| {
            (
                (*rel).to_owned(),
                extract_rust_for_path(rel, src).expect("el fixture parsea"),
            )
        })
        .collect();
    build(&map, &config_rust())
}

fn firmes(g: &Graph, src: &str) -> BTreeSet<String> {
    g.strong_edges.get(src).cloned().unwrap_or_default()
}

fn aristas(g: &Graph, src: &str) -> BTreeSet<String> {
    g.edges.get(src).cloned().unwrap_or_default()
}

/// El id del símbolo `nombre` definido en `archivo` (línea según el AST,
/// sin depender de ella en el test).
fn id_de(g: &Graph, archivo: &str, nombre: &str) -> String {
    g.symbols
        .values()
        .find(|s| s.file == archivo && s.name == nombre)
        .map(|s| s.id())
        .unwrap_or_else(|| panic!("{archivo} no define {nombre}"))
}

const DEFINICIONES: &str = "pub struct Arca { pub n: i32 }\n\
impl Arca {\n    \
    pub fn nueva() -> Self { Arca { n: 0 } }\n    \
    pub fn meter(&self) -> i32 { self.n }\n    \
    pub fn balde(&self) -> Balde { Balde { n: 1 } }\n    \
    pub fn sin_uso(&self) -> i32 { 42 }\n\
}\n\
pub struct Balde { pub n: i32 }\n\
impl Balde {\n    \
    pub fn meter(&self) -> i32 { self.n + 1 }\n\
}\n\
pub fn hacer_balde() -> Balde { Balde { n: 2 } }\n";

const CAJA: &str = "use crate::definiciones::Arca;\n\
pub struct CajaArca { pub arca: Arca }\n\
pub struct DobleArca { pub caja: CajaArca }\n";

const USO: &str = "use crate::definiciones::{Arca, hacer_balde};\n\
use crate::caja::{CajaArca, DobleArca};\n\
\n\
pub fn a_param(p: Arca) -> i32 { p.meter() }\n\
pub fn b_ctor() -> i32 { let x = Arca::nueva(); x.meter() }\n\
pub fn c_sombra() -> i32 {\n    \
    let x = Arca::nueva();\n    \
    let _n = x.n;\n    \
    let x = hacer_balde();\n    \
    x.meter()\n\
}\n\
pub fn d_anotado() -> i32 { let x: Arca = Arca { n: 3 }; x.meter() }\n\
pub fn e_campo(c: &CajaArca) -> i32 { c.arca.meter() }\n\
pub fn f_campo_doble(d: &DobleArca) -> i32 { d.caja.arca.meter() }\n\
pub fn g_retorno(p: &Arca) -> i32 { let x = p.balde(); x.meter() }\n\
pub fn h_cadena(p: &Arca) -> i32 { p.balde().meter() }\n\
pub fn i_literal() -> i32 { let x = Arca { n: 1 }; x.meter() }\n\
pub fn arrancar() -> i32 {\n    \
    a_param(Arca { n: 0 })\n        \
        + b_ctor() + c_sombra() + d_anotado()\n        \
        + e_campo(&CajaArca { arca: Arca { n: 0 } })\n        \
        + f_campo_doble(&DobleArca { caja: CajaArca { arca: Arca { n: 0 } } })\n        \
        + g_retorno(&Arca::nueva()) + h_cadena(&Arca::nueva()) + i_literal()\n\
}\n";

const USO_REL: &str = "crates/fx/src/uso.rs";
const DEF_REL: &str = "crates/fx/src/definiciones.rs";

fn grafo_tabla() -> Graph {
    grafo(&[
        (DEF_REL, DEFINICIONES),
        ("crates/fx/src/caja.rs", CAJA),
        (USO_REL, USO),
    ])
}

#[test]
fn los_siete_casos_despachan_firme_solo_al_destino_esperado() {
    let g = grafo_tabla();
    let mut meters: Vec<&mcview_graph::Symbol> = g
        .symbols
        .values()
        .filter(|s| s.file == DEF_REL && s.name == "meter")
        .collect();
    meters.sort_by_key(|s| s.line);
    assert_eq!(meters.len(), 2, "{meters:?}");
    // El primer `meter` es el de `Arca` (su `impl` abre el archivo).
    let (arca_meter, balde_meter) = (meters[0].id(), meters[1].id());
    let casos: Vec<(&str, &str)> = vec![
        ("a_param", &arca_meter),
        ("b_ctor", &arca_meter),
        ("c_sombra", &balde_meter),
        ("d_anotado", &arca_meter),
        ("e_campo", &arca_meter),
        ("f_campo_doble", &arca_meter),
        ("g_retorno", &balde_meter),
        ("h_cadena", &balde_meter),
        ("i_literal", &arca_meter),
    ];
    let otra = |s: &str| {
        if s == arca_meter.as_str() {
            balde_meter.clone()
        } else {
            arca_meter.clone()
        }
    };
    for (funcion, esperado) in &casos {
        let src = id_de(&g, USO_REL, funcion);
        let f = firmes(&g, &src);
        assert!(
            f.contains(*esperado),
            "{funcion}: firme a {esperado}: firmes {f:?} débiles {:?}",
            aristas(&g, &src)
        );
        assert!(
            !aristas(&g, &src).contains(&otra(esperado)),
            "{funcion}: ninguna arista al homónimo {}: {:?}",
            otra(esperado),
            aristas(&g, &src)
        );
    }
}

#[test]
fn ningun_meter_usado_es_dead_pero_el_sin_uso_sigue_dead() {
    let g = grafo_tabla();
    let muertos = dead(&g);
    let meters: Vec<String> = g
        .symbols
        .values()
        .filter(|s| s.file == DEF_REL && s.name == "meter")
        .map(|s| s.id())
        .collect();
    assert_eq!(meters.len(), 2, "{meters:?}");
    for m in &meters {
        assert!(!muertos.contains(m), "{m} se usa y no es DEAD_CANDIDATE");
    }
    let sin_uso = id_de(&g, DEF_REL, "sin_uso");
    assert!(
        muertos.contains(&sin_uso),
        "un método de verdad sin uso sigue DEAD_CANDIDATE: {sin_uso}"
    );
}

const MODULO_A: &str = "pub struct Arca { pub n: i32 }\n\
impl Arca {\n    \
    pub fn nueva() -> Self { Arca { n: 0 } }\n    \
    pub fn meter(&self) -> i32 { self.n }\n\
}\n";

const MODULO_B: &str = "pub struct Arca { pub n: i32 }\n\
impl Arca {\n    \
    pub fn nueva() -> Self { Arca { n: 0 } }\n    \
    pub fn meter(&self) -> i32 { self.n + 9 }\n\
}\n";

#[test]
fn dos_arca_el_use_decide_y_sin_use_no_hay_firme() {
    let con_use = "use crate::a::Arca;\n\
\n\
pub fn arrancar() -> i32 { let x = Arca::nueva(); x.meter() }\n";
    let g = grafo(&[
        ("crates/fx/src/a.rs", MODULO_A),
        ("crates/fx/src/b.rs", MODULO_B),
        (USO_REL, con_use),
    ]);
    let src = id_de(&g, USO_REL, "arrancar");
    let esperado = id_de(&g, "crates/fx/src/a.rs", "meter");
    let otro = id_de(&g, "crates/fx/src/b.rs", "meter");
    assert!(
        firmes(&g, &src).contains(&esperado),
        "firme al `Arca` del `use`: {:?}",
        firmes(&g, &src)
    );
    assert!(
        !aristas(&g, &src).contains(&otro),
        "sin arista al homónimo del otro módulo: {:?}",
        aristas(&g, &src)
    );

    let sin_use = "pub fn arrancar() -> i32 { let x = Arca::nueva(); x.meter() }\n";
    let g = grafo(&[
        ("crates/fx/src/a.rs", MODULO_A),
        ("crates/fx/src/b.rs", MODULO_B),
        (USO_REL, sin_use),
    ]);
    let src = id_de(&g, USO_REL, "arrancar");
    let f = firmes(&g, &src);
    assert!(
        !f.contains(&id_de(&g, "crates/fx/src/a.rs", "meter"))
            && !f.contains(&id_de(&g, "crates/fx/src/b.rs", "meter")),
        "sin `use` que aclare no hay arista firme: {f:?}"
    );
}

const CON_PUSH: &str = "pub struct Arca { pub n: i32 }\n\
impl Arca {\n    \
    pub fn nueva() -> Self { Arca { n: 0 } }\n    \
    pub fn push(&self) -> i32 { self.n }\n\
}\n\
pub struct Balde { pub n: i32 }\n\
impl Balde {\n    \
    pub fn push(&self) -> i32 { self.n + 1 }\n\
}\n";

#[test]
fn vec_nuevo_no_crea_arista_hacia_un_push_del_proyecto() {
    let uso = "pub fn arrancar() -> i32 { let v = Vec::new(); v.push(1) }\n";
    let g = grafo(&[("crates/fx/src/tipos.rs", CON_PUSH), (USO_REL, uso)]);
    let src = id_de(&g, USO_REL, "arrancar");
    let e = aristas(&g, &src);
    assert!(
        !e.iter().any(|x| x.ends_with(":push")),
        "`Vec::push` no enlaza a ningún `push` del proyecto: {e:?}"
    );
}

const SOLO_SIN_METER: &str = "pub struct Balde { pub n: i32 }\n\
impl Balde {\n    \
    pub fn nueva() -> Self { Balde { n: 0 } }\n\
}\n\
pub struct Arca { pub n: i32 }\n\
impl Arca {\n    \
    pub fn meter(&self) -> i32 { self.n }\n\
}\n";

#[test]
fn el_tipo_sin_ese_metodo_no_firma_al_unico_homonimo() {
    // Candado de la regla de firmeza: `Balde` no tiene `meter`; que sea
    // el único `meter` del proyecto no lo convierte en destino.
    let uso = "use crate::tipos::Balde;\n\
\n\
pub fn arrancar() -> i32 { let x = Balde::nueva(); x.meter() }\n";
    let g = grafo(&[
        ("crates/fx/src/tipos.rs", SOLO_SIN_METER),
        (USO_REL, uso),
    ]);
    let src = id_de(&g, USO_REL, "arrancar");
    let unico = id_de(&g, "crates/fx/src/tipos.rs", "meter");
    assert!(
        !firmes(&g, &src).contains(&unico),
        "sin método en el tipo resuelto no hay firme (queda débil, como hoy): {:?}",
        aristas(&g, &src)
    );
}

const HACE_A: &str = "pub struct Arca { pub n: i32 }\n\
impl Arca {\n    \
    pub fn meter(&self) -> i32 { self.n }\n\
}\n\
pub fn hace() -> Arca { Arca { n: 0 } }\n";

const HACE_B: &str = "pub struct Balde { pub n: i32 }\n\
impl Balde {\n    \
    pub fn meter(&self) -> i32 { self.n + 9 }\n\
}\n\
pub fn hace() -> Balde { Balde { n: 0 } }\n";

#[test]
fn constructora_con_homonimos_sin_resolver_se_abstiene() {
    let uso = "use crate::a::*;\n\
use crate::b::*;\n\
\n\
pub fn arrancar() -> i32 { let x = hace(); x.meter() }\n";
    let g = grafo(&[
        ("crates/fx/src/a.rs", HACE_A),
        ("crates/fx/src/b.rs", HACE_B),
        (USO_REL, uso),
    ]);
    let src = id_de(&g, USO_REL, "arrancar");
    let f = firmes(&g, &src);
    assert!(
        !f.contains(&id_de(&g, "crates/fx/src/a.rs", "meter"))
            && !f.contains(&id_de(&g, "crates/fx/src/b.rs", "meter")),
        "dos `hace` sin resolver: ninguna firme: {f:?}"
    );
}

/// La cadena de un `let` sale de la ligadura anterior más cercana, no del
/// parámetro que ella tapa.
#[test]
fn un_let_encadenado_usa_la_ligadura_que_tapa_al_parametro() {
    let uso = "use crate::definiciones::{Arca, Balde};\n\
use crate::vuelta::hacer_vuelta;\n\
pub fn arrancar(p: Balde) -> i32 {\n    \
    let p = hacer_vuelta();\n    \
    let x = p.arca();\n    \
    let y = x.balde();\n    \
    let n = y.meter();\n    \
    n + x.meter()\n\
}\n\
pub fn sombra(p: Arca) -> i32 { let p = hacer_vuelta(); let x = p.balde(); x.meter() }\n";
    let vuelta = "use crate::definiciones::Arca;\n\
pub struct Vuelta { pub n: i32 }\n\
impl Vuelta {\n    \
    pub fn arca(&self) -> Arca { Arca { n: 1 } }\n    \
    pub fn balde(&self) -> Arca { Arca { n: 2 } }\n\
}\n\
pub fn hacer_vuelta() -> Vuelta { Vuelta { n: 0 } }\n";
    let g = grafo(&[
        (DEF_REL, DEFINICIONES),
        ("crates/fx/src/vuelta.rs", vuelta),
        (USO_REL, uso),
    ]);
    let mut meters: Vec<String> = g
        .symbols
        .values()
        .filter(|s| s.name == "meter")
        .map(|s| s.id())
        .collect();
    meters.sort_by_key(|id| g.symbols[id].line);
    let (de_arca, de_balde) = (&meters[0], &meters[1]);
    let f = firmes(&g, &id_de(&g, USO_REL, "arrancar"));
    assert!(f.contains(de_arca) && f.contains(de_balde), "cadena de tres `let`: {f:?}");
    let f = firmes(&g, &id_de(&g, USO_REL, "sombra"));
    assert!(
        f.contains(de_arca) && !f.contains(de_balde),
        "`p` es la `Vuelta` que tapa al parámetro: {f:?}"
    );
}

/// Con dos tipos homónimos, el método de uno no se le presta al otro.
#[test]
fn el_metodo_del_homonimo_no_firma() {
    let a = "pub struct Arca { pub n: i32 }\nimpl Arca { pub fn nueva() -> Self { Arca { n: 0 } } }\n";
    let b = "pub struct Arca { pub n: i32 }\nimpl Arca { pub fn solo_b(&self) -> i32 { 1 } }\n";
    let uso = "use crate::a::Arca;\npub fn arrancar() -> i32 { let x = Arca::nueva(); x.solo_b() }\n";
    let g = grafo(&[
        ("crates/fx/src/a.rs", a),
        ("crates/fx/src/b.rs", b),
        (USO_REL, uso),
    ]);
    let f = firmes(&g, &id_de(&g, USO_REL, "arrancar"));
    assert!(!f.contains(&id_de(&g, "crates/fx/src/b.rs", "solo_b")), "{f:?}");
}
