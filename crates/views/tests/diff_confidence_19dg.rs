//! Candado de T-RUST-19DG: cada gemelo estructural de `--diff` lleva
//! `confidence` con sus componentes visibles (forma, tamaño, llamadas o
//! campos compartidos) y la lista va ordenada por confianza descendente.
//! Un gemelo real (misma lógica renombrada) va primero y cuenta como alto;
//! un getter de solo forma no cuenta como alto.
//!
//! Ronda 1: el titular cuenta funciones nuevas (no pares), un original que se
//! movió de archivo no es gemelo, un par test-test no cuenta y `refs` pesa la
//! rareza de lo compartido (una llamada que todos hacen no separa nada).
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

/// [`gram`] de una función en ámbito de test (`#[test]`/`#[cfg(test)]`).
fn test_gram(
    file: &str,
    name: &str,
    skeleton: &str,
    statements: usize,
    calls: &[&str],
    fields: &[&str],
) -> Value {
    let mut v = gram(file, name, skeleton, statements, calls, fields);
    v["test"] = json!(true);
    v
}

/// Snapshot por JSON con área por símbolo y aristas firmas
/// `(origin_file, origin_name, target_file, target_name)`.
fn snap_areas(
    symbols: &[(&str, &str, &str)],
    grams: Vec<Value>,
    edges: &[(&str, &str, &str, &str)],
) -> Snapshot {
    let symbols: Vec<Value> = symbols
        .iter()
        .map(|(file, name, area)| json!({ "file": file, "name": name, "area": area }))
        .collect();
    let edges: Vec<Value> = edges
        .iter()
        .map(|(of, on, tf, tn)| {
            json!({
                "origin_file": of, "origin_name": on, "origin_line": 0,
                "target_file": tf, "target_name": tn, "target_line": 0,
            })
        })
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
        "edges": edges,
    }))
    .expect("snapshot JSON")
}

fn snap(symbols: &[(&str, &str)], grams: Vec<Value>) -> Snapshot {
    let symbols: Vec<(&str, &str, &str)> = symbols.iter().map(|(f, n)| (*f, *n, "app")).collect();
    snap_areas(&symbols, grams, &[])
}

