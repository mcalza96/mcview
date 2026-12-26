//! The impact answer keeps apart the files it reaches only by a liveness
//! link (a type keeps its trait methods alive): the type is used there, but
//! no use of the function was seen. Both lists together are the whole chain,
//! and a file reached both ways stays confirmed. Invented names.

use std::collections::BTreeMap;

use mcview_views::graph::{Graph, Symbol};
use mcview_views::orient::{impact_with_lines, ImpactRow, SymbolImpact};
use mcview_views::ProjectConfig;

const METODO: &str = "src/farol.rs:5:encender";
const TIPO: &str = "src/farol.rs:1:Farol";
const LLAMA: &str = "src/muelle.rs:3:atraca";
const GUARDA: &str = "src/bodega.rs:3:guarda";
const CIMA: &str = "src/puerto.rs:3:abre";

fn simbolo(id: &str) -> Symbol {
    let p: Vec<&str> = id.split(':').collect();
    let line: u32 = p[1].parse().expect("line");
    Symbol {
        id: id.to_owned(),
        name: p[2].to_owned(),
        kind: if id == TIPO { "type" } else { "function" }.to_owned(),
        file: p[0].to_owned(),
        line,
        end: line + 1,
    }
}

/// `usos`: (caller, callee) with a real site; `TIPO -> METODO` is the link.
fn impacto(usos: &[(&str, &str)]) -> SymbolImpact {
    let mut g = Graph {
        symbols: [METODO, TIPO, LLAMA, GUARDA, CIMA].map(simbolo).to_vec(),
        synthetic_call_order: BTreeMap::from([(TIPO.to_owned(), vec![(1, METODO.to_owned())])]),
        ..Default::default()
    };
    g.edges.entry(TIPO.to_owned()).or_default().push(METODO.to_owned());
    for (o, d) in usos {
        g.edges.entry((*o).to_owned()).or_default().push((*d).to_owned());
        g.call_order.entry((*o).to_owned()).or_default().push((4, (*d).to_owned()));
    }
    g.strong_edges = g.edges.clone();
    impact_with_lines(
        &g,
        &ProjectConfig::default(),
        &BTreeMap::new(),
        &|_: &str, _: u32, _: &str| false,
        &|_: &str, _: u32| String::new(),
        "src/farol.rs::encender",
    )
    .expect("resolves")
    .remove(0)
}

fn archivos(filas: &[ImpactRow]) -> Vec<&str> {
    let mut v: Vec<&str> = filas.iter().map(|r| r.file.as_str()).collect();
    v.sort_unstable();
    v
}

#[test]
fn lo_que_solo_usa_el_tipo_va_aparte_con_quien_lo_llama() {
    let imp = impacto(&[(LLAMA, METODO), (GUARDA, TIPO), (CIMA, GUARDA)]);
    assert_eq!(archivos(&imp.product), ["src/muelle.rs"], "{imp:?}");
    let t = imp.type_only.as_ref().expect("type_only");
    let aparte = archivos(&t.product);
    assert!(aparte.contains(&"src/bodega.rs") && aparte.contains(&"src/puerto.rs"), "{t:?}");
    assert!(!aparte.contains(&"src/muelle.rs"), "no file in both lists: {t:?}");
    assert_eq!((imp.product_total, t.product_total), (1, aparte.len()));
    assert_eq!(imp.product_files, ["src/muelle.rs"]);
}

#[test]
fn un_archivo_alcanzado_de_las_dos_formas_queda_confirmado_con_su_camino() {
    let imp = impacto(&[(LLAMA, METODO), (GUARDA, TIPO), (CIMA, GUARDA), (CIMA, LLAMA)]);
    assert_eq!(archivos(&imp.product), ["src/muelle.rs", "src/puerto.rs"], "{imp:?}");
    let cima = imp.product.iter().find(|r| r.file == "src/puerto.rs").expect("row");
    assert_eq!((cima.uses.as_str(), cima.distance), ("atraca", 2), "{cima:?}");
}

#[test]
fn sin_enlaces_en_la_cadena_no_hay_bloque() {
    let mut imp = impacto(&[(LLAMA, METODO)]);
    // The type itself is in the method's file: only that row may be apart.
    if let Some(t) = imp.type_only.take() {
        assert_eq!(archivos(&t.product), ["src/farol.rs"], "{t:?}");
    }
    assert_eq!(archivos(&imp.product), ["src/muelle.rs"], "{imp:?}");
}
