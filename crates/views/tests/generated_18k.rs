//! Candados de T-RUST-18K (área `generated`, decisión M-417 opción B).
//!
//! - Los grupos con todas sus copias en archivos generados van al final,
//!   marcados `generado`, sin esconderse.
//! - Un grupo mezclado (una copia a mano) es señal real y va primero.
//! - `sort_generated_last` no cambia el total, solo el orden.

use mcview_views::duplicates::{
    group_is_generated, sort_generated_last, DupSymbol, DuplicatesReport, Type12Group, Type3Pair,
};
use mcview_views::orient::{duplicates_of_target, DupType12, Duplicates};
use std::collections::BTreeSet;

fn sym(file: &str, name: &str) -> DupSymbol {
    DupSymbol {
        name: name.to_owned(),
        file: file.to_owned(),
        line: 1,
        kind: "function".to_owned(),
    }
}

fn orient_dup(file: &str, name: &str) -> mcview_views::orient::DupSymbol {
    mcview_views::orient::DupSymbol {
        name: name.to_owned(),
        file: file.to_owned(),
        line: 1,
    }
}

fn generado() -> BTreeSet<String> {
    BTreeSet::from(["gen/a.rs".to_owned()])
}

#[test]
fn grupo_todo_generado_al_final_marcado() {
    let dups = Duplicates {
        type12: vec![
            DupType12 {
                symbols: vec![orient_dup("gen/a.rs", "g"), orient_dup("gen/a.rs", "g")],
            },
            DupType12 {
                symbols: vec![orient_dup("app/a.py", "f"), orient_dup("app/b.py", "f")],
            },
        ],
        type3: vec![],
    };
    let files: BTreeSet<String> = [
        "gen/a.rs".to_owned(),
        "app/a.py".to_owned(),
        "app/b.py".to_owned(),
    ]
    .into_iter()
    .collect();
    let filas = duplicates_of_target(&dups, &files, 8, &generado());
    assert_eq!(filas.len(), 2, "nada se esconde: {filas:?}");
    assert!(!filas[0].generado, "lo de a mano va primero: {filas:?}");
    assert!(
        filas[1].generado,
        "lo generado va al final marcado: {filas:?}"
    );
    assert_eq!(filas[1].what, "g");
}

#[test]
fn grupo_mezclado_no_es_generado() {
    let dups = Duplicates {
        type12: vec![DupType12 {
            symbols: vec![orient_dup("app/a.py", "f"), orient_dup("gen/a.rs", "f")],
        }],
        type3: vec![],
    };
    let files: BTreeSet<String> = ["app/a.py".to_owned(), "gen/a.rs".to_owned()]
        .into_iter()
        .collect();
    let filas = duplicates_of_target(&dups, &files, 8, &generado());
    assert_eq!(filas.len(), 1);
    assert!(
        !filas[0].generado,
        "una copia a mano es señal real: {filas:?}"
    );
}

#[test]
fn el_tope_rige_por_seccion_lo_generado_no_desaparece() {
    // Réplica en miniatura de kiri `orient crates`: lo de a mano llena el
    // preview y lo generado igual queda al final, no se trunca fuera.
    let dups = Duplicates {
        type12: vec![
            DupType12 {
                symbols: vec![orient_dup("app/a.py", "f"), orient_dup("app/b.py", "f")],
            },
            DupType12 {
                symbols: vec![orient_dup("gen/a.rs", "g"), orient_dup("gen/a.rs", "g")],
            },
            DupType12 {
                symbols: vec![orient_dup("gen/a.rs", "h"), orient_dup("gen/a.rs", "h")],
            },
        ],
        type3: vec![],
    };
    let files: BTreeSet<String> = [
        "app/a.py".to_owned(),
        "app/b.py".to_owned(),
        "gen/a.rs".to_owned(),
    ]
    .into_iter()
    .collect();
    let filas = duplicates_of_target(&dups, &files, 1, &generado());
    assert_eq!(filas.len(), 2, "1 a mano + 1 generada: {filas:?}");
    assert!(!filas[0].generado);
    assert!(filas[1].generado);
}

#[test]
fn sort_generated_last_conserva_el_total_y_es_estable() {
    let mut reporte = DuplicatesReport {
        analizadas: 4,
        blocks: 0,
        type12: vec![
            Type12Group {
                fingerprint: "g1".to_owned(),
                symbols: vec![sym("gen/a.rs", "g"), sym("gen/a.rs", "g")],
                espejo: false,
            },
            Type12Group {
                fingerprint: "m1".to_owned(),
                symbols: vec![sym("app/a.py", "f"), sym("app/b.py", "f")],
                espejo: false,
            },
            Type12Group {
                fingerprint: "m2".to_owned(),
                symbols: vec![sym("app/c.py", "h"), sym("app/d.py", "h")],
                espejo: false,
            },
        ],
        type3: vec![Type3Pair {
            jaccard: 0.9,
            a: sym("gen/a.rs", "x"),
            b: sym("gen/a.rs", "y"),
            tokens: 10,
            espejo: false,
        }],
    };
    let total_antes = reporte.total();
    sort_generated_last(&mut reporte, &generado());
    assert_eq!(reporte.total(), total_antes, "solo cambia el orden");
    let orden: Vec<&str> = reporte
        .type12
        .iter()
        .map(|g| g.fingerprint.as_str())
        .collect();
    assert_eq!(
        orden,
        vec!["m1", "m2", "g1"],
        "generados al final, el resto en su orden: {orden:?}"
    );
    assert!(group_is_generated(&reporte.type12[2].symbols, &generado()));
    assert!(!group_is_generated(&reporte.type12[0].symbols, &generado()));
}
