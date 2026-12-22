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

const RUST_CONFIG: &str = "[project]\nname = \"fx\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
[roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n";

/// Dos `handle` en el MISMO archivo (ronda 1): `path::symbol` no alcanza
/// para distinguirlas, `path:line` sí.
fn rust_project(name: &str) -> Dir {
    let d = fixture(&format!("19dl-mismo-archivo-{name}"));
    write(&d, "mcview.toml", RUST_CONFIG);
    write(
        &d,
        "Cargo.toml",
        "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(
        &d,
        "src/a.rs",
        "struct A;\nstruct B;\n\nimpl A {\n    pub fn handle(&self) -> u32 {\n        first_step()\n    }\n}\n\nimpl B {\n    pub fn handle(&self) -> u32 {\n        second_step()\n    }\n}\n\nfn first_step() -> u32 { 1 }\nfn second_step() -> u32 { 2 }\n",
    );
    Dir(d)
}

/// Las líneas de seis espacios que siguen a `marker` en una salida de texto.
fn listed_after(t: &str, marker: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in t.lines().skip_while(|l| !l.contains(marker)).skip(1) {
        if let Some(rest) = line.strip_prefix("      ") {
            if !rest.starts_with("and ") {
                out.push(rest.to_owned());
            }
        } else if !line.trim().is_empty() {
            break;
        }
    }
    out
}

fn distinct(names: &[String]) -> bool {
    let set: std::collections::BTreeSet<&String> = names.iter().collect();
    set.len() == names.len()
}

/// T-RUST-19DL ronda 1: con dos definiciones homónimas en el MISMO archivo,
/// cada forma listada (texto, JSON, orient y MCP) es distinta de las demás
/// y, pasada como target, fija UNA sola definición. `path::symbol` se
/// conserva donde ya es única.
#[test]
fn same_file_homonyms_are_listed_once_each_and_each_pins_one() {
    let d = rust_project("candidatas");
    let v = json(&d.0, &["--sequence", "handle"]);
    assert_eq!(v["of_candidates"], 2, "{v}");
    let from_json = strings(&v, "candidates");
    assert_eq!(from_json.len(), 2, "{v}");
    assert!(distinct(&from_json), "distintas: {from_json:?}");

    let t = text(&d.0, &["--sequence", "handle"]);
    let from_text = listed_after(&t, "give it as path::symbol:");
    assert_eq!(from_text, from_json, "el texto lista lo mismo:\n{t}");

    // La ruta y el nombre juntos tampoco alcanzan: el mismo par se repite.
    let by_path = json(&d.0, &["--sequence", "src/a.rs::handle"]);
    assert_eq!(by_path["of_candidates"], 2, "{by_path}");
    assert_eq!(strings(&by_path, "candidates"), from_json, "{by_path}");
    // `--all` lista las mismas formas.
    let all = json(&d.0, &["--sequence", "handle", "--all"]);
    assert_eq!(strings(&all, "candidates"), from_json, "{all}");

    let o = json(&d.0, &["--orient", "handle", "--no-twins"]);
    let from_orient = strings(&o, "candidates");
    assert_eq!(from_orient, from_json, "{o}");
    let ot = text(&d.0, &["--orient", "handle", "--no-twins"]);
    assert_eq!(
        listed_after(&ot, "each one is chosen by:"),
        from_json,
        "{ot}"
    );

    let m = mcp(&d.0, "mcview_process", json!({"target": "handle"}));
    let from_mcp = strings(&m["ask_the_user"], "candidates");
    assert_eq!(from_mcp.len(), 2, "{m}");
    assert!(
        m["ask_the_user"]["question"]
            .as_str()
            .unwrap()
            .contains("path::symbol"),
        "la pregunta habla la forma del producto: {m}"
    );
    assert!(distinct(&from_mcp), "distintas: {from_mcp:?}");
    assert_eq!(
        from_mcp.iter().collect::<std::collections::BTreeSet<_>>(),
        from_json.iter().collect::<std::collections::BTreeSet<_>>(),
        "MCP ofrece las mismas definiciones: {m}"
    );

    for cand in &from_json {
        let r = json(&d.0, &["--sequence", cand]);
        assert_eq!(r["of_candidates"], 1, "{cand} fija una: {r}");
        assert_eq!(strings(&r, "candidates"), vec![cand.clone()], "{cand}: {r}");
        let o = json(&d.0, &["--orient", cand, "--no-twins"]);
        assert!(strings(&o, "candidates").is_empty(), "{cand}: {o}");
    }
    for cand in &from_mcp {
        let r = mcp(&d.0, "mcview_process", json!({"target": cand}));
        assert_eq!(r["of_candidates"], 1, "{cand} fija una: {r}");
        assert!(r.get("ask_the_user").is_none(), "{cand}: {r}");
    }
}

/// T-RUST-19DL ronda 1: lo mismo para las definiciones excluidas (externas):
/// dos homónimas en el mismo archivo externo se listan por línea, distintas,
/// y cada una fija una sola.
#[test]
fn same_file_externals_are_listed_once_each_and_each_pins_one() {
    let d = fixture("19dl-externas");
    write(&d, "mcview.toml", CONFIG);
    write(&d, "src/wb/mod.py", "def dispatch_key(x):\n    return x\n");
    write(
        &d,
        "vendor/gp/mod.py",
        "def dispatch_key(x):\n    return x\n\n\ndef dispatch_key(y):\n    return y\n",
    );
    let d = Dir(d);
    let v = json(&d.0, &["--sequence", "dispatch_key"]);
    assert_eq!(v["of_candidates"], 1, "solo la de producto: {v}");
    let excluded = strings(&v, "excluded");
    assert_eq!(excluded.len(), 2, "{v}");
    assert!(distinct(&excluded), "distintas: {excluded:?}");
    for cand in &excluded {
        let r = json(&d.0, &["--sequence", cand]);
        assert_eq!(r["of_candidates"], 1, "{cand} fija una: {r}");
    }
}
