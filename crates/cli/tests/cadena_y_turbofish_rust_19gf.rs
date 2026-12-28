//! T-RUST-19GF: la cadena que empieza en `Tipo::f(…)` queda firme aunque
//! el tipo venga de otro crate o de la propia lib vista desde `examples/`,
//! `tests/` o un binario del paquete raíz; y `ruta::f::<T>` / `f::<T>`
//! como valor cuenta como uso cuando la ruta sin `::<T>` ya contaría.
//! Nombres inventados, helpers de `common/`.

mod common;
use common::*;
use serde_json::Value;
use std::path::Path;

const PEER: &str = "pub struct Troquel19gf { n: u8 }\n\
impl Troquel19gf {\n    \
pub fn nueva19gf() -> Self { Self { n: 0 } }\n    \
pub fn paso19gf(mut self, n: u8) -> Self { self.n += n; self }\n    \
pub fn termina19gf(&self) -> u8 { self.n }\n    \
pub fn fabrica19gf() -> Result<Self, String> { Ok(Self { n: 0 }) }\n    \
pub async fn paso_lento19gf(mut self, n: u8) -> Self { self.n += n; self }\n\
}\n\
pub struct Gen19gf<T> { b: T }\n\
impl<T> Gen19gf<T> {\n    \
pub fn nueva19gf() -> Self { Self { b: unsafe { std::mem::zeroed() } } }\n    \
pub fn con19gf(mut self, b: T) -> Self { self.b = b; self }\n    \
pub fn termina19gf(&self) -> u8 { 7 }\n\
}\n\
pub struct Ajena19gf;\n\
impl Ajena19gf {\n    \
pub fn nueva19gf() -> Otra19gf { Otra19gf }\n    \
pub fn paso19gf(self) -> u8 { 99 }\n\
}\n\
pub struct Otra19gf;\n\
impl Otra19gf {\n    \
pub fn paso19gf(self) -> u8 { 5 }\n    \
pub fn termina19gf(&self) -> u8 { 5 }\n\
}\n\
pub struct Doble19gf;\n\
impl Doble19gf {\n    \
pub fn nueva19gf() -> Self { Self }\n    \
pub fn paso19gf(self, n: u8) -> Self { let _ = n; Self }\n    \
pub fn termina19gf(&self) -> u8 { 1 }\n\
}\n";

/// Homónimo de `Troquel19gf` y de `Doble19gf` en otro módulo, más las
/// funciones de valor del punto B.
const OTRO: &str = "pub struct Troquel19gf { n: u8 }\n\
impl Troquel19gf {\n    \
pub fn nueva19gf() -> Self { Self { n: 0 } }\n    \
pub fn paso19gf(mut self, n: u8) -> Self { self.n += n; self }\n    \
pub fn termina19gf(&self) -> u8 { self.n + 100 }\n\
}\n\
pub struct Doble19gf;\n\
impl Doble19gf {\n    \
pub fn nueva19gf() -> Self { Self }\n    \
pub fn paso19gf(self, n: u8) -> Self { let _ = n; Self }\n    \
pub fn termina19gf(&self) -> u8 { 2 }\n\
}\n\
pub fn simple19gf(x: u8) -> u8 { x + 1 }\n\
pub fn gen19gf<T>(x: T) -> T { x }\n\
pub fn registra19gf<F: Fn(u8) -> u8>(f: F) -> u8 { f(1) }\n\
pub struct Caja19gf { pub f: fn(u8) -> u8 }\n";

