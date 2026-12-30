//! T-RUST-19GK: el aviso de `--orient` separa «es otra función con el
//! mismo nombre» de «falta revisarlo». Un archivo es de otra función
//! solo si cada aparición del nombre como identificador queda
//! explicada por el grafo (definición de otro símbolo, import ya
//! resuelto a otro símbolo, o uso firme de otro símbolo en esa
//! línea); un uso ambiguo, por nombre o sin resolver no explica
//! nada. `product_total`/`test_total`/`file`/`line` no cambian; se
//! agregan `other_symbol_total` y `other_symbol` por archivo, con
//! los que hay que revisar primero. Nombres inventados.

mod common;
use common::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

fn config_19gk(dir: &Dir, language: &str) {
    write(
        dir,
        "mcview.toml",
        &format!(
            "[project]\nname = \"mini19gk\"\nroot = \".\"\nlanguage = \"{language}\"\n\n\
             [areas]\ntest = [\"tests/\"]\n\n\
             [roots]\ndirs = [\"src/\", \"tests/\"]\nproduct_dirs = [\"src/\"]\n\n\
             [modules]\n\"App\" = [\"src/\"]\n"
        ),
    );
}

fn brief(dir: &Path, target: &str) -> Value {
    json(dir, &["--orient", target, "--no-twins"])
}

fn objetivo(v: &Value) -> &Value {
    let ts = v["symbol_targets"].as_array().expect("symbol_targets");
    assert_eq!(ts.len(), 1, "{v}");
    &ts[0]
}

fn menciones(v: &Value) -> &Value {
    objetivo(v)
        .get("name_mentions")
        .unwrap_or_else(|| panic!("name_mentions en {v}"))
}

fn nota_de(v: &Value) -> &str {
    menciones(v)
        .get("note")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("name_mentions.note en {v}"))
}

/// `(file, line, other_symbol?)` en el orden de `files`.
fn entradas(m: &Value) -> Vec<(String, u64, Option<String>)> {
    m["files"]
        .as_array()
        .unwrap_or_else(|| panic!("name_mentions.files en {m}"))
        .iter()
        .map(|f| {
            (
                f["file"].as_str().expect("file").to_owned(),
                f["line"].as_u64().expect("line"),
                f.get("other_symbol").and_then(Value::as_str).map(str::to_owned),
            )
        })
        .collect()
}

fn por_archivo(m: &Value) -> BTreeMap<String, Option<String>> {
    entradas(m).into_iter().map(|(f, _, o)| (f, o)).collect()
}

/// Los que hay que revisar van primero; dentro de cada grupo, por ruta.
fn orden_revisar_primero(m: &Value) {
    let es = entradas(m);
    let primero_otra = es.iter().position(|(_, _, o)| o.is_some());
    if let Some(i) = primero_otra {
        assert!(
            es[i..].iter().all(|(_, _, o)| o.is_some()),
            "revisar primero, despues otra funcion: {m}"
        );
    }
    for grupo in [true, false] {
        let rutas: Vec<&str> = es
            .iter()
            .filter(|(_, _, o)| (o.is_some()) == grupo)
            .map(|(f, _, _)| f.as_str())
            .collect();
        let mut ordenadas = rutas.clone();
        ordenadas.sort_unstable();
        assert_eq!(rutas, ordenadas, "grupo {grupo} por ruta: {m}");
    }
}

fn seccion(dir: &Path, target: &str) -> String {
    let (code, out, err) = run(dir, &["--orient", target, "--no-twins"]);
    assert_eq!(code, 0, "{err}");
    let start = out
        .find("THE SYMBOL")
        .unwrap_or_else(|| panic!("symbol section in:\n{out}"));
    let end = out.find("(the rest of this brief").unwrap_or(out.len());
    out[start..end].to_owned()
}

// ---------------------------------------------------------------- Python

