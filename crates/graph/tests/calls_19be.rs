//! T-RUST-19BE (lado grafo): cada sitio de llamada queda registrado con
//! la resolución del punto de decisión, y coincide con la arista del
//! grafo (firme o débil) del mismo sitio. Nombres sintéticos.

use std::collections::{BTreeMap, BTreeSet};

use mcview_extract::extract_rust_for_path;
use mcview_facts::{Config, FileFacts};
use mcview_graph::{build, CallSite, Graph};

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

fn id_de(g: &Graph, archivo: &str, nombre: &str) -> String {
    g.symbols
        .values()
        .find(|s| s.file == archivo && s.name == nombre)
        .map(|s| s.id())
        .unwrap_or_else(|| panic!("{archivo} no define {nombre}"))
}

fn sitios_de(g: &Graph, owner: &str) -> Vec<CallSite> {
    g.call_sites.get(owner).cloned().unwrap_or_default()
}

/// La fila de la llamada `name` de `owner` en la primera línea donde
/// aparece; para sitios repetidos en la misma línea ver `filas`.
fn fila(g: &Graph, owner: &str, name: &str) -> CallSite {
    sitios_de(g, owner)
        .into_iter()
        .find(|r| r.name == name)
        .unwrap_or_else(|| panic!("{owner} no registra llamada a {name}"))
}

const DEFINICIONES: &str = "pub struct Tela { pub n: i32 }\n\
impl Tela {\n    \
    pub fn nueva() -> Self { Tela { n: 0 } }\n    \
    pub fn medir(&self) -> i32 { self.n }\n    \
    pub fn medirse(&self) -> i32 { self.n }\n    \
    pub fn otra(&self) -> i32 { self.medirse() }\n\
}\n\
pub struct Mesa { pub n: i32 }\n\
impl Mesa {\n    \
    pub fn medir(&self) -> i32 { self.n + 1 }\n\
}\n\
pub fn objetivo() -> i32 { 7 }\n\
pub fn hacer_tela() -> Tela { Tela { n: 2 } }\n\
pub fn hacer_mesa() -> Mesa { Mesa { n: 3 } }\n\
pub fn fantasma() -> i32 { 1 }\n\
pub trait Medidor { fn medida(&self) -> i32; }\n\
pub fn dyn_medidor(m: &dyn Medidor) -> i32 { m.medida() }\n\
pub struct Par(pub i32);\n\
pub enum Color { Rgb(i32, i32, i32), Gris }\n";

const CAJA: &str = "use crate::definiciones::Tela;\n\
pub struct CajaTela { pub tela: Tela }\n\
pub fn fantasma() -> i32 { 2 }\n";

const USO: &str = "use crate::definiciones::{Tela, hacer_tela, hacer_mesa};\n\
use crate::caja::CajaTela;\n\
\n\
pub fn por_anotacion() -> i32 { let x: Tela = Tela { n: 3 }; x.medir() }\n\
pub fn por_constructor() -> i32 { let x = Tela::nueva(); x.medir() }\n\
pub fn por_retorno() -> i32 { let x = hacer_tela(); x.medir() }\n\
pub fn por_campo(c: &CajaTela) -> i32 { c.tela.medir() }\n\
pub fn por_patron(c: CajaTela) -> i32 { let CajaTela { tela } = c; tela.medir() }\n\
pub fn por_ruta() -> i32 { crate::definiciones::objetivo() }\n\
pub fn ambiguo() -> i32 { fantasma() }\n\
pub fn ayudante_unico() -> i32 { 5 }\n\
pub fn por_nombre_unico() -> i32 { ayudante_unico() }\n\
pub fn mismo_renglon() -> i32 { let a = hacer_tela(); let b = hacer_mesa(); a.medir() + b.medir() }\n\
pub fn sin_destino() -> i32 { let t = Tela::nueva(); t.teletransportar() }\n\
pub fn solo_llamadas(x: &CajaTela) -> i32 { let p = Par(3); let c = Color::Rgb(1, 2, 3); let s = Some(p.0 + x.tela.n); let _ = (p, c, s); hacer_tela().medir() + hacer_mesa().medir() }\n\
pub fn arrancar() -> i32 { 0 }\n";

const DEF_REL: &str = "crates/fx/src/definiciones.rs";
const USO_REL: &str = "crates/fx/src/uso.rs";

fn grafo_tabla() -> Graph {
    grafo(&[
        (DEF_REL, DEFINICIONES),
        ("crates/fx/src/caja.rs", CAJA),
        (USO_REL, USO),
    ])
}

