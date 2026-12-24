//! T-RUST-19FC (cli): the impact answer shows why it can be
//! trusted — every product row carries the proof of its step (the
//! real use line and its text, cut to 120 chars) and an `evidence`
//! block counts, for that chain, the firm steps followed by class
//! and the ambiguous uses of every symbol on it. One example per
//! language (Python, TypeScript, Rust, Go), each with a direct
//! call AND a function passed as an argument to another — the
//! passed-as-value step rides as a direct firm use (the graph
//! stores no finer class) and its proof line is the argument line.
//! Invented names, `/` paths.

mod common;
use common::*;

use serde_json::json;
use std::path::Path;

fn config_19fc(dir: &Dir, language: &str) {
    write(
        dir,
        "mcview.toml",
        &format!(
            "[project]\nname = \"mini19fc\"\nroot = \".\"\nlanguage = \"{language}\"\n\n\
             [areas]\ntest = [\"tests/\"]\n\n\
             [roots]\ndirs = [\"src/\", \"tests/\"]\nproduct_dirs = [\"src/\"]\n\n\
             [modules]\n\"App\" = [\"src/\"]\n"
        ),
    );
}

fn impacto19fc(dir: &Path, target: &str) -> serde_json::Value {
    json(dir, &["--orient", target, "--impact"])
}

fn fila19fc<'a>(
    imp: &'a serde_json::Value,
    file: &str,
) -> &'a serde_json::Value {
    imp["product"]
        .as_array()
        .expect("product rows")
        .iter()
        .find(|r| r["file"] == file)
        .unwrap_or_else(|| panic!("product row {file}: {imp}"))
}

