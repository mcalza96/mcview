//! Candado de T-RUST-19CC: `--diff` lista las aristas firmes NUEVAS que
//! entran a un símbolo que la base ya llamaba desde varios lugares.
//!
//! Construye los snapshots por JSON (no por literal de struct) y lee el
//! resultado como JSON: en `main`, sin el campo `edges`, esta prueba
//! compila igual y falla con una aserción (`Null` contra la lista
//! esperada), no con un error de import ni una excepción.

use mcview_views::{compare_with_fan_in, Snapshot, DEFAULT_FAN_IN};
use serde_json::{json, Value};

fn edge(
    origin_file: &str,
    origin_name: &str,
    origin_line: u32,
    target_file: &str,
    target_name: &str,
    target_line: u32,
) -> Value {
    json!({
        "origin_file": origin_file,
        "origin_name": origin_name,
        "origin_line": origin_line,
        "target_file": target_file,
        "target_name": target_name,
        "target_line": target_line,
    })
}

fn snapshot(edges: Vec<Value>) -> Snapshot {
    serde_json::from_value(json!({
        "symbols": [],
        "dead": [],
        "weak": [],
        "rows": [],
        "conc": {"archivos_50pct": null, "archivos_80pct": null, "total": 0},
        "esqueletos": [],
        "grams": [],
        "jaccard_threshold": 0.8,
        "edges": edges,
    }))
    .expect("snapshot JSON")
}

#[test]
fn new_edges_carry_base_fan_in_and_order_by_callers() {
    // Base: `shared` con 6 llamadores firmes, `lonely` con 1 y `hot` con 10.
    let mut base: Vec<Value> = Vec::new();
    for i in 0..6 {
        base.push(edge(
            &format!("app/c{i}.py"),
            &format!("c{i}"),
            1,
            "app/shared.py",
            "shared",
            1,
        ));
    }
    base.push(edge("app/one.py", "one", 1, "app/lonely.py", "lonely", 1));
    for i in 0..10 {
        base.push(edge(
            &format!("app/h{i}.py"),
            &format!("h{i}"),
            1,
            "app/hot.py",
            "hot",
            1,
        ));
    }
    let before = snapshot(base.clone());

    // La rama agrega una llamada a cada destino: con el umbral por
    // defecto (5) aparecen `hot` (10) y `shared` (6), no `lonely` (1),
    // ordenadas por llamadores.
    let mut after_edges = base;
    after_edges.push(edge(
        "app/nuevo.py",
        "caller_shared",
        10,
        "app/shared.py",
        "shared",
        1,
    ));
    after_edges.push(edge(
        "app/nuevo.py",
        "caller_lonely",
        20,
        "app/lonely.py",
        "lonely",
        1,
    ));
    after_edges.push(edge(
        "app/nuevo.py",
        "caller_hot",
        30,
        "app/hot.py",
        "hot",
        1,
    ));
    let after = snapshot(after_edges);

    let report =
        serde_json::to_value(compare_with_fan_in(&before, &after, DEFAULT_FAN_IN))
            .expect("report JSON");
    assert_eq!(
        report["new_edges"],
        json!([
            {"origin": "app/nuevo.py:30", "target": "app/hot.py:1:hot", "callers": 10},
            {"origin": "app/nuevo.py:10", "target": "app/shared.py:1:shared", "callers": 6},
        ])
    );

    // Lock (b): una rama sin aristas nuevas no agrega ninguna.
    let report =
        serde_json::to_value(compare_with_fan_in(&before, &before, DEFAULT_FAN_IN))
            .expect("report JSON");
    assert_eq!(report["new_edges"], json!([]));
}
