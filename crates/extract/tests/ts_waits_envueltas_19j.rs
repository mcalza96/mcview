//! Candados T-RUST-19J retorno 2 (fila TypeScript, nivel hechos): las
//! esperas de `const f = envoltorio(async () => { … })` (React `cache`,
//! `unstable_cache` u otro envoltorio) viven en el cuerpo de la función
//! pasada como primer argumento, no se pierden.
//!
//! Solo usa la API del extractor (`extract_typescript`, `facts_json`);
//! sin el arreglo `f` no trae fila en `waits`.

use mcview_extract::{extract_typescript, facts_json};
use serde_json::Value;

fn json(src: &str) -> Value {
    let f = extract_typescript(src);
    assert!(f.is_some(), "no hubo hechos para el fixture");
    facts_json(&f.unwrap())
}

fn pasos(v: &Value, funcion: &str) -> Vec<Value> {
    let waits = v.get("waits").and_then(|w| w.as_array());
    assert!(waits.is_some(), "sin waits en {v}");
    let fila = waits.unwrap().iter().find(|w| w["name"] == funcion);
    assert!(fila.is_some(), "sin función {funcion} en {v}");
    fila.unwrap()["steps"].as_array().unwrap().clone()
}

fn fila_opt(v: &Value, funcion: &str) -> Option<Value> {
    v.get("waits")
        .and_then(|w| w.as_array())
        .and_then(|ws| ws.iter().find(|w| w["name"] == funcion).cloned())
}

#[test]
fn cache_envuelto_expone_sus_awaits_con_literal() {
    // Candado 1 (nivel hechos): `cache(async () => …)` expone el
    // `.from("t")` con su callee, su línea y su literal.
    let v = json(
        "import { cache } from \"react\";\n\
         \u{20}export const f = cache(async (): Promise<void> => {\n\
         \u{20} \u{20}await sb.from(\"t\");\n\
         \u{20}});\n",
    );
    let p = pasos(&v, "f");
    assert_eq!(p.len(), 1, "un await ⇒ un paso, fue: {p:?}");
    assert_eq!(p[0]["line"], 3, "línea del await, fue: {:?}", p[0]);
    assert_eq!(p[0]["callee"], "sb.from", "callee, fue: {:?}", p[0]);
    assert_eq!(
        p[0]["literals"],
        Value::Array(vec!["t".into()]),
        "literal del .from, fue: {:?}",
        p[0]
    );
}

#[test]
fn otro_envoltorio_tambien_abre_y_flecha_sola_igual() {
    // `unstable_cache` (u otro envoltorio) abre igual; la flecha sin
    // envoltorio sigue como estaba (candado 3, nivel hechos).
    let v = json(
        "import { unstable_cache } from \"next/cache\";\n\
         \u{20}export const h = unstable_cache(async (id: string): Promise<void> => {\n\
         \u{20} \u{20}await sb.from(\"m\");\n\
         \u{20}});\n\
         \u{20}export const plana = async (): Promise<void> => {\n\
         \u{20} \u{20}await sb.from(\"p\");\n\
         \u{20}};\n",
    );
    let h = pasos(&v, "h");
    assert_eq!(h.len(), 1, "el envuelto expone su await, fue: {h:?}");
    assert_eq!(
        h[0]["literals"],
        Value::Array(vec!["m".into()]),
        "literal del envuelto, fue: {:?}",
        h[0]
    );
    let plana = pasos(&v, "plana");
    assert_eq!(plana.len(), 1, "la flecha sola sigue igual, fue: {plana:?}");
    assert_eq!(
        plana[0]["literals"],
        Value::Array(vec!["p".into()]),
        "literal de la sola, fue: {:?}",
        plana[0]
    );
}

#[test]
fn envoltorio_sin_funcion_no_inventa_cuerpo() {
    // `const f = memo(G)`: el argumento es un identificador, no hay
    // cuerpo que tratar como el de `f` (no se inventan esperas).
    let v = json(
        "import { memo } from \"react\";\n\
         \u{20}export const f = memo(G);\n",
    );
    assert!(
        fila_opt(&v, "f").is_none(),
        "sin cuerpo no hay fila de esperas: {v}"
    );
}
