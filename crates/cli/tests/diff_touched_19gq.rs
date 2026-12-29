//! Candados de T-RUST-19GQ (A y C): `files_touched` / `change_heat_pct`
//! cuentan todo archivo analizado cuyo contenido cambió contra la
//! referencia (cuerpo editado, nuevo sin seguimiento, borrado,
//! renombrado; nunca `.md` ni excluidos, siempre dentro de `root`), en
//! texto, JSON y MCP, en los cuatro lenguajes; y la sección
//! `NEW EDGES INTO SHARED SYMBOLS` agrupa por destino con los orígenes
//! de prueba como cantidad, sin tocar `new_edges` del JSON.

mod common;
use common::*;

use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn run_json(dir: &Path, args: &[&str]) -> Value {
    let (code, out, err) = run(dir, args);
    assert_eq!(code, 0, "stderr: {err}\nstdout: {out}");
    serde_json::from_str(&out).expect("JSON válido")
}

fn diff_json(dir: &Path) -> Value {
    run_json(dir, &["--diff", "HEAD", "--json"])
}

fn touched(v: &Value) -> i64 {
    v["files_touched"].as_i64().unwrap_or_else(|| panic!("files_touched: {v}"))
}

fn heat(v: &Value) -> f64 {
    v["change_heat_pct"]
        .as_f64()
        .unwrap_or_else(|| panic!("change_heat_pct: {v}"))
}

fn init_repo(dir: &Path) {
    git(dir, &["init", "-q"]);
    git(dir, &["config", "user.email", "dev@example.com"]);
    git(dir, &["config", "user.name", "dev"]);
}

fn commit_all(dir: &Path, msg: &str) {
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", msg]);
}

const TOML_PY: &str = "[project]\nname = \"mini19gq\"\nroot = \".\"\nlanguage = \"python\"\n\n\
     [roots]\ndirs = [\"app/\", \"tests/\"]\nproduct_dirs = [\"app/\"]\n\n\
     [areas]\ntest = [\"tests/\"]\n\n\
     [modules]\n\"App\" = [\"app/\", \"tests/\"]\n\n\
     [exclude]\ndirs = [\"gen/\"]\npatterns = [\"app/patron\\\\.py$\"]\n";

const CORE_PY: &str = "def ayuda():\n    return 1\n\ndef extra():\n    return 2\n";
const CORE_PY_BODY: &str = "def ayuda():\n    return 11\n\ndef extra():\n    return 2\n";
const MAIN_PY: &str = "from core import ayuda, extra\n\ndef main():\n    return ayuda() + extra()\n";
const MAIN_PY_BODY: &str =
    "from core import ayuda, extra\n\ndef main():\n    return ayuda() + extra() + 0\n";
const VIEJO_PY: &str = "def pasado():\n    return 3\n";
const VIEJO_PY_BODY: &str = "def pasado():\n    return 33\n";

