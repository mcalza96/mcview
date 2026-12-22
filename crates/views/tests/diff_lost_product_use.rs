//! Candado de T-RUST-19DM: `compare` lista los símbolos definidos antes y
//! después que tenían al menos un uso directo y firme de producto en la base
//! y ninguno en el head, con la evidencia `archivo:línea` de la base.
//!
//! Construye los snapshots por JSON y lee el resultado como JSON: en `main`,
//! sin el campo `lost_last_product_use`, la prueba compila igual y falla con
//! una aserción (`Null` contra la lista esperada), no con un error de import.

use mcview_views::{compare, verdict, Snapshot};
use serde_json::{json, Value};

fn keys(xs: &[(&str, &str)]) -> Vec<Value> {
    xs.iter()
        .map(|(file, name)| json!({ "file": file, "name": name }))
        .collect()
}

/// `uses` son `(target_file, target_name, origin_file, origin_name, line)`:
/// un sitio de llamada directo de la base o del head.
fn snap(
    symbols: &[(&str, &str)],
    dead: &[(&str, &str)],
    weak: &[(&str, &str)],
    not_product: &[(&str, &str)],
    uses: &[(&str, &str, &str, &str, u32)],
) -> Snapshot {
    let symbols: Vec<Value> = symbols
        .iter()
        .map(|(file, name)| json!({ "file": file, "name": name, "area": "app" }))
        .collect();
    let uses: Vec<Value> = uses
        .iter()
        .map(|(tf, tn, of, on, line)| {
            json!({
                "target_file": tf,
                "target_name": tn,
                "origin_file": of,
                "origin_name": on,
                "line": line,
            })
        })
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
        "product_uses": uses,
    }))
    .expect("snapshot JSON")
}

#[test]
fn losing_the_last_product_use_is_listed_with_the_base_sites() {
    let symbols = [
        ("app/a.py", "f"),
        ("app/a.py", "g"),
        ("app/main.py", "usa"),
        ("app/otro.py", "homonymo"),
    ];
    // Antes: `f` se llama dos veces desde producto; `g` y el homónimo, una.
    let before = snap(
        &symbols,
        &[],
        &[],
        &[],
        &[
            ("app/a.py", "f", "app/main.py", "usa", 20),
            ("app/a.py", "f", "app/main.py", "usa", 10),
            ("app/a.py", "g", "app/main.py", "usa", 5),
            ("app/otro.py", "homonymo", "app/main.py", "usa", 7),
        ],
    );
    // Después: solo se retiraron las llamadas a `f`; sigue definido y el
    // homónimo sigue vivo.
    let after = snap(
        &symbols,
        &[],
        &[],
        &[],
        &[
            ("app/a.py", "g", "app/main.py", "usa", 5),
            ("app/otro.py", "homonymo", "app/main.py", "usa", 7),
        ],
    );

    let d = compare(&before, &after);
    let v = serde_json::to_value(&d).expect("report JSON");
    assert!(
        v["lost_last_product_use"].is_array(),
        "lost_last_product_use: {v}"
    );
    assert_eq!(
        v["lost_last_product_use"],
        json!([{
            "symbol": "f",
            "path": "app/a.py",
            "base_uses": 2,
            "head_uses": 0,
            "evidence_lines": ["app/main.py:10", "app/main.py:20"],
        }]),
        "{v}"
    );

    // El veredicto no queda `clean` y nombra el símbolo.
    let v = verdict(&d);
    assert_eq!(v.label, "review", "{:?}", v.signals);
    let signal = v
        .signals
        .iter()
        .find(|s| s.contains("last direct product use"))
        .unwrap_or_else(|| panic!("señal ausente: {:?}", v.signals));
    assert!(signal.starts_with("1 symbol(s)"), "{signal}");
    assert!(signal.contains("f (app/a.py)"), "{signal}");
}

