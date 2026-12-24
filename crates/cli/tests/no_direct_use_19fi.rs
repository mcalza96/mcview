//! Candados de T-RUST-19FI: `--status NO_DIRECT_USE` (since 0.7.0) es
//! una consulta, no un nivel: lista funciones y métodos de producto sin
//! ningún uso directo firme desde código de producto, en dos grupos
//! (`unused` y `check`), con la salvaguarda textual. Un proyecto
//! mínimo por lenguaje (Python, Go, Rust, TypeScript) con una función
//! que nadie usa, una usada solo por pruebas, una usada, una homónima
//! y un método llamado por contrato; un test por trampa.

mod common;
use common::*;
use serde_json::Value;
use std::path::Path;

fn filas(dir: &Path) -> Vec<Value> {
    let v = json(dir, &["--status", "NO_DIRECT_USE", "--limit", "200"]);
    v.as_array()
        .unwrap_or_else(|| panic!("--status NO_DIRECT_USE --json es un arreglo: {v}"))
        .clone()
}

fn buscar<'a>(filas: &'a [Value], nombre: &str) -> Vec<&'a Value> {
    filas
        .iter()
        .filter(|f| f["name"].as_str() == Some(nombre))
        .collect()
}

fn grupo(f: &Value) -> &str {
    f["group"].as_str().expect("cada fila trae group")
}

fn razon(f: &Value) -> &str {
    f["reason"].as_str().expect("cada fila trae reason")
}

fn toml(dir: &Path, language: &str, roots: &str) {
    write_file(
        dir,
        "mcview.toml",
        &format!(
            "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"{language}\"\n\n\
             [roots]\n{roots}\n\n\
             [modules]\n\"App\" = [\"app/\", \"src/\"]\n\n\
             [areas]\ntest = [\"tests/\"]\n"
        ),
    );
}

fn fixture_python(name: &str) -> Dir {
    let dir = fixture(name);
    // `app/` es solo la entrada (raíz); el producto medido vive en
    // `sub/`, fuera de `dirs`, para que sembrar la raíz no lo oculte.
    toml(&dir, "python", "dirs = [\"app/\"]\nproduct_dirs = [\"app/\", \"sub/\"]");
    write_file(
        &dir,
        "app/main.py",
        "from sub.lib import Cosa, usada_py\n\n\
         def main():\n    usada_py()\n    Cosa().metodo_usado_py()\n",
    );
    write_file(
        &dir,
        "sub/lib.py",
        "def usada_py():\n    return 1\n\n\
         def nadie_py():\n    return 2\n\n\
         def solo_tests_py():\n    return 3\n\n\
         def con_mencion_py():\n    return 4\n\n\
         def recursiva_py(n):\n    if n <= 0:\n        return 0\n    return recursiva_py(n - 1)\n\n\
         class Cosa:\n    def metodo_usado_py(self):\n        return 5\n\n\
    def __str__(self):\n        return \"cosa\"\n",
    );
    write_file(&dir, "sub/hom1.py", "def homonima_py():\n    return 1\n");
    write_file(&dir, "sub/hom2.py", "def homonima_py():\n    return 2\n");
    write_file(
        &dir,
        "tests/test_app.py",
        "from sub.lib import solo_tests_py\n\n\
         def test_algo():\n    assert solo_tests_py() == 3\n",
    );
    write_file(&dir, "notas.txt", "con_mencion_py se menciona en una nota\n");
    dir
}

#[test]
fn python_nadie_tests_solo_y_usada() {
    let dir = fixture_python("ndi-python");
    let filas = filas(&dir);
    let nadie = buscar(&filas, "nadie_py");
    assert_eq!(nadie.len(), 1, "{filas:?}");
    assert_eq!(grupo(nadie[0]), "unused");
    assert_eq!(razon(nadie[0]), "nobody");

    let solo = buscar(&filas, "solo_tests_py");
    assert_eq!(solo.len(), 1, "{filas:?}");
    assert_eq!(grupo(solo[0]), "unused");
    assert_eq!(razon(solo[0]), "tests only (1)");

    assert!(buscar(&filas, "usada_py").is_empty(), "la usada no sale: {filas:?}");
    assert!(buscar(&filas, "main").is_empty(), "main no sale: {filas:?}");
    assert!(buscar(&filas, "__str__").is_empty(), "el dunder no sale: {filas:?}");
}

