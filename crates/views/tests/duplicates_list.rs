//! Candados T-RUST-17A: el modo que lista TODOS los duplicados
//! (`duplicates::for_files` + `DuplicatesReport::total`) no recorta:
//! un grupo con más lugares que el tope 4+4 de `orient` conserva todos,
//! y el filtro por archivo deja solo los grupos/pares que tocan el target.

use mcview_views::duplicates::{
    for_files, DuplicatesReport, DupSymbol, Type12Group, Type3Pair,
};
use std::collections::BTreeSet;

fn sym(name: &str, file: &str) -> DupSymbol {
    DupSymbol {
        name: name.to_owned(),
        file: file.to_owned(),
        line: 1,
        kind: "function".to_owned(),
    }
}

fn reporte() -> DuplicatesReport {
    // Grupo grande: 9 lugares en a.rs + 3 en b.rs (más que 4+4).
    let mut grande: Vec<DupSymbol> = (0..9).map(|i| sym(&format!("g{i}"), "src/a.rs")).collect();
    grande.extend((0..3).map(|i| sym(&format!("h{i}"), "src/b.rs")));
    DuplicatesReport {
        analizadas: 20,
        blocks: 2,
        type12: vec![
            Type12Group {
                fingerprint: "big".to_owned(),
                symbols: grande,
                espejo: false,
            },
            Type12Group {
                fingerprint: "solo_b".to_owned(),
                symbols: vec![sym("x", "src/b.rs"), sym("y", "src/b.rs")],
                espejo: false,
            },
        ],
        type3: vec![
            Type3Pair {
                jaccard: 0.9,
                a: sym("p", "src/a.rs"),
                b: sym("q", "src/c.rs"),
                tokens: 10,
                espejo: false,
            },
            Type3Pair {
                jaccard: 0.8,
                a: sym("r", "src/b.rs"),
                b: sym("s", "src/c.rs"),
                tokens: 8,
                espejo: false,
            },
        ],
    }
}

#[test]
fn total_suma_grupos_y_pares() {
    assert_eq!(reporte().total(), 4);
}

#[test]
fn for_files_conserva_todos_los_lugares_sin_tope() {
    let files: BTreeSet<String> = ["src/a.rs".to_owned()].into_iter().collect();
    let filtrado = for_files(&reporte(), &files);
    assert_eq!(filtrado.type12.len(), 1, "solo el grupo que toca a.rs");
    assert_eq!(
        filtrado.type12[0].symbols.len(),
        12,
        "los 12 lugares, sin el tope 4+4 de orient"
    );
    assert_eq!(filtrado.type3.len(), 1, "solo el par que toca a.rs");
    assert_eq!(filtrado.total(), 2);
    assert_eq!(filtrado.analizadas, 20, "los conteos del proyecto se conservan");
}

#[test]
fn for_files_sin_coincidencias_deja_vacio() {
    let files: BTreeSet<String> = ["src/otra.rs".to_owned()].into_iter().collect();
    let filtrado = for_files(&reporte(), &files);
    assert_eq!(filtrado.total(), 0);
    assert!(filtrado.type12.is_empty() && filtrado.type3.is_empty());
}
