//! T-RUST-19GI: `--orient <file>::<symbol>` dice si puede haber
//! usuarios directos que no muestra: archivos de producto que escriben
//! el nombre como identificador y no están confirmados como usuarios
//! (ni firmes ni dudosos), contando aparte los de prueba. Nombres
//! inventados, rutas con `/`.

mod common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

fn config_19gi(dir: &Dir, language: &str) {
    write(
        dir,
        "mcview.toml",
        &format!(
            "[project]\nname = \"mini19gi\"\nroot = \".\"\nlanguage = \"{language}\"\n\n\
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

fn archivos_mencionados(m: &Value) -> Vec<(String, u64)> {
    m["files"]
        .as_array()
        .unwrap_or_else(|| panic!("name_mentions.files en {m}"))
        .iter()
        .map(|f| {
            (
                f["file"].as_str().expect("file").to_owned(),
                f["line"].as_u64().expect("line"),
            )
        })
        .collect()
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

// ---------------------------------------------------------------- Python

fn espacio_py19gi() -> Dir {
    let dir = fixture("menciones19gi-py");
    config_19gi(&dir, "python");
    write(
        &dir,
        "src/base19gi.py",
        "def empuja19gi(n):\n    return n + 1\n\n\ndef solitaria19gi(n):\n    return n + 2\n\n\nclass Caja19gi:\n    def metodo19gi(self, n):\n        return n + 3\n",
    );
    write(
        &dir,
        "src/usa19gi.py",
        "from base19gi import empuja19gi\n\n\ndef usa19gi(n):\n    return empuja19gi(n)\n",
    );
    write(
        &dir,
        "src/homonimo19gi.py",
        "def empuja19gi(n):\n    return n + 100\n\n\ndef usa_local19gi(n):\n    return empuja19gi(n)\n",
    );
    write(
        &dir,
        "src/comentario19gi.py",
        "# empuja19gi solo en este comentario\n\n\ndef nota19gi():\n    texto = \"empuja19gi\"\n    return texto + empuja19giExtra19gi\n\n\ndef empuja19giExtra19gi():\n    return 1\n",
    );
    write(
        &dir,
        "src/interp19gi.py",
        "def muestra19gi():\n    return f\"valor {funcion19gi(empuja19gi=1)}\"\n",
    );
    write(
        &dir,
        "tests/test_empuja19gi.py",
        "def empuja19gi(n):\n    return n + 200\n",
    );
    dir
}

#[test]
fn python_menciones_no_confirmadas_comentario_cadena_interp_y_pruebas() {
    let dir = espacio_py19gi();
    let v = brief(&dir.0, "src/base19gi.py::empuja19gi");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 2, "{v}");
    assert_eq!(m["test_total"], 1, "{v}");
    assert_eq!(
        archivos_mencionados(&m),
        vec![
            ("src/interp19gi.py".to_owned(), 2),
            ("src/homonimo19gi.py".to_owned(), 1),
        ],
        "{v}"
    );
    let s = seccion(&dir.0, "src/base19gi.py::empuja19gi");
    assert!(
        s.contains("1 more production file writes empuja19gi, not confirmed as users; another 1 uses a different function with that name (+ 1 test file):"),
        "{s}"
    );
    assert!(s.contains("src/homonimo19gi.py:1"), "{s}");
    assert!(s.contains("src/interp19gi.py:2"), "{s}");
    assert!(!s.contains("comentario19gi.py"), "{s}");
    assert!(!s.contains("tests/test_empuja19gi.py"), "{s}");
    // Nadie más lo escribe: la lista de directos está completa.
    let v = brief(&dir.0, "src/base19gi.py::solitaria19gi");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 0, "{v}");
    assert_eq!(m["test_total"], 0, "{v}");
    assert!(archivos_mencionados(&m).is_empty(), "{v}");
    let s = seccion(&dir.0, "src/base19gi.py::solitaria19gi");
    assert!(s.contains("no other production file writes solitaria19gi"), "{s}");
    assert!(s.contains("complete"), "{s}");
    // Un método también lo lleva; una clase, no (se queda como hoy).
    let v = brief(&dir.0, "src/base19gi.py::metodo19gi");
    assert_eq!(menciones(&v)["product_total"], 0, "{v}");
    let v = brief(&dir.0, "src/base19gi.py::Caja19gi");
    assert!(objetivo(&v).get("name_mentions").is_none(), "{v}");
}

// ------------------------------------------------------------ TypeScript

fn espacio_ts19gi() -> Dir {
    let dir = fixture("menciones19gi-ts");
    config_19gi(&dir, "typescript");
    write(
        &dir,
        "src/base19gi.ts",
        "export function empuja19gi(n: number): number {\n  return n + 1;\n}\n\nexport function solitaria19gi(n: number): number {\n  return n + 2;\n}\n\nexport class Caja19gi {\n  metodo19gi(n: number): number {\n    return n + 3;\n  }\n}\n",
    );
    write(
        &dir,
        "src/usa19gi.ts",
        "import { empuja19gi } from \"./base19gi\";\n\nexport function usa19gi(n: number): number {\n  return empuja19gi(n);\n}\n",
    );
    write(
        &dir,
        "src/homonimo19gi.ts",
        "export function empuja19gi(n: number): number {\n  return n + 100;\n}\n\nexport function usaLocal19gi(n: number): number {\n  return empuja19gi(n);\n}\n",
    );
    write(
        &dir,
        "src/comentario19gi.ts",
        "// empuja19gi solo en este comentario\nexport function nota19gi(): string {\n  const texto = \"empuja19gi\";\n  return texto + empuja19giExtra19gi();\n}\n\nexport function empuja19giExtra19gi(): string {\n  return \"x\";\n}\n",
    );
    write(
        &dir,
        "src/interp19gi.ts",
        "export function muestra19gi(): string {\n  return `valor ${funcion19gi({ empuja19gi: 1 })}`;\n}\n",
    );
    write(
        &dir,
        "tests/test_empuja19gi.ts",
        "export function empuja19gi(n: number): number {\n  return n + 200;\n}\n",
    );
    dir
}

#[test]
fn typescript_menciones_no_confirmadas_comentario_cadena_interp_y_pruebas() {
    let dir = espacio_ts19gi();
    let v = brief(&dir.0, "src/base19gi.ts::empuja19gi");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 2, "{v}");
    assert_eq!(m["test_total"], 1, "{v}");
    assert_eq!(
        archivos_mencionados(&m),
        vec![
            ("src/interp19gi.ts".to_owned(), 2),
            ("src/homonimo19gi.ts".to_owned(), 1),
        ],
        "{v}"
    );
    let s = seccion(&dir.0, "src/base19gi.ts::empuja19gi");
    assert!(
        s.contains("1 more production file writes empuja19gi, not confirmed as users; another 1 uses a different function with that name (+ 1 test file):"),
        "{s}"
    );
    assert!(!s.contains("comentario19gi.ts"), "{s}");
    assert!(!s.contains("tests/test_empuja19gi.ts"), "{s}");
    let v = brief(&dir.0, "src/base19gi.ts::solitaria19gi");
    assert_eq!(menciones(&v)["product_total"], 0, "{v}");
    let s = seccion(&dir.0, "src/base19gi.ts::solitaria19gi");
    assert!(s.contains("no other production file writes solitaria19gi"), "{s}");
    let v = brief(&dir.0, "src/base19gi.ts::metodo19gi");
    assert_eq!(menciones(&v)["product_total"], 0, "{v}");
}

// -------------------------------------------------------------------- Go

fn espacio_go19gi() -> Dir {
    let dir = fixture("menciones19gi-go");
    config_19gi(&dir, "go");
    write(&dir, "go.mod", "module example.com/app19gi\n\ngo 1.21\n");
    write(
        &dir,
        "src/base19gi.go",
        "package app19gi\n\nfunc Empuja19gi(n int) int {\n\treturn n + 1\n}\n\nfunc Solitaria19gi(n int) int {\n\treturn n + 2\n}\n\ntype Caja19gi struct{}\n\nfunc (c *Caja19gi) Metodo19gi(n int) int {\n\treturn n + 3\n}\n",
    );
    write(
        &dir,
        "src/usa19gi.go",
        "package app19gi\n\nfunc Usa19gi(n int) int {\n\treturn Empuja19gi(n)\n}\n",
    );
    write(
        &dir,
        "src/homonimo19gi/homonimo19gi.go",
        "package homonimo19gi\n\nfunc Empuja19gi(n int) int {\n\treturn n + 100\n}\n\nfunc UsaLocal19gi(n int) int {\n\treturn Empuja19gi(n)\n}\n",
    );
    write(
        &dir,
        "src/comentario19gi.go",
        "package app19gi\n\n// Empuja19gi solo en este comentario\nfunc Nota19gi() string {\n\ttexto := \"Empuja19gi\"\n\treturn texto + Empuja19giExtra19gi()\n}\n\nfunc Empuja19giExtra19gi() string {\n\treturn \"x\"\n}\n",
    );
    write(
        &dir,
        "tests/test_empuja19gi.go",
        "package tests\n\nfunc Empuja19gi(n int) int {\n\treturn n + 200\n}\n",
    );
    dir
}

#[test]
fn go_menciones_no_confirmadas_comentario_cadena_y_pruebas() {
    let dir = espacio_go19gi();
    let v = brief(&dir.0, "src/base19gi.go::Empuja19gi");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 1, "{v}");
    assert_eq!(m["test_total"], 1, "{v}");
    assert_eq!(
        archivos_mencionados(&m),
        vec![("src/homonimo19gi/homonimo19gi.go".to_owned(), 3)],
        "{v}"
    );
    let s = seccion(&dir.0, "src/base19gi.go::Empuja19gi");
    assert!(
        s.contains("1 remaining production file uses a different function named Empuja19gi; none left to check (+ 1 test file):"),
        "{s}"
    );
    assert!(!s.contains("comentario19gi.go"), "{s}");
    assert!(!s.contains("tests/test_empuja19gi.go"), "{s}");
    let v = brief(&dir.0, "src/base19gi.go::Solitaria19gi");
    assert_eq!(menciones(&v)["product_total"], 0, "{v}");
    let s = seccion(&dir.0, "src/base19gi.go::Solitaria19gi");
    assert!(s.contains("no other production file writes Solitaria19gi"), "{s}");
    let v = brief(&dir.0, "src/base19gi.go::Metodo19gi");
    assert_eq!(menciones(&v)["product_total"], 0, "{v}");
}

