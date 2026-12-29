//! Candados de T-RUST-19GQ (B y D): la señal de zona fría no fuerza
//! `review` (es un dato, y sigue apareciendo con el peso corregido); las
//! señales de producción perdida y de subcomando perdido salen en inglés.

use mcview_views::diff::InvocacionPerdida;
use mcview_views::{compare, verdict, FileMass, HuerfanoNuevo, Snapshot};
use serde_json::{json, Value};

fn keys(xs: &[(&str, &str)]) -> Vec<Value> {
    xs.iter()
        .map(|(file, name)| json!({ "file": file, "name": name }))
        .collect()
}

fn snap(
    symbols: &[(&str, &str, &str)],
    dead: &[(&str, &str)],
    weak: &[(&str, &str)],
    not_product: &[(&str, &str)],
    rows: Vec<FileMass>,
) -> Snapshot {
    let symbols: Vec<Value> = symbols
        .iter()
        .map(|(file, name, area)| json!({ "file": file, "name": name, "area": area }))
        .collect();
    serde_json::from_value(json!({
        "symbols": symbols,
        "dead": keys(dead),
        "weak": keys(weak),
        "alive_not_product": keys(not_product),
        "rows": rows,
        "conc": {"archivos_50pct": null, "archivos_80pct": null, "total": 0},
        "grams": [],
        "jaccard_threshold": 0.8,
    }))
    .expect("snapshot JSON")
}

fn row(file: &str, pct: f64) -> FileMass {
    FileMass {
        file: file.to_owned(),
        mass: pct,
        pct,
        symbols: 1,
        frios: 0,
    }
}

/// B sola: superficie nueva en el núcleo con peso frío alcanza para la
/// señal, pero el veredicto queda `clean` y el texto lo dice.
#[test]
fn cold_zone_alone_is_informative_and_stays_clean() {
    let before = snap(
        &[("core/a.py", "brisa", "core")],
        &[],
        &[],
        &[],
        vec![row("core/a.py", 99.0)],
    );
    let after = snap(
        &[
            ("core/a.py", "brisa", "core"),
            ("core/z.py", "cenit", "core"),
        ],
        &[],
        &[],
        &[],
        vec![row("core/z.py", 0.0)],
    );
    let d = compare(&before, &after);
    assert!(d.net_symbols.get("core").copied().unwrap_or(0) > 0, "{d:?}");
    assert_eq!(d.change_heat_pct, 0.0, "{d:?}");

    let v = verdict(&d);
    assert_eq!(v.label, "clean", "la zona fría no fuerza review: {v:?}");
    assert_eq!(
        v.signals,
        ["adds surface to the core in a cold zone (mass < 0.05%): informative only"]
    );
}

/// B junto a otra señal que sí decide: el conjunto sigue en `review` y
/// ambas señales aparecen.
#[test]
fn cold_zone_with_a_deciding_signal_stays_review() {
    let before = snap(
        &[("core/a.py", "brisa", "core")],
        &[],
        &[],
        &[],
        vec![row("core/a.py", 99.0)],
    );
    let after = snap(
        &[
            ("core/a.py", "brisa", "core"),
            ("core/z.py", "cenit", "core"),
        ],
        &[],
        &[],
        &[],
        vec![row("core/z.py", 0.0)],
    );
    let mut d = compare(&before, &after);
    d.huerfanos_nuevos.push(HuerfanoNuevo {
        name: "cenit".to_owned(),
        file: "core/z.py".to_owned(),
        area: "core".to_owned(),
        nuevo: true,
    });

    let v = verdict(&d);
    assert_eq!(v.label, "review", "{v:?}");
    assert!(
        v.signals
            .iter()
            .any(|s| s.contains("adds 1 symbol(s) that nothing references")),
        "{v:?}"
    );
    assert!(
        v.signals.iter().any(|s| s.contains("cold zone")),
        "la señal fría sigue apareciendo: {v:?}"
    );
}

/// D: la señal de lo que quedó vivo solo por tests o por nombre ambiguo,
/// en inglés y con los mismos nombres.
#[test]
fn lost_production_signal_is_in_english() {
    let symbols = [
        ("app/a.py", "mirela", "app"),
        ("app/a.py", "zolda", "app"),
        ("app/a.py", "muerta", "app"),
        ("app/a.py", "borrada", "app"),
        ("tests/t.py", "test_mirela", "test"),
    ];
    let before = snap(&symbols, &[], &[], &[("tests/t.py", "test_mirela")], vec![]);
    let after = snap(
        &[
            ("app/a.py", "mirela", "app"),
            ("app/a.py", "zolda", "app"),
            ("app/a.py", "muerta", "app"),
            ("tests/t.py", "test_mirela", "test"),
        ],
        &[("app/a.py", "muerta")],
        &[("app/a.py", "zolda")],
        &[("app/a.py", "mirela"), ("tests/t.py", "test_mirela")],
        vec![],
    );

    let d = compare(&before, &after);
    let v = verdict(&d);
    assert_eq!(v.label, "review", "{v:?}");
    let signal = v
        .signals
        .iter()
        .find(|s| s.contains("stayed alive only through tests"))
        .unwrap_or_else(|| panic!("señal en inglés ausente: {:?}", v.signals));
    assert!(
        signal.starts_with("2 symbol(s) stayed alive only through tests or an ambiguous name:"),
        "{signal}"
    );
    assert!(signal.contains("mirela (app/a.py)"), "{signal}");
    assert!(signal.contains("zolda (app/a.py)"), "{signal}");
    assert!(!signal.contains("quedaron"), "{signal}");
}

/// D: la señal del subcomando sin invocación de producción, en inglés y
/// con el mismo nombre y la misma evidencia.
#[test]
fn lost_subcommand_signal_is_in_english() {
    let empty = snap(&[("app/a.py", "brisa", "app")], &[], &[], &[], vec![]);
    let mut d = compare(&empty, &empty);
    d.invocaciones_perdidas = vec![InvocacionPerdida {
        palabras: vec!["config".to_owned(), "limpiar".to_owned()],
        evidencia: vec!["app/worker.py:6".to_owned()],
    }];

    let v = verdict(&d);
    assert_eq!(v.label, "review", "{v:?}");
    assert_eq!(
        v.signals,
        ["1 project subcommand(s) with no production invocation: config limpiar (app/worker.py:6)"]
    );
}
