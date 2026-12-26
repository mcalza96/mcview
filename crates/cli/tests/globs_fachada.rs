//! Facades that bring everything with globs (`pub use a::*; pub use b::*; …`)
//! over modules that import the facade back, as generated bindings do. There
//! are more paths between those modules than can be tried one by one: these
//! tests only end if each module is visited once. Invented names.

mod common;
use common::*;
use serde_json::Value;
use std::path::Path;

fn taller(nombre: &str, raiz: &str) -> Dir {
    let d = fixture(nombre);
    let manifiesto = "[package]\nname = \"taller\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
    write(&d.0, "Cargo.toml", manifiesto);
    write(&d.0, "src/lib.rs", raiz);
    d
}

fn inicia(d: Dir) -> Dir {
    let (code, out, err) = run(&d.0, &["--init"]);
    assert_eq!(code, 0, "--init: {out} {err}");
    d
}

/// `n` modules under a facade. Each one calls the function of the next, one
/// that two of them declare, and a private one of the next.
fn fachada(nombre: &str, n: usize) -> Dir {
    let d = taller(nombre, "pub mod piezas;\n");
    let mut indice = String::new();
    for i in 0..n {
        indice.push_str(&format!("mod pieza_{i};\npub use pieza_{i}::*;\n"));
        let sig = (i + 1) % n;
        let mut src = format!(
            "use super::*;\n\npub fn arma_{i}() -> i32 {{\n    \
             arma_{sig}() + repetida() + oculta_{sig}()\n}}\n\nfn oculta_{i}() -> i32 {{ {i} }}\n"
        );
        if i == 2 || i == 3 {
            src.push_str("\npub fn repetida() -> i32 { 0 }\n");
        }
        write(&d.0, &format!("src/piezas/pieza_{i}.rs"), &src);
    }
    write(&d.0, "src/piezas/mod.rs", &indice);
    inicia(d)
}

fn llamada(dir: &Path, spec: &str, nombre: &str) -> Value {
    let v = json(dir, &["--calls", spec]);
    let sitios = v["calls"].as_array().expect("calls");
    let sitio = sitios.iter().find(|c| c["name"] == nombre);
    sitio.unwrap_or_else(|| panic!("no call to {nombre} in {spec}: {v}")).clone()
}

fn va_a(c: &Value, archivo: &str) -> bool {
    c["target_count"] == 1 && c["targets"][0].as_str().expect("target").starts_with(archivo)
}

#[test]
fn a_facade_of_any_size_gives_the_same_answers() {
    for (nombre, n) in [("fachada_chica", 5), ("fachada_grande", 300)] {
        let p = fachada(nombre, n);
        let desde = "src/piezas/pieza_0.rs:arma_0";
        let unica = llamada(&p.0, desde, "arma_1");
        assert_eq!(unica["strong"], true, "{n} modules: {unica}");
        assert!(va_a(&unica, "src/piezas/pieza_1.rs"), "{n} modules: {unica}");
        let repetida = llamada(&p.0, desde, "repetida");
        assert_eq!(repetida["strong"], false, "two modules declare it, {n} modules: {repetida}");
        assert_eq!(repetida["target_count"], 2, "{n} modules: {repetida}");
    }
}

#[test]
fn modules_that_all_import_each_other_end_with_the_right_answer() {
    let n = 16;
    let raiz: String = (0..n).map(|i| format!("pub mod rueda_{i};\n")).collect();
    let d = taller("ruedas", &(raiz + "pub mod usa;\npub mod aparte;\n"));
    for i in 0..n {
        let globs = (0..n).filter(|j| *j != i).map(|j| format!("pub use crate::rueda_{j}::*;\n"));
        let mut src: String = globs.collect();
        if i == n - 1 {
            src.push_str("\npub fn engrana() -> i32 { 1 }\n");
        }
        write(&d.0, &format!("src/rueda_{i}.rs"), &src);
    }
    // A second `engrana`: only the globs tell which one it is.
    write(&d.0, "src/aparte.rs", "pub fn engrana() -> i32 { 2 }\npub fn suelta() -> i32 { 3 }\n");
    write(
        &d.0,
        "src/usa.rs",
        "use crate::rueda_0::*;\n\npub fn caso() -> i32 { engrana() + suelta() }\n",
    );
    let p = inicia(d);
    let c = llamada(&p.0, "src/usa.rs:caso", "engrana");
    assert_eq!(c["strong"], true, "{c}");
    assert!(va_a(&c, "src/rueda_15.rs"), "{c}");
}
