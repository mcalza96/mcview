//! T-RUST-19BE (lado CLI/MCP): `--calls` y `mcview_calls` listan cada
//! llamada con su `resolution`; «varios» se acota a 10 con conteo de
//! omitidos; la herramienta aparece en tools/list.

use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

mod common;
use common::{fixture, json, mcp, run, write};

fn proyecto_base() -> std::path::PathBuf {
    let dir = fixture("calls19be");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"calls19be\"\nlanguage = \"rust\"\n\n[roots]\ndirs = [\"src\"]\nproduct_dirs = [\"src\"]\n",
    );
    write(
        &dir,
        "src/store.rs",
        "pub struct Store { pub n: i32 }\nimpl Store {\n    pub fn new() -> Self { Store { n: 0 } }\n    pub fn snapshot(&self) -> i32 { self.n }\n}\npub fn hacer_store() -> Store { Store { n: 1 } }\npub fn fantasma() -> i32 { 1 }\n",
    );
    write(
        &dir,
        "src/other.rs",
        "pub struct Otra { pub n: i32 }\nimpl Otra {\n    pub fn snapshot(&self) -> i32 { self.n + 1 }\n}\npub fn fantasma() -> i32 { 2 }\n",
    );
    write(
        &dir,
        "src/lib.rs",
        "use crate::store::{Store, hacer_store};\npub fn por_anotacion() -> i32 { let x: Store = Store { n: 3 }; x.snapshot() }\npub fn por_constructor() -> i32 { let x = Store::new(); x.snapshot() }\npub fn por_retorno() -> i32 { let x = hacer_store(); x.snapshot() }\npub fn ambiguo() -> i32 { fantasma() }\npub fn sin_destino() -> i32 { let t = Store::new(); t.teletransportar() }\n",
    );
    dir
}

fn filas_de(dir: &Path, target: &str) -> Value {
    json(dir, &["--calls", target])
}

#[test]
fn json_lleva_resolucion_receptor_y_destino() {
    let dir = proyecto_base();
    let casos: Vec<(&str, &str)> = vec![
        ("por_anotacion", "annotation"),
        ("por_constructor", "constructor"),
        ("por_retorno", "return"),
    ];
    for (target, res) in casos {
        let r = filas_de(&dir, target);
        let calls = r["calls"].as_array().unwrap();
        let fila = calls
            .iter()
            .find(|c| c["name"] == "snapshot")
            .unwrap_or_else(|| panic!("{target}: {r}"));
        assert_eq!(fila["resolution"], res, "{target}: {r}");
        assert_eq!(fila["strong"], true, "{target}: {r}");
        assert_eq!(fila["targets"].as_array().unwrap().len(), 1, "{target}: {r}");
        assert!(
            fila["targets"][0].as_str().unwrap().contains("snapshot"),
            "{target}: {r}"
        );
        assert!(
            fila["receiver_type"].as_str().unwrap().ends_with("Store"),
            "{target}: {r}"
        );
        assert!(!r["caveat"].as_str().unwrap().is_empty(), "{r}");
    }
    // Solo llamadas reales: el tipo anotado y el literal `Store { .. }`
    // de `por_anotacion` no aparecen; en `por_constructor` el
    // calificador `Store` tampoco (ronda 1).
    let nombres = |target: &str| -> Vec<String> {
        let r = filas_de(&dir, target);
        r["calls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(nombres("por_anotacion"), vec!["snapshot".to_owned()]);
    assert_eq!(
        nombres("por_constructor"),
        vec!["new".to_owned(), "snapshot".to_owned()]
    );
    // Repartido entre homónimos: varios por nombre, sin firme.
    let r = filas_de(&dir, "ambiguo");
    let fila = &r["calls"][0];
    assert_eq!(fila["resolution"], "by-name-only", "{r}");
    assert_eq!(fila["strong"], false, "{r}");
    assert_eq!(fila["target_count"], 2, "{r}");
    assert_eq!(r["by_name_only_count"], 1, "{r}");
    // Sin destino en el proyecto: se lista marcado, no se omite.
    let r = filas_de(&dir, "sin_destino");
    let fila = r["calls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "teletransportar")
        .unwrap_or_else(|| panic!("{r}"));
    assert_eq!(fila["resolution"], "unresolved", "{r}");
    assert!(fila["targets"].as_array().unwrap().is_empty(), "{r}");
}

#[test]
fn texto_acota_varios_a_diez_con_omitidos() {
    let dir = fixture("calls19be-varios");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"calls19be-varios\"\nlanguage = \"rust\"\n\n[roots]\ndirs = [\"src\"]\nproduct_dirs = [\"src\"]\n",
    );
    for i in 0..12 {
        write(
            &dir,
            &format!("src/f{i}.rs"),
            &format!("pub fn fantasma() -> i32 {{ {i} }}\n"),
        );
    }
    write(
        &dir,
        "src/lib.rs",
        "pub fn ambiguo() -> i32 { fantasma() }\n",
    );
    let (code, out, err) = run(&dir, &["--calls", "ambiguo"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("several (12)"), "{out}");
    assert!(out.contains("(+2 omitted)"), "{out}");
    assert!(out.contains("[by-name-only]"), "{out}");
    let r = filas_de(&dir, "ambiguo");
    let fila = &r["calls"][0];
    assert_eq!(fila["target_count"], 12, "{r}");
    assert_eq!(fila["targets"].as_array().unwrap().len(), 10, "{r}");
    assert_eq!(fila["omitted_target_count"], 2, "{r}");
    // Nombre ambiguo como destino de --calls: error con los ids.
    let (code, _out, err) = run(&dir, &["--calls", "fantasma"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("exact id"), "{err}");
}

fn herramientas_mcp(dir: &Path) -> Value {
    let mut child = Command::new(common::bin())
        .arg("--mcp")
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(input, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}})).unwrap();
    writeln!(input, "{}", json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})).unwrap();
    drop(input);
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let lista = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v["result"]["tools"].is_array())
        .expect("respuesta MCP con tools/list");
    lista["result"]["tools"].clone()
}

#[test]
fn mcp_publica_mcview_calls_y_responde_como_el_cli() {
    let dir = proyecto_base();
    let tools = herramientas_mcp(&dir);
    let nombres: Vec<&str> = tools
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(nombres.contains(&"mcview_calls"), "{nombres:?}");
    let mut via_mcp = mcp(&dir, "mcview_calls", json!({"target": "por_anotacion"}));
    // El envoltorio MCP agrega su propio `_seconds`; el resto es el
    // mismo reporte que imprime el CLI.
    via_mcp.as_object_mut().unwrap().remove("_seconds");
    let via_cli = filas_de(&dir, "por_anotacion");
    assert_eq!(via_mcp, via_cli);
    let fila = via_mcp["calls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "snapshot")
        .unwrap_or_else(|| panic!("{via_mcp}"));
    assert_eq!(fila["resolution"], "annotation", "{via_mcp}");
}