// ------------------------------------------------------------------ Rust

fn espacio_rs19gi() -> Dir {
    let dir = fixture("menciones19gi-rs");
    config_19gi(&dir, "rust");
    write(
        &dir,
        "src/lib.rs",
        "pub mod base19gi;\npub mod usa19gi;\npub mod homonimo19gi;\npub mod comentario19gi;\n",
    );
    write(
        &dir,
        "src/base19gi.rs",
        "pub fn empuja19gi(n: u32) -> u32 {\n    n + 1\n}\n\npub fn solitaria19gi(n: u32) -> u32 {\n    n + 2\n}\n\npub struct Caja19gi;\n\nimpl Caja19gi {\n    pub fn metodo19gi(&self, n: u32) -> u32 {\n        n + 3\n    }\n}\n",
    );
    write(
        &dir,
        "src/usa19gi.rs",
        "use crate::base19gi::empuja19gi;\n\npub fn usa19gi(n: u32) -> u32 {\n    empuja19gi(n)\n}\n",
    );
    write(
        &dir,
        "src/homonimo19gi.rs",
        "pub fn empuja19gi(n: u32) -> u32 {\n    n + 100\n}\n\npub fn usa_local19gi(n: u32) -> u32 {\n    empuja19gi(n)\n}\n",
    );
    write(
        &dir,
        "src/comentario19gi.rs",
        "// empuja19gi solo en este comentario\npub fn nota19gi() -> String {\n    let texto = \"empuja19gi\";\n    texto.to_owned() + &empuja19gi_extra19gi()\n}\n\npub fn empuja19gi_extra19gi() -> String {\n    \"x\".to_owned()\n}\n",
    );
    write(
        &dir,
        "tests/test_empuja19gi.rs",
        "pub fn empuja19gi(n: u32) -> u32 {\n    n + 200\n}\n",
    );
    dir
}

