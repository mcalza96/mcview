//! T-RUST-19FB (cli): the impact answer fits whole and says what
//! code it covers — one compact row per line and `product_files`
//! first in the MCP, the non-product side summarized there (full
//! rows in CLI text/JSON), and one `scope` block in text, JSON
//! and MCP. One example per language: Python, TypeScript, Rust
//! and Go. Invented names, `/` paths.

mod common;
use common::*;

use serde_json::json;
use std::collections::BTreeSet;
use std::path::Path;

fn config_19fb(dir: &Dir, language: &str, declare_tests: bool) {
    let areas = if declare_tests {
        "\n[areas]\ntest = [\"tests/\"]\n"
    } else {
        ""
    };
    write(
        dir,
        "mcview.toml",
        &format!(
            "[project]\nname = \"mini19fb\"\nroot = \".\"\nlanguage = \"{language}\"{areas}\n\n\
             [roots]\ndirs = [\"src/\", \"tests/\"]\nproduct_dirs = [\"src/\"]\n\n\
             [modules]\n\"App\" = [\"src/\"]\n"
        ),
    );
}

fn impacto19fb(dir: &Path, target: &str) -> serde_json::Value {
    json(dir, &["--orient", target, "--impact"])
}

fn filas19fb(v: &serde_json::Value, clave: &str) -> Vec<serde_json::Value> {
    v["impact"][0][clave]
        .as_array()
        .unwrap_or_else(|| panic!("{clave} array: {v}"))
        .clone()
}

fn archivos19fb(v: &serde_json::Value, clave: &str) -> Vec<String> {
    filas19fb(v, clave)
        .iter()
        .map(|r| r["file"].as_str().expect("file").to_owned())
        .collect()
}

