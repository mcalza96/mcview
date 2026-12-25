//! Homónimos entre scripts JavaScript: la declaración propia gana, el
//! miembro de un valor no es la variable suelta de otro script, y el
//! global de otro script sí se alcanza pelado o por `window`.

mod common;
use common::*;

use mcview_graph::build;

const OTRO: &str = "class Lampara {}\nfunction encender() {}\n";

/// `true` si algo de `uso.js` queda unido a `nombre` de `otro.js`.
fn une(uso: &str, nombre: &str) -> bool {
    let g = build(
        &hechos_por_ruta(vec![("otro.js", OTRO), ("uso.js", uso)]),
        &config(vec![]),
    );
    let destino = g
        .symbols
        .values()
        .find(|s| s.file == "otro.js" && s.name == nombre)
        .map(|s| s.id())
        .expect("otro.js define el nombre");
    let desde_simbolo = g.edges.iter().any(|(origen, destinos)| {
        g.symbols[origen].file == "uso.js" && destinos.contains(&destino)
    });
    let desde_archivo = g
        .module_refs
        .get("uso.js")
        .is_some_and(|destinos| destinos.contains(&destino));
    desde_simbolo || desde_archivo
}

#[test]
fn la_declaracion_propia_gana_al_homonimo_de_otro_script() {
    assert!(!une(
        "class Lampara {}\nfunction uso() {\n  return new Lampara();\n}\n",
        "Lampara"
    ));
}

#[test]
fn el_miembro_de_un_valor_no_es_la_suelta_de_otro_script() {
    assert!(!une("function uso(v) {\n  return v.encender();\n}\n", "encender"));
}

#[test]
fn el_global_de_otro_script_se_alcanza_pelado() {
    assert!(une("function uso() {\n  return encender();\n}\n", "encender"));
}

#[test]
fn el_global_de_otro_script_se_alcanza_por_window() {
    assert!(une("function uso() {\n  return window.encender();\n}\n", "encender"));
}