fn espacio_py19gk() -> Dir {
    let dir = fixture("otra19gk-py");
    config_19gk(&dir, "python");
    write(
        &dir,
        "src/base19gk.py",
        "def empuja19gk(n):\n    return n + 1\n\n\nclass Caja19gk:\n    def metodo19gk(self, n):\n        return n + 3\n",
    );
    // A1: solo define la otra función.
    write(
        &dir,
        "src/otra19gk.py",
        "def empuja19gk(n):\n    return n + 100\n",
    );
    // A2: solo usa la otra (definida en el mismo archivo y llamada ahí).
    // En Python el import de la otra queda como referencia ambigua al
    // objetivo por nombre, así que este archivo nunca llegaría a
    // `name_mentions`: el patrón local sí, como en 19GI.
    write(
        &dir,
        "src/usaotra19gk.py",
        "def empuja19gk(n):\n    return n + 100\n\n\ndef usa_local19gk(n):\n    return empuja19gk(n)\n",
    );
    // B: usa la otra local y ademas escribe el nombre sin resolver (kwarg).
    write(
        &dir,
        "src/mixta19gk.py",
        "def empuja19gk(n):\n    return n + 100\n\n\ndef usa_local19gk(n):\n    return empuja19gk(n)\n\n\ndef extra19gk(n):\n    return funcion19gk(empuja19gk=n)\n",
    );
    // C: dos apariciones en una linea (kwarg + llamada) con un solo uso firme.
    write(
        &dir,
        "src/doble19gk.py",
        "def empuja19gk(n):\n    return n + 100\n\n\ndef usa19gk(n):\n    return funcion19gk(empuja19gk=empuja19gk(n))\n",
    );
    // D (apoyo): una función libre homónima del método objetivo.
    write(
        &dir,
        "src/otra_metodo19gk.py",
        "def metodo19gk(n):\n    return n + 200\n",
    );
    // D: solo uso ambiguo de la otra (llamada pelada, sin import).
    write(
        &dir,
        "src/duda19gk.py",
        "def usa_duda19gk(n):\n    return metodo19gk(n)\n",
    );
    dir
}

#[test]
fn python_otra_funcion_19gk() {
    let dir = espacio_py19gk();
    let v = brief(&dir.0, "src/base19gk.py::empuja19gk");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 4, "{v}");
    assert_eq!(m["test_total"], 0, "{v}");
    assert_eq!(m["other_symbol_total"], 2, "{v}");
    let por = por_archivo(&m);
    assert_eq!(
        por["src/otra19gk.py"].as_deref(),
        Some("src/otra19gk.py::empuja19gk"),
        "{v}"
    );
    assert_eq!(
        por["src/usaotra19gk.py"].as_deref(),
        Some("src/usaotra19gk.py::empuja19gk"),
        "{v}"
    );
    assert_eq!(por["src/mixta19gk.py"], None, "B por revisar: {v}");
    assert_eq!(por["src/doble19gk.py"], None, "C por revisar: {v}");
    orden_revisar_primero(&m);
    // La nota de la mezcla: K por revisar; N de otra función.
    assert_eq!(
        nota_de(&v),
        "2 more production files write empuja19gk, not confirmed as users; \
         another 2 use a different function with that name",
        "{v}"
    );
    // La terminal: revisar primero y marca las otras.
    let s = seccion(&dir.0, "src/base19gk.py::empuja19gk");
    let pos_mixta = s.find("src/mixta19gk.py").expect(&s);
    let pos_otra = s.find("src/otra19gk.py:").expect(&s);
    assert!(pos_mixta < pos_otra, "revisar antes que otra:\n{s}");
    assert!(
        s.contains("(different function: src/otra19gk.py::empuja19gk)"),
        "{s}"
    );
    // D: en Python el respaldo por nombre es ambiguo para todo
    // homónimo, objetivo incluido: la duda queda en los ambiguos del
    // objetivo (ya «por revisar» ahí), nunca como firme ni como otra
    // en `name_mentions`.
    let met = brief(&dir.0, "src/base19gk.py::metodo19gk");
    let mm = menciones(&met).clone();
    let porm = por_archivo(&mm);
    assert!(!porm.contains_key("src/duda19gk.py"), "D no llega a menciones: {met}");
    let amb_met: Vec<&str> = objetivo(&met)["ambiguous_uses"]
        .as_array()
        .expect("ambiguous_uses")
        .iter()
        .filter_map(|u| u["file"].as_str())
        .collect();
    assert!(amb_met.contains(&"src/duda19gk.py"), "D ambiguo del objetivo: {met}");
    assert_eq!(
        porm["src/otra_metodo19gk.py"].as_deref(),
        Some("src/otra_metodo19gk.py::metodo19gk"),
        "{met}"
    );
    let otro = brief(&dir.0, "src/otra_metodo19gk.py::metodo19gk");
    let ambiguos: Vec<&str> = objetivo(&otro)["ambiguous_uses"]
        .as_array()
        .expect("ambiguous_uses")
        .iter()
        .filter_map(|u| u["file"].as_str())
        .collect();
    assert!(ambiguos.contains(&"src/duda19gk.py"), "duda ambiguo de la libre: {otro}");
}