fn proyecto_raiz(name: &str) -> Dir {
    let d = fixture(name);
    let files: Vec<(&str, &str)> = vec![
        (
            "Cargo.toml",
            "[package]\nname = \"semilla19gf\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        ),
        (
            "src/lib.rs",
            "pub mod peer19gf;\npub mod otro19gf;\npub mod gemela19gf;\npub mod local19gf;\n\
             pub use peer19gf::Troquel19gf;\n",
        ),
        ("src/peer19gf.rs", PEER),
        ("src/otro19gf.rs", OTRO),
        (
            "src/gemela19gf.rs",
            "pub fn gen19gf<T>(x: T) -> T { x }\npub fn simple19gf(x: u8) -> u8 { x + 50 }\n",
        ),
        // Control dentro del mismo crate (`crate::`) y negativo sin ruta
        // que decida entre los dos `Doble19gf`.
        (
            "src/local19gf.rs",
            "use crate::peer19gf::{Gen19gf, Troquel19gf};\n\
             pub fn cadena_local19gf() -> u8 { Troquel19gf::nueva19gf().paso19gf(1).termina19gf() }\n\
             pub fn generica_local19gf() -> u8 { Gen19gf::<u8>::nueva19gf().con19gf(1).termina19gf() }\n\
             pub fn ambigua19gf() -> u8 { Doble19gf::nueva19gf().paso19gf(1).termina19gf() }\n",
        ),
        (
            "examples/e19gf.rs",
            "use semilla19gf::peer19gf::{Ajena19gf, Gen19gf, Troquel19gf};\n\
             use semilla19gf::peer19gf::Troquel19gf as Alias19gf;\n\
             use semilla19gf::Troquel19gf as Re19gf;\n\
             pub fn cadena19gf() -> u8 {\n    \
             Troquel19gf::nueva19gf()\n        \
             .paso19gf(1)\n        \
             .termina19gf()\n\
             }\n\
             pub async fn cadena_await19gf() -> u8 {\n    \
             Troquel19gf::nueva19gf().paso_lento19gf(1).await.paso19gf(1).termina19gf()\n\
             }\n\
             pub fn cadena_try19gf() -> Result<u8, String> {\n    \
             Ok(Troquel19gf::fabrica19gf()?.paso19gf(1).termina19gf())\n\
             }\n\
             pub fn cadena_unwrap19gf() -> u8 {\n    \
             Troquel19gf::fabrica19gf().unwrap().paso19gf(1).termina19gf()\n\
             }\n\
             pub fn cadena_gen19gf() -> u8 { Gen19gf::<u8>::nueva19gf().con19gf(1).termina19gf() }\n\
             pub fn cadena_alias19gf() -> u8 { Alias19gf::nueva19gf().paso19gf(1).termina19gf() }\n\
             pub fn cadena_reexport19gf() -> u8 { Re19gf::nueva19gf().paso19gf(1).termina19gf() }\n\
             pub fn cadena_ajena19gf() -> u8 { Ajena19gf::nueva19gf().paso19gf() }\n\
             pub fn cadena_sin_tipo19gf() -> u8 { Troquel19gf::nueva19gf().termina19gf().paso19gf(1) }\n\
             fn main() {}\n",
        ),
        (
            "examples/valores19gf.rs",
            "use semilla19gf::otro19gf;\nuse semilla19gf::otro19gf::gen19gf;\n\
             pub fn valor_simple19gf() -> u8 { otro19gf::registra19gf(otro19gf::simple19gf) }\n\
             pub fn valor_gen_calificada19gf() -> u8 { otro19gf::registra19gf(otro19gf::gen19gf::<u8>) }\n\
             pub fn valor_gen_pelada19gf() -> u8 { otro19gf::registra19gf(gen19gf::<u8>) }\n\
             pub fn valor_gen_campo19gf() -> u8 {\n    \
             let c = otro19gf::Caja19gf { f: otro19gf::gen19gf::<u8> };\n    \
             (c.f)(1)\n\
             }\n\
             pub fn valor_gen_arreglo19gf() -> u8 {\n    \
             let a = [otro19gf::gen19gf::<u8>, otro19gf::simple19gf];\n    \
             (a[0])(1)\n\
             }\n\
             pub fn valor_gen_let19gf() -> u8 { let f = gen19gf::<u8>; f(1) }\n\
             pub fn sombra_valor19gf() -> u8 {\n    \
             let gen19gf = |x: u8| x + 9;\n    \
             let f = gen19gf::<u8>;\n    \
             f(1)\n\
             }\n\
             fn main() {}\n",
        ),
        (
            "tests/t19gf.rs",
            "use semilla19gf::peer19gf::Troquel19gf;\n\
             pub fn cadena19gf() -> u8 { Troquel19gf::nueva19gf().paso19gf(1).termina19gf() }\n",
        ),
        (
            "src/main.rs",
            "use semilla19gf::peer19gf::Troquel19gf;\n\
             pub fn cadena19gf() -> u8 { Troquel19gf::nueva19gf().paso19gf(1).termina19gf() }\n\
             fn main() {}\n",
        ),
        (
            "src/bin/bin19gf.rs",
            "use semilla19gf::peer19gf::Troquel19gf;\n\
             pub fn cadena19gf() -> u8 { Troquel19gf::nueva19gf().paso19gf(1).termina19gf() }\n\
             fn main() {}\n",
        ),
    ];
    for (p, t) in files {
        write(&d.0, p, t);
    }
    let (code, out, err) = run(&d.0, &["--init"]);
    assert_eq!(code, 0, "--init: {out} {err}");
    d
}

fn proyecto_workspace(name: &str) -> Dir {
    let d = fixture(name);
    let files: Vec<(&str, &str)> = vec![
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"dador19gf\", \"tomador19gf\"]\nresolver = \"2\"\n",
        ),
        (
            "dador19gf/Cargo.toml",
            "[package]\nname = \"dador19gf\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        ),
        (
            "dador19gf/src/lib.rs",
            "pub mod peer19gf;\npub use peer19gf::Troquel19gf;\n",
        ),
        ("dador19gf/src/peer19gf.rs", PEER),
        (
            "tomador19gf/Cargo.toml",
            "[package]\nname = \"tomador19gf\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\ndador19gf = { path = \"../dador19gf\" }\n",
        ),
        (
            "tomador19gf/src/lib.rs",
            "pub mod uso19gf;\n",
        ),
        (
            "tomador19gf/src/uso19gf.rs",
            "use dador19gf::peer19gf::Troquel19gf;\n\
             pub fn cadena19gf() -> u8 { Troquel19gf::nueva19gf().paso19gf(1).termina19gf() }\n\
             pub fn reexport19gf() -> u8 { dador19gf::Troquel19gf::nueva19gf().paso19gf(1).termina19gf() }\n",
        ),
    ];
    for (p, t) in files {
        write(&d.0, p, t);
    }
    let (code, out, err) = run(&d.0, &["--init"]);
    assert_eq!(code, 0, "--init: {out} {err}");
    d
}

/// La llamada `nombre` del `--calls` de `spec`.
fn llamada(dir: &Path, spec: &str, nombre: &str) -> Value {
    let v = json(dir, &["--calls", spec]);
    v["calls"]
        .as_array()
        .expect("calls")
        .iter()
        .find(|c| c["name"] == nombre)
        .unwrap_or_else(|| panic!("sin llamada {nombre} en {spec}: {v}"))
        .clone()
}

/// Firme, un solo destino, bajo `destino` (archivo del símbolo).
fn firme(dir: &Path, spec: &str, nombre: &str, destino: &str) {
    let c = llamada(dir, spec, nombre);
    assert_eq!(c["strong"], true, "{spec} {nombre}: {c}");
    assert_eq!(c["target_count"], 1, "{spec} {nombre}: {c}");
    let target = c["targets"][0].as_str().expect("target");
    assert!(
        target.starts_with(destino),
        "{spec} {nombre} -> {target}, se esperaba bajo {destino}"
    );
}

fn dudoso(dir: &Path, spec: &str, nombre: &str) {
    let c = llamada(dir, spec, nombre);
    assert_eq!(c["strong"], false, "{spec} {nombre}: {c}");
}

/// Tres eslabones firmes de una cadena `Troquel::nueva().paso().termina()`.
fn cadena_firme(dir: &Path, spec: &str) {
    firme(dir, spec, "nueva19gf", "src/peer19gf.rs:");
    firme(dir, spec, "paso19gf", "src/peer19gf.rs:");
    firme(dir, spec, "termina19gf", "src/peer19gf.rs:");
}

/// Quiénes usan `target` según `--orient`, como `(file, symbol)`.
fn usos(dir: &Path, target: &str) -> Vec<(String, String)> {
    let v = json(dir, &["--orient", target, "--no-twins"]);
    let mut out = Vec::new();
    for st in v["symbol_targets"].as_array().expect("symbol_targets") {
        for u in st["uses"].as_array().expect("uses") {
            out.push((
                u["file"].as_str().unwrap().to_owned(),
                u["symbol"].as_str().unwrap().to_owned(),
            ));
        }
    }
    out
}

#[test]
fn cadena_desde_examples_tests_y_bins_queda_firme() {
    let p = proyecto_raiz("cadena-raiz19gf");
    // Control dentro del mismo crate (`crate::`): ya era firme.
    cadena_firme(&p.0, "src/local19gf.rs:cadena_local19gf");
    // La lib vista desde examples/, tests/, src/main.rs y otro binario.
    cadena_firme(&p.0, "examples/e19gf.rs:cadena19gf");
    cadena_firme(&p.0, "tests/t19gf.rs:cadena19gf");
    cadena_firme(&p.0, "src/main.rs:cadena19gf");
    cadena_firme(&p.0, "src/bin/bin19gf.rs:cadena19gf");
}

#[test]
fn cadena_con_await_try_y_unwrap_en_medio() {
    let p = proyecto_raiz("cadena-medios19gf");
    let e = "examples/e19gf.rs";
    firme(&p.0, &format!("{e}:cadena_await19gf"), "paso_lento19gf", "src/peer19gf.rs:");
    firme(&p.0, &format!("{e}:cadena_await19gf"), "paso19gf", "src/peer19gf.rs:");
    firme(&p.0, &format!("{e}:cadena_await19gf"), "termina19gf", "src/peer19gf.rs:");
    firme(&p.0, &format!("{e}:cadena_try19gf"), "fabrica19gf", "src/peer19gf.rs:");
    firme(&p.0, &format!("{e}:cadena_try19gf"), "paso19gf", "src/peer19gf.rs:");
    firme(&p.0, &format!("{e}:cadena_try19gf"), "termina19gf", "src/peer19gf.rs:");
    firme(&p.0, &format!("{e}:cadena_unwrap19gf"), "fabrica19gf", "src/peer19gf.rs:");
    firme(&p.0, &format!("{e}:cadena_unwrap19gf"), "paso19gf", "src/peer19gf.rs:");
    firme(&p.0, &format!("{e}:cadena_unwrap19gf"), "termina19gf", "src/peer19gf.rs:");
}

#[test]
fn cadena_generica_alias_reexporte_y_otro_crate() {
    let p = proyecto_raiz("cadena-formas19gf");
    let e = "examples/e19gf.rs";
    // Turbofish en el tipo: `Gen19gf::<u8>::nueva19gf()`.
    firme(&p.0, "src/local19gf.rs:generica_local19gf", "nueva19gf", "src/peer19gf.rs:");
    firme(&p.0, &format!("{e}:cadena_gen19gf"), "nueva19gf", "src/peer19gf.rs:");
    firme(&p.0, &format!("{e}:cadena_gen19gf"), "con19gf", "src/peer19gf.rs:");
    firme(&p.0, &format!("{e}:cadena_gen19gf"), "termina19gf", "src/peer19gf.rs:");
    // `use … as …`, y el tipo reexportado por la raíz de la lib.
    cadena_firme(&p.0, &format!("{e}:cadena_alias19gf"));
    cadena_firme(&p.0, &format!("{e}:cadena_reexport19gf"));
    // Otro crate del workspace, y su reexporte.
    let w = proyecto_workspace("cadena-ws19gf");
    firme(&w.0, "tomador19gf/src/uso19gf.rs:cadena19gf", "nueva19gf", "dador19gf/src/peer19gf.rs:");
    firme(&w.0, "tomador19gf/src/uso19gf.rs:cadena19gf", "paso19gf", "dador19gf/src/peer19gf.rs:");
    firme(&w.0, "tomador19gf/src/uso19gf.rs:cadena19gf", "termina19gf", "dador19gf/src/peer19gf.rs:");
    firme(&w.0, "tomador19gf/src/uso19gf.rs:reexport19gf", "paso19gf", "dador19gf/src/peer19gf.rs:");
    firme(&w.0, "tomador19gf/src/uso19gf.rs:reexport19gf", "termina19gf", "dador19gf/src/peer19gf.rs:");
}

#[test]
fn cadena_sigue_la_firma_y_no_afirma_en_dudas() {
    let p = proyecto_raiz("cadena-neg19gf");
    // El constructor devuelve `Otra19gf`: el eslabón es de `Otra19gf`,
    // no del dueño escrito (`Ajena19gf` también tiene `paso19gf`).
    firme(&p.0, "examples/e19gf.rs:cadena_ajena19gf", "nueva19gf", "src/peer19gf.rs:");
    firme(&p.0, "examples/e19gf.rs:cadena_ajena19gf", "paso19gf", "src/peer19gf.rs:");
    let c = llamada(&p.0, "examples/e19gf.rs:cadena_ajena19gf", "paso19gf");
    let target = c["targets"][0].as_str().expect("target");
    // La línea de `Otra19gf::paso19gf` en el módulo (la tercera firma
    // `paso19gf` de PEER, tras la de Troquel y la de Ajena).
    let linea_otra = PEER
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains("pub fn paso19gf"))
        .nth(2)
        .map(|(i, _)| i + 1)
        .expect("paso de Otra19gf en PEER");
    assert!(
        target.ends_with(&format!(":{linea_otra}:paso19gf")),
        "paso de Otra19gf (línea {linea_otra}): {target}"
    );
    // Sin tipo de retorno que sostenga el eslabón (`termina` devuelve `u8`).
    dudoso(&p.0, "examples/e19gf.rs:cadena_sin_tipo19gf", "paso19gf");
    // Dos homónimos sin ruta que decida (`Doble19gf` pelado, dos módulos).
    dudoso(&p.0, "src/local19gf.rs:ambigua19gf", "paso19gf");
    dudoso(&p.0, "src/local19gf.rs:ambigua19gf", "termina19gf");
}

