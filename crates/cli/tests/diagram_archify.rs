//! T-DIA-01: `--diagram --archify` sobre proyectos sintéticos.
//! Candados (a) usos firmes sin test, (b) trait→impl como `implements`,
//! (c) ids sin choques, (d) omitidos contados, (e) salida byte a byte
//! estable. Sin archify ni Node: solo se parsea el JSON emitido.

mod common;
use common::*;
use serde_json::Value;
use std::path::Path;

fn config_abc(dir: &Path) {
    write(
        dir,
        "mcview.toml",
        "[project]\nname = \"dia\"\nlanguage = \"rust\"\nroot = \".\"\n\n[modules]\nA = [\"src/a\"]\nB = [\"src/b\"]\nC = [\"src/c\"]\n",
    );
}

fn conexion<'a>(doc: &'a Value, from: &str, to: &str) -> Option<&'a Value> {
    doc["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["from"] == from && c["to"] == to)
}

fn archify(dir: &Path, extra: &[&str]) -> Value {
    let mut args = vec!["--diagram", "--archify"];
    args.extend_from_slice(extra);
    let (code, out, err) = run(dir, &args);
    assert_eq!(code, 0, "{err}");
    serde_json::from_str(&out).unwrap_or_else(|e| panic!("salida no JSON: {e}\n{out}"))
}

/// Candado (a): A→B con peso 3 y sus líneas; el `#[test]` de A y el
/// archivo de test de A que usan C no entran. Candado (e): dos corridas,
/// bytes idénticos.
#[test]
fn usos_firmes_con_peso_tres_y_sin_test() {
    let dir = Dir(fixture("dia-usos"));
    config_abc(&dir.0);
    write(
        &dir.0,
        "src/lib.rs",
        "pub mod a;\npub mod a_test;\npub mod b;\npub mod c;\n",
    );
    write(
        &dir.0,
        "src/a.rs",
        "use crate::b::la_b;\n\
         pub fn f1() -> i32 { la_b() }\npub fn f2() -> i32 { la_b() }\npub fn f3() -> i32 { la_b() }\n\
         #[cfg(test)]\nmod pruebas {\n    #[test]\n    fn prueba() -> i32 { crate::c::la_c() }\n}\n",
    );
    write(
        &dir.0,
        "src/a_test.rs",
        "use crate::c::la_c;\n\npub fn desde_archivo_test() -> i32 { la_c() }\n",
    );
    write(
        &dir.0,
        "src/b.rs",
        "use crate::c::la_c;\n\npub fn la_b() -> i32 { la_c() }\n",
    );
    write(&dir.0, "src/c.rs", "pub fn la_c() -> i32 { 1 }\n");

    let doc = archify(&dir.0, &[]);
    assert_eq!(doc["diagram_type"], "architecture");
    assert_eq!(doc["schema_version"], 1);
    assert_eq!(doc["layout"]["mode"], "auto");
    for c in doc["components"].as_array().unwrap() {
        assert_eq!(c["type"], "backend", "{c}");
    }
    let ab = conexion(&doc, "A", "B").unwrap_or_else(|| panic!("falta A→B: {doc}"));
    assert_eq!(ab["label"], "3", "{ab}");
    assert!(ab.get("variant").is_none(), "{ab}");
    let citas = ab["citations"].as_array().unwrap();
    assert_eq!(citas.len(), 3, "{ab}");
    assert!(citas.iter().all(|c| c["path"] == "src/a.rs"), "{citas:?}");
    assert!(conexion(&doc, "B", "C").is_some(), "{doc}");
    assert!(conexion(&doc, "A", "C").is_none(), "el test no entra: {doc}");
    let items: Vec<&str> = doc["cards"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i.as_str().unwrap())
        .collect();
    // Las dos salidas de test (el `#[test]` y el archivo) agregan en una
    // sola arista omitida A→C.
    assert!(
        items.iter().any(|i| i.starts_with("Omitted from test code: 1")),
        "{items:?}"
    );

    // (e) bytes idénticos en dos corridas.
    let args = ["--diagram", "--archify"];
    let (_, out1, _) = run(&dir.0, &args);
    let (_, out2, _) = run(&dir.0, &args);
    assert_eq!(out1, out2);
}

/// Candado (b): trait en A implementado en B → conexión `implements`
/// con `variant: "dashed"`, nunca un `uses` más por ese enlace.
#[test]
fn rasgo_implementado_en_otro_modulo_sale_implements() {
    let dir = Dir(fixture("dia-rasgo"));
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"dia\"\nlanguage = \"rust\"\nroot = \".\"\n\n[modules]\nA = [\"a/\"]\nB = [\"b/\"]\nC = [\"c/\"]\n",
    );
    write(
        &dir.0,
        "a/t.rs",
        "pub trait Rasgo {\n    fn metodo(&self) -> i32;\n}\n",
    );
    write(
        &dir.0,
        "b/i.rs",
        "pub struct Cosa;\nimpl Rasgo for Cosa {\n    fn metodo(&self) -> i32 { 1 }\n}\n",
    );
    write(&dir.0, "c/z.rs", "pub fn suelo() -> i32 { 2 }\n");

    let doc = archify(&dir.0, &[]);
    let imp = conexion(&doc, "A", "B").unwrap_or_else(|| panic!("falta A→B: {doc}"));
    assert_eq!(imp["variant"], "dashed", "{imp}");
    assert_eq!(imp["label"], "implements", "{imp}");
}

