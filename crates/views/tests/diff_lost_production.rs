//! Candado de T-RUST-19CQ: `compare` avisa los símbolos que existían antes y
//! siguen después, pero dejaron de ser `ALIVE_PRODUCT`: quedaron vivos solo
//! por tests (`ALIVE_NOT_PRODUCT`) o por nombre ambiguo (`ALIVE_PRODUCT_WEAK`).
//!
//! Construye los snapshots por JSON y lee el resultado como JSON: en `main`,
//! sin el campo nuevo, la prueba compila igual y falla con una aserción
//! (`Null` contra la lista esperada), no con un error de import.

use mcview_views::{compare, verdict, Snapshot};
use serde_json::{json, Value};

fn keys(xs: &[(&str, &str)]) -> Vec<Value> {
    xs.iter()
        .map(|(file, name)| json!({ "file": file, "name": name }))
        .collect()
}

fn snap(
    symbols: &[(&str, &str)],
    dead: &[(&str, &str)],
    weak: &[(&str, &str)],
    not_product: &[(&str, &str)],
) -> Snapshot {
    let symbols: Vec<Value> = symbols
        .iter()
        .map(|(file, name)| json!({ "file": file, "name": name, "area": "app" }))
        .collect();
    serde_json::from_value(json!({
        "symbols": symbols,
        "dead": keys(dead),
        "weak": keys(weak),
        "alive_not_product": keys(not_product),
        "rows": [],
        "conc": {"archivos_50pct": null, "archivos_80pct": null, "total": 0},
        "esqueletos": [],
        "grams": [],
        "jaccard_threshold": 0.8,
    }))
    .expect("snapshot JSON")
}

#[test]
fn losing_product_use_is_listed_and_never_duplicates_an_orphan() {
    let symbols = [
        ("app/a.py", "usada"),
        ("app/a.py", "ambigua"),
        ("app/a.py", "muerta"),
        ("app/a.py", "borrada"),
        ("tests/t.py", "test_usa"),
    ];
    // Antes: todo existe; el test ya estaba fuera de producto.
    let before = snap(&symbols, &[], &[], &[("tests/t.py", "test_usa")]);
    // Después: `usada` solo la llama el test, `ambigua` solo por homónimo,
    // `muerta` se quedó sin llamadores y `borrada` desapareció.
    let after = snap(
        &symbols,
        &[("app/a.py", "muerta")],
        &[("app/a.py", "ambigua")],
        &[("app/a.py", "usada"), ("tests/t.py", "test_usa")],
    );

    let d = compare(&before, &after);
    let v = serde_json::to_value(&d).expect("report JSON");
    assert!(
        v["perdieron_produccion"].is_array(),
        "perdieron_produccion: {v}"
    );
    let losses = v["perdieron_produccion"].as_array().unwrap();
    let names: Vec<&str> = losses.iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        ["usada", "ambigua"],
        "solo los que siguen vivos: {v}"
    );

    let usada = &losses[0];
    assert_eq!(usada["file"], "app/a.py");
    assert_eq!(usada["antes"], "ALIVE_PRODUCT");
    assert_eq!(usada["ahora"], "ALIVE_NOT_PRODUCT");
    assert_eq!(losses[1]["ahora"], "ALIVE_PRODUCT_WEAK");

    // Lock (b): la borrada no aparece; la que pasó a DEAD_CANDIDATE sigue
    // solo en `huerfanos_nuevos`.
    assert!(!names.contains(&"borrada"));
    assert!(!names.contains(&"muerta"));
    let huerfanos: Vec<&str> = d.huerfanos_nuevos.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(huerfanos, ["muerta"]);

    // La señal del veredicto cuenta y nombra.
    let v = verdict(&d);
    let signal = v
        .signals
        .iter()
        .find(|s| s.contains("quedaron vivos solo por tests"))
        .unwrap_or_else(|| panic!("señal ausente: {:?}", v.signals));
    assert!(signal.starts_with("2 símbolo(s)"), "{signal}");
    assert!(signal.contains("usada (app/a.py)"), "{signal}");
    assert!(signal.contains("ambigua (app/a.py)"), "{signal}");
}

#[test]
fn a_snapshot_without_the_new_field_still_deserializes() {
    let s = snap(&[("app/a.py", "f")], &[], &[], &[]);
    let mut v = serde_json::to_value(&s).expect("snapshot JSON");
    v.as_object_mut().unwrap().remove("alive_not_product");
    let back: Snapshot = serde_json::from_value(v).expect("un snapshot viejo se lee");
    assert_eq!(
        serde_json::to_value(&back)
            .unwrap()
            .get("alive_not_product"),
        Some(&json!([])),
        "el campo ausente vale vacío"
    );
}