#[test]
fn rust_menciones_no_confirmadas_comentario_cadena_y_pruebas() {
    let dir = espacio_rs19gi();
    let v = brief(&dir.0, "src/base19gi.rs::empuja19gi");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 1, "{v}");
    assert_eq!(m["test_total"], 1, "{v}");
    assert_eq!(
        archivos_mencionados(&m),
        vec![("src/homonimo19gi.rs".to_owned(), 1)],
        "{v}"
    );
    let s = seccion(&dir.0, "src/base19gi.rs::empuja19gi");
    assert!(
        s.contains("1 remaining production file uses a different function named empuja19gi; none left to check (+ 1 test file):"),
        "{s}"
    );
    assert!(!s.contains("comentario19gi.rs"), "{s}");
    assert!(!s.contains("tests/test_empuja19gi.rs"), "{s}");
    let v = brief(&dir.0, "src/base19gi.rs::solitaria19gi");
    assert_eq!(menciones(&v)["product_total"], 0, "{v}");
    let s = seccion(&dir.0, "src/base19gi.rs::solitaria19gi");
    assert!(s.contains("no other production file writes solitaria19gi"), "{s}");
    let v = brief(&dir.0, "src/base19gi.rs::metodo19gi");
    assert_eq!(menciones(&v)["product_total"], 0, "{v}");
}