#[test]
fn a_symbol_still_used_or_gone_is_not_lost() {
    // `f` sigue usado en el head (otra línea); `borrada` desaparece entera.
    let before = snap(
        &[("app/a.py", "f"), ("app/a.py", "borrada")],
        &[],
        &[],
        &[],
        &[
            ("app/a.py", "f", "app/main.py", "usa", 10),
            ("app/a.py", "borrada", "app/main.py", "usa", 11),
        ],
    );
    let after = snap(
        &[("app/a.py", "f")],
        &[],
        &[],
        &[],
        &[("app/a.py", "f", "app/main.py", "otra", 30)],
    );
    let d = compare(&before, &after);
    let v = serde_json::to_value(&d).expect("report JSON");
    assert_eq!(v["lost_last_product_use"], json!([]), "{v}");
    assert_eq!(v["perdieron_produccion"], json!([]), "{v}");
    // Sin pérdidas: `clean`, aunque el NET-REDUCE siga informándose.
    let v = verdict(&d);
    assert_eq!(v.label, "clean", "{:?}", v.signals);
}

#[test]
fn an_existing_symbol_that_became_an_orphan_forces_review() {
    // `nuevo` documenta el nacimiento en este diff: `x` ya existía, así que
    // es un huérfano viejo (`nuevo = false`) y también fuerza `review`.
    let before = snap(&[("app/a.py", "x")], &[], &[], &[], &[]);
    let after = snap(&[("app/a.py", "x")], &[("app/a.py", "x")], &[], &[], &[]);
    let d = compare(&before, &after);
    let v = serde_json::to_value(&d).expect("report JSON");
    assert_eq!(v["huerfanos_nuevos"][0]["nuevo"], json!(false), "{v}");
    let v = verdict(&d);
    assert_eq!(v.label, "review", "{:?}", v.signals);
    assert!(
        v.signals.iter().any(|s| s.contains("lost every reference")),
        "{:?}",
        v.signals
    );
}

#[test]
fn the_two_loss_lists_answer_different_questions_and_both_name_it() {
    // `y` baja de ALIVE_PRODUCT a ALIVE_NOT_PRODUCT (perdieron_produccion)
    // y además pierde su último uso directo de producto: las dos listas.
    let symbols = [("app/a.py", "y"), ("app/main.py", "usa")];
    let before = snap(
        &symbols,
        &[],
        &[],
        &[],
        &[("app/a.py", "y", "app/main.py", "usa", 4)],
    );
    let after = snap(
        &symbols,
        &[],
        &[],
        &[("app/a.py", "y")],
        &[],
    );
    let d = compare(&before, &after);
    let v = serde_json::to_value(&d).expect("report JSON");
    assert_eq!(v["perdieron_produccion"][0]["name"], json!("y"), "{v}");
    assert_eq!(v["lost_last_product_use"][0]["symbol"], json!("y"), "{v}");
}

#[test]
fn more_than_five_losses_are_cut_in_the_signal_and_complete_in_the_json() {
    let names = ["s0", "s1", "s2", "s3", "s4", "s5", "s6"];
    let symbols: Vec<(&str, &str)> = names.iter().map(|n| ("app/a.py", *n)).collect();
    // Un uso firme de producto en la base para cada uno; ninguno en el head.
    let uses: Vec<(&str, &str, &str, &str, u32)> = names
        .iter()
        .enumerate()
        .map(|(i, n)| ("app/a.py", *n, "app/main.py", "usa", i as u32 + 1))
        .collect();
    let before = snap(&symbols, &[], &[], &[], &uses);
    let after = snap(&symbols, &[], &[], &[], &[]);

    let d = compare(&before, &after);
    let v = serde_json::to_value(&d).expect("report JSON");
    let all: Vec<&str> = v["lost_last_product_use"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["symbol"].as_str().unwrap())
        .collect();
    assert_eq!(all, names, "el JSON no se recorta: {v}");

    let signal = verdict(&d)
        .signals
        .into_iter()
        .find(|s| s.contains("last direct product use"))
        .unwrap_or_else(|| panic!("señal ausente"));
    assert!(signal.starts_with("7 symbol(s)"), "{signal}");
    for n in &names[..5] {
        assert!(signal.contains(&format!("{n} (app/a.py)")), "{signal}");
    }
    assert!(!signal.contains("s5 (app/a.py)"), "{signal}");
    assert!(!signal.contains("s6 (app/a.py)"), "{signal}");
    assert!(signal.ends_with("and 2 more"), "{signal}");
}
