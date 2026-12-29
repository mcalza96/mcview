//! T-RUST-19GJ: la conclusión sobre usuarios directos llega en palabras
//! también por MCP (`name_mentions.note`, tras el recorte) y nunca dice
//! «listed above» sobre una lista recortada. Nombres inventados.

mod common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

fn config_19gj(dir: &Dir, language: &str) {
    write(
        dir,
        "mcview.toml",
        &format!(
            "[project]\nname = \"mini19gj\"\nroot = \".\"\nlanguage = \"{language}\"\n\n\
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

fn mcp_orient(dir: &Path, target: &str, full: bool) -> Value {
    mcp(
        dir,
        "mcview_orient",
        json!({"target": target, "twins": false, "full": full}),
    )
}

/// The symbol section of the text brief.
fn seccion(dir: &Path, target: &str) -> String {
    let (code, out, err) = run(dir, &["--orient", target, "--no-twins"]);
    assert_eq!(code, 0, "{err}");
    let start = out
        .find("THE SYMBOL")
        .unwrap_or_else(|| panic!("symbol section in:\n{out}"));
    let end = out.find("(the rest of this brief").unwrap_or(out.len());
    out[start..end].to_owned()
}

fn espacio_py19gj() -> Dir {
    let dir = fixture("nota19gj-py");
    config_19gj(&dir, "python");
    write(
        &dir,
        "src/base19gj.py",
        "def usada19gj(n):\n    return n + 1\n\n\ndef solitaria19gj(n):\n    return n + 2\n",
    );
    write(
        &dir,
        "src/usa19gj.py",
        "from base19gj import usada19gj\n\n\ndef usa19gj(n):\n    return usada19gj(n)\n",
    );
    dir
}

fn espacio_py_muchos19gj(n: usize) -> Dir {
    let dir = fixture("nota19gj-py-muchos");
    config_19gj(&dir, "python");
    write(
        &dir,
        "src/base19gj.py",
        "def objetivo19gj(n):\n    return n + 1\n",
    );
    for i in 0..n {
        write(
            &dir,
            &format!("src/usa{i:02}19gj.py"),
            "from base19gj import objetivo19gj\n\n\n\
             def usa19gj(n):\n    return objetivo19gj(n) + 1111111111 + 2222222222 + 3333333333\n",
        );
    }
    dir
}

#[test]
fn mcp_completa_sin_recorte_ni_ambiguos_ni_menciones() {
    let dir = espacio_py19gj();
    let v = mcp_orient(&dir.0, "src/base19gj.py::usada19gj", false);
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 0, "{v}");
    assert_eq!(m["test_total"], 0, "{v}");
    assert_eq!(
        nota_de(&v),
        "no other production file writes usada19gj: the direct users listed above are complete apart from calls under another name or dynamic calls",
        "{v}"
    );
}

#[test]
fn mcp_recortada_dice_showing_y_full_deja_la_lista_entera() {
    let dir = espacio_py_muchos19gj(40);
    let cli = brief(&dir.0, "src/base19gj.py::objetivo19gj");
    assert_eq!(objetivo(&cli)["uses"].as_array().unwrap().len(), 40, "{cli}");
    // Sin `full`: la respuesta se recorta y la nota lo cuenta.
    let v = mcp_orient(&dir.0, "src/base19gj.py::objetivo19gj", false);
    let mostrados = objetivo(&v)["uses"].as_array().unwrap().len();
    let omitidos = objetivo(&v)["uses_omitted"].as_u64().unwrap_or_else(|| {
        panic!("uses_omitted en la respuesta recortada: {v}")
    }) as usize;
    assert_eq!(mostrados + omitidos, 40, "{v}");
    assert!(mostrados < 40, "debía recortar: {v}");
    let nota = nota_de(&v).to_owned();
    assert!(nota.contains("complete"), "{nota}");
    assert!(
        nota.contains(&format!("showing {mostrados} of 40 firm uses")),
        "{nota} (mostrados={mostrados})"
    );
    assert!(nota.contains("full: true"), "{nota}");
    assert!(!nota.contains("listed above"), "{nota}");
    // Con `full: true`: la lista entera y la frase de siempre.
    let v = mcp_orient(&dir.0, "src/base19gj.py::objetivo19gj", true);
    assert_eq!(objetivo(&v)["uses"].as_array().unwrap().len(), 40, "{v}");
    assert_eq!(
        nota_de(&v),
        "no other production file writes objetivo19gj: the direct users listed above are complete apart from calls under another name or dynamic calls",
        "{v}"
    );
}

#[test]
fn mcp_con_ambiguos_no_los_da_por_confirmados() {
    let dir = fixture("nota19gj-rs-ambiguos");
    config_19gj(&dir, "rust");
    write(
        &dir,
        "src/lib.rs",
        "pub mod base19gj;\npub mod firme19gj;\npub mod duda19gj;\n",
    );
    write(
        &dir,
        "src/base19gj.rs",
        "pub fn ayudante19gj(n: u32) -> u32 {\n    n + 1\n}\n",
    );
    write(
        &dir,
        "src/firme19gj.rs",
        "use crate::base19gj::ayudante19gj;\n\npub fn usa_firme19gj(n: u32) -> u32 {\n    ayudante19gj(n)\n}\n",
    );
    // Sin `use`: el nombre pelado queda como uso ambiguo, no firme.
    write(
        &dir,
        "src/duda19gj.rs",
        "pub fn usa_duda19gj(n: u32) -> u32 {\n    ayudante19gj(n)\n}\n",
    );
    let cli = brief(&dir.0, "src/base19gj.rs::ayudante19gj");
    assert_eq!(objetivo(&cli)["uses"].as_array().unwrap().len(), 1, "{cli}");
    assert_eq!(
        objetivo(&cli)["ambiguous_uses"].as_array().unwrap().len(),
        1,
        "{cli}"
    );
    assert_eq!(menciones(&cli)["product_total"], 0, "{cli}");
    let v = mcp_orient(&dir.0, "src/base19gj.rs::ayudante19gj", false);
    let nota = nota_de(&v).to_owned();
    assert!(
        nota.contains("no other production file writes ayudante19gj"),
        "{nota}"
    );
    assert!(nota.contains("firm uses are confirmed"), "{nota}");
    assert!(nota.contains("ambiguous"), "{nota}");
    assert!(nota.contains("checking"), "{nota}");
    assert!(!nota.contains("listed above"), "{nota}");
}

#[test]
fn mcp_con_otra_mencion_no_dice_complete() {
    let dir = espacio_py19gj();
    write(
        &dir,
        "src/homonimo19gj.py",
        "def usada19gj(n):\n    return n + 100\n",
    );
    let cli = brief(&dir.0, "src/base19gj.py::usada19gj");
    assert_eq!(menciones(&cli)["product_total"], 1, "{cli}");
    let v = mcp_orient(&dir.0, "src/base19gj.py::usada19gj", false);
    let nota = nota_de(&v).to_owned();
    assert!(
        nota.contains(
            "1 remaining production file uses a different function named usada19gj; none left to check"
        ),
        "{nota}"
    );
    assert!(!nota.contains("complete"), "{nota}");
}

#[test]
fn mcp_con_archivo_sin_revisar_no_dice_complete() {
    let dir = fixture("nota19gj-ts-singuardar");
    config_19gj(&dir, "typescript");
    write(
        &dir,
        "src/a19gj.ts",
        "export function envia19gj(): number {\n  return 1;\n}\n",
    );
    let mut grande = String::from("export const relleno19gj = 1;\n");
    while grande.len() <= 256 * 1024 {
        grande.push_str("// relleno para pasar el tope\n");
    }
    write(&dir, "src/grande19gj.js", &grande);
    let cli = brief(&dir.0, "src/a19gj.ts::envia19gj");
    assert_eq!(menciones(&cli)["product_total"], 0, "{cli}");
    assert_eq!(menciones(&cli)["unread_files"], 1, "{cli}");
    let v = mcp_orient(&dir.0, "src/a19gj.ts::envia19gj", false);
    let nota = nota_de(&v).to_owned();
    assert!(
        nota.contains(
            "could not check whether any other production file writes envia19gj"
        ),
        "{nota}"
    );
    assert!(nota.contains("1 file(s) were not checked"), "{nota}");
    assert!(!nota.contains("complete"), "{nota}");
}

#[test]
fn terminal_recortada_no_dice_listed_above() {
    let dir = espacio_py_muchos19gj(12);
    let s = seccion(&dir.0, "src/base19gj.py::objetivo19gj");
    assert!(s.contains("… and 4 more firm uses (full list in --json)"), "{s}");
    assert!(!s.contains("listed above"), "{s}");
    assert!(s.contains("complete"), "{s}");
    assert!(s.contains("showing 8 of 12 firm uses"), "{s}");
    assert!(s.contains("--json"), "{s}");
}

#[test]
fn terminal_sin_recortar_conserva_la_frase_de_hoy() {
    let dir = espacio_py19gj();
    let s = seccion(&dir.0, "src/base19gj.py::usada19gj");
    assert!(
        s.contains(
            "no other production file writes usada19gj: the direct users listed above are complete apart from calls under another name or dynamic calls"
        ),
        "{s}"
    );
}

#[test]
fn json_lleva_la_misma_nota_que_mcp_sin_recorte() {
    let dir = espacio_py_muchos19gj(40);
    let blanco = "src/base19gj.py::objetivo19gj";
    let cli = brief(&dir.0, blanco);
    assert!(nota_de(&cli).contains("listed above are complete"), "{cli}");
    assert_eq!(menciones(&cli), menciones(&mcp_orient(&dir.0, blanco, true)));
}