// ------------------------------------------------------------ TypeScript

fn espacio_ts19gk() -> Dir {
    let dir = fixture("otra19gk-ts");
    config_19gk(&dir, "typescript");
    write(
        &dir,
        "src/base19gk.ts",
        "export function empuja19gk(n: number): number {\n  return n + 1;\n}\n\nexport class Caja19gk {\n  metodo19gk(n: number): number {\n    return n + 3;\n  }\n}\n",
    );
    write(
        &dir,
        "src/otra19gk.ts",
        "export function empuja19gk(n: number): number {\n  return n + 100;\n}\n",
    );
    write(
        &dir,
        "src/usaotra19gk.ts",
        "import { empuja19gk } from \"./otra19gk\";\n\nexport function usa19gk(n: number): number {\n  return empuja19gk(n);\n}\n",
    );
    write(
        &dir,
        "src/mixta19gk.ts",
        "import { empuja19gk } from \"./otra19gk\";\n\nexport function usa19gk(n: number): number {\n  return empuja19gk(n);\n}\n\nexport function extra19gk(o: unknown): unknown {\n  return { empuja19gk: o };\n}\n",
    );
    write(
        &dir,
        "src/doble19gk.ts",
        "import { empuja19gk } from \"./otra19gk\";\n\nexport function usa19gk(n: number): number {\n  return funcion19gk({ empuja19gk: empuja19gk(n) });\n}\n",
    );
    write(
        &dir,
        "src/otra_metodo19gk.ts",
        "export function metodo19gk(n: number): number {\n  return n + 200;\n}\n",
    );
    write(
        &dir,
        "src/duda19gk.ts",
        "export function usa_duda19gk(n: number): number {\n  return metodo19gk(n);\n}\n",
    );
    dir
}

#[test]
fn typescript_otra_funcion_19gk() {
    let dir = espacio_ts19gk();
    let v = brief(&dir.0, "src/base19gk.ts::empuja19gk");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 4, "{v}");
    assert_eq!(m["other_symbol_total"], 2, "{v}");
    let por = por_archivo(&m);
    assert_eq!(
        por["src/usaotra19gk.ts"].as_deref(),
        Some("src/otra19gk.ts::empuja19gk"),
        "{v}"
    );
    assert_eq!(por["src/mixta19gk.ts"], None, "B por revisar: {v}");
    assert_eq!(por["src/doble19gk.ts"], None, "C por revisar: {v}");
    assert!(por["src/otra19gk.ts"].is_some(), "{v}");
    orden_revisar_primero(&m);
    let met = brief(&dir.0, "src/base19gk.ts::metodo19gk");
    let porm = por_archivo(menciones(&met));
    assert_eq!(porm["src/duda19gk.ts"], None, "D por revisar: {met}");
    assert_eq!(
        porm["src/otra_metodo19gk.ts"].as_deref(),
        Some("src/otra_metodo19gk.ts::metodo19gk"),
        "{met}"
    );
    // La llamada pelada no enlaza firme a la libre homónima: sin uso
    // firme del otro, el archivo queda por revisar (sin resolver, en
    // este lenguaje; el ambiguo explica lo mismo: nada).
    let otro = brief(&dir.0, "src/otra_metodo19gk.ts::metodo19gk");
    let firmes: Vec<&str> = objetivo(&otro)["uses"]
        .as_array()
        .expect("uses")
        .iter()
        .filter_map(|u| u["file"].as_str())
        .collect();
    assert!(!firmes.contains(&"src/duda19gk.ts"), "duda nunca firme: {otro}");
}

// -------------------------------------------------------------------- Go