#[test]
fn valor_turbofish_cuenta_como_uso() {
    let p = proyecto_raiz("valor19gf");
    let gen = usos(&p.0, "src/otro19gf.rs::gen19gf");
    for simbolo in [
        "valor_gen_calificada19gf",
        "valor_gen_pelada19gf",
        "valor_gen_campo19gf",
        "valor_gen_arreglo19gf",
        "valor_gen_let19gf",
    ] {
        assert!(
            gen.iter().any(|(f, s)| f == "examples/valores19gf.rs" && s == simbolo),
            "gen19gf sin uso desde {simbolo}: {gen:?}"
        );
    }
    let simple = usos(&p.0, "src/otro19gf.rs::simple19gf");
    assert!(
        simple.iter().any(|(f, s)| f == "examples/valores19gf.rs" && s == "valor_simple19gf"),
        "simple19gf (control): {simple:?}"
    );
    assert!(
        simple.iter().any(|(f, s)| f == "examples/valores19gf.rs" && s == "valor_gen_arreglo19gf"),
        "simple19gf en el arreglo: {simple:?}"
    );
}

#[test]
fn valor_turbofish_no_cuenta_con_sombra_ni_homonimo() {
    let p = proyecto_raiz("valor-neg19gf");
    let gen = usos(&p.0, "src/otro19gf.rs::gen19gf");
    assert!(
        !gen.iter().any(|(_, s)| s == "sombra_valor19gf"),
        "el local homónimo no es la función: {gen:?}"
    );
    // La homónima de `gemela19gf` no recibe el uso de la ruta de `otro19gf`.
    let gemela = usos(&p.0, "src/gemela19gf.rs::gen19gf");
    assert!(gemela.is_empty(), "gemela19gf::gen19gf sin usos: {gemela:?}");
}
