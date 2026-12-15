//! Candados T-RUST-19J (fila TypeScript, nivel hechos): literales del
//! operando de cada `await` — los argumentos con los que la costura se
//! alcanza (la vista `--latency` agrupa (2) por patrón + literales).
//!
//! Solo usa la API del extractor (`extract_typescript`, `facts_json`);
//! en main falla por aserción (los pasos no traen `literals`).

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

#[test]
fn fetch_con_ruta_trae_su_literal() {
    let v = json(
        "async function carga(): Promise<void> {\n\
         \u{20} await fetch(\"/a\");\n\
         }\n",
    );
    let p = pasos(&v, "carga");
    assert_eq!(
        p[0]["literals"],
        Value::Array(vec!["/a".into()]),
        "la ruta del fetch: {:?}",
        p[0]
    );
}

#[test]
fn llamada_sin_cadenas_no_trae_literales() {
    let v = json(
        "async function quien(): Promise<void> {\n\
         \u{20} await supabase.auth.getUser();\n\
         }\n",
    );
    let p = pasos(&v, "quien");
    assert!(
        p[0].get("literals").is_none(),
        "sin cadenas la clave se omite (bytes idénticos a antes): {:?}",
        p[0]
    );
}

#[test]
fn cadena_encadenada_junta_sus_literales() {
    // `supabase.from("t").select("*")`: el operando trae ambas.
    let v = json(
        "async function lista(): Promise<void> {\n\
         \u{20} await supabase.from(\"t\").select(\"*\");\n\
         }\n",
    );
    let p = pasos(&v, "lista");
    assert_eq!(
        p[0]["literals"],
        Value::Array(vec!["t".into(), "*".into()]),
        "ambos literales del operando: {:?}",
        p[0]
    );
}

#[test]
fn import_dinamico_no_cuenta_como_literal() {
    // La ruta del `import()` nombra un archivo, no una costura.
    let v = json(
        "async function vago(): Promise<void> {\n\
         \u{20} await import(\"./otro\");\n\
         }\n",
    );
    let p = pasos(&v, "vago");
    assert!(
        p[0].get("literals").is_none(),
        "la ruta de import no es literal de costura: {:?}",
        p[0]
    );
}

#[test]
fn plantilla_aporta_su_prefijo_como_literal() {
    // Retorno 1, punto D: la plantilla distingue por su prefijo estático
    // (dos URLs distintas no se juntan en la misma costura).
    let v = json(
        "async function filtra(f: string): Promise<void> {\n\
         \u{20} await fetch(`/api/dashboard/client-filter?f=${f}`);\n\
         }\n",
    );
    let p = pasos(&v, "filtra");
    assert_eq!(
        p[0]["literals"],
        Value::Array(vec!["/api/dashboard/client-filter?f=".into()]),
        "el prefijo de la plantilla: {:?}",
        p[0]
    );
}

#[test]
fn plantilla_que_empieza_interpolando_no_aporta() {
    let v = json(
        "async function base(u: string): Promise<void> {\n\
         \u{20} await fetch(`${u}/x`);\n\
         }\n",
    );
    let p = pasos(&v, "base");
    assert!(
        p[0].get("literals").is_none(),
        "sin prefijo no hay literal (como antes): {:?}",
        p[0]
    );
}