fn espacio_go19gk() -> Dir {
    let dir = fixture("otra19gk-go");
    config_19gk(&dir, "go");
    write(&dir, "go.mod", "module example.com/app19gk\n\ngo 1.21\n");
    write(
        &dir,
        "src/base19gk.go",
        "package app19gk\n\nfunc Empuja19gk(n int) int {\n\treturn n + 1\n}\n\ntype Caja19gk struct{}\n\nfunc (c *Caja19gk) Metodo19gk(n int) int {\n\treturn n + 3\n}\n",
    );
    write(
        &dir,
        "src/otra19gk/otra19gk.go",
        "package otra19gk\n\nfunc Empuja19gk(n int) int {\n\treturn n + 100\n}\n",
    );
    write(
        &dir,
        "src/otra19gk/otra_metodo19gk.go",
        "package otra19gk\n\nfunc Metodo19gk(n int) int {\n\treturn n + 200\n}\n",
    );
    write(
        &dir,
        "src/usaotra19gk.go",
        "package app19gk\n\nimport otra19gk \"example.com/app19gk/src/otra19gk\"\n\nfunc Usa19gk(n int) int {\n\treturn otra19gk.Empuja19gk(n)\n}\n",
    );
    write(
        &dir,
        "src/mixta19gk.go",
        "package app19gk\n\nimport otra19gk \"example.com/app19gk/src/otra19gk\"\n\ntype CajaMixta19gk struct {\n\tEmpuja19gk int\n}\n\nfunc Usa19gk(n int) int {\n\treturn otra19gk.Empuja19gk(n)\n}\n\nfunc Extra19gk(c CajaMixta19gk) int {\n\treturn c.Empuja19gk\n}\n",
    );
    write(
        &dir,
        "src/doble19gk.go",
        "package app19gk\n\nimport otra19gk \"example.com/app19gk/src/otra19gk\"\n\ntype CajaDoble19gk struct {\n\tEmpuja19gk int\n}\n\nfunc Usa19gk(c CajaDoble19gk, n int) int {\n\treturn c.Empuja19gk + otra19gk.Empuja19gk(n)\n}\n",
    );
    // D en su propio paquete: en el paquete del método la llamada
    // pelada enlaza firme al objetivo («same package») y no llegaría.
    write(
        &dir,
        "src/duda19gk/duda19gk.go",
        "package duda19gk\n\nfunc UsaDuda19gk(n int) int {\n\treturn Metodo19gk(n)\n}\n",
    );
    dir
}

#[test]
fn go_otra_funcion_19gk() {
    let dir = espacio_go19gk();
    let v = brief(&dir.0, "src/base19gk.go::Empuja19gk");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 4, "{v}");
    assert_eq!(m["other_symbol_total"], 2, "{v}");
    let por = por_archivo(&m);
    assert_eq!(
        por["src/usaotra19gk.go"].as_deref(),
        Some("src/otra19gk/otra19gk.go::Empuja19gk"),
        "{v}"
    );
    assert_eq!(por["src/mixta19gk.go"], None, "B por revisar: {v}");
    assert_eq!(por["src/doble19gk.go"], None, "C por revisar: {v}");
    assert!(por["src/otra19gk/otra19gk.go"].is_some(), "{v}");
    orden_revisar_primero(&m);
    assert_eq!(
        nota_de(&v),
        "2 more production files write Empuja19gk, not confirmed as users; \
         another 2 use a different function with that name",
        "{v}"
    );
    let met = brief(&dir.0, "src/base19gk.go::Metodo19gk");
    let porm = por_archivo(menciones(&met));
    assert_eq!(porm["src/duda19gk/duda19gk.go"], None, "D por revisar: {met}");
    assert_eq!(
        porm["src/otra19gk/otra_metodo19gk.go"].as_deref(),
        Some("src/otra19gk/otra_metodo19gk.go::Metodo19gk"),
        "{met}"
    );
    let otro = brief(&dir.0, "src/otra19gk/otra_metodo19gk.go::Metodo19gk");
    let firmes: Vec<&str> = objetivo(&otro)["uses"]
        .as_array()
        .expect("uses")
        .iter()
        .filter_map(|u| u["file"].as_str())
        .collect();
    assert!(!firmes.contains(&"src/duda19gk/duda19gk.go"), "duda nunca firme: {otro}");
}

// ------------------------------------------------------------------ Rust