// ------------------------------------------------------- más de ocho / 20

#[test]
fn mas_de_ocho_en_texto_y_tope_de_veinte_en_json_con_total_exacto() {
    let dir = fixture("menciones19gi-py-muchos");
    config_19gi(&dir, "python");
    write(
        &dir,
        "src/base19gi.py",
        "def sobran19gi(n):\n    return n + 1\n",
    );
    for i in 0..25 {
        write(
            &dir,
            &format!("src/hom{i:02}19gi.py"),
            "def sobran19gi(n):\n    return n + 100\n",
        );
    }
    let v = brief(&dir.0, "src/base19gi.py::sobran19gi");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 25, "{v}");
    assert_eq!(m["test_total"], 0, "{v}");
    assert_eq!(archivos_mencionados(&m).len(), 20, "{v}");
    let s = seccion(&dir.0, "src/base19gi.py::sobran19gi");
    assert!(
        s.contains("25 remaining production files use a different function named sobran19gi; none left to check:"),
        "{s}"
    );
    assert!(s.contains("… and 17 more"), "{s}");
    let listadas = s.lines().filter(|l| l.contains("hom") && l.contains(":1")).count();
    assert_eq!(listadas, 8, "{s}");
}

// -------------------------------------------- archivo sin cambios / MCP

#[test]
fn consulta_por_archivo_no_cambia_y_mcp_lleva_el_mismo_dato() {
    let dir = espacio_py19gi();
    // Por archivo: ni el texto ni el JSON ganan la sección nueva.
    let (code, out, err) = run(&dir.0, &["--orient", "src/base19gi.py", "--no-twins"]);
    assert_eq!(code, 0, "{err}");
    assert!(!out.contains("not confirmed as users"), "{out}");
    assert!(!out.contains("no other production file writes"), "{out}");
    let v = brief(&dir.0, "src/base19gi.py");
    assert!(
        v["symbol_targets"]
            .as_array()
            .map_or(true, |a| a.is_empty()),
        "sin symbol_targets por archivo: {v}"
    );
    assert!(!serde_json::to_string(&v).unwrap().contains("name_mentions"), "{v}");
    // JSON y MCP (con `full: true`) llevan el mismo objeto.
    let cli = brief(&dir.0, "src/base19gi.py::empuja19gi");
    let p = mcp(
        &dir.0,
        "mcview_orient",
        json!({"target": "src/base19gi.py::empuja19gi", "twins": false, "full": true}),
    );
    assert_eq!(
        menciones(&p),
        menciones(&cli),
        "MCP vs CLI:\n{p}\nvs\n{cli}"
    );
}

// ---------------------------------------- retorno: regex/JSX difíciles (A)

