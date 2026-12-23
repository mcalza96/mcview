//! Candado de rendimiento (T-RUST-04Q2R, sin cota de tiempo en T-RUST-19CP):
//! extracción sin recorrido cuadrático en un bloque ancho y profundo.
//!
//! El fixture es UNA función con D bloques anidados; en cada nivel hay S
//! sentencias con un identificador en posición de expresión antes del
//! bloque siguiente, y el bloque más interno tiene otras S. Son
//! (D+1)·S sitios de referencia (T0), y esa cuenta exacta es el candado:
//! no es vacío y crece con las dos dimensiones.
//!
//! Segundo candado (b): `Node::parent` en tree-sitter 0.23 recorre la lista
//! de hermanos desde la raíz en cada llamada, así que su costo crece con la
//! profundidad del nodo. Por eso no se mide un tiempo absoluto: se mide el
//! costo por sitio a dos profundidades en el mismo proceso y se acota la
//! razón. Con el mapa de padres (T-RUST-04Q2R) la razón se
//! mantiene baja; volviendo a `Node::parent` en `parent_in` sube muy por
//! encima del tope.

use mcview_extract::extract_rust;
use std::time::{Duration, Instant};

fn source(depth: usize, width: usize) -> String {
    let mut src = String::from("fn f() {\n");
    for _ in 0..depth {
        src.push_str(&"relleno;\n".repeat(width));
        src.push_str("{\n");
    }
    src.push_str(&"valor;\n".repeat(width));
    src.push_str(&"}\n".repeat(depth));
    src.push_str("}\n");
    src
}

/// Menor tiempo de `reps` extracciones completas del fixture, verificando en
/// cada una la cuenta exacta de sitios.
fn min_time(depth: usize, width: usize, reps: usize) -> Duration {
    let src = source(depth, width);
    let mut best = Duration::MAX;
    for _ in 0..reps {
        let start = Instant::now();
        let facts = extract_rust(&src).expect("el fixture parsea");
        let elapsed = start.elapsed();
        assert_eq!(facts.ref_sites.len(), (depth + 1) * width);
        best = best.min(elapsed);
    }
    best
}

fn per_site(depth: usize, width: usize, reps: usize) -> f64 {
    min_time(depth, width, reps).as_secs_f64() / ((depth + 1) * width) as f64
}

#[test]
fn candado_bloque_ancho_profundo_sin_recorrido_cuadratico() {
    const D: usize = 30;
    const S: usize = 500;

    let facts = extract_rust(&source(D, S)).expect("el fixture parsea");

    // El candado no es vacío: cada sentencia dejó su sitio (T0).
    assert_eq!(facts.ref_sites.len(), (D + 1) * S);

    // El costo por sitio no debe crecer con la profundidad. Mismo ancho y
    // mismo proceso para las dos medidas; el menor tiempo de varias
    // repeticiones absorbe el ruido de la máquina.
    const W: usize = 20;
    const REPS: usize = 5;
    const SHALLOW: usize = 30;
    const DEEP: usize = 120;
    // Medido en el perfil de los tests: ~2,2 con el mapa de padres y ~11 si
    // `parent_in` vuelve a `Node::parent`.
    const MAX_RATIO: f64 = 4.0;

    let shallow = per_site(SHALLOW, W, REPS);
    let deep = per_site(DEEP, W, REPS);
    let ratio = deep / shallow;
    assert!(
        ratio < MAX_RATIO,
        "el costo por sitio crece con la profundidad: {deep:.3e} s / {shallow:.3e} s = {ratio:.2} (tope {MAX_RATIO})"
    );
}
