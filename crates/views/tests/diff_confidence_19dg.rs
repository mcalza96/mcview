//! Candado de T-RUST-19DG: cada gemelo estructural de `--diff` lleva
//! `confidence` con sus componentes visibles (forma, tamaño, llamadas o
//! campos compartidos) y la lista va ordenada por confianza descendente.
//! Un gemelo real (misma lógica renombrada) va primero y cuenta como alto;
//! un getter de solo forma no cuenta como alto.
//!
//! Construye los snapshots por JSON y lee el resultado como JSON: en
//! `main`, sin los campos nuevos, la prueba compila igual y falla con una
//! aserción (`Null` contra el valor esperado), no con un error de import.

use mcview_views::{compare, ngrams, verdict, Snapshot, ALTA_CONFIANZA};
use serde_json::{json, Value};

/// Un `grams` entry con la evidencia de confianza de una función.
fn gram(
    file: &str,
    name: &str,
    skeleton: &str,
    statements: usize,
    calls: &[&str],
    fields: &[&str],
) -> Value {
    json!({
        "file": file,
        "name": name,
        "grams": ngrams(skeleton).into_iter().collect::<Vec<_>>(),
        "statements": statements,
        "calls": calls,
        "fields": fields,
    })
}

fn snap(symbols: &[(&str, &str)], grams: Vec<Value>) -> Snapshot {
    let symbols: Vec<Value> = symbols
        .iter()
        .map(|(file, name)| json!({ "file": file, "name": name, "area": "app" }))
        .collect();
    serde_json::from_value(json!({
        "symbols": symbols,
        "dead": [],
        "weak": [],
        "alive_not_product": [],
        "rows": [],
        "conc": { "archivos_50pct": null, "archivos_80pct": null, "total": 0 },
        "esqueletos": [],
        "grams": grams,
        "jaccard_threshold": 0.8,
    }))
    .expect("snapshot JSON")
}

/// Cuerpo de 5 statements: el gemelo «real» sustancial.
const REAL: &str = "Assign ( Call ( Name ) )|If ( Compare ) Return ( Name )|\
For ( Name ) Assign ( Call ( Attribute ) )|Call ( Attribute ( Name ) )|Return ( Name )";

/// Cuerpo de 1 statement: el getter.
const GETTER: &str = "Return ( Attribute ( Name ( Load ) ) )";

#[test]
fn real_twin_first_and_high_getter_shape_only() {
    let before = snap(
        &[("app/a.py", "procesa"), ("app/a.py", "nombre")],
        vec![
            gram("app/a.py", "procesa", REAL, 5, &["valida", "guarda"], &["total"]),
            gram("app/a.py", "nombre", GETTER, 1, &[], &["nombre"]),
        ],
    );
    let after = snap(
        &[
            ("app/a.py", "procesa"),
            ("app/a.py", "nombre"),
            ("app/b.py", "procesa_v2"),
            ("app/b.py", "nombre_v2"),
        ],
        vec![
            gram("app/a.py", "procesa", REAL, 5, &["valida", "guarda"], &["total"]),
            gram("app/a.py", "nombre", GETTER, 1, &[], &["nombre"]),
            gram("app/b.py", "procesa_v2", REAL, 5, &["valida", "guarda"], &["total"]),
            gram("app/b.py", "nombre_v2", GETTER, 1, &[], &["nombre"]),
        ],
    );

    let d = compare(&before, &after);
    let v = serde_json::to_value(&d).expect("report JSON");
    let gemelos = v["duplicacion_introducida"].as_array().expect("array");
    assert_eq!(gemelos.len(), 2, "un gemelo por candidato: {v}");

    // Orden: el real (confianza alta) primero, el getter después.
    assert_eq!(gemelos[0]["name"], "procesa_v2", "el real primero: {v}");
    assert_eq!(gemelos[1]["name"], "nombre_v2", "el getter después: {v}");
    let alta = gemelos[0]["confidence"].as_f64().expect("confidence");
    let solo_forma = gemelos[1]["confidence"].as_f64().expect("confidence");
    assert!(alta >= ALTA_CONFIANZA, "el real cuenta como alto: {alta}");
    assert!(
        solo_forma < ALTA_CONFIANZA,
        "el getter no cuenta como alto: {solo_forma}"
    );

    // Componentes visibles: forma, tamaño y llamadas/campos compartidos.
    let real = &gemelos[0]["components"];
    assert_eq!(real["shape"], 1.0);
    assert_eq!(real["statements"], 5);
    assert_eq!(real["twin_statements"], 5);
    assert_eq!(real["shared_calls"], json!(["guarda", "valida"]));
    let getter = &gemelos[1]["components"];
    assert_eq!(getter["statements"], 1);
    assert_eq!(getter["twin_statements"], 1);
    assert_eq!(getter["shared_fields"], json!(["nombre"]));
    assert_eq!(getter["shared_calls"], json!([]));

    // Titular: cuenta aparte los altos.
    let veredicto = verdict(&d);
    assert!(
        veredicto
            .signals
            .iter()
            .any(|s| s == "introduces 1 likely duplicates, 1 shape-only"),
        "{:?}",
        veredicto.signals
    );
}

#[test]
fn an_old_gram_entry_still_deserializes() {
    // Un snapshot viejo no trae statements/calls/fields: valen 0/vacío y la
    // confianza se calcula igual (sin reventar).
    let viejo = snap(
        &[("app/a.py", "f")],
        vec![json!({ "file": "app/a.py", "name": "f", "grams": ["a b c d e"] })],
    );
    assert_eq!(viejo.grams[0].statements, 0);
    assert!(viejo.grams[0].calls.is_empty());
    assert!(viejo.grams[0].fields.is_empty());
}