#[test]
fn typescript_regex_y_jsx_dificiles_no_esconden_la_mencion() {
    let dir = fixture("menciones19gi-ts-dificil");
    config_19gi(&dir, "typescript");
    write(&dir, "src/a.ts", "export function envia(): number {\n  return 1;\n}\n");
    write(&dir, "src/caso1_19gi.ts", "const r = /`/g;\nexport const z = { envia: 1 };\n");
    write(&dir, "src/caso2_19gi.ts", "const r = /[/*]/g;\nexport const z = { envia: 1 };\n");
    write(&dir, "src/caso3_19gi.ts", "const r = /[\"]/g; export const z = { envia: 1 };\n");
    write(
        &dir,
        "src/caso4_19gi.ts",
        "export const V = () => <p>usa ` aqui</p>;\nexport const w = { envia: 1 };\n",
    );
    write(&dir, "src/caso5_19gi.ts", "export const u = <p>don't {({ envia: 1 }).x}</p>;\n");
    write(
        &dir,
        "src/caso6_19gi.ts",
        "export const u = <p>http://a.b {({ envia: 1 }).x}</p>;\n",
    );
    let v = brief(&dir.0, "src/a.ts::envia");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 6, "{v}");
    assert_eq!(m["test_total"], 0, "{v}");
    assert_eq!(
        archivos_mencionados(&m),
        vec![
            ("src/caso1_19gi.ts".to_owned(), 2),
            ("src/caso2_19gi.ts".to_owned(), 2),
            ("src/caso3_19gi.ts".to_owned(), 1),
            ("src/caso4_19gi.ts".to_owned(), 2),
            ("src/caso5_19gi.ts".to_owned(), 1),
            ("src/caso6_19gi.ts".to_owned(), 1),
        ],
        "{v}"
    );
    let s = seccion(&dir.0, "src/a.ts::envia");
    assert!(
        s.contains("6 more production files write envia, not confirmed as users:"),
        "{s}"
    );
}

#[test]
fn python_cadena_dificil_no_esconde_ni_inventa_la_mencion() {
    let dir = fixture("menciones19gi-py-dificil");
    config_19gi(&dir, "python");
    write(&dir, "src/base19gi.py", "def envia19gi():\n    return 1\n");
    write(
        &dir,
        "src/solo19gi.py",
        "def nota19gi():\n    texto = \"\"\"con \" y # envia19gi dentro\"\"\"\n    return texto\n",
    );
    write(
        &dir,
        "src/despues19gi.py",
        "def nota19gi():\n    texto = \"\"\"con \" y # envia19gi dentro\"\"\"\n    return funcion19gi(envia19gi=1)\n",
    );
    let v = brief(&dir.0, "src/base19gi.py::envia19gi");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 1, "{v}");
    assert_eq!(
        archivos_mencionados(&m),
        vec![("src/despues19gi.py".to_owned(), 3)],
        "{v}"
    );
    let s = seccion(&dir.0, "src/base19gi.py::envia19gi");
    assert!(!s.contains("solo19gi.py"), "{s}");
}

#[test]
fn go_cadena_dificil_no_esconde_ni_inventa_la_mencion() {
    let dir = fixture("menciones19gi-go-dificil");
    config_19gi(&dir, "go");
    write(&dir, "go.mod", "module example.com/app19gi\n\ngo 1.21\n");
    write(&dir, "src/base19gi.go", "package app19gi\n\nfunc envia19gi() int {\n\treturn 1\n}\n");
    write(
        &dir,
        "src/solo19gi.go",
        "package app19gi\n\n// envia19gi con \" comilla y /*\nconst Texto19gi = `crudo \" // /* envia19gi`\n\nfunc Nota19gi() int {\n\treturn 1\n}\n",
    );
    write(
        &dir,
        "src/despues19gi.go",
        "package app19gi\n\nconst Texto19gi = `crudo \" // /* envia19gi`\n\ntype Caja19gi struct { Valor int }\n\nfunc Nota19gi(c Caja19gi) int {\n\treturn c.envia19gi\n}\n",
    );
    let v = brief(&dir.0, "src/base19gi.go::envia19gi");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 1, "{v}");
    assert_eq!(
        archivos_mencionados(&m),
        vec![("src/despues19gi.go".to_owned(), 8)],
        "{v}"
    );
    let s = seccion(&dir.0, "src/base19gi.go::envia19gi");
    assert!(!s.contains("solo19gi.go"), "{s}");
}

