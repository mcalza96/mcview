//! T-RUST-19FY: `--sequence` marca `loop` (la función tiene un bucle
//! propio) y `loop, inside a loop` (además, la llamada directa corre
//! dentro de un bucle de quien llama), en texto y en JSON (CLI y MCP).
//! Las mismas marcas salen en un proyecto Python y uno TypeScript.

mod common;
use common::*;

use serde_json::{json, Value};
use std::path::Path;

const TOML_RS: &str = "[project]\nname = \"mini19fy\"\nroot = \".\"\nlanguage = \"rust\"\n\
     [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n";

fn buscar<'a>(n: &'a Value, name: &str) -> Option<&'a Value> {
    if n["name"] == Value::String(name.to_owned()) {
        return Some(n);
    }
    n["steps"].as_array()?.iter().find_map(|s| buscar(s, name))
}

fn secuencia(dir: &Path, entry: &str) -> Value {
    json(dir, &["--sequence", entry])
}

fn buscar_paso<'a>(v: &'a Value, name: &str) -> &'a Value {
    buscar(&v["tree"], name).unwrap_or_else(|| panic!("step {name} in {v}"))
}

fn proyecto_rust() -> Dir {
    let d = fixture("bucles-19fy");
    write(&d.0, "mcview.toml", TOML_RS);
    write(
        &d.0,
        "src/lib.rs",
        "pub mod alfa {\n\
         \u{20}pub fn guardar(x: u32) -> u32 { let v = [x]; if v.iter().any(|c| *c == x) { 0 } else { x } }\n\
         }\n\
         pub mod beta {\n\
         \u{20}pub fn guardar(x: u32) -> u32 { let v = [x]; if v.iter().any(|c| *c == x) { 0 } else { x } }\n\
         }\n\
         pub fn recargar(v: Vec<u32>) -> u32 {\n\
         \u{20}let mut s = 0;\n\
         \u{20}for x in v { s += guardar_z(x); }\n\
         \u{20}s\n\
         }\n\
         pub fn guardar_z(x: u32) -> u32 { let v = [x]; if v.iter().any(|c| *c == x) { 0 } else { x } }\n\
         pub fn solo_llamante(v: Vec<u32>) -> u32 {\n\
         \u{20}let mut s = 0;\n\
         \u{20}for x in v { s += plana(x); }\n\
         \u{20}s\n\
         }\n\
         pub fn plana(x: u32) -> u32 { x + 1 }\n\
         pub fn solo_llamada(x: u32) -> u32 { guardar_z(x) }\n\
         pub fn con_opcion(x: u32) -> u32 {\n\
         \u{20}let o = Some(x);\n\
         \u{20}o.map(|y| plana(y)).unwrap_or(0)\n\
         }\n\
         pub fn en_cabecera() -> u32 {\n\
         \u{20}let mut s = 0;\n\
         \u{20}for x in fabrica() { s += plana(x); }\n\
         \u{20}s\n\
         }\n\
         pub fn fabrica() -> Vec<u32> { vec![1] }\n\
         pub fn en_condicion() -> u32 {\n\
         \u{20}while vigente() { return plana(1); }\n\
         \u{20}0\n\
         }\n\
         pub fn vigente() -> bool { false }\n\
         pub fn en_retorno() -> u32 { loop { return plana(1); } }\n\
         pub fn en_corte() -> u32 { loop { break plana(1); } }\n\
         pub fn en_cierre_no_pasado(v: Vec<u32>) -> u32 {\n\
         \u{20}let mut s = 0;\n\
         \u{20}for x in &v { let c = || plana(x); s += c(); }\n\
         \u{20}s\n\
         }\n\
         pub fn es_cero(x: &u32) -> bool { *x == 0 }\n\
         pub fn con_ruta(v: Vec<u32>) -> bool { v.iter().any(es_cero) }\n\
         pub fn dos_llamadas(v: Vec<u32>) -> u32 {\n\
         \u{20}let mut s = plana(1);\n\
         \u{20}for x in v { s += plana(x); }\n\
         \u{20}s\n\
         }\n\
         pub fn ambigua(v: Vec<u32>) -> u32 {\n\
         \u{20}let mut s = 0;\n\
         \u{20}for x in v { let t = (alfa::guardar(x), beta::guardar(x)); s += t.0 + t.1; }\n\
         \u{20}s\n\
         }\n\
         pub fn ambigua2(x: u32) -> u32 { guardar(x) }\n",
    );
    d
}

