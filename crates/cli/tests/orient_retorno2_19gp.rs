//! T-RUST-19GP retorno 2: usuarios Python por import plano y por
//! submódulo, cero Rust/Go no medido, líneas con 0 símbolos y clave
//! JSON en inglés.

mod common;
use common::*;
use std::path::Path;

fn proyecto_py(dir: &Path) {
    write(
        dir,
        "mcview.toml",
        "[project]\nname = \"gp2-py\"\nroot = \".\"\nlanguage = \"python\"\n\n[roots]\ndirs = [\"./\"]\n",
    );
    write(dir, "pk/__init__.py", "NOMBRE = 1\n");
    write(dir, "pk/ajustes.py", "LIMITE = 3\n");
    write(dir, "pk/u1.py", "import pk.ajustes\n\ndef a():\n    return pk.ajustes.LIMITE\n");
    write(dir, "pk/u2.py", "import pk.ajustes as aj\n\ndef b():\n    return aj.LIMITE\n");
    write(dir, "pk/u3.py", "from pk import ajustes\n\ndef c():\n    return ajustes.LIMITE\n");
    write(dir, "pk/u4.py", "from . import ajustes\n\ndef d():\n    return ajustes.LIMITE\n");
    write(dir, "pk/u5.py", "from pk.ajustes import LIMITE\n\ndef e():\n    return LIMITE\n");
    write(dir, "pk/u6.py", "from .ajustes import *\n\ndef f():\n    return LIMITE\n");
    write(dir, "pk/u7.py", "from pk import NOMBRE\n\ndef g():\n    return NOMBRE\n");
    write(
        dir,
        "pk/u8.py",
        "def h():\n    import pk.ajustes\n    return pk.ajustes.LIMITE\n",
    );
    write(
        dir,
        "pk/u9.py",
        "from typing import TYPE_CHECKING\n\nif TYPE_CHECKING:\n    import pk.ajustes\n\ndef i():\n    return 1\n",
    );
}

#[test]
fn python_los_seis_importan_ajustes_y_fallback_a_init() {
    let dir = fixture("gp2-py");
    proyecto_py(&dir.0);
    let v = json(&dir.0, &["--orient", "pk/ajustes.py", "--no-twins"]);
    assert_eq!(v["symbols"], 0, "{v}");
    assert_eq!(v["no_definitions"], true, "{v}");
    assert!(v.get("sin_definiciones").is_none(), "sin clave en español: {v}");
    let entrantes: Vec<&str> = v["incoming"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["file"].as_str().unwrap())
        .collect();
    for esperado in [
        "pk/u1.py", "pk/u2.py", "pk/u3.py", "pk/u4.py", "pk/u5.py", "pk/u6.py", "pk/u8.py",
        "pk/u9.py",
    ] {
        assert!(entrantes.contains(&esperado), "falta {esperado}: {v}");
    }
    assert!(!entrantes.contains(&"pk/u7.py"), "u7 va al __init__: {v}");

    let v = json(&dir.0, &["--orient", "pk/__init__.py", "--no-twins"]);
    let entrantes: Vec<&str> = v["incoming"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["file"].as_str().unwrap())
        .collect();
    assert!(entrantes.contains(&"pk/u7.py"), "fallback al __init__: {v}");
    assert!(!entrantes.contains(&"pk/u3.py"), "submódulo manda sobre el __init__: {v}");

    // Con 0 símbolos: sin cohesión ni TEMPERATURE.
    let (code, out, err) = run(&dir.0, &["--orient", "pk/ajustes.py", "--no-twins"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(!out.contains("cohesion"), "0 símbolos sin cohesión: {out}");
    assert!(!out.contains("TEMPERATURE"), "0 símbolos sin TEMPERATURE: {out}");
}

#[test]
fn rust_lib_sin_definiciones_no_muestra_cero() {
    let dir = fixture("gp2-rs");
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"gp2-rs\"\nroot = \".\"\nlanguage = \"rust\"\n\n[roots]\ndirs = [\"src/main.rs\"]\nproduct_dirs = [\"src/main.rs\"]\n",
    );
    write(
        &dir.0,
        "Cargo.toml",
        "[package]\nname = \"caso\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(&dir.0, "src/lib.rs", "pub mod uno;\npub use uno::ir;\n");
    write(&dir.0, "src/uno.rs", "pub fn ir() {}\n");
    write(&dir.0, "src/main.rs", "fn main() { caso::ir() }\n");

    let (code, out, err) = run(&dir.0, &["--orient", "src/lib.rs", "--no-twins"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(!out.contains("firm users: 0"), "cero no medido no es hecho: {out}");
    assert!(out.contains("pub use"), "dice lo de pub use/mod: {out}");
    assert!(!out.contains("cohesion"), "0 símbolos sin cohesión: {out}");
    assert!(!out.contains("TEMPERATURE"), "0 símbolos sin TEMPERATURE: {out}");

    let v = json(&dir.0, &["--orient", "src/lib.rs", "--no-twins"]);
    assert_eq!(v["no_definitions"], true, "{v}");
    let nota = v["users_note"].as_str().unwrap_or("");
    assert!(nota.contains("pub use"), "JSON dice lo de pub use/mod: {v}");
    let vm = mcp(
        &dir.0,
        "mcview_orient",
        serde_json::json!({"target": "src/lib.rs"}),
    );
    assert_eq!(vm["no_definitions"], true, "MCP: {vm}");
    assert!(
        vm["users_note"].as_str().unwrap_or("").contains("pub use"),
        "MCP dice lo de pub use/mod: {vm}"
    );
}

#[test]
fn go_sin_definiciones_no_muestra_cero() {
    let dir = fixture("gp2-go");
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"gp2-go\"\nroot = \".\"\nlanguage = \"go\"\n\n[roots]\ndirs = [\"./\"]\n",
    );
    write(&dir.0, "go.mod", "module ejemplo.com/sind2\n\ngo 1.21\n");
    write(&dir.0, "doc.go", "package sind2\n\n// Solo documenta el paquete.\n");
    write(&dir.0, "usa.go", "package sind2\n\nfunc G() int { return 1 }\n");

    let (code, out, err) = run(&dir.0, &["--orient", "doc.go", "--no-twins"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(!out.contains("firm users: 0"), "cero no medido no es hecho: {out}");
    assert!(out.contains("package"), "dice lo del paquete: {out}");
    assert!(!out.contains("cohesion"), "0 símbolos sin cohesión: {out}");
    assert!(!out.contains("TEMPERATURE"), "0 símbolos sin TEMPERATURE: {out}");

    let v = json(&dir.0, &["--orient", "doc.go", "--no-twins"]);
    assert_eq!(v["no_definitions"], true, "{v}");
    assert!(
        v["users_note"].as_str().unwrap_or("").contains("package"),
        "JSON dice lo del paquete: {v}"
    );
}