#[test]
fn python_trampas_homonima_recursiva_y_mencion() {
    let dir = fixture_python("ndi-python-trampas");
    let filas = filas(&dir);
    // Dos funciones con el mismo nombre: ninguna es `unused`.
    let homonimas = buscar(&filas, "homonima_py");
    assert_eq!(homonimas.len(), 2, "{filas:?}");
    for f in &homonimas {
        assert_eq!(grupo(f), "check", "{f}");
        assert!(
            razon(f).starts_with("name also appears in sub/hom"),
            "la otra declaración la salva hacia check: {f}"
        );
    }
    // La recursión no salva: se nombra a sí misma y sigue `nobody`.
    let rec = buscar(&filas, "recursiva_py");
    assert_eq!(rec.len(), 1, "{filas:?}");
    assert_eq!(grupo(rec[0]), "unused");
    assert_eq!(razon(rec[0]), "nobody");
    // Una mención en un archivo de texto fuera del código lleva a check.
    let mencion = buscar(&filas, "con_mencion_py");
    assert_eq!(mencion.len(), 1, "{filas:?}");
    assert_eq!(grupo(mencion[0]), "check");
    assert_eq!(razon(mencion[0]), "name also appears in notas.txt:1");
}

#[test]
fn texto_agrupa_encabeza_y_respeta_limit() {
    let dir = fixture_python("ndi-texto");
    let (code, out, err) = run(&dir, &["--status", "NO_DIRECT_USE", "--limit", "1"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.starts_with("NO_DIRECT_USE — a query, not a liveness level"),
        "el encabezado dice que es una consulta, no un nivel: {out}"
    );
    assert!(out.contains("omitted by --limit"), "cuenta lo que quedó fuera: {out}");
    let (code, out, err) = run(&dir, &["--status", "NO_DIRECT_USE", "--limit", "200"]);
    assert_eq!(code, 0, "{err}");
    let pos_unused = out.find("\nunused (").expect("grupo unused");
    let pos_check = out.find("\ncheck (").expect("grupo check");
    assert!(pos_unused < pos_check, "unused va antes que check: {out}");
    assert!(out.contains("\n  sub"), "agrupa por carpeta: {out}");
}

#[test]
fn mcp_consulta_y_censo_sin_nivel_nuevo() {
    let dir = fixture_python("ndi-mcp");
    let v = mcp(
        &dir,
        "mcview_status",
        serde_json::json!({"level": "NO_DIRECT_USE", "limit": 200}),
    );
    assert_eq!(v["level"], "NO_DIRECT_USE");
    assert!(
        v["groups"]["unused"].as_u64().unwrap_or(0) >= 1,
        "trae los totales por grupo: {v}"
    );
    let filas = v["symbols"].as_array().expect("symbols");
    let nadie = filas
        .iter()
        .find(|f| f["name"] == "nadie_py")
        .expect("nadie_py por MCP");
    assert_eq!(nadie["group"], "unused");
    assert_eq!(nadie["reason"], "nobody");
    // El censo sin nivel no cuenta la consulta como nivel.
    let censo = mcp(&dir, "mcview_status", serde_json::json!({}));
    let niveles = censo["levels"].as_object().expect("levels");
    assert!(!niveles.contains_key("NO_DIRECT_USE"), "{censo}");
    assert_eq!(niveles.len(), 5, "los cinco niveles de siempre: {censo}");
}

#[test]
fn go_minimo() {
    let dir = fixture("ndi-go");
    toml(&dir, "go", "dirs = [\"app/main.go\"]\nproduct_dirs = [\"app/\"]");
    write_file(&dir, "go.mod", "module example.com/m\n\ngo 1.23\n");
    write_file(
        &dir,
        "app/main.go",
        "package main\n\n\
         func main() {\n    usada_go()\n    una := Cosa{}\n    una.MetodoUsado()\n}\n\n\
         func usada_go() {}\n\n\
         func nadie_go() {}\n\n\
         func solo_tests_go() {}\n\n\
         type Cosa struct{}\n\n\
         func (c Cosa) MetodoUsado() {}\n\n\
         type Saluda interface {\n    Saludar() string\n}\n\n\
         func (c Cosa) Saludar() string { return \"\" }\n",
    );
    write_file(
        &dir,
        "app/main_test.go",
        "package main\n\nimport \"testing\"\n\n\
         func TestAlgo(t *testing.T) {\n    solo_tests_go()\n}\n",
    );
    let filas = filas(&dir);
    let nadie = buscar(&filas, "nadie_go");
    assert_eq!(nadie.len(), 1, "{filas:?}");
    assert_eq!(grupo(nadie[0]), "unused");
    assert_eq!(razon(nadie[0]), "nobody");
    let solo = buscar(&filas, "solo_tests_go");
    assert_eq!(solo.len(), 1, "{filas:?}");
    assert_eq!(grupo(solo[0]), "unused");
    assert_eq!(razon(solo[0]), "tests only (1)");
    assert!(buscar(&filas, "usada_go").is_empty(), "{filas:?}");
    assert!(buscar(&filas, "main").is_empty(), "{filas:?}");
    // El método que satisface la interfaz lo llama el contrato, no sale.
    assert!(
        buscar(&filas, "Saludar").iter().all(|f| grupo(f) == "check"),
        "Saludar nunca cae en unused: {filas:?}"
    );
}

#[test]
fn go_biblioteca_api_publica() {
    let dir = fixture("ndi-go-lib");
    toml(
        &dir,
        "go",
        "product_dirs = [\"lib/\"]\ngo_packages = [\"lib/\"]",
    );
    write_file(&dir, "go.mod", "module example.com/m\n\ngo 1.23\n");
    write_file(
        &dir,
        "lib/lib.go",
        "package lib\n\nfunc Exportada() {}\n\nfunc interna_sin_uso() {}\n",
    );
    let filas = filas(&dir);
    let exp = buscar(&filas, "Exportada");
    assert_eq!(exp.len(), 1, "{filas:?}");
    assert_eq!(grupo(exp[0]), "check");
    assert_eq!(razon(exp[0]), "public API");
    let interna = buscar(&filas, "interna_sin_uso");
    assert_eq!(interna.len(), 1, "{filas:?}");
    assert_eq!(grupo(interna[0]), "unused");
    assert_eq!(razon(interna[0]), "nobody");
}

#[test]
fn rust_minimo() {
    let dir = fixture("ndi-rust");
    toml(&dir, "rust", "dirs = [\"src/main.rs\"]\nproduct_dirs = [\"src/\"]");
    write_file(
        &dir,
        "src/main.rs",
        "fn main() {\n    usada_rs();\n    let cosa = Cosa;\n    cosa.metodo_usado_rs();\n    homonima_rs();\n}\n\n\
         fn usada_rs() {}\n\n\
         fn nadie_rs() {}\n\n\
         fn solo_tests_rs() {}\n\n\
         mod uno {\n    pub fn homonima_rs() {}\n}\n\n\
         mod dos {\n    pub fn homonima_rs() {}\n}\n\n\
         trait SaludaRs {\n    fn saludar_rs(&self);\n}\n\n\
         struct Cosa;\n\n\
         impl SaludaRs for Cosa {\n    fn saludar_rs(&self) {}\n}\n\n\
         impl Cosa {\n    fn metodo_usado_rs(&self) {}\n}\n\n\
         impl std::fmt::Display for Cosa {\n    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {\n        write!(f, \"cosa\")\n    }\n}\n\n\
         #[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn prueba() {\n        solo_tests_rs();\n    }\n}\n",
    );
    let filas = filas(&dir);
    let nadie = buscar(&filas, "nadie_rs");
    assert_eq!(nadie.len(), 1, "{filas:?}");
    assert_eq!(grupo(nadie[0]), "unused");
    assert_eq!(razon(nadie[0]), "nobody");
    // El uso desde el `#[cfg(test)]` del mismo archivo es de prueba.
    let solo = buscar(&filas, "solo_tests_rs");
    assert_eq!(solo.len(), 1, "{filas:?}");
    assert_eq!(grupo(solo[0]), "unused");
    assert_eq!(razon(solo[0]), "tests only (1)");
    assert!(buscar(&filas, "usada_rs").is_empty(), "{filas:?}");
    // El método del impl de un trait externo es raíz: no sale.
    assert!(buscar(&filas, "fmt").is_empty(), "{filas:?}");
    // Ninguna homónima cae en `unused` mientras la otra existe.
    for f in buscar(&filas, "homonima_rs") {
        assert_ne!(grupo(f), "unused", "{f}");
    }
    assert!(!buscar(&filas, "homonima_rs").is_empty(), "{filas:?}");
}

#[test]
fn typescript_minimo() {
    let dir = fixture("ndi-ts");
    toml(
        &dir,
        "typescript",
        "dirs = [\"src/main.ts\", \"src/page.ts\"]\nproduct_dirs = [\"src/\"]",
    );
    write_file(&dir, "package.json", "{\"name\":\"mini\",\"private\":true}\n");
    write_file(
        &dir,
        "src/app.ts",
        "export function usada_ts(): number {\n  return 1;\n}\n\n\
         export function nadie_ts(): number {\n  return 2;\n}\n\n\
         export function solo_tests_ts(): number {\n  return 3;\n}\n\n\
         export function nadie_reexport_ts(): number {\n  return 4;\n}\n\n\
         export function homonima_ts(): number {\n  return 5;\n}\n",
    );
    write_file(
        &dir,
        "src/other.ts",
        "export function homonima_ts(): number {\n  return 6;\n}\n",
    );
    write_file(
        &dir,
        "src/main.ts",
        "import { usada_ts } from \"./app\";\n\n\
         export class CosaTs {\n  metodo_usado_ts(): number {\n    return 7;\n  }\n}\n\n\
         export function principal_ts(): number {\n  const cosa = new CosaTs();\n  return usada_ts() + cosa.metodo_usado_ts();\n}\n",
    );
    write_file(&dir, "src/barrel.ts", "export { nadie_reexport_ts } from \"./app\";\n");
    write_file(
        &dir,
        "src/page.ts",
        "export default function PaginaTs(): number {\n  return 8;\n}\n\n\
         export function generar_metadatos_ts(): number {\n  return 9;\n}\n",
    );
    write_file(
        &dir,
        "tests/app.test.ts",
        "import { solo_tests_ts } from \"../src/app\";\n\n\
         function prueba_ts(): void {\n  solo_tests_ts();\n}\n\nprueba_ts();\n",
    );
    let filas = filas(&dir);
    let nadie = buscar(&filas, "nadie_ts");
    assert_eq!(nadie.len(), 1, "{filas:?}");
    assert_eq!(grupo(nadie[0]), "unused");
    assert_eq!(razon(nadie[0]), "nobody");
    let solo = buscar(&filas, "solo_tests_ts");
    assert_eq!(solo.len(), 1, "{filas:?}");
    assert_eq!(grupo(solo[0]), "unused");
    assert_eq!(razon(solo[0]), "tests only (1)");
    assert!(buscar(&filas, "usada_ts").is_empty(), "{filas:?}");
    // Solo re-exportada: va a `check` con esa razón.
    let reexp = buscar(&filas, "nadie_reexport_ts");
    assert_eq!(reexp.len(), 1, "{filas:?}");
    assert_eq!(grupo(reexp[0]), "check");
    assert_eq!(razon(reexp[0]), "re-exported only");
    // La entrada del framework no sale en ningún grupo.
    assert!(buscar(&filas, "PaginaTs").is_empty(), "{filas:?}");
    assert!(buscar(&filas, "generar_metadatos_ts").is_empty(), "{filas:?}");
    // Ninguna homónima cae en `unused` mientras la otra existe.
    let homonimas = buscar(&filas, "homonima_ts");
    assert_eq!(homonimas.len(), 2, "{filas:?}");
    for f in &homonimas {
        assert_eq!(grupo(f), "check", "{f}");
    }
}