#[test]
fn bucle_en_ambos_y_en_el_texto() {
    let d = proyecto_rust();
    let v = secuencia(&d.0, "recargar");
    let raiz = &v["tree"];
    assert_eq!(raiz["has_loop"], json!(true), "{v}");
    let pel = buscar_paso(&v, "guardar_z");
    assert_eq!(pel["has_loop"], json!(true), "{v}");
    assert_eq!(pel["inside_loop"], json!(true), "{v}");
    let (code, text, _) = run(&d.0, &["--sequence", "recargar"]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("starts at src/lib.rs:") && text.contains("loop"), "{text}");
    let linea = text.lines().find(|l| l.contains("guardar_z")).expect("step line");
    assert!(linea.contains("loop, inside a loop"), "{text}");
    assert!(text.contains("loop inside a loop:"), "{text}");
}

#[test]
fn bucle_solo_en_quien_llama() {
    let d = proyecto_rust();
    let v = secuencia(&d.0, "solo_llamante");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    let pel = buscar_paso(&v, "plana");
    assert_eq!(pel["inside_loop"], json!(true), "{v}");
    assert!(pel.get("has_loop").is_none(), "{v}");
    let (_, text, _) = run(&d.0, &["--sequence", "solo_llamante"]);
    assert!(!text.contains("loop inside a loop:"), "{text}");
}

#[test]
fn bucle_solo_en_la_llamada() {
    let d = proyecto_rust();
    let v = secuencia(&d.0, "solo_llamada");
    assert!(v["tree"].get("has_loop").is_none(), "{v}");
    let pel = buscar_paso(&v, "guardar_z");
    assert_eq!(pel["has_loop"], json!(true), "{v}");
    assert!(pel.get("inside_loop").is_none(), "{v}");
}

#[test]
fn option_map_no_es_bucle() {
    let d = proyecto_rust();
    let v = secuencia(&d.0, "con_opcion");
    assert!(v["tree"].get("has_loop").is_none(), "{v}");
    let pel = buscar_paso(&v, "plana");
    assert!(pel.get("inside_loop").is_none(), "{v}");
}

#[test]
fn posiciones_que_no_cuentan() {
    let d = proyecto_rust();
    // La expresión que recorre el `for` corre una vez.
    let v = secuencia(&d.0, "en_cabecera");
    assert!(buscar_paso(&v, "fabrica").get("inside_loop").is_none(), "{v}");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");
    // La condición del `while` corre en cada vuelta.
    let v = secuencia(&d.0, "en_condicion");
    assert_eq!(buscar_paso(&v, "vigente")["inside_loop"], json!(true), "{v}");
    // Dentro de un `return` o de un `break` ya no da otra vuelta.
    let v = secuencia(&d.0, "en_retorno");
    assert!(buscar_paso(&v, "plana").get("inside_loop").is_none(), "{v}");
    let v = secuencia(&d.0, "en_corte");
    assert!(buscar_paso(&v, "plana").get("inside_loop").is_none(), "{v}");
    // Un cierre definido dentro y no pasado a un recorrido: su
    // contenido no cuenta (el paso puede ni aparecer; si aparece, sin marca).
    let v = secuencia(&d.0, "en_cierre_no_pasado");
    if let Some(pel) = buscar(&v["tree"], "plana") {
        assert!(pel.get("inside_loop").is_none(), "{v}");
    }
}

#[test]
fn recorrido_con_ruta_es_bucle() {
    let d = proyecto_rust();
    let v = secuencia(&d.0, "con_ruta");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
}

#[test]
fn dos_llamadas_una_adentro_marca_el_paso() {
    let d = proyecto_rust();
    let v = secuencia(&d.0, "dos_llamadas");
    let pasos: Vec<&Value> = v["tree"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["name"] == "plana")
        .collect();
    assert_eq!(pasos.len(), 1, "{v}");
    assert_eq!(pasos[0]["inside_loop"], json!(true), "{v}");
}