/// Points 1–2 over one answer: the direct row proofs its call line,
/// the passed-as-value row proofs the argument line, the evidence
/// counts both as the 2 direct steps followed and states the
/// counted zero of ambiguous uses.
fn revisa_cadena19fc(
    dir: &Path,
    target: &str,
    lenguaje: &str,
    directo_file: &str,
    directo_linea: u64,
    directo_texto: &str,
    pasado_file: &str,
    pasado_linea: u64,
    pasado_texto: &str,
) {
    let v = impacto19fc(dir, target);
    let imp = &v["impact"][0];
    let directo = fila19fc(imp, directo_file);
    assert_eq!(directo["uses_line"], directo_linea, "{directo}");
    assert_eq!(
        directo["uses_text"].as_str().expect("uses_text").trim(),
        directo_texto,
        "{directo}"
    );
    let pasado = fila19fc(imp, pasado_file);
    assert_eq!(pasado["uses_line"], pasado_linea, "{pasado}");
    assert_eq!(
        pasado["uses_text"].as_str().expect("uses_text").trim(),
        pasado_texto,
        "{pasado}"
    );
    assert_eq!(imp["product_files"], json!([directo_file, pasado_file]), "{imp}");
    assert_eq!(imp["evidence"]["direct_steps"], 2, "{lenguaje}: {imp}");
    assert_eq!(imp["evidence"]["ambiguous_uses"], 0, "{lenguaje}: {imp}");
    assert_eq!(imp["evidence"]["ambiguous_in_listed_files"], 0, "{lenguaje}: {imp}");
    assert!(imp.get("ambiguous").is_none(), "{lenguaje}: {imp}");
    assert!(
        imp["evidence"].get("via_steps").is_none(),
        "{lenguaje} delivers no via class here, so it is omitted, not zero: {imp}"
    );
    assert!(
        imp["evidence"].get("module_steps").is_none(),
        "{lenguaje}: {imp}"
    );
    // The text says the same, proof included.
    let (code, out, err) = run(dir, &["--orient", target, "--impact"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains(directo_texto), "{lenguaje} proof in text: {out}");
    assert!(out.contains(pasado_texto), "{lenguaje} passed proof in text: {out}");
    assert!(out.contains("evidence: 2 direct steps; 0 ambiguous uses (0 in listed files)"), "{lenguaje}: {out}");
}

/// Python: blanco19fc <- directo19fc (call), blanco19fc passed to
/// aplicar19fc in pasado19fc (argument on its own line).
fn espacio_py19fc() -> Dir {
    let dir = fixture("impact19fc-py");
    config_19fc(&dir, "python");
    write(
        &dir,
        "src/objetivo19fc.py",
        "def blanco19fc(n):\n    return n + 1\n\n\ndef aplicar19fc(f, n):\n    return f(n)\n",
    );
    write(
        &dir,
        "src/directo19fc.py",
        "from objetivo19fc import blanco19fc\n\n\ndef directo19fc(n):\n    x = blanco19fc(n)\n    return x + 1\n",
    );
    write(
        &dir,
        "src/pasado19fc.py",
        "from objetivo19fc import blanco19fc, aplicar19fc\n\n\ndef pasado19fc(n):\n    return aplicar19fc(\n        blanco19fc,\n        n,\n    )\n",
    );
    dir
}

#[test]
fn python_llamada_directa_y_funcion_pasada_como_argumento() {
    let dir = espacio_py19fc();
    revisa_cadena19fc(
        &dir.0,
        "src/objetivo19fc.py::blanco19fc",
        "python",
        "src/directo19fc.py",
        5,
        "x = blanco19fc(n)",
        "src/pasado19fc.py",
        6,
        "blanco19fc,",
    );
}

/// TypeScript: same shape, plus the MCP rendering of the proof.
fn espacio_ts19fc() -> Dir {
    let dir = fixture("impact19fc-ts");
    config_19fc(&dir, "typescript");
    write(
        &dir,
        "src/objetivo19fc.ts",
        "export function blanco19fc(n: number) {\n  return n + 1;\n}\nexport function aplicar19fc(f: (n: number) => number, n: number) {\n  return f(n);\n}\n",
    );
    write(
        &dir,
        "src/directo19fc.ts",
        "import { blanco19fc } from \"./objetivo19fc\";\nexport function directo19fc(n: number) {\n  const x = blanco19fc(n);\n  return x + 1;\n}\n",
    );
    write(
        &dir,
        "src/pasado19fc.ts",
        "import { blanco19fc, aplicar19fc } from \"./objetivo19fc\";\nexport function pasado19fc(n: number) {\n  return aplicar19fc(\n    blanco19fc,\n    n,\n  );\n}\n",
    );
    dir
}

#[test]
fn typescript_llamada_directa_y_funcion_pasada_como_argumento() {
    let dir = espacio_ts19fc();
    revisa_cadena19fc(
        &dir.0,
        "src/objetivo19fc.ts::blanco19fc",
        "typescript",
        "src/directo19fc.ts",
        3,
        "const x = blanco19fc(n);",
        "src/pasado19fc.ts",
        4,
        "blanco19fc,",
    );
    // MCP: the parsed product rows (proof included) are the CLI's,
    // the evidence block travels, and the caveat now says only
    // what the block cannot count.
    let target = "src/objetivo19fc.ts::blanco19fc";
    let v = impacto19fc(&dir.0, target);
    let raw = mcp_text(&dir.0, "mcview_orient", json!({"target": target, "impact": true}));
    let p: serde_json::Value =
        serde_json::from_str(&raw).unwrap_or_else(|e| panic!("one JSON doc: {e}\n{raw}"));
    assert_eq!(p["impact"][0]["product"], v["impact"][0]["product"], "MCP vs CLI product: {p}");
    assert_eq!(p["impact"][0]["evidence"], v["impact"][0]["evidence"], "MCP evidence: {p}");
    assert!(
        p["caveat"].as_str().is_some_and(|c| {
            c.contains("firm")
                && c.contains("evidence")
                && c.contains("names built at runtime")
                && c.contains("plugins loaded by name")
        }),
        "caveat says what the block cannot count: {p}"
    );
    for l in raw.lines().filter(|l| l.trim_start().starts_with('{') && l.contains("\"distance\"")) {
        let l = l.trim().trim_end_matches(',');
        assert_eq!(l.matches('{').count(), 1, "one structural brace per row line: {l}");
        assert!(l.contains("uses_text"), "proof in the MCP row: {l}");
    }
}

/// Rust: same shape (`--init` writes the fixture's own config).
fn espacio_rs19fc() -> Dir {
    let dir = fixture("impact19fc-rs");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"fx19fc\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(&dir, "src/lib.rs", "pub mod objetivo19fc;\npub mod directo19fc;\npub mod pasado19fc;\n");
    write(
        &dir,
        "src/objetivo19fc.rs",
        "pub fn blanco19fc(n: u32) -> u32 {\n    n + 1\n}\npub fn aplicar19fc(f: fn(u32) -> u32, n: u32) -> u32 {\n    f(n)\n}\n",
    );
    write(
        &dir,
        "src/directo19fc.rs",
        "use crate::objetivo19fc::blanco19fc;\npub fn directo19fc(n: u32) -> u32 {\n    let x = blanco19fc(n);\n    x + 1\n}\n",
    );
    write(
        &dir,
        "src/pasado19fc.rs",
        "use crate::objetivo19fc::{aplicar19fc, blanco19fc};\npub fn pasado19fc(n: u32) -> u32 {\n    aplicar19fc(\n        blanco19fc,\n        n,\n    )\n}\n",
    );
    let st = std::process::Command::new(bin())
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
fn rust_llamada_directa_y_funcion_pasada_como_argumento() {
    let dir = espacio_rs19fc();
    revisa_cadena19fc(
        &dir.0,
        "src/objetivo19fc.rs::blanco19fc",
        "rust",
        "src/directo19fc.rs",
        3,
        "let x = blanco19fc(n);",
        "src/pasado19fc.rs",
        4,
        "blanco19fc,",
    );
}

/// Go: same shape, tab-indented (the text output escapes the tab
/// like any other repo text; the JSON value carries it).
fn espacio_go19fc() -> Dir {
    let dir = fixture("impact19fc-go");
    config_19fc(&dir, "go");
    write(
        &dir,
        "src/objetivo19fc.go",
        "package app19fc\n\nfunc Blanco19fc(n int) int {\n\treturn n + 1\n}\nfunc Aplicar19fc(f func(int) int, n int) int {\n\treturn f(n)\n}\n",
    );
    write(
        &dir,
        "src/directo19fc.go",
        "package app19fc\n\nfunc Directo19fc(n int) int {\n\tx := Blanco19fc(n)\n\treturn x + 1\n}\n",
    );
    write(
        &dir,
        "src/pasado19fc.go",
        "package app19fc\n\nfunc Pasado19fc(n int) int {\n\treturn Aplicar19fc(\n\t\tBlanco19fc,\n\t\tn,\n\t)\n}\n",
    );
    dir
}

#[test]
fn go_llamada_directa_y_funcion_pasada_como_argumento() {
    let dir = espacio_go19fc();
    revisa_cadena19fc(
        &dir.0,
        "src/objetivo19fc.go::Blanco19fc",
        "go",
        "src/directo19fc.go",
        4,
        "x := Blanco19fc(n)",
        "src/pasado19fc.go",
        5,
        "Blanco19fc,",
    );
    // Trap: the tab of a Go line never reaches the text raw.
    let (code, out, err) = run(&dir.0, &["--orient", "src/objetivo19fc.go::Blanco19fc", "--impact"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("\\tx := Blanco19fc(n)"), "tab escaped in text: {out}");
}

/// Traps together: a `via` step proofs the constant-use line (not
/// the using symbol's definition), a module-level step proofs the
/// table line that names the target, and the hand count over this
/// fixture (0 direct, 1 via, 1 module-level) is the evidence.
#[test]
fn via_y_modulo_apuntan_al_uso_real_y_el_conteo_es_el_de_la_fixture() {
    let dir = fixture("impact19fc-via");
    config_19fc(&dir, "typescript");
    write(
        &dir,
        "src/precios19fc.ts",
        "export function precio19fc(n: number) {\n  return n + 1;\n}\n",
    );
    write(
        &dir,
        "src/registro19fc.ts",
        "import { precio19fc } from \"./precios19fc\";\nexport const REGISTRO19FC = {\n  apply: precio19fc,\n};\n",
    );
    write(
        &dir,
        "src/usa19fc.ts",
        "import { REGISTRO19FC } from \"./registro19fc\";\nexport function usaTabla19fc(n: number) {\n  const r = REGISTRO19FC.apply(n);\n  return r;\n}\n",
    );
    let target = "src/precios19fc.ts::precio19fc";
    let v = impacto19fc(&dir.0, target);
    let imp = &v["impact"][0];
    let registro = fila19fc(imp, "src/registro19fc.ts");
    assert_eq!(registro["module_ref"], true, "{registro}");
    assert_eq!(registro["uses_line"], 3, "the table line: {registro}");
    assert_eq!(
        registro["uses_text"].as_str().expect("uses_text").trim(),
        "apply: precio19fc,",
        "{registro}"
    );
    let usa = fila19fc(imp, "src/usa19fc.ts");
    assert_eq!(usa["via"], "REGISTRO19FC", "{usa}");
    assert_eq!(usa["line"], 3, "{usa}");
    assert_eq!(usa["uses_line"], 3, "where the constant is used: {usa}");
    assert_eq!(
        usa["uses_text"].as_str().expect("uses_text").trim(),
        "const r = REGISTRO19FC.apply(n);",
        "{usa}"
    );
    assert_eq!(
        imp["evidence"],
        json!({
            "direct_steps": 0,
            "via_steps": 1,
            "module_steps": 1,
            "ambiguous_uses": 0,
            "ambiguous_in_listed_files": 0,
        }),
        "{imp}"
    );
    let (code, out, err) = run(&dir.0, &["--orient", target, "--impact"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("evidence: 0 direct steps, 1 via module-level constants, 1 module-level; 0 ambiguous uses (0 in listed files)"), "{out}");
}

/// Trap: a proof line longer than the bound is cut to 120 chars.
#[test]
fn una_linea_muy_larga_se_recorta_a_120_caracteres() {
    let dir = fixture("impact19fc-larga");
    config_19fc(&dir, "typescript");
    write(
        &dir,
        "src/precios19fc.ts",
        "export function precio19fc(n: number) {\n  return n + 1;\n}\n",
    );
    let relleno = "a".repeat(160);
    write(
        &dir,
        "src/medio19fc.ts",
        &format!(
            "import {{ precio19fc }} from \"./precios19fc\";\nexport function medio19fc(n: number) {{\n  return precio19fc(n) + 1; // {relleno}\n}}\n"
        ),
    );
    let v = impacto19fc(&dir.0, "src/precios19fc.ts::precio19fc");
    let medio = fila19fc(&v["impact"][0], "src/medio19fc.ts");
    let texto = medio["uses_text"].as_str().expect("uses_text");
    assert_eq!(texto.chars().count(), 120, "{medio}");
    assert!(texto.trim_start().starts_with("return precio19fc(n)"), "{medio}");
}