/// A en Python, paso a paso sobre el mismo árbol: cuerpo editado, nuevo
/// sin seguimiento, `.md`, excluido, borrado y renombrado; texto, JSON
/// y MCP dicen lo mismo.
#[test]
fn touched_counts_every_analyzed_change_in_python() {
    let dir = fixture("touched-py");
    init_repo(&dir);
    write(&dir, "mcview.toml", TOML_PY);
    write(&dir, "app/core.py", CORE_PY);
    write(&dir, "app/main.py", MAIN_PY);
    write(&dir, "app/viejo.py", VIEJO_PY);
    write(&dir, "app/borrador.py", "def borrable():\n    return 4\n");
    write(&dir, "app/mover.py", "def movible():\n    return 5\n");
    write(&dir, "nota.md", "# base\n");
    write(&dir, "gen/generado.py", "def gen():\n    return 9\n");
    commit_all(&dir, "base");

    let v = diff_json(&dir);
    assert_eq!(touched(&v), 0, "sin cambios: {v}");
    assert_eq!(heat(&v), 0.0, "{v}");

    // Solo el cuerpo de una función: ningún símbolo aparece ni desaparece.
    write(&dir, "app/core.py", CORE_PY_BODY);
    let v = diff_json(&dir);
    assert_eq!(touched(&v), 1, "cuerpo editado cuenta: {v}");
    assert!(heat(&v) > 0.0, "el peso del árbol actual: {v}");
    let heat_one = heat(&v);

    // Tres cuerpos editados: pesa más que uno, pero quedan archivos
    // intactos con peso, así que aún no es el 100 %.
    write(&dir, "app/main.py", MAIN_PY_BODY);
    write(&dir, "app/viejo.py", VIEJO_PY_BODY);
    let v = diff_json(&dir);
    assert_eq!(touched(&v), 3, "tres cuerpos editados: {v}");
    assert!(
        heat(&v) > heat_one && heat(&v) < 100.0,
        "más peso tocado, sin llegar a todo: {v}"
    );

    // Nuevo sin seguimiento: cuenta.
    write(&dir, "app/nueva.py", "def flamante():\n    return 6\n");
    let v = diff_json(&dir);
    assert_eq!(touched(&v), 4, "nuevo sin seguimiento cuenta: {v}");

    // Un `.md` y un archivo excluido: no cuentan, y el peso no se mueve.
    let heat_before = heat(&v);
    write(&dir, "nota.md", "# cambiado\n");
    write(&dir, "gen/generado.py", "def gen():\n    return 99\n");
    write(&dir, "gen/otra.py", "def otra():\n    return 7\n");
    // Tampoco cuenta lo que casa con un patrón de `[exclude]`.
    write(&dir, "app/patron.py", "def patron():\n    return 8\n");
    let v = diff_json(&dir);
    assert_eq!(touched(&v), 4, "ni el .md ni el excluido cuentan: {v}");
    assert_eq!(heat(&v), heat_before, "su peso tampoco: {v}");

    // Borrado de un archivo que no se había tocado: cuenta una vez.
    fs::remove_file(dir.join("app/borrador.py")).unwrap();
    let v = diff_json(&dir);
    assert_eq!(touched(&v), 5, "el borrado cuenta: {v}");

    // Renombrado con git: la ruta nueva una vez, la vieja no se suma.
    git(&dir, &["mv", "app/mover.py", "app/movida.py"]);
    let v = diff_json(&dir);
    assert_eq!(touched(&v), 6, "el renombrado suma solo la ruta nueva: {v}");
    assert!(
        (heat(&v) - 100.0).abs() < 0.01,
        "todo el peso presente está tocado y el borrado pesa cero: {v}"
    );
    let json_touched = touched(&v);
    let json_heat = heat(&v);

    // El texto dice lo mismo que el JSON.
    let (code, out, err) = run(&dir, &["--diff", "HEAD"]);
    assert_eq!(code, 0, "stderr: {err}");
    assert!(
        out.contains(&format!("files touched: {json_touched}")),
        "texto = JSON: {out}"
    );

    // Y el MCP también.
    let vm = mcp(
        &dir,
        "mcview_diff",
        serde_json::json!({"ref": "HEAD"}),
    );
    assert_eq!(touched(&vm), json_touched, "MCP = JSON en archivos: {vm}");
    assert_eq!(heat(&vm), json_heat, "MCP = JSON en peso: {vm}");
}

/// Borrar un archivo analizado sin símbolos cuenta, con peso cero.
#[test]
fn deleted_analyzed_file_without_symbols_counts_and_weighs_zero() {
    let dir = fixture("touched-deleted");
    init_repo(&dir);
    write(&dir, "mcview.toml", TOML_PY);
    write(&dir, "app/main.py", MAIN_PY);
    write(&dir, "app/core.py", CORE_PY);
    write(&dir, "app/vacia.py", "# solo un comentario\n");
    commit_all(&dir, "base");

    fs::remove_file(dir.join("app/vacia.py")).unwrap();
    let v = diff_json(&dir);
    assert_eq!(touched(&v), 1, "el borrado analizado cuenta: {v}");
    assert_eq!(heat(&v), 0.0, "borrado: peso cero del árbol actual: {v}");
}