fn twins(d: &mcview_views::DiffReport) -> Vec<Value> {
    serde_json::to_value(d).expect("report JSON")["duplicacion_introducida"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Cuerpo de 5 statements: el gemelo «real» sustancial.
const REAL: &str = "Assign ( Call ( Name ) )|If ( Compare ) Return ( Name )|\
For ( Name ) Assign ( Call ( Attribute ) )|Call ( Attribute ( Name ) )|Return ( Name )";

/// Cuerpo de 1 statement: el getter.
const GETTER: &str = "Return ( Attribute ( Name ( Load ) ) )";

/// Cuerpo de relleno, distinto de [`REAL`] y de [`GETTER`].
const FILLER: &str = "Assign ( Name )|If ( Name )|For ( Name )|Call ( Name )|Return ( Name )";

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
    // Un snapshot viejo no trae statements/calls/fields/test: valen 0/vacío y
    // la confianza se calcula igual (sin reventar).
    let viejo = snap(
        &[("app/a.py", "f")],
        vec![json!({ "file": "app/a.py", "name": "f", "grams": ["a b c d e"] })],
    );
    assert_eq!(viejo.grams[0].statements, 0);
    assert!(viejo.grams[0].calls.is_empty());
    assert!(viejo.grams[0].fields.is_empty());
    assert!(!viejo.grams[0].test, "sin el campo, no es test");
}

#[test]
fn a_moved_original_is_not_a_twin_but_an_alive_one_is() {
    // `procesa` cambió de archivo: su clave vieja ya no está en el head, así
    // que los pares contra ella son una mudanza, no un duplicado.
    let before = snap(
        &[("app/a.py", "procesa")],
        vec![gram("app/a.py", "procesa", REAL, 5, &["valida"], &["total"])],
    );
    let after = snap(
        &[("app/b.py", "procesa"), ("app/c.py", "copia")],
        vec![
            gram("app/b.py", "procesa", REAL, 5, &["valida"], &["total"]),
            gram("app/c.py", "copia", REAL, 5, &["valida"], &["total"]),
        ],
    );
    let d = compare(&before, &after);
    let v = serde_json::to_value(&d).expect("report JSON");
    assert_eq!(
        v["duplicacion_introducida"].as_array().map(Vec::len),
        Some(0),
        "una mudanza no entra a la lista de gemelos: {v}"
    );
    assert_eq!(v["movidas"], 2, "los pares movidos se cuentan aparte: {v}");
    let veredicto = verdict(&d);
    assert!(
        !veredicto
            .signals
            .iter()
            .any(|s| s.starts_with("introduces")),
        "una mudanza no es likely ni shape-only: {:?}",
        veredicto.signals
    );
    assert!(
        veredicto
            .signals
            .iter()
            .any(|s| s == "2 moved twin(s), not counted"),
        "{:?}",
        veredicto.signals
    );
    assert_eq!(veredicto.label, "clean", "no fuerza review");

    // La misma función viva en el head sí es un gemelo: cuenta y va alta.
    let before2 = snap(
        &[("app/a.py", "procesa")],
        vec![gram("app/a.py", "procesa", REAL, 5, &["valida"], &["total"])],
    );
    let after2 = snap(
        &[("app/a.py", "procesa"), ("app/c.py", "copia")],
        vec![
            gram("app/a.py", "procesa", REAL, 5, &["valida"], &["total"]),
            gram("app/c.py", "copia", REAL, 5, &["valida"], &["total"]),
        ],
    );
    let d2 = compare(&before2, &after2);
    assert_eq!(twins(&d2).len(), 1, "un par contra la original viva");
    assert!(
        verdict(&d2)
            .signals
            .iter()
            .any(|s| s == "introduces 1 likely duplicates, 0 shape-only"),
        "{:?}",
        verdict(&d2).signals
    );
}

#[test]
fn the_headline_counts_functions_once_by_best_twin() {
    // Una función nueva que calza con 4 viejas es UNA duplicada, no 4: el
    // titular cuenta funciones (cada una por su mejor gemelo) y el JSON
    // conserva los 4 pares.
    let before = snap(
        &[
            ("app/a.py", "uno"),
            ("app/a.py", "dos"),
            ("app/a.py", "tres"),
            ("app/a.py", "cuatro"),
        ],
        vec![
            gram("app/a.py", "uno", REAL, 5, &["valida"], &["total"]),
            gram("app/a.py", "dos", REAL, 5, &["valida"], &["total"]),
            gram("app/a.py", "tres", REAL, 5, &["valida"], &["total"]),
            gram("app/a.py", "cuatro", REAL, 5, &["valida"], &["total"]),
        ],
    );
    let after = snap(
        &[
            ("app/a.py", "uno"),
            ("app/a.py", "dos"),
            ("app/a.py", "tres"),
            ("app/a.py", "cuatro"),
            ("app/b.py", "nueva"),
        ],
        vec![
            gram("app/a.py", "uno", REAL, 5, &["valida"], &["total"]),
            gram("app/a.py", "dos", REAL, 5, &["valida"], &["total"]),
            gram("app/a.py", "tres", REAL, 5, &["valida"], &["total"]),
            gram("app/a.py", "cuatro", REAL, 5, &["valida"], &["total"]),
            gram("app/b.py", "nueva", REAL, 5, &["valida"], &["total"]),
        ],
    );
    let d = compare(&before, &after);
    assert_eq!(twins(&d).len(), 4, "el JSON conserva los 4 pares");
    assert!(
        verdict(&d)
            .signals
            .iter()
            .any(|s| s == "introduces 1 likely duplicates, 0 shape-only"),
        "{:?}",
        verdict(&d).signals
    );
}

#[test]
fn test_test_pairs_are_not_twins_also_inside_src() {
    // Dos tests con la misma plantilla (los helpers de la preparación):
    // uno en tests/ (área test) y otro #[cfg(test)] dentro de src (área
    // core, marcado `test`). Falso positivo: no son gemelos.
    let before = snap_areas(
        &[
            ("tests/a.py", "test_uno", "test"),
            ("src/x.rs", "test_dos", "core"),
        ],
        vec![
            gram("tests/a.py", "test_uno", REAL, 5, &["prepara"], &[]),
            test_gram("src/x.rs", "test_dos", REAL, 5, &["prepara"], &[]),
        ],
        &[],
    );
    let after = snap_areas(
        &[
            ("tests/a.py", "test_uno", "test"),
            ("src/x.rs", "test_dos", "core"),
            ("tests/a.py", "test_tres", "test"),
            ("src/x.rs", "test_cuatro", "core"),
        ],
        vec![
            gram("tests/a.py", "test_uno", REAL, 5, &["prepara"], &[]),
            test_gram("src/x.rs", "test_dos", REAL, 5, &["prepara"], &[]),
            gram("tests/a.py", "test_tres", REAL, 5, &["prepara"], &[]),
            test_gram("src/x.rs", "test_cuatro", REAL, 5, &["prepara"], &[]),
        ],
        &[],
    );
    let d = compare(&before, &after);
    assert!(
        d.duplicacion_introducida.is_empty(),
        "un par test-test no es gemelo: {:?}",
        d.duplicacion_introducida
    );
    let v = verdict(&d);
    assert!(
        !v.signals.iter().any(|s| s.starts_with("introduces")),
        "ni likely ni shape-only: {:?}",
        v.signals
    );
}

#[test]
fn a_helper_in_test_scope_is_not_a_test() {
    // Como pr_abierta ~ pr_abierta_en: viven en un módulo cfg(test), pero se
    // llaman entre sí (no son tests, son helpers) y el original sigue vivo.
    let before = snap_areas(
        &[("src/r.rs", "pr_abierta", "core"), ("src/r.rs", "usa_pr", "core")],
        vec![
            test_gram("src/r.rs", "pr_abierta", REAL, 5, &["reloj"], &[]),
            test_gram("src/r.rs", "usa_pr", FILLER, 5, &[], &[]),
        ],
        &[("src/r.rs", "usa_pr", "src/r.rs", "pr_abierta")],
    );
    let after = snap_areas(
        &[
            ("src/r.rs", "pr_abierta", "core"),
            ("src/r.rs", "usa_pr", "core"),
            ("src/r.rs", "pr_abierta_en", "core"),
        ],
        vec![
            test_gram("src/r.rs", "pr_abierta", REAL, 5, &["reloj"], &[]),
            test_gram("src/r.rs", "usa_pr", FILLER, 5, &[], &[]),
            test_gram("src/r.rs", "pr_abierta_en", REAL, 5, &["reloj"], &[]),
        ],
        &[
            ("src/r.rs", "usa_pr", "src/r.rs", "pr_abierta"),
            ("src/r.rs", "pr_abierta", "src/r.rs", "pr_abierta_en"),
        ],
    );
    let d = compare(&before, &after);
    let gemelos = twins(&d);
    assert_eq!(gemelos.len(), 1, "un helper no es test: {gemelos:?}");
    assert_eq!(gemelos[0]["name"], "pr_abierta_en");
    assert!(
        gemelos[0]["confidence"].as_f64().unwrap() >= ALTA_CONFIANZA,
        "sigue alto: {}",
        gemelos[0]
    );
}

#[test]
fn one_shared_ubiquitous_call_is_weak_evidence() {
    // 10 funciones más llaman a `constructor`: compartirlo no separa nada.
    let nombres: Vec<String> = (0..10).map(|i| format!("f{i}")).collect();
    let mut before_symbols: Vec<(&str, &str)> = vec![("app/a.py", "vieja")];
    let mut before_grams: Vec<Value> =
        vec![gram("app/a.py", "vieja", REAL, 8, &["constructor"], &[])];
    for name in &nombres {
        before_symbols.push(("app/a.py", name));
        before_grams.push(gram("app/a.py", name, FILLER, 5, &["constructor"], &[]));
    }
    // Un helper que solo comparten el par: la evidencia fuerte.
    before_symbols.push(("app/a.py", "rara"));
    before_grams.push(gram("app/a.py", "rara", GETTER, 1, &["raro"], &[]));
    let before = snap(&before_symbols, before_grams);

    let mut after_symbols: Vec<(&str, &str)> = vec![
        ("app/a.py", "vieja"),
        ("app/a.py", "rara"),
        ("app/b.py", "nueva"),
        ("app/b.py", "rara_nueva"),
    ];
    let mut after_grams: Vec<Value> = vec![
        gram("app/a.py", "vieja", REAL, 8, &["constructor"], &[]),
        gram("app/a.py", "rara", GETTER, 1, &["raro"], &[]),
        gram("app/b.py", "nueva", REAL, 5, &["constructor"], &[]),
        gram("app/b.py", "rara_nueva", GETTER, 1, &["raro"], &[]),
    ];
    for name in &nombres {
        after_symbols.push(("app/a.py", name));
        after_grams.push(gram("app/a.py", name, FILLER, 5, &["constructor"], &[]));
    }
    let after = snap(&after_symbols, after_grams);

    let d = compare(&before, &after);
    let gemelos = twins(&d);
    let de = |name: &str| -> Value {
        gemelos
            .iter()
            .find(|g| g["name"] == name)
            .cloned()
            .unwrap_or_else(|| panic!("sin gemelo para {name}: {gemelos:?}"))
    };
    let nueva = de("nueva");
    let refs = nueva["components"]["refs"].as_f64().unwrap();
    assert!(refs < 0.3, "una llamada de todos vale poco: {refs}");
    assert!(
        nueva["confidence"].as_f64().unwrap() < ALTA_CONFIANZA,
        "no alcanza para likely: {}",
        nueva["confidence"]
    );
    let rara = de("rara_nueva");
    assert_eq!(
        rara["components"]["refs"].as_f64().unwrap(),
        1.0,
        "un helper que solo comparten el par sí es evidencia: {rara}"
    );
}
