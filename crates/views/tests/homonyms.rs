//! Candados T-RUST-18N: homónimos divergentes.
//!
//! Mismo nombre en 2+ archivos, agrupado por forma de cuerpo, con la
//! marca de divergencia. Cada caso afirma sobre el RESULTADO (grupos,
//! variantes, divergencia), no sobre «corrió sin romper».

use mcview_views::homonyms::{analyze, homonyms_of_target, HomonymEntry};
use std::collections::BTreeSet;

fn entry(name: &str, file: &str, line: u32, skeleton: &str) -> HomonymEntry {
    HomonymEntry {
        name: name.to_owned(),
        file: file.to_owned(),
        line,
        skeleton: skeleton.to_owned(),
    }
}

// Rust rows: una forma por sentencia unida con `|` (statement_count).
const CUERPO_A: &str = "Call|Assign|Return|If";
const CUERPO_B: &str = "Call|Assign|Return|While";

#[test]
fn tres_archivos_dos_iguales_una_distinta_da_dos_variantes() {
    let grupos = analyze(&[
        entry("isRecord", "src/a.ts", 10, CUERPO_A),
        entry("isRecord", "src/b.ts", 10, CUERPO_A),
        entry("isRecord", "src/c.ts", 22, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    let g = &grupos[0];
    assert_eq!(g.name, "isRecord");
    assert_eq!(g.variants.len(), 2, "dos variantes, fue: {g:?}");
    assert!(g.divergent, "más de una variante se marca, fue: {g:?}");
    assert_eq!(g.copies(), 3);
    assert_eq!(
        g.files,
        vec![
            "src/a.ts".to_owned(),
            "src/b.ts".to_owned(),
            "src/c.ts".to_owned()
        ]
    );
    assert_eq!(
        g.variants[0].symbols.len(),
        2,
        "la primera vista agrupa a+{g:?}"
    );
    assert_eq!(g.variants[1].symbols.len(), 1);
}

#[test]
fn tres_copias_identicas_de_una_linea_no_aparecen() {
    let grupos = analyze(&[
        entry("tiny", "src/a.ts", 1, "Return"),
        entry("tiny", "src/b.ts", 1, "Return"),
        entry("tiny", "src/c.ts", 1, "Return"),
    ]);
    assert!(
        grupos.is_empty(),
        "trivial idéntico se excluye, fue: {grupos:?}"
    );
}

#[test]
fn divergente_de_una_linea_si_aparece() {
    let grupos = analyze(&[
        entry("tiny", "src/a.ts", 1, "Return"),
        entry("tiny", "src/b.ts", 1, "Raise"),
    ]);
    assert_eq!(
        grupos.len(),
        1,
        "divergente se muestra igual, fue: {grupos:?}"
    );
    assert!(grupos[0].divergent);
    assert_eq!(grupos[0].variants.len(), 2);
}

#[test]
fn un_solo_archivo_no_es_homonimo() {
    let grupos = analyze(&[
        entry("solo", "src/a.ts", 1, CUERPO_A),
        entry("solo", "src/a.ts", 40, CUERPO_B),
    ]);
    assert!(grupos.is_empty(), "un archivo no homonima, fue: {grupos:?}");
}

#[test]
fn sin_cuerpo_no_es_comparable() {
    let grupos = analyze(&[
        entry("decl", "src/a.ts", 1, ""),
        entry("decl", "src/b.ts", 1, ""),
    ]);
    assert!(
        grupos.is_empty(),
        "sin esqueleto no se agrupa, fue: {grupos:?}"
    );
}

#[test]
fn homonyms_of_target_deja_solo_los_que_tocan_con_todos_sus_lugares() {
    let grupos = analyze(&[
        entry("isRecord", "src/a.ts", 10, CUERPO_A),
        entry("isRecord", "src/b.ts", 10, CUERPO_B),
        entry("otro", "src/b.ts", 50, CUERPO_A),
        entry("otro", "src/c.ts", 50, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 2);
    let files: BTreeSet<String> = ["src/a.ts".to_owned()].into_iter().collect();
    let filtrado = homonyms_of_target(&grupos, &files);
    assert_eq!(filtrado.len(), 1, "solo el grupo que toca a.ts");
    assert_eq!(filtrado[0].name, "isRecord");
    assert_eq!(filtrado[0].copies(), 2, "los lugares no se recortan");
}