/// Con `root` en una subcarpeta, lo de fuera no cuenta aunque cambie.
#[test]
fn touched_stays_inside_the_configured_root() {
    let dir = fixture("touched-root");
    init_repo(&dir);
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"mini19gq-root\"\nroot = \"src\"\nlanguage = \"python\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    );
    write(&dir, "src/app/core.py", CORE_PY);
    write(&dir, "src/app/main.py", MAIN_PY);
    write(&dir, "src/nota.md", "# base\n");
    write(&dir, "fuera.py", "def fuera():\n    return 8\n");
    commit_all(&dir, "base");

    write(&dir, "src/app/core.py", CORE_PY_BODY);
    let v = diff_json(&dir);
    assert_eq!(touched(&v), 1, "cuerpo editado dentro de root: {v}");
    assert!(heat(&v) > 0.0, "{v}");

    write(&dir, "fuera.py", "def fuera():\n    return 88\n");
    write(
        &dir,
        "src/app/main.py",
        "from core import ayuda, extra\n\ndef main():\n    return ayuda() + extra() + 0\n",
    );
    // main.py sí está dentro: suma. fuera.py y el .md no.
    write(&dir, "src/nota.md", "# cambiado\n");
    let v = diff_json(&dir);
    assert_eq!(
        touched(&v),
        2,
        "solo cuentan los de adentro de root: {v}"
    );
}

/// A en Rust: editar solo el cuerpo cuenta.
#[test]
fn touched_counts_a_body_edit_in_rust() {
    let dir = fixture("touched-rust");
    init_repo(&dir);
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"fx19gq\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"src/main.rs\"]\nproduct_dirs = [\"src/main.rs\"]\n\n\
         [modules]\n\"Caja\" = [\"src/\"]\n",
    );
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"fx19gq\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(
        &dir,
        "src/main.rs",
        "mod a;\n\nfn main() {\n    let _ = a::valor();\n}\n",
    );
    write(&dir, "src/a.rs", "pub fn valor() -> i32 {\n    1\n}\n");
    commit_all(&dir, "base");

    write(&dir, "src/a.rs", "pub fn valor() -> i32 {\n    11\n}\n");
    let v = diff_json(&dir);
    assert_eq!(touched(&v), 1, "cuerpo en Rust cuenta: {v}");
    assert!(heat(&v) > 0.0, "{v}");
}

/// A en Go: editar solo el cuerpo cuenta.
#[test]
fn touched_counts_a_body_edit_in_go() {
    let dir = fixture("touched-go");
    init_repo(&dir);
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"fx19gq\"\nroot = \".\"\nlanguage = \"go\"\n\n\
         [roots]\ndirs = [\"./\"]\nproduct_dirs = [\"./\"]\n",
    );
    write(&dir, "go.mod", "module ejemplo.com/fx19gq\n\ngo 1.21\n");
    write(
        &dir,
        "main.go",
        "package fx19gq\n\nfunc main() {\n\t_ = Valor()\n}\n",
    );
    write(
        &dir,
        "valor.go",
        "package fx19gq\n\nfunc Valor() int {\n\treturn 1\n}\n",
    );
    commit_all(&dir, "base");

    write(
        &dir,
        "valor.go",
        "package fx19gq\n\nfunc Valor() int {\n\treturn 11\n}\n",
    );
    let v = diff_json(&dir);
    assert_eq!(touched(&v), 1, "cuerpo en Go cuenta: {v}");
    assert!(heat(&v) > 0.0, "{v}");
}