#[test]
fn cada_resolucion_queda_registrada_con_su_destino() {
    let g = grafo_tabla();
    let tela_medir = {
        let mut v: Vec<&mcview_graph::Symbol> = g
            .symbols
            .values()
            .filter(|s| s.file == DEF_REL && s.name == "medir")
            .collect();
        v.sort_by_key(|s| s.line);
        // Tela (impl) y Mesa (impl); el trait usa otro nombre a propósito.
        assert_eq!(v.len(), 2, "{v:?}");
        v[0].id()
    };
    let casos: Vec<(&str, &str, bool)> = vec![
        ("por_anotacion", "annotation", true),
        ("por_constructor", "constructor", true),
        ("por_retorno", "return", true),
        ("por_campo", "annotation", true),
        ("por_patron", "field", true),
    ];
    for (fn_name, res, fuerte) in casos {
        let owner = id_de(&g, USO_REL, fn_name);
        let row = fila(&g, &owner, "medir");
        assert_eq!(row.resolution, res, "{fn_name}: {row:?}");
        assert_eq!(row.strong, fuerte, "{fn_name}: {row:?}");
        assert_eq!(row.targets, vec![tela_medir.clone()], "{fn_name}: {row:?}");
        let rt = row.receiver_type.as_deref().unwrap_or("");
        assert!(rt.ends_with("Tela"), "{fn_name} receptor: {rt}");
    }
    // Ruta escrita calificada: exacta por módulo, firme.
    let owner = id_de(&g, USO_REL, "por_ruta");
    let row = fila(&g, &owner, "objetivo");
    assert_eq!(row.resolution, "qualified-path", "{row:?}");
    assert!(row.strong && row.targets.len() == 1, "{row:?}");
    // self dentro del impl.
    let owner = id_de(&g, DEF_REL, "otra");
    let row = fila(&g, &owner, "medirse");
    assert_eq!(row.resolution, "self", "{row:?}");
    assert!(row.strong, "{row:?}");
    // dyn Trait: despacho por trait al método declarado.
    let owner = id_de(&g, DEF_REL, "dyn_medidor");
    let row = fila(&g, &owner, "medida");
    assert_eq!(row.resolution, "trait", "{row:?}");
    assert_eq!(row.targets, vec![id_de(&g, DEF_REL, "medida")], "{row:?}");
}

#[test]
fn varios_por_nombre_y_sin_destino() {
    let g = grafo_tabla();
    let owner = id_de(&g, USO_REL, "ambiguo");
    let row = fila(&g, &owner, "fantasma");
    assert_eq!(row.resolution, "by-name-only", "{row:?}");
    assert!(!row.strong, "{row:?}");
    let mut targets = row.targets.clone();
    targets.sort();
    let mut esperados = vec![
        id_de(&g, DEF_REL, "fantasma"),
        id_de(&g, "crates/fx/src/caja.rs", "fantasma"),
    ];
    esperados.sort();
    assert_eq!(targets, esperados, "{row:?}");
    // Sin símbolo con ese nombre: el sitio se lista igual, sin destino.
    let owner = id_de(&g, USO_REL, "sin_destino");
    let row = fila(&g, &owner, "teletransportar");
    assert_eq!(row.resolution, "unresolved", "{row:?}");
    assert!(row.targets.is_empty() && row.weak_targets.is_empty(), "{row:?}");
}

#[test]
fn dos_llamadas_al_mismo_metodo_en_un_renglon_no_deciden() {
    // Sonda del ticket: dos receptores diferidos de tipos distintos en
    // la misma línea. El grafo se abstiene (tipos > 1) y ambas filas
    // quedan por nombre con los dos destinos, sin receptor afirmado.
    let g = grafo_tabla();
    let owner = id_de(&g, USO_REL, "mismo_renglon");
    let filas: Vec<CallSite> = sitios_de(&g, &owner)
        .into_iter()
        .filter(|r| r.name == "medir")
        .collect();
    assert_eq!(filas.len(), 2, "{filas:?}");
    for row in &filas {
        assert_eq!(row.resolution, "by-name-only", "{row:?}");
        assert_eq!(row.receiver_type, None, "{row:?}");
        assert!(!row.strong, "{row:?}");
        // Ambos impls: el reparto por nombre no acota al tipo de
        // ningún receptor.
        assert_eq!(row.targets.len() + row.weak_targets.len(), 2, "{row:?}");
    }
    // Las llamadas a `medir` no firman (los constructores de la misma
    // línea sí, y no son este sitio).
    let firmes = g.strong_edges.get(&owner).cloned().unwrap_or_default();
    for row in &filas {
        for t in &row.targets {
            assert!(!firmes.contains(t), "medir firma desde la sonda: {t}");
        }
    }
}

/// Ronda 1 (rework): `--calls` lists only actual invocations — type
/// qualifiers, struct literals and bare reads are graph uses, not
/// calls — and a firm row never carries the weak `by-name-only` label.
#[test]
fn solo_llamadas_reales_y_by_name_only_nunca_firme() {
    let g = grafo_tabla();
    for rows in g.call_sites.values() {
        for row in rows {
            assert!(
                row.resolution != "by-name-only" || !row.strong,
                "by-name-only firme: {row:?}"
            );
        }
    }
    let nombres = |owner: &str| -> Vec<String> {
        sitios_de(&g, owner).into_iter().map(|r| r.name).collect()
    };
    // Anotación `: Tela` y literal `Tela { .. }` no son llamadas.
    let owner = id_de(&g, USO_REL, "por_anotacion");
    assert_eq!(nombres(&owner), vec!["medir".to_owned()]);
    // El calificador `Tela` de `Tela::nueva()` tampoco.
    let owner = id_de(&g, USO_REL, "por_constructor");
    assert_eq!(nombres(&owner), vec!["nueva".to_owned(), "medir".to_owned()]);
    // Destino único en el mismo archivo: firme vía la ruta de módulo que
    // el extractor ya resolvió, pero no `by-name-only`.
    let owner = id_de(&g, USO_REL, "por_nombre_unico");
    let row = fila(&g, &owner, "ayudante_unico");
    assert_eq!(row.resolution, "qualified-path", "{row:?}");
    assert!(row.strong && row.targets.len() == 1, "{row:?}");
}

