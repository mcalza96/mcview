//! T-OPT-12: el descarte por tamaño compara el Jaccard máximo posible
//! (`min(|g|) / max(|g|)`) contra el umbral ANTES de intersectar. En el
//! borde exacto (`min/max == t`) el par todavía puede llegar y se informa;
//! un gramo menos ya no puede llegar y no se informa.

use mcview_views::duplicates::{analyze, SkeletonEntry, MIN_STATEMENTS_FN};

fn entry(name: &str, skeleton: &str) -> SkeletonEntry {
    SkeletonEntry {
        name: name.to_owned(),
        file: "src/lib.rs".to_owned(),
        line: 1,
        kind: "function".to_owned(),
        skeleton: Some(skeleton.to_owned()),
        blocks: Vec::new(),
    }
}

#[test]
fn borde_exacto_del_descarte_por_tamano() {
    // 14 tokens -> 10 gramos; 12 tokens -> 8 gramos (todos del primero:
    // Jaccard 8/10 == 0.80, el umbral exacto); 11 tokens -> 7 gramos
    // (Jaccard 7/10 < 0.80, imposible de alcanzar).
    let largo = "x y z | p | q | r | s t1 t2 t3";
    let borde = "x y z | p | q | r | s t1";
    let corto = "| p | q | r | s t1 t2 t3";
    let rep = analyze(
        &[
            entry("borde", borde),
            entry("corto", corto),
            entry("largo", largo),
        ],
        0.80,
        MIN_STATEMENTS_FN,
        true,
    );

    assert_eq!(rep.type3.len(), 1, "solo el par del borde: {:?}", rep.type3);
    let par = &rep.type3[0];
    assert_eq!(
        (par.a.name.as_str(), par.b.name.as_str()),
        ("borde", "largo")
    );
    assert!(
        (par.jaccard - 0.80).abs() < 1e-12,
        "jaccard en el borde: {}",
        par.jaccard
    );
    assert!(
        rep.type3
            .iter()
            .all(|p| p.a.name != "corto" && p.b.name != "corto"),
        "el de 7 gramos no puede llegar al umbral: {:?}",
        rep.type3
    );
}