/// A en TypeScript: editar solo el cuerpo cuenta.
#[test]
fn touched_counts_a_body_edit_in_typescript() {
    let dir = fixture("touched-ts");
    init_repo(&dir);
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"fx19gq\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    );
    write(
        &dir,
        "app/core.ts",
        "export function ayuda(): number {\n    return 1;\n}\n",
    );
    write(
        &dir,
        "app/main.ts",
        "import { ayuda } from \"./core\";\n\nexport function main(): number {\n    return ayuda();\n}\n",
    );
    commit_all(&dir, "base");

    write(
        &dir,
        "app/core.ts",
        "export function ayuda(): number {\n    return 11;\n}\n",
    );
    let v = diff_json(&dir);
    assert_eq!(touched(&v), 1, "cuerpo en TypeScript cuenta: {v}");
    assert!(heat(&v) > 0.0, "{v}");
}

const CORE_C: &str = "def vuelco():\n    return 1\n\n\
def tizona():\n    return 2\n\n\
def c1():\n    return vuelco()\n\n\
def c2():\n    return vuelco()\n\n\
def c3():\n    return vuelco()\n\n\
def c4():\n    return vuelco()\n\n\
def c5():\n    return vuelco()\n\n\
def c6():\n    return vuelco()\n\n\
def d1():\n    return tizona()\n\n\
def d2():\n    return tizona()\n\n\
def d3():\n    return tizona()\n\n\
def d4():\n    return tizona()\n\n\
def d5():\n    return tizona()\n";

/// C: una fila por destino, orígenes de producto por archivo con sus
/// líneas, los de prueba como cantidad; el JSON no pierde ninguna fila.
#[test]
fn new_edges_text_groups_by_target_and_summarizes_tests() {
    let dir = fixture("edges-grouped");
    init_repo(&dir);
    write(&dir, "mcview.toml", TOML_PY);
    write(&dir, "app/core.py", CORE_C);
    write(&dir, "tests/test_vacio.py", "def test_nada():\n    return 0\n");
    commit_all(&dir, "base");

    // Dos usos en un archivo, dos archivos, y uno de prueba.
    write(
        &dir,
        "app/uno.py",
        "from core import tizona, vuelco\n\n\
         def alfa():\n    return vuelco()\n\n\
         def beta():\n    return vuelco()\n",
    );
    write(
        &dir,
        "app/dos.py",
        "from core import tizona, vuelco\n\n\
         def gamma():\n    return vuelco() + tizona()\n\n\
         def delta():\n    return tizona()\n",
    );
    write(
        &dir,
        "tests/test_uno.py",
        "from core import vuelco\n\n\
         def test_alfa():\n    return vuelco()\n",
    );

    // El JSON queda intacto: seis filas, la de prueba incluida.
    let v = diff_json(&dir);
    let edges = v["new_edges"].as_array().expect("new_edges array");
    assert_eq!(edges.len(), 6, "ninguna fila se pierde en JSON: {v}");
    let origins: Vec<&str> = edges.iter().map(|e| e["origin"].as_str().unwrap()).collect();
    for esperado in [
        "app/uno.py:3",
        "app/uno.py:6",
        "app/dos.py:3",
        "app/dos.py:6",
        "tests/test_uno.py:3",
    ] {
        assert!(origins.contains(&esperado), "{esperado} en {origins:?}: {v}");
    }
    // El de tizona desde gamma comparte origen con el de vuelco: dos
    // filas con el mismo origen y distinto destino.
    assert_eq!(
        origins.iter().filter(|o| **o == "app/dos.py:3").count(),
        2,
        "{v}"
    );

    let (code, out, err) = run(&dir, &["--diff", "HEAD"]);
    assert_eq!(code, 0, "stderr: {err}");
    assert!(out.contains("NEW EDGES INTO SHARED SYMBOLS"), "{out}");
    // Una sola fila por destino: cada destino aparece una vez.
    assert_eq!(
        out.matches("app/core.py:1:vuelco").count(),
        1,
        "una fila para vuelco: {out}"
    );
    assert_eq!(
        out.matches("app/core.py:4:tizona").count(),
        1,
        "una fila para tizona: {out}"
    );
    // El mismo orden de hoy: primero el de más llamadores (6), luego el de 5.
    let pos_vuelco = out.find("app/core.py:1:vuelco").unwrap();
    let pos_tizona = out.find("app/core.py:4:tizona").unwrap();
    assert!(pos_vuelco < pos_tizona, "orden por llamadores: {out}");
    // Todos los orígenes de producto, agrupados por archivo con sus líneas.
    for esperado in ["app/uno.py:3,6", "app/dos.py:3,6"] {
        assert!(out.contains(esperado), "{esperado} en el texto: {out}");
    }
    let pos_dos = out.find("app/dos.py:3").unwrap();
    let pos_uno = out.find("app/uno.py:3").unwrap();
    assert!(pos_dos < pos_uno, "agrupados por archivo: {out}");
    // La mezcla: el origen de prueba es una cantidad, no una línea.
    assert!(out.contains("1 in tests"), "{out}");
    assert!(!out.contains("tests/test_uno.py"), "sin línea de prueba: {out}");

    // Solo pruebas: queda el destino con su cantidad y ninguna línea.
    fs::remove_file(dir.join("app/uno.py")).unwrap();
    fs::remove_file(dir.join("app/dos.py")).unwrap();
    let v = diff_json(&dir);
    let edges = v["new_edges"].as_array().unwrap();
    assert_eq!(edges.len(), 1, "solo queda la fila de prueba en JSON: {v}");
    assert_eq!(edges[0]["origin"], "tests/test_uno.py:3", "{v}");
    let (code, out, err) = run(&dir, &["--diff", "HEAD"]);
    assert_eq!(code, 0, "stderr: {err}");
    assert!(out.contains("NEW EDGES INTO SHARED SYMBOLS"), "{out}");
    assert_eq!(out.matches("app/core.py:1:vuelco").count(), 1, "{out}");
    assert!(out.contains("1 in tests"), "{out}");
    assert!(!out.contains("tests/test_uno.py"), "{out}");
    assert!(!out.contains("app/uno.py"), "{out}");
}