/// Candado (c): dos módulos que se normalizan igual reciben ids
/// distintos y válidos.
#[test]
fn nombres_que_se_normalizan_igual_dan_ids_distintos() {
    let dir = Dir(fixture("dia-ids"));
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"dia\"\nlanguage = \"rust\"\nroot = \".\"\n\n[modules]\n\"a b\" = [\"ab/\"]\n\"a-b\" = [\"a-b/\"]\n",
    );
    write(&dir.0, "ab/x.rs", "pub fn uno() -> i32 { dos() }\n");
    write(&dir.0, "a-b/y.rs", "pub fn dos() -> i32 { 1 }\n");

    let doc = archify(&dir.0, &[]);
    let ids: Vec<&str> = doc["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 2, "{doc}");
    assert_ne!(ids[0], ids[1], "{ids:?}");
    for id in &ids {
        let mut chars = id.chars();
        assert!(chars.next().unwrap().is_ascii_alphabetic(), "{id}");
        assert!(
            id.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
            "{id}"
        );
    }
}

/// Umbral: por omisión a lo más 3 salientes por nodo y lo cortado va
/// contado en la tarjeta; con `--min-refs` manda el piso de peso.
/// Candado (d).
#[test]
fn umbral_deja_tres_salientes_y_cuenta_lo_omitido() {
    let dir = Dir(fixture("dia-umbral"));
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"dia\"\nlanguage = \"rust\"\nroot = \".\"\n\n[modules]\nA = [\"src/a.rs\"]\nB = [\"src/b.rs\"]\nC = [\"src/c.rs\"]\nD = [\"src/d.rs\"]\nE = [\"src/e.rs\"]\n",
    );
    write(
        &dir.0,
        "src/lib.rs",
        "pub mod a;\npub mod b;\npub mod c;\npub mod d;\npub mod e;\n",
    );
    let mut cuerpo = String::from("use crate::b::la_b;\nuse crate::c::la_c;\nuse crate::d::la_d;\nuse crate::e::la_e;\n\npub fn usa() -> i32 {\n");
    for (nombre, veces) in [("la_b", 5), ("la_c", 4), ("la_d", 3), ("la_e", 2)] {
        for _ in 0..veces {
            cuerpo.push_str(&format!("    let _ = {nombre}();\n"));
        }
    }
    cuerpo.push_str("    0\n}\n");
    write(&dir.0, "src/a.rs", &cuerpo);
    for (modulo, nombre) in [("b", "la_b"), ("c", "la_c"), ("d", "la_d"), ("e", "la_e")] {
        write(
            &dir.0,
            &format!("src/{modulo}.rs"),
            &format!("pub fn {nombre}() -> i32 {{ 1 }}\n"),
        );
    }

    let doc = archify(&dir.0, &[]);
    let salientes: Vec<&str> = doc["connections"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["from"] == "A")
        .map(|c| c["to"].as_str().unwrap())
        .collect();
    assert_eq!(salientes, ["B", "C", "D"], "{doc}");
    let items: Vec<&str> = doc["cards"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i.as_str().unwrap())
        .collect();
    assert!(
        items.iter().any(|i| i.starts_with("Omitted by threshold: 1")),
        "{items:?}"
    );

    let doc4 = archify(&dir.0, &["--min-refs", "4"]);
    let salientes4: Vec<&str> = doc4["connections"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["from"] == "A")
        .map(|c| c["to"].as_str().unwrap())
        .collect();
    assert_eq!(salientes4, ["B", "C"], "{doc4}");
}

/// Sin `--archify`, `--diagram` sale 2 y lo dice. La regla del umbral
/// por omisión va escrita en `--help`.
#[test]
fn sin_archify_sale_dos_y_la_ayuda_escribe_la_regla() {
    let dir = Dir(fixture("dia-sin-archify"));
    config_abc(&dir.0);
    write(&dir.0, "a/x.rs", "pub fn f() -> i32 { 1 }\n");
    let (code, out, err) = run(&dir.0, &["--diagram"]);
    assert_eq!(code, 2, "{out}{err}");
    assert!(err.contains("--archify"), "{err}");

    let (code, out, _) = run(&dir.0, &["--help"]);
    assert_eq!(code, 0);
    assert!(out.contains("--diagram"), "{out}");
    assert!(out.contains("at most 3 outgoing edges per node"), "{out}");
    assert!(out.contains("--min-refs"), "{out}");
}