#[test]
fn llamada_ambigua_nunca_marca() {
    let d = proyecto_rust();
    // Dos llamadas en la misma línea, a destinos distintos con el
    // mismo nombre: no se pueden separar, así que ninguna se marca
    // como adentro (el bucle propio de cada una sí se dice).
    let v = secuencia(&d.0, "ambigua");
    let pasos: Vec<&Value> = v["tree"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["name"] == "guardar")
        .collect();
    assert_eq!(pasos.len(), 2, "{v}");
    for p in &pasos {
        assert_eq!(p["has_loop"], json!(true), "{v}");
        assert!(p.get("inside_loop").is_none(), "{v}");
    }
    // Y una llamada que solo resuelve por nombre ambiguo ni siquiera
    // es paso: sin marca posible.
    let v = secuencia(&d.0, "ambigua2");
    assert!(buscar(&v["tree"], "guardar").is_none(), "{v}");
}

#[test]
fn vale_con_destino_y_por_mcp() {
    let d = proyecto_rust();
    let v = json(&d.0, &["--sequence", "recargar", "--to", "guardar_z"]);
    let pel = buscar_paso(&v, "guardar_z");
    assert_eq!(pel["has_loop"], json!(true), "{v}");
    assert_eq!(pel["inside_loop"], json!(true), "{v}");
    let m = mcp(
        &d.0,
        "mcview_process",
        json!({"target": "recargar"}),
    );
    let pel = buscar_paso(&m, "guardar_z");
    assert_eq!(pel["has_loop"], json!(true), "{m}");
    assert_eq!(pel["inside_loop"], json!(true), "{m}");
}

#[test]
fn python_y_typescript_tambien_marcan() {
    let py = fixture("bucles-19fy-py");
    write(
        &py.0,
        "mcview.toml",
        "[project]\nname = \"mini19fy\"\nroot = \".\"\nlanguage = \"python\"\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    write(
        &py.0,
        "src/app.py",
        "def guardar(x):\n    for i in range(x):\n        s = i\n    return s\n\n\ndef recargar(v):\n    total = 0\n    for x in v:\n        total += guardar(x)\n    return total\n",
    );
    let v = secuencia(&py.0, "recargar");
    let pel = buscar_paso(&v, "guardar");
    assert_eq!(pel["has_loop"], json!(true), "{v}");
    assert_eq!(pel["inside_loop"], json!(true), "{v}");
    let (_, text, _) = run(&py.0, &["--sequence", "recargar"]);
    assert!(text.contains("loop, inside a loop"), "{text}");

    let ts = fixture("bucles-19fy-ts");
    write(
        &ts.0,
        "mcview.toml",
        "[project]\nname = \"mini19fy\"\nroot = \".\"\nlanguage = \"typescript\"\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    write(
        &ts.0,
        "src/app.ts",
        "export function guardar(x: number): number {\n  let s = 0;\n  for (let i = 0; i < x; i++) { s = i; }\n  return s;\n}\n\
         export function recargar(v: number[]): number {\n  let t = 0;\n  for (const x of v) { t += guardar(x); }\n  return t;\n}\n",
    );
    let v = secuencia(&ts.0, "recargar");
    let pel = buscar_paso(&v, "guardar");
    assert_eq!(pel["has_loop"], json!(true), "{v}");
    assert_eq!(pel["inside_loop"], json!(true), "{v}");
}

#[test]
fn archivo_ilegible_sin_marca_y_sin_error() {
    let d = proyecto_rust();
    // Bytes que no son UTF-8: el archivo no se puede leer como texto.
    std::fs::write(d.0.join("src").join("roto.rs"), [0xff, 0xfe, 0x00, 0x41]).unwrap();
    let v = secuencia(&d.0, "recargar");
    assert_eq!(buscar_paso(&v, "guardar_z")["inside_loop"], json!(true), "{v}");
    let (code, text, _) = run(&d.0, &["--sequence", "recargar"]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("loop, inside a loop"), "{text}");
}