/// Una función de producto que se llama igual que una prueba del mismo
/// archivo sigue siendo producto: su línea sale en el texto.
#[test]
fn new_edges_text_keeps_a_product_function_named_like_a_test() {
    let dir = fixture("edges-homonym");
    init_repo(&dir);
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"mini19gqrs\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n\n\
         [modules]\n\"App\" = [\"src/\"]\n",
    );
    let nucleo = "pub fn vuelco() -> u32 {\n    1\n}\n\n\
                  pub fn a() -> u32 {\n    vuelco()\n}\npub fn b() -> u32 {\n    vuelco()\n}\n\
                  pub fn c() -> u32 {\n    vuelco()\n}\npub fn d() -> u32 {\n    vuelco()\n}\n\
                  pub fn e() -> u32 {\n    vuelco()\n}\n";
    write(&dir, "src/nucleo.rs", nucleo);
    write(&dir, "src/lib.rs", "pub mod nucleo;\npub mod giro;\n");
    write(&dir, "src/giro.rs", "pub struct Giro;\n");
    commit_all(&dir, "base");
    write(
        &dir,
        "src/giro.rs",
        "use crate::nucleo::vuelco;\n\npub struct Giro;\n\nimpl Giro {\n    \
         pub fn tizona(&self) -> u32 {\n        vuelco()\n    }\n}\n\n\
         #[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn tizona() {\n        \
         assert_eq!(Giro.tizona(), 1);\n    }\n\n    #[test]\n    fn sola() {\n        \
         assert_eq!(vuelco(), 1);\n    }\n}\n",
    );
    let (code, out, err) = run(&dir, &["--diff", "HEAD"]);
    assert_eq!(code, 0, "stderr: {err}");
    let fila = out
        .lines()
        .find(|l| l.contains("src/nucleo.rs:1:vuelco"))
        .unwrap_or_else(|| panic!("fila de vuelco: {out}"));
    assert!(fila.contains("src/giro.rs:6"), "la línea de producto: {out}");
    assert!(fila.contains("1 in tests"), "la prueba va como cantidad: {out}");
}
