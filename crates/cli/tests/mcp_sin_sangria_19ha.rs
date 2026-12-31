//! T-RUST-19HA: el texto MCP que sale por el fallback de `text_result`
//! (sin pasar por `impact_text`, `orient_text` ni `reach_text`) va sin
//! sangría: un solo documento JSON, ninguna línea empieza con espacios
//! y ocupa menos que la forma con sangría, con el mismo valor y orden
//! de claves que el `--json` de la CLI. La respuesta de `mcview_orient`
//! de una función (que sí pasa por `orient_text`) no cambia.
//!
//! Solo en Unix: los nombres de archivo con comillas y saltos de línea no
//! son válidos en Windows. El escritor se prueba en todas las plataformas
//! con las pruebas unitarias de `mcp.rs`.
#![cfg(unix)]

mod common;
use common::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Proyecto mínimo con los textos difíciles en los nombres de archivo:
/// Unicode y comillas en uno, un salto de línea real en otro.
fn proyecto19ha() -> Dir {
    let d = fixture("mcp-sin-sangria19ha");
    write(
        &d,
        "mcview.toml",
        "[project]\nname = \"mini19ha\"\nroot = \".\"\nlanguage = \"python\"\n",
    );
    write(
        &d,
        "app/café \"x\"19ha.py",
        "def retroceso19ha():\n    return 1\n\ndef empuja19ha():\n    return retroceso19ha()\n",
    );
    write(
        &d,
        "app/salto\n19ha.py",
        "def muerta_salto19ha():\n    return 2\n",
    );
    write(
        &d,
        "app/util19ha.py",
        "def viva19ha():\n    return empuja19ha()\n",
    );
    write(&d, "app/__init__.py", "");
    d
}

/// La respuesta JSON-RPC entera de una llamada MCP (sobre incluido).
fn respuesta_mcp19ha(dir: &Path, tool: &str, args: Value) -> Value {
    let mut child = Command::new(bin())
        .arg("--mcp")
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let req = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": tool, "arguments": args}});
    writeln!(child.stdin.take().unwrap(), "{req}").unwrap();
    let out = child.wait_with_output().unwrap();
    serde_json::from_slice(&out.stdout).unwrap()
}

/// El texto MCP se interpreta como JSON, ninguna línea empieza con
/// espacios y ocupa menos que su forma con sangría. Devuelve el valor.
fn revisa_sin_sangria19ha(texto: &str) -> Value {
    let v: Value =
        serde_json::from_str(texto).unwrap_or_else(|e| panic!("un solo JSON: {e}\n{texto}"));
    assert!(
        texto
            .lines()
            .all(|l| !l.starts_with(' ') && !l.starts_with('\t')),
        "ninguna línea empieza con espacios:\n{texto}"
    );
    let pretty = serde_json::to_string_pretty(&v).unwrap();
    assert!(
        texto.len() < pretty.len(),
        "ocupa menos que con sangría: {} vs {}\n{texto}",
        texto.len(),
        pretty.len()
    );
    v
}