#[test]
fn rust_cadena_dificil_no_esconde_la_mencion() {
    let dir = fixture("menciones19gi-rs-dificil");
    config_19gi(&dir, "rust");
    write(
        &dir,
        "src/lib.rs",
        "pub mod base19gi;\npub mod solo19gi;\npub mod despues19gi;\n",
    );
    write(&dir, "src/base19gi.rs", "pub fn envia19gi() -> u32 {\n    1\n}\n");
    write(
        &dir,
        "src/solo19gi.rs",
        "// envia19gi solo en comentario\npub fn nota19gi() -> u32 {\n    let texto = r#\"con \" /* envia19gi en crudo\"#;\n    let comilla = '\"';\n    let _ = (texto, comilla);\n    0\n}\n",
    );
    write(
        &dir,
        "src/despues19gi.rs",
        "pub fn nota19gi() -> u32 {\n    let texto = r#\"con \" /* envia19gi en crudo\"#;\n    let otro = Otro19gi { envia19gi: 1 };\n    otro.envia19gi\n}\n\npub struct Otro19gi {\n    envia19gi: u32,\n}\n",
    );
    let v = brief(&dir.0, "src/base19gi.rs::envia19gi");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 1, "{v}");
    assert_eq!(
        archivos_mencionados(&m),
        vec![("src/despues19gi.rs".to_owned(), 3)],
        "{v}"
    );
    let s = seccion(&dir.0, "src/base19gi.rs::envia19gi");
    assert!(!s.contains("solo19gi.rs"), "{s}");
}

// ---------------------------------------- retorno: .js omitido por tamaño (B)

#[test]
fn js_omitido_por_tamano_no_afirma_la_lista_completa() {
    let dir = fixture("menciones19gi-ts-jsomitido");
    config_19gi(&dir, "typescript");
    write(
        &dir,
        "src/a19gi.ts",
        "export function envia19gi(): number {\n  return 1;\n}\n",
    );
    let mut grande = String::from("export const relleno19gi = 1;\n");
    while grande.len() <= 256 * 1024 {
        grande.push_str("// relleno para pasar el tope\n");
    }
    write(&dir, "src/grande19gi.js", &grande);
    let v = brief(&dir.0, "src/a19gi.ts::envia19gi");
    let m = menciones(&v).clone();
    assert_eq!(m["product_total"], 0, "{v}");
    assert_eq!(m["unread_files"], 1, "{v}");
    let s = seccion(&dir.0, "src/a19gi.ts::envia19gi");
    assert!(!s.contains("no other production file writes envia19gi"), "{s}");
    assert!(s.contains("1 file(s) were not checked"), "{s}");
    assert!(!s.contains("could not be read"), "{s}");
}

/// Un `.js` sin revisar no puede usar una función de Go: no calla la
/// afirmación.
#[test]
fn js_omitido_no_afecta_a_otro_lenguaje() {
    let dir = fixture("menciones19gi-go-jsomitido");
    config_19gi(&dir, "go");
    write(&dir, "go.mod", "module ejemplo19gi\n\ngo 1.21\n");
    write(
        &dir,
        "src/base19gi.go",
        "package src\n\nfunc envia19gi() int { return 1 }\n",
    );
    let mut grande = String::from("export const relleno19gi = 1;\n");
    while grande.len() <= 256 * 1024 {
        grande.push_str("// relleno para pasar el tope\n");
    }
    write(&dir, "src/grande19gi.js", &grande);
    let v = brief(&dir.0, "src/base19gi.go::envia19gi");
    assert!(menciones(&v).get("unread_files").is_none(), "{v}");
    let s = seccion(&dir.0, "src/base19gi.go::envia19gi");
    assert!(s.contains("no other production file writes envia19gi"), "{s}");
}
