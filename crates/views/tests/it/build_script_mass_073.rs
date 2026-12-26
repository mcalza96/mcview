//! A Cargo build script runs when the project is compiled: with another entry
//! point declared, its `main` does not seed the heat map, so neither it nor
//! its helpers take mass from the program. Alone, it still seeds.

use mcview_views::{pagerank, Graph, ProjectConfig};
use serde_json::{json, Value};

fn simbolo(id: &str) -> Value {
    let mut p = id.rsplitn(3, ':');
    let (name, line) = (p.next().unwrap(), p.next().unwrap().parse::<u32>().unwrap());
    json!({"id": id, "name": name, "kind": "function", "file": p.next().unwrap(), "line": line, "end": line + 1})
}

fn grafo(raices: &[&str]) -> Graph {
    let ids = ["app/src/main.rs:1:main", "app/src/turno.rs:1:abrir", "app/build.rs:1:main", "ayuda.rs:1:emitir"];
    let vacio = json!({});
    serde_json::from_value(json!({
        "symbols": ids.iter().map(|i| simbolo(i)).collect::<Vec<_>>(),
        "edges": vacio, "strong_edges": vacio, "call_order": vacio, "branches": vacio,
        "module_refs": vacio, "strong_module_refs": vacio, "reasons": vacio,
        "roots_by_reason": vacio, "levels": vacio, "pagerank": [],
        "weights": [
            {"from": ids[0], "to": ids[1], "weight": 1.0},
            {"from": ids[2], "to": ids[3], "weight": 1.0},
        ],
        "roots": raices, "product_roots": raices,
    }))
    .expect("graph JSON")
}

fn masa(raices: &[&str], id: &str) -> f64 {
    let cfg = ProjectConfig::default();
    pagerank(&grafo(raices), &cfg).get(id).copied().unwrap_or(0.0)
}

#[test]
fn el_build_rs_no_reparte_masa_si_hay_programa() {
    let r = ["app/src/main.rs:1:main", "app/build.rs:1:main"];
    assert_eq!(masa(&r, "app/build.rs:1:main"), 0.0);
    assert_eq!(masa(&r, "ayuda.rs:1:emitir"), 0.0);
    assert!(masa(&r, "app/src/turno.rs:1:abrir") > 0.4);
}

#[test]
fn si_es_la_unica_raiz_sigue_sembrando() {
    assert!(masa(&["app/build.rs:1:main"], "ayuda.rs:1:emitir") > 0.4);
}