/// Ruta de cada clave en orden de recorrido (objetos en su orden guardado).
fn orden_claves_19ha(v: &Value) -> Vec<String> {
    fn paso(v: &Value, ruta: &str, out: &mut Vec<String>) {
        match v {
            Value::Object(o) => {
                for (k, x) in o {
                    let r = format!("{ruta}/{k}");
                    out.push(r.clone());
                    paso(x, &r, out);
                }
            }
            Value::Array(a) => {
                for (i, x) in a.iter().enumerate() {
                    paso(x, &format!("{ruta}[{i}]"), out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    paso(v, "", &mut out);
    out
}

/// Quita las claves propias del MCP del nivel superior.
fn sin_lo_propio19ha(mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.remove("caveat");
        o.remove("_seconds");
    }
    v
}

/// Las formas difíciles presentes en un valor: lista y objeto vacíos,
/// texto Unicode, con comillas y con un salto de línea dentro.
fn formas19ha(v: &Value, vistas: &mut BTreeSet<&'static str>) {
    match v {
        Value::Array(a) => {
            if a.is_empty() {
                vistas.insert("lista_vacia");
            }
            for x in a {
                formas19ha(x, vistas);
            }
        }
        Value::Object(o) => {
            if o.is_empty() {
                vistas.insert("objeto_vacio");
            }
            for (k, x) in o {
                textos19ha(k, vistas);
                formas19ha(x, vistas);
            }
        }
        Value::String(s) => textos19ha(s, vistas),
        _ => {}
    }
}

fn textos19ha(s: &str, vistas: &mut BTreeSet<&'static str>) {
    if !s.is_ascii() {
        vistas.insert("unicode");
    }
    if s.contains('"') {
        vistas.insert("comillas");
    }
    if s.contains('\n') {
        vistas.insert("salto");
    }
}

#[test]
fn respuestas_mcp_sin_sangria_19ha() {
    let d = proyecto19ha();
    let mut formas: BTreeSet<&'static str> = BTreeSet::new();

    // `mcview_status` sin nivel: trae el objeto vacío (`roots`).
    let texto = mcp_text(&d.0, "mcview_status", json!({}));
    let v = revisa_sin_sangria19ha(&texto);
    assert_eq!(v["roots"], json!({}), "objeto vacío en status: {v}");
    formas19ha(&v, &mut formas);

    // Con nivel: las filas son las del `--json`, en el mismo orden, y los
    // nombres difíciles llegan como valor (Unicode, comillas, salto real).
    let texto = mcp_text(&d.0, "mcview_status", json!({"level": "DEAD_CANDIDATE"}));
    let v = revisa_sin_sangria19ha(&texto);
    let cli = json(&d.0, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(v["symbols"], cli, "status MCP vs CLI: {v}");
    assert_eq!(
        orden_claves_19ha(&v["symbols"]),
        orden_claves_19ha(&cli),
        "mismo orden de claves en las filas"
    );
    let locs: Vec<String> = v["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["loc"].as_str().unwrap().to_owned())
        .collect();
    assert!(
        locs.iter().any(|l| l.contains("café \"x\"19ha")),
        "comillas y Unicode como valor: {locs:?}"
    );
    assert!(
        locs.iter().any(|l| l.contains("salto\n19ha")),
        "salto de línea dentro del texto: {locs:?}"
    );
    formas19ha(&v, &mut formas);

    // `mcview_process` (el recorrido, no el `all` con `reach_text`).
    let texto = mcp_text(&d.0, "mcview_process", json!({"target": "viva19ha"}));
    let v = revisa_sin_sangria19ha(&texto);
    let cli = json(&d.0, &["--sequence", "viva19ha"]);
    assert_eq!(sin_lo_propio19ha(v.clone()), cli, "process MCP vs CLI: {v}");
    assert_eq!(
        orden_claves_19ha(&sin_lo_propio19ha(v.clone())),
        orden_claves_19ha(&cli),
        "mismo orden en process"
    );
    formas19ha(&v, &mut formas);

    // `mcview_calls`.
    let texto = mcp_text(&d.0, "mcview_calls", json!({"target": "empuja19ha"}));
    let v = revisa_sin_sangria19ha(&texto);
    let cli = json(&d.0, &["--calls", "empuja19ha"]);
    // El `--calls --json` de la CLI ya trae su `caveat`: se quita de ambos.
    assert_eq!(
        sin_lo_propio19ha(v.clone()),
        sin_lo_propio19ha(cli.clone()),
        "calls MCP vs CLI: {v}"
    );
    assert_eq!(
        orden_claves_19ha(&sin_lo_propio19ha(v.clone())),
        orden_claves_19ha(&sin_lo_propio19ha(cli.clone())),
        "mismo orden en calls"
    );

    // `mcview_exists` por nombre y por contenido.
    let texto = mcp_text(&d.0, "mcview_exists", json!({"name": "retroceso19ha"}));
    let v = revisa_sin_sangria19ha(&texto);
    let cli = json(&d.0, &["--exists", "retroceso19ha"]);
    assert_eq!(sin_lo_propio19ha(v.clone()), cli, "exists MCP vs CLI: {v}");
    assert_eq!(
        orden_claves_19ha(&sin_lo_propio19ha(v.clone())),
        orden_claves_19ha(&cli),
        "mismo orden en exists"
    );
    let texto = mcp_text(
        &d.0,
        "mcview_exists",
        json!({"content": "def retroceso19ha():\n    return 9\n", "path": "app/nuevo19ha.py"}),
    );
    let v = revisa_sin_sangria19ha(&texto);
    assert!(
        v["by_name"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["already_in"].as_str().is_some_and(|s| s.contains("café"))),
        "exists por contenido nombra el archivo difícil: {v}"
    );

    // `mcview_map`.
    let texto = mcp_text(&d.0, "mcview_map", json!({}));
    let v = revisa_sin_sangria19ha(&texto);
    let cli = json(&d.0, &["--map"]);
    assert_eq!(sin_lo_propio19ha(v.clone()), cli, "map MCP vs CLI: {v}");
    assert_eq!(
        orden_claves_19ha(&sin_lo_propio19ha(v.clone())),
        orden_claves_19ha(&cli),
        "mismo orden en map"
    );
    formas19ha(&v, &mut formas);

    // `mcview_orient` de un archivo (sin `symbol_targets`: va por el fallback).
    let texto = mcp_text(&d.0, "mcview_orient", json!({"target": "app/util19ha.py"}));
    let v = revisa_sin_sangria19ha(&texto);
    assert_eq!(v["kind"], json!("path"), "orient de archivo: {v}");
    let cli = json(&d.0, &["--orient", "app/util19ha.py", "--no-twins"]);
    assert_eq!(
        sin_lo_propio19ha(v.clone()),
        cli,
        "orient de archivo MCP vs CLI: {v}"
    );
    assert_eq!(
        orden_claves_19ha(&sin_lo_propio19ha(v.clone())),
        orden_claves_19ha(&cli),
        "mismo orden en orient de archivo"
    );
    formas19ha(&v, &mut formas);

    // Entre todas se vieron las formas pedidas.
    for forma in [
        "lista_vacia",
        "objeto_vacio",
        "unicode",
        "comillas",
        "salto",
    ] {
        assert!(
            formas.contains(forma),
            "falta la forma {forma} en {formas:?}"
        );
    }
}

#[test]
fn error_mcp_llega_igual_19ha() {
    let d = proyecto19ha();
    // El error en texto plano no pasa por `text_result`: byte a byte igual.
    let texto = mcp_text(&d.0, "mcview_orient", json!({}));
    assert_eq!(texto, "KeyError: 'target'\n");

    // El error con objeto (`isError`) sigue llegando parseable y en una línea.
    let resp = respuesta_mcp19ha(&d.0, "mcview_calls", json!({"target": "no_existe19ha"}));
    assert_eq!(resp["result"]["isError"], true, "sobre: {resp}");
    let texto = resp["result"]["content"][0]["text"].as_str().unwrap();
    let v = revisa_sin_sangria19ha(texto);
    assert!(
        v["error"]
            .as_str()
            .is_some_and(|e| e.contains("no_existe19ha")),
        "el error nombra el target: {v}"
    );
    assert!(
        v["caveat"].as_str().is_some(),
        "el objeto conserva caveat: {v}"
    );
    assert_eq!(texto.lines().count(), 1, "una sola línea: {texto}");
}

#[test]
fn orient_de_funcion_no_cambia_19ha() {
    let d = proyecto19ha();
    // De una función sí pasa por `orient_text`: filas con sangría y
    // `"clave": valor` con espacio, como siempre.
    let texto = mcp_text(&d.0, "mcview_orient", json!({"target": "empuja19ha"}));
    let v: Value = serde_json::from_str(&texto).expect("un solo JSON");
    assert!(
        v["symbol_targets"]
            .as_array()
            .is_some_and(|a| !a.is_empty()),
        "orient de función: {v}"
    );
    assert!(
        texto.lines().any(|l| l.starts_with("        {")),
        "las filas de uses conservan su sangría:\n{texto}"
    );
    assert!(
        texto.contains("\"file\": \""),
        "las filas conservan `\"clave\": valor`:\n{texto}"
    );
}
