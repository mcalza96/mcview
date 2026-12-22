//! T-RUST-19DL: `--sequence`, `--orient` y sus tools MCP aceptan
//! `ruta::símbolo` y `ruta:línea` por un solo resolutor; un nombre con
//! definición de producto y externa parte de la de producto y nombra la
//! externa; con varias de producto se conserva la conducta y se listan
//! todas con su forma calificada.

mod common;
use common::*;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

const CONFIG: &str = "[project]\nname = \"fx\"\nroot = \".\"\n\nexternal = [\"vendor/\"]\n\n\
[roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n\n\
[modules]\n\"Wb\" = [\"src/\"]\n\"Gp\" = [\"vendor/\"]\n";

/// `dispatch_key` vive en producto (`src/wb/mod.py`) y en el directorio
/// externo declarado (`vendor/gp/mod.py`); la externa es la más pesada
/// porque dos funciones la llaman. Con `otra`, hay una segunda de producto.
fn project(name: &str, otra: bool) -> Dir {
    let d = fixture(&format!("19dl-{name}"));
    write(&d, "mcview.toml", CONFIG);
    write(
        &d,
        "src/wb/mod.py",
        "def dispatch_key(x):\n    return x\n\n\ndef helper():\n    return 1\n",
    );
    write(
        &d,
        "vendor/gp/mod.py",
        "def dispatch_key(x):\n    return x + 1\n\n\ndef a():\n    return dispatch_key(1)\n\n\ndef b():\n    return dispatch_key(2)\n",
    );
    if otra {
        write(&d, "src/otra.py", "def dispatch_key(y):\n    return y\n");
    }
    Dir(d)
}

fn text(dir: &Path, args: &[&str]) -> String {
    let (code, out, err) = run(dir, args);
    assert_eq!(code, 0, "{args:?}: {out}\n{err}");
    out
}

fn mcp(dir: &Path, tool: &str, arguments: Value) -> Value {
    let mut child = Command::new(bin())
        .arg("--mcp")
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut send = |v: Value| {
        writeln!(stdin, "{v}").unwrap();
        stdin.flush().unwrap();
    };
    send(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {"protocolVersion": "2024-11-05", "capabilities": {},
                           "clientInfo": {"name": "t", "version": "1"}}}));
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    send(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": {"name": tool, "arguments": arguments}}));
    line.clear();
    stdout.read_line(&mut line).unwrap();
    let _ = child.kill();
    let _ = child.wait();
    let resp: Value = serde_json::from_str(&line).unwrap();
    serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

fn strings(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_name_with_a_product_and_an_external_definition_starts_at_the_product() {
    let d = project("nombre", false);
    let v = json(&d.0, &["--sequence", "dispatch_key"]);
    assert_eq!(v["of_candidates"], 1, "solo la de producto: {v}");
    assert!(
        v["starts_at"].as_str().unwrap().starts_with("src/wb/mod.py:1"),
        "parte de producto, no de la externa más pesada: {v}"
    );
    assert!(
        strings(&v, "excluded").contains(&"vendor/gp/mod.py::dispatch_key".to_owned()),
        "la externa se nombra: {v}"
    );

    let t = text(&d.0, &["--sequence", "dispatch_key"]);
    assert!(t.contains("starts at src/wb/mod.py:1"), "{t}");
    assert!(
        t.contains("vendor/gp/mod.py::dispatch_key"),
        "el texto nombra la externa: {t}"
    );

    let o = json(&d.0, &["--orient", "dispatch_key", "--no-twins"]);
    assert_eq!(o["files"], json!(["src/wb/mod.py"]), "{o}");
    assert!(
        strings(&o, "excluded").contains(&"vendor/gp/mod.py::dispatch_key".to_owned()),
        "orient también la nombra: {o}"
    );
    let ot = text(&d.0, &["--orient", "dispatch_key", "--no-twins"]);
    assert!(ot.contains("vendor/gp/mod.py::dispatch_key"), "{ot}");
}

#[test]
fn a_path_picks_either_definition() {
    let d = project("ruta", false);
    let externa = json(&d.0, &["--sequence", "vendor/gp/mod.py::dispatch_key"]);
    assert_eq!(externa["of_candidates"], 1, "{externa}");
    assert!(
        externa["starts_at"].as_str().unwrap().starts_with("vendor/gp/mod.py:1"),
        "la ruta externa se elige igual: {externa}"
    );
    assert!(strings(&externa, "excluded").is_empty(), "{externa}");

    let producto = json(&d.0, &["--sequence", "src/wb/mod.py::dispatch_key"]);
    assert!(
        producto["starts_at"].as_str().unwrap().starts_with("src/wb/mod.py:1"),
        "{producto}"
    );

    // `ruta:línea`: la línea 1 de cada archivo es su `dispatch_key`.
    let por_linea = json(&d.0, &["--sequence", "src/wb/mod.py:1"]);
    assert!(
        por_linea["starts_at"].as_str().unwrap().starts_with("src/wb/mod.py:1"),
        "{por_linea}"
    );
    let externa_linea = json(&d.0, &["--sequence", "vendor/gp/mod.py:1"]);
    assert!(
        externa_linea["starts_at"].as_str().unwrap().starts_with("vendor/gp/mod.py:1"),
        "{externa_linea}"
    );

    let o = json(&d.0, &["--orient", "vendor/gp/mod.py::dispatch_key", "--no-twins"]);
    assert_eq!(o["files"], json!(["vendor/gp/mod.py"]), "{o}");
}

#[test]
fn several_product_definitions_keep_the_current_behavior_and_are_all_listed() {
    let d = project("varias", true);
    let v = json(&d.0, &["--sequence", "dispatch_key"]);
    assert_eq!(v["of_candidates"], 2, "las dos de producto: {v}");
    let c = strings(&v, "candidates");
    assert!(c.contains(&"src/wb/mod.py::dispatch_key".to_owned()), "{c:?}");
    assert!(c.contains(&"src/otra.py::dispatch_key".to_owned()), "{c:?}");
    assert!(
        v["starts_at"].as_str().unwrap().starts_with("src/"),
        "la más pesada de producto, como antes: {v}"
    );
    assert!(
        strings(&v, "excluded").contains(&"vendor/gp/mod.py::dispatch_key".to_owned()),
        "{v}"
    );

    let t = text(&d.0, &["--sequence", "dispatch_key"]);
    assert!(t.contains("src/wb/mod.py::dispatch_key"), "{t}");
    assert!(t.contains("src/otra.py::dispatch_key"), "{t}");
}

#[test]
fn the_mcp_tools_accept_the_same_forms() {
    let d = project("mcp", false);
    let p = mcp(
        &d.0,
        "mcview_process",
        json!({"target": "src/wb/mod.py::dispatch_key"}),
    );
    assert!(
        p["starts_at"].as_str().unwrap().starts_with("src/wb/mod.py:1"),
        "{p}"
    );
    let o = mcp(&d.0, "mcview_orient", json!({"target": "dispatch_key"}));
    assert!(
        strings(&o, "excluded").contains(&"vendor/gp/mod.py::dispatch_key".to_owned()),
        "{o}"
    );
}
