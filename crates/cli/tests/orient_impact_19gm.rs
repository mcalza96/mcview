//! T-RUST-19GM (cli): `--impact` names each doubtful use at the
//! line where the use is written, not at the caller's definition.
//! The recorded sites live only in `call_sites`, which a warm
//! (disk-cached) graph has not loaded: every language below is
//! asked three times — first query (cold), second query (cache)
//! and MCP — and the three `ambiguous` blocks must agree. With no
//! recorded site the definition line stays and says so
//! (`line_is_definition` in JSON/MCP, words in text). The doubtful
//! list is capped at 10 files by default and counts the rest
//! (`files_omitted`); `--full` on the CLI and `full: true` on MCP
//! list them all. One example per language, invented names.
//!
//! These runs go through `bin()` with the extract cache ON
//! (`env_remove`), unlike `common::json`, which sets
//! `MCVIEW_EXTRACT_NO_CACHE=1`: with the cache off every run is
//! cold and the warm-graph trap would pass unnoticed.

mod common;
use common::*;

use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn config_19gm(dir: &Dir, language: &str) {
    write(
        dir,
        "mcview.toml",
        &format!(
            "[project]\nname = \"mini19gm\"\nroot = \".\"\nlanguage = \"{language}\"\n\n\
             [areas]\ntest = [\"tests/\"]\n\n\
             [roots]\ndirs = [\"src/\", \"tests/\"]\nproduct_dirs = [\"src/\"]\n\n\
             [modules]\n\"App\" = [\"src/\"]\n"
        ),
    );
}

/// `--json` with the derived cache enabled (see module docs).
fn json_con_cache(dir: &Path, args: &[&str]) -> Value {
    let out = Command::new(bin())
        .args(args)
        .arg("--json")
        .env_remove("MCVIEW_EXTRACT_NO_CACHE")
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("{args:?}: {}", String::from_utf8_lossy(&out.stdout)))
}

/// Text run with the derived cache enabled.
fn run_con_cache(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(bin())
        .args(args)
        .env_remove("MCVIEW_EXTRACT_NO_CACHE")
        .current_dir(dir)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// One MCP call with the derived cache enabled.
fn mcp_con_cache(dir: &Path, args: Value) -> Value {
    let mut child = Command::new(bin())
        .arg("--mcp")
        .env_remove("MCVIEW_EXTRACT_NO_CACHE")
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let req = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "mcview_orient", "arguments": args}});
    writeln!(child.stdin.take().unwrap(), "{req}").unwrap();
    let out = child.wait_with_output().unwrap();
    let r: Value = serde_json::from_slice(&out.stdout).unwrap();
    serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

fn amb19gm<'a>(v: &'a Value) -> &'a Value {
    &v["impact"][0]["ambiguous"]
}