fn espacio_rs19gk() -> Dir {
    let dir = fixture("otra19gk-rs");
    config_19gk(&dir, "rust");
    write(
        &dir,
        "src/lib.rs",
        "pub mod base19gk;\npub mod otra19gk;\npub mod otra_metodo19gk;\npub mod usaotra19gk;\npub mod mixta19gk;\npub mod doble19gk;\npub mod duda19gk;\n",
    );
    write(
        &dir,
        "src/base19gk.rs",
        "pub fn empuja19gk(n: u32) -> u32 {\n    n + 1\n}\n\npub struct Caja19gk;\n\nimpl Caja19gk {\n    pub fn metodo19gk(&self, n: u32) -> u32 {\n        n + 3\n    }\n}\n",
    );
    write(
        &dir,
        "src/otra19gk.rs",
        "pub fn empuja19gk(n: u32) -> u32 {\n    n + 100\n}\n",
    );
    write(
        &dir,
        "src/otra_metodo19gk.rs",
        "pub fn metodo19gk(n: u32) -> u32 {\n    n + 200\n}\n",
    );
    write(
        &dir,
        "src/usaotra19gk.rs",
        "use crate::otra19gk::empuja19gk;\n\npub fn usa19gk(n: u32) -> u32 {\n    empuja19gk(n)\n}\n",
    );
    write(
        &dir,
        "src/mixta19gk.rs",
        "use crate::otra19gk::empuja19gk;\n\npub fn usa19gk(n: u32) -> u32 {\n    empuja19gk(n)\n}\n\npub struct OtroMixta19gk {\n    pub empuja19gk: u32,\n    pub otro19gk: u32,\n}\n\npub fn extra19gk(o: &OtroMixta19gk) -> u32 {\n    o.empuja19gk\n}\n",
    );
    // C: campo y llamada en la misma linea, un solo uso firme de la otra.
    write(
        &dir,
        "src/doble19gk.rs",
        "use crate::otra19gk::empuja19gk;\n\npub struct OtroDoble19gk {\n    pub empuja19gk: u32,\n    pub otro19gk: u32,\n}\n\npub fn usa19gk(n: u32) -> u32 {\n    let o = OtroDoble19gk { empuja19gk: empuja19gk(n), otro19gk: 0 };\n    o.otro19gk\n}\n",
    );
    write(
        &dir,
        "src/duda19gk.rs",
        "pub fn usa_duda19gk(n: u32) -> u32 {\n    metodo19gk(n)\n}\n",
    );
    dir
}

#[test]
fn rust_otra_funcion_19gk() {
    let dir = espacio_rs19gk();
    let v = brief(&dir.0, "src/base19gk.rs::empuja19gk");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 4, "{v}");
    assert_eq!(m["other_symbol_total"], 2, "{v}");
    let por = por_archivo(&m);
    assert_eq!(
        por["src/usaotra19gk.rs"].as_deref(),
        Some("src/otra19gk.rs::empuja19gk"),
        "{v}"
    );
    assert_eq!(por["src/mixta19gk.rs"], None, "B por revisar: {v}");
    assert_eq!(por["src/doble19gk.rs"], None, "C por revisar: {v}");
    assert!(por["src/otra19gk.rs"].is_some(), "{v}");
    orden_revisar_primero(&m);
    let met = brief(&dir.0, "src/base19gk.rs::metodo19gk");
    let porm = por_archivo(menciones(&met));
    assert_eq!(porm["src/duda19gk.rs"], None, "D por revisar: {met}");
    assert_eq!(
        porm["src/otra_metodo19gk.rs"].as_deref(),
        Some("src/otra_metodo19gk.rs::metodo19gk"),
        "{met}"
    );
    let otro = brief(&dir.0, "src/otra_metodo19gk.rs::metodo19gk");
    let ambiguos: Vec<&str> = objetivo(&otro)["ambiguous_uses"]
        .as_array()
        .expect("ambiguous_uses")
        .iter()
        .filter_map(|u| u["file"].as_str())
        .collect();
    assert!(ambiguos.contains(&"src/duda19gk.rs"), "duda ambiguo del metodo: {otro}");
}

// -------------------------------------------- orden, tope y textos de la nota

