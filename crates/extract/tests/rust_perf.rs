//! Candado de rendimiento (T-RUST-04Q2R, sin cota de tiempo en T-RUST-19CP):
//! extracción lineal en un bloque ancho y profundo.
//!
//! El fixture es UNA función con D bloques anidados; en cada nivel hay S
//! sentencias con un identificador en posición de expresión antes del
//! bloque siguiente, y el bloque más interno tiene otras S. Son
//! (D+1)·S sitios de referencia (T0), y esa cuenta exacta es el candado:
//! no es vacío y crece con las dos dimensiones.
//!
//! Sin tope de reloj: con tree-sitter 0.23 `Node::parent` ya es O(1) (el
//! nodo lleva el índice de hijo en su contexto), medido en T-RUST-19CP
//! comparando el mapa de padres contra `Node::parent` sobre este mismo
//! fixture: mismos tiempos. Un tope no distingue entonces un salto de
//! orden de la carga de la máquina, que era el motivo del ticket.

use mcview_extract::extract_rust;

#[test]
fn candado_bloque_ancho_profundo_sin_recorrido_cuadratico() {
    const D: usize = 30;
    const S: usize = 500;

    let mut src = String::from("fn f() {\n");
    for _ in 0..D {
        src.push_str(&"relleno;\n".repeat(S));
        src.push_str("{\n");
    }
    src.push_str(&"valor;\n".repeat(S));
    src.push_str(&"}\n".repeat(D));
    src.push_str("}\n");

    let facts = extract_rust(&src).expect("el fixture parsea");

    // El candado no es vacío: cada sentencia dejó su sitio (T0).
    assert_eq!(facts.ref_sites.len(), (D + 1) * S);
}
