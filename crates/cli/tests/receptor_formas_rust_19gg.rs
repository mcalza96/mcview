//! T-RUST-19GG: el tipo del receptor en cuatro formas que se pierden:
//! `Option`/`Result` con vista y patrón, campo de un campo, `match`/`if`
//! como valor y tupla desarmada desde una firma
//! `-> (A, B)`. Nombres inventados, helpers de `common/`.

mod common;
use common::*;
use serde_json::Value;
use std::path::Path;

const LIB: &str = "pub mod submod19gg;\n\
pub struct Uno19gg { pub beta: submod19gg::Beta19gg, pub media: submod19gg::Media19gg }\n\
impl Uno19gg {\n    \
pub fn comun19gg(&self) {}\n    \
pub fn nuevo19gg() -> Uno19gg { Uno19gg { beta: submod19gg::Beta19gg { hoja: Uno19gg::nuevo19gg() }, media: submod19gg::Media19gg { b: Uno19gg::nuevo19gg() } } }\n    \
pub fn desde19gg(_n: i32) -> Uno19gg { Uno19gg::nuevo19gg() }\n\
}\n\
pub struct Dos19gg;\n\
impl Dos19gg {\n    \
pub fn comun19gg(&self) {}\n    \
pub fn nuevo19gg() -> Dos19gg { Dos19gg }\n    \
pub fn desde19gg(_n: i32) -> Dos19gg { Dos19gg }\n\
}\n\
pub struct Media19gg { pub b: Uno19gg }\n\
pub struct Gen19gg<T> { pub v: T }\n\
pub trait Rasgo19gg { fn comun19gg(&self); }\n\
pub struct Dueno19gg {\n    \
pub campo: Option<Uno19gg>,\n    \
pub arco: Option<std::sync::Arc<Uno19gg>>,\n    \
pub res: Result<Uno19gg, String>,\n    \
pub a: Media19gg,\n    \
pub directo: Uno19gg,\n    \
pub gen: Gen19gg<Media19gg>,\n\
}\n\
impl Dueno19gg {\n    \
pub fn devuelve_par(&self) -> (Uno19gg, Dos19gg) { par19gg() }\n    \
pub fn f1_asref(&self) { if let Some(r) = self.campo.as_ref() { r.comun19gg(); } }\n    \
pub fn f1_asmut(&mut self) { if let Some(r) = self.campo.as_mut() { r.comun19gg(); } }\n    \
pub fn f1_asderef(&self) { if let Some(r) = self.arco.as_deref() { r.comun19gg(); } }\n    \
pub fn f1_while(&self) { while let Some(r) = self.campo.as_ref() { r.comun19gg(); break; } }\n    \
pub fn f1_match_some(&self) { match self.campo.as_ref() { Some(r) => r.comun19gg(), None => {} } }\n    \
pub fn f1_match_ref(&self) { match &self.campo { Some(r) => r.comun19gg(), None => {} } }\n    \
pub fn f1_match_ok(&self) { match &self.res { Ok(r) => r.comun19gg(), Err(_) => {} } }\n    \
pub fn f1_ref_campo(&self) { if let Some(r) = &self.campo { r.comun19gg(); } }\n    \
pub fn f1_ref_directo(&self) { let r = &self.directo; r.comun19gg(); }\n    \
pub fn f1_sombra(&self) { if let Some(r) = self.campo.as_ref() { let r = Dos19gg::nuevo19gg(); r.comun19gg(); } }\n    \
pub fn f2_self(&self) { self.a.b.comun19gg(); }\n    \
pub fn f2_beta(&self) { self.directo.beta.hoja.comun19gg(); }\n    \
pub fn f2_gen(&self) { self.gen.v.b.comun19gg(); }\n\
}\n\
pub fn f1_letelse(d: &Dueno19gg) { let Some(r) = d.campo.as_ref() else { return }; r.comun19gg(); }\n\
pub fn f1_param_opt(x: Option<Uno19gg>) { if let Some(r) = x.as_ref() { r.comun19gg(); } }\n\
pub fn f1_gen19gg<T>(x: Option<T>) { if let Some(r) = x.as_ref() { r.comun19gg(); } }\n\
pub fn f2_param(x: Media19gg) { x.b.comun19gg(); }\n\
pub enum K19gg { A, B, C }\n\
pub fn f3_match(k: K19gg) { let c = match k { K19gg::A => Uno19gg::nuevo19gg(), K19gg::B => Uno19gg::desde19gg(1) }; c.comun19gg(); }\n\
pub fn f3_match_div(k: K19gg) { let c = match k { K19gg::A => return, K19gg::B => Uno19gg::desde19gg(2), K19gg::C => panic!(\"x\") }; c.comun19gg(); }\n\
pub fn f3_match_try(k: K19gg) -> Result<(), String> { let c = match k { K19gg::A => res_uno19gg()?, _ => Uno19gg::nuevo19gg() }; c.comun19gg(); Ok(()) }\n\
pub fn f3_match_mudo(k: K19gg) { let c = match k { K19gg::A => hecho19gg!(), _ => Uno19gg::nuevo19gg() }; c.comun19gg(); }\n\
pub fn f3_match_duenos(k: K19gg) { let c = match k { K19gg::A => Fabrica19gg::arma(), _ => Uno19gg::nuevo19gg() }; c.comun19gg(); }\n\
pub struct Fabrica19gg;\n\
impl Fabrica19gg { pub fn arma() -> Uno19gg { Uno19gg::nuevo19gg() } }\n\
pub fn f3_iflet(d: Dueno19gg) { let c = if let Some(r) = d.campo { r } else { return }; c.comun19gg(); }\n\
pub fn f3_bloque_tapa(r: Dos19gg, k: bool) { let c = if k { let r = hecho19gg!(); r } else { hecho19gg!() }; c.comun19gg(); }\n\
pub fn f3_if(k: bool) { let c = if k { Uno19gg::nuevo19gg() } else { Uno19gg::desde19gg(1) }; c.comun19gg(); }\n\
pub fn f3_if_bloques(k: bool) { let c = if k { let y = 1; Uno19gg::desde19gg(y) } else { Uno19gg::nuevo19gg() }; c.comun19gg(); }\n\
pub fn res_uno19gg() -> Result<Uno19gg, String> { Ok(Uno19gg::nuevo19gg()) }\n\
pub fn par19gg() -> (Uno19gg, Dos19gg) { (Uno19gg::nuevo19gg(), Dos19gg::nuevo19gg()) }\n\
pub fn par_res19gg() -> Result<(Uno19gg, Dos19gg), String> { Ok(par19gg()) }\n\
pub async fn apar19gg() -> (Uno19gg, Dos19gg) { par19gg() }\n\
pub fn gen_par19gg<T>(x: T) -> (T, Dos19gg) { (x, Dos19gg::nuevo19gg()) }\n\
pub fn f4_fn() { let (a, _b) = par19gg(); a.comun19gg(); }\n\
pub fn f4_fn_seg() { let (_a, b) = par19gg(); b.comun19gg(); }\n\
pub fn f4_lit() { let (a, _b) = (Uno19gg::nuevo19gg(), Dos19gg::nuevo19gg()); a.comun19gg(); }\n\
pub fn f4_try() -> Result<(), String> { let (a, _b) = par_res19gg()?; a.comun19gg(); Ok(()) }\n\
pub async fn f4_await() { let (a, _b) = apar19gg().await; a.comun19gg(); }\n\
pub fn f4_metodo(d: &Dueno19gg) { let (a, _b) = d.devuelve_par(); a.comun19gg(); }\n\
pub fn f4_sombra() { let (a, _b) = par19gg(); let a = Dos19gg::nuevo19gg(); a.comun19gg(); }\n\
pub fn f4_gen() { let (a, _b) = gen_par19gg(Uno19gg::nuevo19gg()); a.comun19gg(); }\n\
pub fn par_num19gg() -> (u32, Uno19gg) { (1, Uno19gg::nuevo19gg()) }\n\
pub fn trio19gg() -> (Uno19gg, Uno19gg, Dos19gg) { (Uno19gg::nuevo19gg(), Uno19gg::nuevo19gg(), Dos19gg) }\n\
pub fn f4_primitivo() { let (_n, b) = par_num19gg(); b.comun19gg(); }\n\
pub fn f4_guion() { let (_, b) = par19gg(); b.comun19gg(); }\n\
pub fn f4_guion_lit() { let (_, b) = (Uno19gg::nuevo19gg(), Dos19gg::nuevo19gg()); b.comun19gg(); }\n\
pub struct Pareja19gg(pub Uno19gg, pub Dos19gg);\n\
pub fn f4_guion_struct(p: Pareja19gg) { let Pareja19gg(_, b) = p; b.comun19gg(); }\n\
pub fn f4_guion_mapa(m: std::collections::HashMap<u8, Dos19gg>) { for (_, v) in m { v.comun19gg(); } }\n\
pub fn f4_guion_mapa_tupla(m: std::collections::HashMap<u8, Pareja19gg>) { for (_, v) in m { v.comun19gg(); } }\n\
pub fn f4_resto() { let (.., z) = trio19gg(); z.comun19gg(); }\n\
pub fn f4_clausura() { let f = || par19gg(); let (a, _b) = f(); a.comun19gg(); }\n";

