//! Candado de rendimiento (T-RUST-04Q2R): extracción lineal en un bloque
//! ancho y profundo.
//!
//! El fixture es UNA función con D bloques anidados; en cada nivel hay S
//! sentencias con un identificador en posición de expresión antes del
//! bloque siguiente, y el bloque más interno tiene otras S. Son
//! (D+1)·S sitios de referencia (T0). Con el recorrido por `Node::parent`
//! de la cabeza regresada (`1fce888`), cada identificador pagaba un
//! ascenso de ancestros donde CADA `parent()` reescanea las listas de
//! hijos desde la raíz: cuadrático en el ancho del bloque anidado. Con el
//! mapa de padres precomputado la extracción es lineal en el tamaño.
//!
//! El tope es holgado a propósito: solo un salto de orden (volver al
//! recorrido cuadrático) lo supera; la holgura sobre el tiempo sano en
//! esta máquina está medida en el reporte del ticket.

use mcview_extract::extract_rust;
use std::time::{Duration, Instant};

#[test]
fn candado_bloque_ancho_profundo_sin_recorrido_cuadratico() {
    const D: usize = 30;
    const S: usize = 2000;
    const TOPE: Duration = Duration::from_secs(15);

    let mut src = String::from("fn f() {\n");
    for _ in 0..D {
        src.push_str(&"relleno;\n".repeat(S));
        src.push_str("{\n");
    }
    src.push_str(&"valor;\n".repeat(S));
    src.push_str(&"}\n".repeat(D));
    src.push_str("}\n");

    let t0 = Instant::now();
    let facts = extract_rust(&src).expect("el fixture parsea");
    let elapsed = t0.elapsed();

    // El candado no es vacío: cada sentencia dejó su sitio (T0).
    assert_eq!(facts.ref_sites.len(), (D + 1) * S);
    assert!(
        elapsed < TOPE,
        "extracción tardó {elapsed:?} (tope {TOPE:?}): sospecha de recorrido cuadrático"
    );
}