#[test]
fn orden_y_tope_con_mezcla_19gk() {
    let dir = fixture("otra19gk-py-orden");
    config_19gk(&dir, "python");
    write(
        &dir,
        "src/base19gk.py",
        "def sobran19gk(n):\n    return n + 1\n",
    );
    // De otra función, con ruta temprana a propósito.
    for i in 0..15 {
        write(
            &dir,
            &format!("src/aaa{i:02}19gk.py"),
            "def sobran19gk(n):\n    return n + 100\n",
        );
    }
    // Por revisar, con ruta tardía a propósito.
    for i in 0..10 {
        write(
            &dir,
            &format!("src/zzz{i:02}19gk.py"),
            "def nota19gk(n):\n    return funcion19gk(sobran19gk=n)\n",
        );
    }
    let v = brief(&dir.0, "src/base19gk.py::sobran19gk");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 25, "{v}");
    assert_eq!(m["test_total"], 0, "{v}");
    assert_eq!(m["other_symbol_total"], 15, "{v}");
    let es = entradas(&m);
    assert_eq!(es.len(), 20, "{v}");
    // Primero las 10 por revisar (zzz…), luego 10 de otra (aaa…) hasta el tope.
    for (i, (f, _, o)) in es.iter().enumerate() {
        if i < 10 {
            assert!(f.starts_with("src/zzz"), "revisar primero: {v}");
            assert_eq!(*o, None, "{v}");
        } else {
            assert!(f.starts_with("src/aaa"), "otra despues: {v}");
            assert!(o.is_some(), "{v}");
        }
    }
    orden_revisar_primero(&m);
    assert_eq!(
        nota_de(&v),
        "10 more production files write sobran19gk, not confirmed as users; \
         another 15 use a different function with that name",
        "{v}"
    );
    // MCP (full) lleva el mismo objeto que --json.
    let p = mcp(
        &dir.0,
        "mcview_orient",
        json!({"target": "src/base19gk.py::sobran19gk", "twins": false, "full": true}),
    );
    assert_eq!(menciones(&p), menciones(&v), "MCP vs --json:\n{p}\nvs\n{v}");
}

#[test]
fn nota_solo_otra_y_ninguna_otra_19gk() {
    let dir = fixture("otra19gk-py-notas");
    config_19gk(&dir, "python");
    write(
        &dir,
        "src/base19gk.py",
        "def objetivo19gk(n):\n    return n + 1\n\n\ndef pendiente19gk(n):\n    return n + 2\n",
    );
    write(
        &dir,
        "src/otra19gk.py",
        "def objetivo19gk(n):\n    return n + 100\n",
    );
    // Todos son de otra función: sin «complete».
    let v = brief(&dir.0, "src/base19gk.py::objetivo19gk");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 1, "{v}");
    assert_eq!(m["other_symbol_total"], 1, "{v}");
    assert_eq!(
        nota_de(&v),
        "1 remaining production file uses a different function named objetivo19gk; none left to check",
        "{v}"
    );
    assert!(!nota_de(&v).contains("complete"), "{v}");
    // MCP sin full coincide en la nota para esta respuesta corta.
    let p = mcp(
        &dir.0,
        "mcview_orient",
        json!({"target": "src/base19gk.py::objetivo19gk", "twins": false, "full": false}),
    );
    assert_eq!(nota_de(&p), nota_de(&v), "{p}");
    // Ninguno es de otra función: el texto de hoy, palabra por palabra,
    // y sin la clave nueva.
    write(
        &dir,
        "src/pendiente19gk.py",
        "def nota19gk(n):\n    return funcion19gk(pendiente19gk=n)\n",
    );
    let v = brief(&dir.0, "src/base19gk.py::pendiente19gk");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 1, "{v}");
    assert!(m.get("other_symbol_total").is_none(), "omitida si es 0: {v}");
    assert_eq!(
        nota_de(&v),
        "1 more production file writes pendiente19gk, not confirmed as users",
        "{v}"
    );
    // Todos de otra con ambiguos: se conserva lo que hoy se dice de ellos.
    write(
        &dir,
        "src/duda19gk.py",
        "def usa_duda19gk(n):\n    return objetivo19gk(n)\n",
    );
    let v = brief(&dir.0, "src/base19gk.py::objetivo19gk");
    assert_eq!(menciones(&v)["other_symbol_total"], 1, "{v}");
    let nota = nota_de(&v).to_owned();
    assert!(!nota.contains("complete"), "{nota}");
    assert!(nota.contains("none left to check"), "{nota}");
    assert!(nota.contains("ambiguous"), "{nota}");
    assert!(nota.contains("checking"), "{nota}");
}

/// `file:line` of each call in `reached_via`: calls made through the base.
fn llamadas_por_la_base(v: &Value) -> Vec<String> {
    objetivo(v)["reached_via"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|base| base["uses"].as_array().into_iter().flatten())
        .map(|u| format!("{}:{}", u["file"].as_str().unwrap(), u["line"]))
        .collect()
}