const SUB: &str = "pub struct Beta19gg { pub hoja: crate::Uno19gg }\n\
pub struct Media19gg { pub b: crate::Uno19gg }\n\
pub fn f2_sub(x: Media19gg) { x.b.comun19gg(); }\n\
pub fn f2_sub_beta(x: Media19gg) { x.b.beta.hoja.comun19gg(); }\n";

fn proyecto(name: &str) -> Dir {
    let d = fixture(name);
    write(&d.0, "Cargo.toml", "[package]\nname = \"semilla19gg\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
    write(&d.0, "src/lib.rs", LIB);
    write(&d.0, "src/submod19gg.rs", SUB);
    let (code, out, err) = run(&d.0, &["--init"]);
    assert_eq!(code, 0, "--init: {out} {err}");
    d
}

fn proyecto_ws(name: &str) -> Dir {
    let d = fixture(name);
    write(&d.0, "Cargo.toml", "[workspace]\nmembers = [\"dador19gg\", \"tomador19gg\"]\nresolver = \"2\"\n");
    write(&d.0, "dador19gg/Cargo.toml", "[package]\nname = \"dador19gg\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
    write(
        &d.0,
        "dador19gg/src/lib.rs",
        "pub struct Uno19gg { pub b: Media19gg }\n\
         pub struct Media19gg { pub hoja: Uno19gg }\n\
         impl Uno19gg { pub fn comun19gg(&self) {} pub fn nuevo19gg() -> Uno19gg { Uno19gg { b: Media19gg { hoja: Uno19gg } } } }\n\
         pub struct Dos19gg;\n\
         impl Dos19gg { pub fn comun19gg(&self) {} }\n\
         pub fn par19gg() -> (Uno19gg, Dos19gg) { (Uno19gg::nuevo19gg(), Dos19gg) }\n",
    );
    write(&d.0, "tomador19gg/Cargo.toml", "[package]\nname = \"tomador19gg\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ndador19gg = { path = \"../dador19gg\" }\n");
    write(&d.0, "tomador/src/lib.rs", "");
    write(
        &d.0,
        "tomador19gg/src/lib.rs",
        "pub struct Uno19gg;\n\
         impl Uno19gg { pub fn comun19gg(&self) {} }\n\
         pub fn w_campo(d: &dador19gg::Uno19gg) { d.b.hoja.comun19gg(); }\n\
         pub fn w_tupla() { let (a, _b) = dador19gg::par19gg(); a.comun19gg(); }\n",
    );
    let (code, out, err) = run(&d.0, &["--init"]);
    assert_eq!(code, 0, "--init: {out} {err}");
    d
}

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

/// Línea (1-based) de la aparición `n`-ésima de `aguja` en `texto`.
fn linea_de(texto: &str, aguja: &str, n: usize) -> usize {
    texto
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains(aguja))
        .nth(n)
        .map(|(i, _)| i + 1)
        .expect("aguja presente")
}

fn firme_a(dir: &Path, spec: &str, destino: &str) {
    let c = llamada(dir, spec, "comun19gg");
    assert_eq!(c["strong"], true, "{spec}: {c}");
    assert_eq!(c["target_count"], 1, "{spec}: {c}");
    let target = c["targets"][0].as_str().expect("target");
    assert!(target.starts_with(destino), "{spec} -> {target}, se esperaba {destino}");
}

fn firme_uno_lib(dir: &Path, spec: &str) {
    let linea = linea_de(LIB, "pub fn comun19gg", 0);
    firme_a(dir, spec, &format!("src/lib.rs:{linea}:"));
}

fn firme_dos_lib(dir: &Path, spec: &str) {
    let linea = linea_de(LIB, "pub fn comun19gg", 1);
    firme_a(dir, spec, &format!("src/lib.rs:{linea}:"));
}

fn dudoso(dir: &Path, spec: &str) {
    let c = llamada(dir, spec, "comun19gg");
    assert_eq!(c["strong"], false, "{spec}: {c}");
}

#[test]
fn forma1_opcion_result_vista_y_patron() {
    let p = proyecto("forma1-19gg");
    for s in [
        "f1_asref", "f1_asmut", "f1_asderef", "f1_while", "f1_match_some",
        "f1_match_ref", "f1_match_ok", "f1_ref_campo", "f1_ref_directo",
        "f1_letelse", "f1_param_opt",
    ] {
        firme_uno_lib(&p.0, &format!("src/lib.rs:{s}"));
    }
    // Tapada por otra variable: manda la de Dos, no la del patrón.
    firme_dos_lib(&p.0, "src/lib.rs:f1_sombra");
    // Genérico sin cota: no se afirma.
    dudoso(&p.0, "src/lib.rs:f1_gen19gg");
}

#[test]
fn forma2_campo_de_campo() {
    let p = proyecto("forma2-19gg");
    firme_uno_lib(&p.0, "src/lib.rs:f2_self");
    firme_uno_lib(&p.0, "src/lib.rs:f2_beta");
    firme_uno_lib(&p.0, "src/lib.rs:f2_param");
    firme_uno_lib(&p.0, "src/submod19gg.rs:f2_sub");
    firme_uno_lib(&p.0, "src/submod19gg.rs:f2_sub_beta");
    // Campo a través de un genérico sin cota: no se afirma.
    dudoso(&p.0, "src/lib.rs:f2_gen");
}

#[test]
fn forma3_match_if_como_valor() {
    let p = proyecto("forma3-19gg");
    firme_uno_lib(&p.0, "src/lib.rs:f3_match");
    firme_uno_lib(&p.0, "src/lib.rs:f3_if");
    firme_uno_lib(&p.0, "src/lib.rs:f3_if_bloques");
    // Un brazo divergente (return/panic) y otro con `?` no cuentan.
    firme_uno_lib(&p.0, "src/lib.rs:f3_match_div");
    firme_uno_lib(&p.0, "src/lib.rs:f3_match_try");
    // En código que compila todas las ramas valen lo mismo: basta una.
    firme_uno_lib(&p.0, "src/lib.rs:f3_match_mudo");
    firme_uno_lib(&p.0, "src/lib.rs:f3_match_duenos");
    firme_uno_lib(&p.0, "src/lib.rs:f3_iflet");
    // El bloque vuelve a ligar `r`: no es el de fuera.
    dudoso(&p.0, "src/lib.rs:f3_bloque_tapa");
}

#[test]
fn forma4_tupla_desarmada() {
    let p = proyecto("forma4-19gg");
    firme_uno_lib(&p.0, "src/lib.rs:f4_fn");
    firme_dos_lib(&p.0, "src/lib.rs:f4_fn_seg");
    firme_uno_lib(&p.0, "src/lib.rs:f4_lit");
    firme_uno_lib(&p.0, "src/lib.rs:f4_try");
    firme_uno_lib(&p.0, "src/lib.rs:f4_await");
    firme_uno_lib(&p.0, "src/lib.rs:f4_metodo");
    // Tapada tras desarmar: manda la asignación posterior.
    firme_dos_lib(&p.0, "src/lib.rs:f4_sombra");
    // Un elemento primitivo no anula al otro; tras `..` no se sabe el lugar.
    firme_uno_lib(&p.0, "src/lib.rs:f4_primitivo");
    dudoso(&p.0, "src/lib.rs:f4_resto");
    // `_` ocupa su lugar aunque no ligue nada.
    for s in ["f4_guion", "f4_guion_lit", "f4_guion_struct", "f4_guion_mapa"] {
        firme_dos_lib(&p.0, &format!("src/lib.rs:{s}"));
    }
    // `v` es la pareja, no uno de sus campos.
    dudoso(&p.0, "src/lib.rs:f4_guion_mapa_tupla");
    // Elemento genérico y llamada por clausura sin firma: no se afirma.
    dudoso(&p.0, "src/lib.rs:f4_gen");
    dudoso(&p.0, "src/lib.rs:f4_clausura");
}

#[test]
fn formas_en_otro_crate_con_homonimo() {
    let p = proyecto_ws("formas-ws19gg");
    // El homónimo `Uno19gg` de tomador no se impone: el campo y la tupla
    // vienen escritos desde dador.
    firme_a(&p.0, "tomador19gg/src/lib.rs:w_campo", "dador19gg/src/lib.rs:");
    firme_a(&p.0, "tomador19gg/src/lib.rs:w_tupla", "dador19gg/src/lib.rs:");
}