/// Points 1–2: cold, warm and MCP agree on the use line; text says
/// the same and does not call it a definition line.
fn revisa_linea19gm(dir: &Path, target: &str, usa_file: &str, linea_real: u64) {
    let fria = json_con_cache(dir, &["--orient", target, "--impact"]);
    let amb_fria = amb19gm(&fria).clone();
    assert_eq!(amb_fria["files_total"], 1, "one doubt file: {fria}");
    let fila = &amb_fria["files"][0];
    assert_eq!(fila["file"], usa_file, "{fila}");
    assert_eq!(fila["line"], linea_real, "use line, cold: {fila}");
    assert!(fila.get("line_is_definition").is_none(), "real site: {fila}");

    let caliente = json_con_cache(dir, &["--orient", target, "--impact"]);
    assert_eq!(
        amb19gm(&caliente),
        &amb_fria,
        "second query (warm cache) names the same use line"
    );

    let p = mcp_con_cache(dir, json!({"target": target, "impact": true}));
    assert_eq!(p["impact"][0]["ambiguous"], amb_fria, "MCP agrees: {p}");

    let (code, out, err) = run_con_cache(dir, &["--orient", target, "--impact"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains(&format!("{usa_file}:{linea_real}")),
        "text names the use line: {out}"
    );
    assert!(
        !out.contains("not the use"),
        "a recorded site is not called a definition line: {out}"
    );
}

/// Point 2: the default caps the doubtful files at 10 and says how
/// many are missing and how to see them; `--full` (CLI) and
/// `full: true` (MCP) list them all.
fn revisa_full19gm(dir: &Path, target: &str, ultimo: &str) {
    let v = json_con_cache(dir, &["--orient", target, "--impact"]);
    let amb = amb19gm(&v);
    assert_eq!(amb["files"].as_array().unwrap().len(), 10, "default cap: {amb}");
    assert_eq!(amb["files_total"], 12, "{amb}");
    assert_eq!(amb["files_omitted"], 2, "{amb}");

    let (code, out, err) = run_con_cache(dir, &["--orient", target, "--impact"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("… and 2 more files (`--full` lists them)"),
        "text says the cut and how to lift it: {out}"
    );

    let v_full = json_con_cache(dir, &["--orient", target, "--impact", "--full"]);
    let amb_full = amb19gm(&v_full);
    assert_eq!(amb_full["files"].as_array().unwrap().len(), 12, "CLI --full: {amb_full}");
    assert!(amb_full.get("files_omitted").is_none(), "{amb_full}");
    assert!(
        amb_full["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["file"] == ultimo),
        "the twelfth file arrives with --full: {amb_full}"
    );

    let (code, out, err) = run_con_cache(dir, &["--orient", target, "--impact", "--full"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains(ultimo), "text --full lists every file: {out}");

    let p = mcp_con_cache(dir, json!({"target": target, "impact": true}));
    assert_eq!(
        p["impact"][0]["ambiguous"]["files"].as_array().unwrap().len(),
        10,
        "MCP default cap: {p}"
    );
    assert_eq!(p["impact"][0]["ambiguous"]["files_omitted"], 2, "{p}");
    let p_full =
        mcp_con_cache(dir, json!({"target": target, "impact": true, "full": true}));
    assert_eq!(
        p_full["impact"][0]["ambiguous"]["files"].as_array().unwrap().len(),
        12,
        "MCP full: true lists every doubtful file: {p_full}"
    );
    assert!(
        p_full["impact"][0]["ambiguous"].get("files_omitted").is_none(),
        "{p_full}"
    );

    // `--full` without `--impact` keeps having no effect.
    let (code, _, err) = run_con_cache(dir, &["--orient", target, "--full"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("--full has no effect"), "{err}");
}

/// Python: `objeto.blanco19gm(n)` on an unknown receiver resolves
/// by name only (weak), at line 4 of a function defined at line 1.
fn espacio_py19gm(n: usize) -> Dir {
    let dir = fixture(&format!("impact19gm-py{n}"));
    config_19gm(&dir, "python");
    write(&dir, "src/objetivo19gm.py", "def blanco19gm(n):\n    return n + 1\n");
    for i in 1..=n {
        write(
            &dir,
            &format!("src/usa{i:02}_19gm.py"),
            &format!(
                "def usa{i:02}_19gm(obj, n):\n    a = 1\n    b = 2\n    return obj.blanco19gm(n) + a + b\n"
            ),
        );
    }
    dir
}

#[test]
fn python_linea_del_uso_en_frio_cache_y_mcp() {
    let dir = espacio_py19gm(1);
    revisa_linea19gm(&dir.0, "src/objetivo19gm.py::blanco19gm", "src/usa01_19gm.py", 4);
}

#[test]
fn python_lista_completa_de_dudas_con_full() {
    let dir = espacio_py19gm(12);
    revisa_full19gm(&dir.0, "src/objetivo19gm.py::blanco19gm", "src/usa12_19gm.py");
}

/// No recorded site: `obj.blanco19gm` as a value (never called)
/// leaves a weak edge with no `call_sites` row. The definition
/// line stays, flagged in JSON/MCP and in words in text.
#[test]
fn python_sin_sitio_la_linea_es_la_definicion_y_lo_dice() {
    let dir = fixture("impact19gm-py-sin-sitio");
    config_19gm(&dir, "python");
    write(&dir, "src/objetivo19gm.py", "def blanco19gm(n):\n    return n + 1\n");
    write(
        &dir,
        "src/usa19gm.py",
        "def usa19gm(obj, n):\n    a = 1\n    b = 2\n    return obj.blanco19gm\n",
    );
    let target = "src/objetivo19gm.py::blanco19gm";
    for v in [
        json_con_cache(&dir.0, &["--orient", target, "--impact"]),
        json_con_cache(&dir.0, &["--orient", target, "--impact"]),
        mcp_con_cache(&dir.0, json!({"target": target, "impact": true})),
    ] {
        let fila = &amb19gm(&v)["files"][0];
        assert_eq!(fila["file"], "src/usa19gm.py", "{fila}");
        assert_eq!(fila["line"], 1, "definition line kept: {fila}");
        assert_eq!(fila["line_is_definition"], true, "{fila}");
    }
    let (code, out, err) = run_con_cache(&dir.0, &["--orient", target, "--impact"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("? usa19gm  src/usa19gm.py:1")
            && out.contains("not the use"),
        "text says it is the definition, not the use: {out}"
    );
}

/// Go: `x.Blanco19gm()` on a type with no such method resolves by
/// name only (weak), at line 6 of a function defined at line 3.
fn espacio_go19gm(n: usize) -> Dir {
    let dir = fixture(&format!("impact19gm-go{n}"));
    config_19gm(&dir, "go");
    write(
        &dir,
        "src/objetivo19gm.go",
        "package app19gm\n\nfunc Blanco19gm() int { return 1 }\n",
    );
    write(&dir, "src/tipo19gm.go", "package app19gm\n\ntype Algo19gm struct{}\n");
    for i in 1..=n {
        let name = format!("Usa{i:02}19gm");
        write(
            &dir,
            &format!("src/usa{i:02}19gm.go"),
            &format!(
                "package app19gm\n\nfunc {name}(x *Algo19gm) int {{\n\ta := 1\n\t_ = a\n\treturn x.Blanco19gm()\n}}\n"
            ),
        );
    }
    dir
}

#[test]
fn go_linea_del_uso_en_frio_cache_y_mcp() {
    let dir = espacio_go19gm(1);
    revisa_linea19gm(&dir.0, "src/objetivo19gm.go::Blanco19gm", "src/usa0119gm.go", 6);
}

#[test]
fn go_lista_completa_de_dudas_con_full() {
    let dir = espacio_go19gm(12);
    revisa_full19gm(&dir.0, "src/objetivo19gm.go::Blanco19gm", "src/usa1219gm.go");
}

/// TypeScript: `obj.blanco19gm(n)` on an `any` receiver resolves
/// by name only (weak), at line 3 of a function defined at line 1.
fn espacio_ts19gm(n: usize) -> Dir {
    let dir = fixture(&format!("impact19gm-ts{n}"));
    config_19gm(&dir, "typescript");
    write(
        &dir,
        "src/objetivo19gm.ts",
        "export function blanco19gm(n: number) {\n  return n + 1;\n}\n",
    );
    for i in 1..=n {
        write(
            &dir,
            &format!("src/usa{i:02}19gm.ts"),
            &format!(
                "export function usa{i:02}19gm(obj: any, n: number) {{\n  const a = 1;\n  return obj.blanco19gm(n) + a;\n}}\n"
            ),
        );
    }
    dir
}

#[test]
fn typescript_linea_del_uso_en_frio_cache_y_mcp() {
    let dir = espacio_ts19gm(1);
    revisa_linea19gm(&dir.0, "src/objetivo19gm.ts::blanco19gm", "src/usa0119gm.ts", 3);
}

#[test]
fn typescript_lista_completa_de_dudas_con_full() {
    let dir = espacio_ts19gm(12);
    revisa_full19gm(&dir.0, "src/objetivo19gm.ts::blanco19gm", "src/usa1219gm.ts");
}

/// Rust: two homonym functions brought in by glob imports; the
/// plain call resolves to either (weak), at line 5 of a function
/// defined at line 3.
fn espacio_rs19gm(n: usize) -> Dir {
    let dir = fixture(&format!("impact19gm-rs{n}"));
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"fx19gm\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    let mut mods = String::from("pub mod uno19gm;\npub mod dos19gm;\n");
    for i in 1..=n {
        mods.push_str(&format!("pub mod usa{i:02}19gm;\n"));
    }
    write(&dir, "src/lib.rs", &mods);
    write(
        &dir,
        "src/uno19gm.rs",
        "pub fn misma19gm(n: u32) -> u32 {\n    n + 1\n}\n",
    );
    write(
        &dir,
        "src/dos19gm.rs",
        "pub fn misma19gm(n: u32) -> u32 {\n    n + 2\n}\n",
    );
    for i in 1..=n {
        write(
            &dir,
            &format!("src/usa{i:02}19gm.rs"),
            &format!(
                "use crate::uno19gm::*;\nuse crate::dos19gm::*;\npub fn usa{i:02}19gm(n: u32) -> u32 {{\n    let a = 1;\n    misma19gm(n) + a\n}}\n"
            ),
        );
    }
    let st = Command::new(bin())
        .arg("--init")
        .current_dir(&dir.0)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "--init");
    dir
}

#[test]
fn rust_linea_del_uso_en_frio_cache_y_mcp() {
    let dir = espacio_rs19gm(1);
    revisa_linea19gm(&dir.0, "src/uno19gm.rs::misma19gm", "src/usa0119gm.rs", 5);
}

#[test]
fn rust_lista_completa_de_dudas_con_full() {
    let dir = espacio_rs19gm(12);
    revisa_full19gm(&dir.0, "src/uno19gm.rs::misma19gm", "src/usa1219gm.rs");
}