#[test]
fn metodo_heredado_queda_por_revisar_19gk() {
    let d = fixture("otra-funcion-herencia-19gk");
    config_19gk(&d, "python");
    write(
        &d.0,
        "src/base.py",
        "class Forma:\n    def pintar(self):\n        return 0\n",
    );
    write(
        &d.0,
        "src/media.py",
        "from src.base import Forma\n\nclass Media(Forma):\n    pass\n",
    );
    write(
        &d.0,
        "src/hija.py",
        "from src.media import Media\n\nclass Hija(Media):\n    def pintar(self):\n        return 1\n",
    );
    write(
        &d.0,
        "src/ajena.py",
        "class Ajena:\n    def pintar(self):\n        return 2\n",
    );
    write(
        &d.0,
        "src/por_base.py",
        "from src.base import Forma\n\ndef usa(f: Forma):\n    return f.pintar()\n",
    );
    write(
        &d.0,
        "src/por_ajena.py",
        "from src.ajena import Ajena\n\ndef usa(a: Ajena):\n    return a.pintar()\n",
    );
    let v = brief(&d.0, "src/hija.py::pintar");
    let m = por_archivo(menciones(&v));
    // Called on the base: it may be `Hija` at run time. It has its own list,
    // so it is not left among the names to check.
    assert!(!m.contains_key("src/por_base.py"), "{v}");
    assert_eq!(llamadas_por_la_base(&v), ["src/por_base.py:4"], "{v}");
    // An unrelated class, and the base's own definition, are other functions.
    assert_eq!(m["src/por_ajena.py"].as_deref(), Some("src/ajena.py::pintar"), "{v}");
    assert_eq!(m["src/base.py"].as_deref(), Some("src/base.py::pintar"), "{v}");
    // The call that may be `Hija` is already listed above.
    assert_eq!(
        nota_de(&v),
        "3 remaining production files use a different function named pintar; none left to check",
        "{v}"
    );
}

#[test]
fn metodo_de_trait_queda_por_revisar_19gk() {
    let d = fixture("otra-funcion-trait-19gk");
    config_19gk(&d, "rust");
    write(&d.0, "src/lib.rs", "pub mod forma;\npub mod hija;\npub mod usa;\n");
    write(
        &d.0,
        "src/forma.rs",
        "pub trait Forma {\n    fn pintar(&self) -> u32;\n}\n",
    );
    write(
        &d.0,
        "src/hija.rs",
        "use crate::forma::Forma;\npub struct Hija;\nimpl Forma for Hija {\n    fn pintar(&self) -> u32 {\n        1\n    }\n}\n",
    );
    write(
        &d.0,
        "src/usa.rs",
        "use crate::forma::Forma;\npub fn usa(f: &dyn Forma) -> u32 {\n    f.pintar()\n}\n",
    );
    let v = brief(&d.0, "src/hija.rs::pintar");
    let m = por_archivo(menciones(&v));
    assert!(!m.contains_key("src/usa.rs"), "{v}");
    assert_eq!(llamadas_por_la_base(&v), ["src/usa.rs:3"], "{v}");
    assert_eq!(m["src/forma.rs"].as_deref(), Some("src/forma.rs::pintar"), "{v}");
}

/// Las llamadas a nivel de módulo viven en una entrada aparte del caché:
/// la respuesta no puede depender de si el grafo se acaba de construir.
#[test]
fn misma_respuesta_con_y_sin_cache_19gk() {
    let d = fixture("otra-funcion-cache-19gk");
    config_19gk(&d, "python");
    write(&d.0, "src/uno.py", "def armar():\n    return 1\n");
    write(
        &d.0,
        "src/dos.py",
        "def armar():\n    return 2\n\nif __name__ == \"__main__\":\n    armar()\n",
    );
    let sin_cache = brief(&d.0, "src/uno.py::armar");
    let esperado = menciones(&sin_cache);
    assert_eq!(
        por_archivo(esperado)["src/dos.py"].as_deref(),
        Some("src/dos.py::armar"),
        "{sin_cache}"
    );
    for vuelta in ["fría", "con caché", "con caché otra vez"] {
        let (codigo, salida, error) =
            run(&d.0, &["--orient", "src/uno.py::armar", "--no-twins", "--json"]);
        assert_eq!(codigo, 0, "{error}");
        let v: Value = serde_json::from_str(&salida).expect("json");
        assert_eq!(menciones(&v), esperado, "{vuelta}");
    }
}