/// Rework ronda 1 (PO): tuple constructors are not calls in Rust —
/// neither a same-file-style `Some(x)`, a cross-file tuple struct
/// `Par(3)` resolved to a type symbol, nor a cross-file tuple variant
/// `Color::Rgb(..)` with no symbol. A type in the signature and a
/// field read (`x.tela.n`) add no rows either; only the two real
/// invocations (and their receiver calls) remain.
#[test]
fn constructores_de_tupla_no_son_llamadas() {
    let g = grafo_tabla();
    let owner = id_de(&g, USO_REL, "solo_llamadas");
    let nombres: Vec<String> = sitios_de(&g, &owner).into_iter().map(|r| r.name).collect();
    let mut ordenadas = nombres.clone();
    ordenadas.sort();
    assert_eq!(
        ordenadas,
        vec![
            "hacer_mesa".to_owned(),
            "hacer_tela".to_owned(),
            "medir".to_owned(),
            "medir".to_owned(),
        ],
        "{nombres:?}"
    );
}

/// Rework ronda 1 (PO): when the name has a single definition the
/// label is `unique-name` (firm, not counted as `by-name-only`); a
/// name split among homonyms stays `by-name-only` and weak. Exercised
/// on the non-Rust dispatch (`refer_sin_rust`, Python fixture).
#[test]
fn destino_unico_por_nombre_es_unique_name() {
    let map = hechos_python(vec![
        (
            "a.py",
            "def ayudante_unico():\n    return 1\n\ndef comun():\n    return 2\n",
        ),
        (
            "b.py",
            "def comun():\n    return 3\n\ndef principal():\n    a = ayudante_unico()\n    return a + comun()\n",
        ),
    ]);
    let g = build(&map, &config_python());
    let owner = id_de(&g, "b.py", "principal");
    let row = fila(&g, &owner, "ayudante_unico");
    assert_eq!(row.resolution, "unique-name", "{row:?}");
    assert!(row.strong, "{row:?}");
    assert_eq!(row.targets, vec![id_de(&g, "a.py", "ayudante_unico")], "{row:?}");
    let row = fila(&g, &owner, "comun");
    assert_eq!(row.resolution, "by-name-only", "{row:?}");
    assert!(!row.strong && row.targets.len() == 2, "{row:?}");
}

#[test]
fn los_sitios_coinciden_con_las_aristas_y_excluyen_sinteticas() {
    let g = grafo_tabla();
    // Candado (a): todo destino listado es arista del grafo, y todo
    // destino firme listado es arista firme, para el mismo dueño.
    for (owner, rows) in &g.call_sites {
        let aristas: BTreeSet<String> = g.edges.get(owner).cloned().unwrap_or_default();
        let firmes: BTreeSet<String> =
            g.strong_edges.get(owner).cloned().unwrap_or_default();
        for row in rows {
            for t in row.targets.iter().chain(row.weak_targets.iter()) {
                assert!(aristas.contains(t), "{owner} -> {t} fuera de edges");
            }
            if row.strong {
                for t in &row.targets {
                    assert!(firmes.contains(t), "{owner} -> {t} firme sin arista firme");
                }
            }
        }
    }
    // Las aristas sintéticas trait→impl que la vivacidad agrega no son
    // llamadas: el trait no es dueño de ningún sitio.
    let trait_id = id_de(&g, DEF_REL, "Medidor");
    assert!(
        !g.call_sites.contains_key(&trait_id),
        "el trait no registra sitios: {:?}",
        g.call_sites.get(&trait_id)
    );
    // Orden de aparición: en `mismo_renglon` las dos filas `medir`
    // conservan el orden escrito (primero la de `a`, después la de `b`)
    // y ninguna línea retrocede dentro de `por_constructor` (ctor
    // antes que la llamada al método).
    let owner = id_de(&g, USO_REL, "por_constructor");
    let nombres: Vec<String> = sitios_de(&g, &owner)
        .into_iter()
        .map(|r| r.name)
        .collect();
    // Entre los sitios del extractor hay calificadores de tipo; lo que
    // manda acá es que la llamada al constructor precede a la del
    // método, como están escritas.
    let pos = |n: &str| nombres.iter().position(|x| x == n).unwrap_or(usize::MAX);
    assert!(pos("nueva") < pos("medir"), "{nombres:?}");
}