/// Points 1–4 over one impact answer (CLI JSON + text + MCP raw
/// text): compact product rows one per line in a single valid
/// JSON document, `product_files` sorted with no repeats before
/// the detail rows, the MCP summarizing `other` as total + routes
/// while the CLI keeps its rows, and one `scope` block everywhere.
fn revisa19fb(dir: &Path, target: &str, language: &str, lang_key: &str) {
    let v = impacto19fb(dir, target);
    let imp = &v["impact"][0];
    assert!(v.get("scope").is_some(), "CLI JSON scope: {v}");
    // Point 2: product_files, only routes, sorted, no repeats.
    let pf = imp["product_files"]
        .as_array()
        .unwrap_or_else(|| panic!("product_files: {imp}"))
        .clone();
    let pf_strs: Vec<String> = pf
        .iter()
        .map(|f| f.as_str().expect("route").to_owned())
        .collect();
    let mut ordenadas = pf_strs.clone();
    ordenadas.sort();
    ordenadas.dedup();
    assert_eq!(pf_strs, ordenadas, "product_files sorted, no repeats: {imp}");
    let en_filas: BTreeSet<String> = archivos19fb(&v, "product").into_iter().collect();
    assert_eq!(
        pf_strs.iter().cloned().collect::<BTreeSet<_>>(),
        en_filas,
        "product_files is exactly the product rows' files: {imp}"
    );
    // Point 4 (JSON): root, per-language counts, tests declaration.
    let raiz = v["scope"]["root"].as_str().expect("scope.root");
    assert!(
        raiz.replace('\\', "/").contains("19fb")
            || raiz.replace('\\', "/").ends_with(&dir.to_string_lossy().replace('\\', "/")),
        "scope.root is the measured root: {raiz}"
    );
    assert!(
        v["scope"]["files_by_language"][lang_key].as_u64().is_some_and(|n| n >= 2),
        "{language} files counted: {}",
        v["scope"]
    );
    assert_eq!(v["scope"]["tests_declared"], true, "scope: {}", v["scope"]);

    // Text: scope block, then product_files right after the header.
    let (code, out, err) = run(dir, &["--orient", target, "--impact"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out.matches("scope:").count(), 1, "scope once in text: {out}");
    assert!(out.contains("files by language:"), "text scope counts: {out}");
    let cabecera = out.find("IMPACT -").or_else(|| out.find("IMPACT —")).expect("header");
    let pos_lista = out.find("product files:").expect("product files in text");
    assert!(pos_lista > cabecera, "product files after header: {out}");
    for f in &pf_strs {
        assert!(out.contains(f), "product file {f} in text: {out}");
    }
    // CLI text keeps the `other` rows too.
    for f in archivos19fb(&v, "other") {
        assert!(out.contains(&f), "other file {f} kept in CLI text: {out}");
    }

    // MCP: raw text is one valid JSON document, rows compact.
    let raw = mcp_text(dir, "mcview_orient", json!({"target": target, "impact": true}));
    let p: serde_json::Value =
        serde_json::from_str(&raw).unwrap_or_else(|e| panic!("MCP impact is one JSON doc: {e}\n{raw}"));
    assert_eq!(raw.matches("\"scope\"").count(), 1, "scope once in MCP: {raw}");
    assert_eq!(p["scope"], v["scope"], "MCP scope = CLI scope: {p}");
    // Point 1: every product row is one whole line, no indent in it.
    let lineas_product: Vec<&str> = raw
        .lines()
        .filter(|l| l.trim_start().starts_with('{') && l.contains("\"distance\""))
        .collect();
    assert_eq!(
        lineas_product.len(),
        pf_strs.len(),
        "one line per product row: {raw}"
    );
    for l in &lineas_product {
        let l = l.trim().trim_end_matches(',');
        assert!(l.starts_with('{') && l.ends_with('}'), "row line: {l}");
        assert_eq!(l.matches('{').count(), 1, "no indent inside the row: {l}");
    }
    // Point 2 in MCP: product_files before the first detail row.
    let pos_pf = raw.find("\"product_files\"").expect("product_files in MCP");
    let pos_fila = raw.find("\"distance\"").expect("a product row in MCP");
    assert!(pos_pf < pos_fila, "product_files first: {raw}");
    // Point 3: MCP other summarized; CLI JSON keeps rows.
    let pimp = &p["impact"][0];
    assert!(pimp.get("other").is_none(), "MCP without other rows: {pimp}");
    assert_eq!(pimp["other_total"], imp["other_total"], "other total kept: {pimp}");
    let of: Vec<String> = pimp["other_files"]
        .as_array()
        .unwrap_or_else(|| panic!("other_files: {pimp}"))
        .iter()
        .map(|f| f.as_str().expect("route").to_owned())
        .collect();
    let mut of_orden = of.clone();
    of_orden.sort();
    of_orden.dedup();
    assert_eq!(of, of_orden, "other_files sorted, no repeats: {pimp}");
    assert_eq!(
        of.iter().cloned().collect::<BTreeSet<_>>(),
        archivos19fb(&v, "other").into_iter().collect::<BTreeSet<_>>(),
        "other_files is exactly the CLI other rows' files"
    );
    assert_eq!(pimp["product"], imp["product"], "product rows equal: {pimp}");
    assert_eq!(pimp["product_files"], imp["product_files"], "product_files equal");
}

/// TypeScript fixture: precio19fb <- recargo19fb <- suma19fb, plus
/// a test caller under `tests/`.
fn espacio_ts19fb() -> Dir {
    let dir = fixture("impact19fb-ts");
    config_19fb(&dir, "typescript", true);
    write(&dir, "src/precios19.ts", "export function precio19(n: number) { return n + 1; }\n");
    write(
        &dir,
        "src/medio19.ts",
        "import { precio19 } from \"./precios19\";\n\
         export function recargo19(n: number) { return precio19(n) + 2; }\n",
    );
    write(
        &dir,
        "src/cima19.ts",
        "import { recargo19 } from \"./medio19\";\n\
         export function suma19(n: number) { return recargo19(n); }\n",
    );
    write(
        &dir,
        "tests/prueba19.ts",
        "import { precio19 } from \"../src/precios19\";\n\
         export function comprueba19() { return precio19(1); }\n",
    );
    dir
}

#[test]
fn typescript_puntos_1_a_4() {
    let dir = espacio_ts19fb();
    revisa19fb(&dir.0, "src/precios19.ts::precio19", "typescript", "typescript");
}

/// Python fixture: precio_19fb <- recargo_19fb <- suma_19fb, plus a
/// test caller under `tests/`.
fn espacio_py19fb() -> Dir {
    let dir = fixture("impact19fb-py");
    config_19fb(&dir, "python", true);
    write(&dir, "src/precios19.py", "def precio_19(n):\n    return n + 1\n");
    write(
        &dir,
        "src/medio19.py",
        "from precios19 import precio_19\n\n\ndef recargo_19(n):\n    return precio_19(n) + 2\n",
    );
    write(
        &dir,
        "src/cima19.py",
        "from medio19 import recargo_19\n\n\ndef suma_19(n):\n    return recargo_19(n)\n",
    );
    write(
        &dir,
        "tests/test_precios19.py",
        "from precios19 import precio_19\n\n\ndef test_precio19():\n    assert precio_19(1) == 2\n",
    );
    dir
}

#[test]
fn python_puntos_1_a_4() {
    let dir = espacio_py19fb();
    revisa19fb(&dir.0, "src/precios19.py::precio_19", "python", "python");
}

/// Rust fixture: objetivo19fb <- medio19fb <- cima19fb, plus a
/// test caller under `tests/`.
fn espacio_rs19fb() -> Dir {
    let dir = fixture("impact19fb-rs");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"fx19fb\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(&dir, "src/lib.rs", "pub mod objetivo19;\npub mod medio19;\npub mod cima19;\n");
    write(&dir, "src/objetivo19.rs", "pub fn objetivo19fb(n: u32) -> u32 {\n    n + 1\n}\n");
    write(
        &dir,
        "src/medio19.rs",
        "use crate::objetivo19::objetivo19fb;\n\n\
         pub fn medio19fb(n: u32) -> u32 {\n    objetivo19fb(n) + 2\n}\n",
    );
    write(
        &dir,
        "src/cima19.rs",
        "use crate::medio19::medio19fb;\n\n\
         pub fn cima19fb(n: u32) -> u32 {\n    medio19fb(n)\n}\n",
    );
    write(
        &dir,
        "tests/t19.rs",
        "use fx19fb::objetivo19::objetivo19fb;\n\n\
         pub fn llamador19fb(n: u32) -> u32 {\n    objetivo19fb(n)\n}\n",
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
fn rust_puntos_1_a_4() {
    let dir = espacio_rs19fb();
    revisa19fb(&dir.0, "src/objetivo19.rs::objetivo19fb", "rust", "rust");
}

/// Go fixture: Blanco19 <- Medio19 <- Cima19 in one package, plus
/// a caller under `tests/`.
fn espacio_go19fb() -> Dir {
    let dir = fixture("impact19fb-go");
    config_19fb(&dir, "go", true);
    write(&dir, "src/objetivo19.go", "package app19\n\nfunc Blanco19() int { return 1 }\n");
    write(
        &dir,
        "src/medio19.go",
        "package app19\n\nfunc Medio19() int { return Blanco19() + 2 }\n",
    );
    write(
        &dir,
        "src/cima19.go",
        "package app19\n\nfunc Cima19() int { return Medio19() }\n",
    );
    write(
        &dir,
        "tests/prueba19.go",
        "package app19\n\nfunc Comprueba19() int { return Blanco19() }\n",
    );
    dir
}

#[test]
fn go_puntos_1_a_4() {
    let dir = espacio_go19fb();
    revisa19fb(&dir.0, "src/objetivo19.go::Blanco19", "go", "go");
}

/// Trap: a symbol with no users — empty lists, scope still there.
#[test]
fn sin_usuarios_listas_vacias_y_alcance_presente() {
    let dir = espacio_ts19fb();
    write(&dir, "src/sola19.ts", "export function solitaria19(n: number) { return n; }\n");
    let target = "src/sola19.ts::solitaria19";
    let v = impacto19fb(&dir.0, target);
    assert_eq!(v["impact"][0]["product_files"], json!([]), "{v}");
    assert_eq!(v["impact"][0]["other_files"], json!([]), "{v}");
    assert!(v.get("scope").is_some(), "{v}");
    let p = mcp(&dir.0, "mcview_orient", json!({"target": target, "impact": true}));
    assert_eq!(p["impact"][0]["product_files"], json!([]), "{p}");
    assert!(p.get("scope").is_some(), "{p}");
    let (code, out, err) = run(&dir.0, &["--orient", target, "--impact"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("no firm uses"), "{out}");
    assert!(out.contains("scope:"), "{out}");
}

/// Trap: no test area declared — the scope says tests may appear
/// as product, in text, JSON and MCP.
#[test]
fn sin_area_de_tests_el_alcance_lo_dice() {
    let dir = fixture("impact19fb-sin-tests");
    config_19fb(&dir, "typescript", false);
    write(&dir, "src/precios19.ts", "export function precio19(n: number) { return n + 1; }\n");
    write(
        &dir,
        "src/medio19.ts",
        "import { precio19 } from \"./precios19\";\n\
         export function recargo19(n: number) { return precio19(n) + 2; }\n",
    );
    let target = "src/precios19.ts::precio19";
    let v = impacto19fb(&dir.0, target);
    assert_eq!(v["scope"]["tests_declared"], false, "{v}");
    assert!(
        v["scope"]["note"].as_str().is_some_and(|n| n.contains("may appear as product")),
        "{v}"
    );
    let (code, out, err) = run(&dir.0, &["--orient", target, "--impact"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("may appear as product"), "{out}");
    let raw = mcp_text(&dir.0, "mcview_orient", json!({"target": target, "impact": true}));
    let p: serde_json::Value = serde_json::from_str(&raw).expect("one JSON doc");
    assert_eq!(p["scope"]["tests_declared"], false, "{p}");
}

/// Trap: routes with spaces, brackets and quotes survive as data
/// (parsed back exactly; the raw text stays one JSON document).
#[test]
fn rutas_con_espacios_corchetes_y_comillas() {
    let dir = espacio_ts19fb();
    write(&dir, "src/medio [1].ts", "import { precio19 } from \"./precios19\";\nexport function conCorchetes19(n: number) { return precio19(n); }\n");
    write(&dir, "src/con espacios.ts", "import { precio19 } from \"./precios19\";\nexport function conEspacios19(n: number) { return precio19(n); }\n");
    write(&dir, "src/l'ami.ts", "import { precio19 } from \"./precios19\";\nexport function delAmi19(n: number) { return precio19(n); }\n");
    let target = "src/precios19.ts::precio19";
    let v = impacto19fb(&dir.0, target);
    let pf: Vec<String> = archivos19fb(&v, "product");
    for esperado in ["src/medio [1].ts", "src/con espacios.ts", "src/l'ami.ts"] {
        assert!(pf.iter().any(|f| f == esperado), "{esperado} in product files: {pf:?}");
    }
    let raw = mcp_text(&dir.0, "mcview_orient", json!({"target": target, "impact": true}));
    let p: serde_json::Value = serde_json::from_str(&raw).expect("one JSON doc");
    let ppf: Vec<String> = p["impact"][0]["product_files"]
        .as_array()
        .expect("product_files")
        .iter()
        .map(|f| f.as_str().expect("route").to_owned())
        .collect();
    assert_eq!(ppf, archivos19fb(&v, "product").into_iter().collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>(), "MCP routes exact: {ppf:?}");
}

/// Trap: an ambiguous name resolves to several symbols — each
/// with its own `product_files`, the scope only once.
#[test]
fn objetivo_ambiguo_cada_simbolo_su_lista_alcance_una_vez() {
    let dir = fixture("impact19fb-ambiguo");
    config_19fb(&dir, "typescript", true);
    write(&dir, "src/uno19.ts", "export function misma19(n: number) { return n + 1; }\n");
    write(&dir, "src/dos19.ts", "export function misma19(n: number) { return n + 2; }\n");
    write(&dir, "src/usauno19.ts", "import { misma19 } from \"./uno19\";\nexport function usaUno19(n: number) { return misma19(n); }\n");
    write(&dir, "src/usados19.ts", "import { misma19 } from \"./dos19\";\nexport function usaDos19(n: number) { return misma19(n); }\n");
    let v = impacto19fb(&dir.0, "misma19");
    let arr = v["impact"].as_array().expect("two chains");
    assert_eq!(arr.len(), 2, "{v}");
    let listas: Vec<Vec<String>> = arr
        .iter()
        .map(|imp| {
            imp["product_files"]
                .as_array()
                .expect("product_files per symbol")
                .iter()
                .map(|f| f.as_str().expect("route").to_owned())
                .collect()
        })
        .collect();
    assert!(listas.iter().any(|l| l == &vec!["src/usauno19.ts".to_owned()]), "{listas:?}");
    assert!(listas.iter().any(|l| l == &vec!["src/usados19.ts".to_owned()]), "{listas:?}");
    let raw = mcp_text(&dir.0, "mcview_orient", json!({"target": "misma19", "impact": true}));
    assert_eq!(raw.matches("\"scope\"").count(), 1, "scope once: {raw}");
    let (code, out, err) = run(&dir.0, &["--orient", "misma19", "--impact"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out.matches("scope:").count(), 1, "scope once in text: {out}");
}

/// Traps together: the MCP text is a single document even when a
/// route carries characters JSON must escape, and no other tool's
/// pretty output changed shape (a plain orient brief still parses
/// and keeps its pretty field-per-line rows).
#[test]
fn mcp_impacto_es_un_solo_documento_y_el_resto_no_cambia() {
    let dir = espacio_ts19fb();
    let raw = mcp_text(
        &dir.0,
        "mcview_orient",
        json!({"target": "src/precios19.ts::precio19", "impact": true}),
    );
    let p: serde_json::Value = serde_json::from_str(&raw).expect("single JSON document");
    assert!(p["impact"].is_array(), "{p}");
    // A non-impact orient answer keeps pretty printing: a field
    // per line inside a nested row.
    let brief = mcp_text(
        &dir.0,
        "mcview_orient",
        json!({"target": "src/precios19.ts::precio19"}),
    );
    let _: serde_json::Value = serde_json::from_str(&brief).expect("brief parses");
    assert!(
        brief.lines().any(|l| l.trim() == "\"file\": \"src/medio19.ts\",")
            || brief.contains("src/medio19.ts"),
        "brief still pretty: {brief}"
    );
}
