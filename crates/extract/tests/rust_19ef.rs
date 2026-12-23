//! T-RUST-19EF: en Rust, el nombre que liga una clausura no es un uso del
//! símbolo homónimo, ni su lectura dentro de ella. Fuera de la clausura el
//! nombre sigue contando; las rutas (`x::m`, `Tipo::x`) y el método de
//! `y.x()` también. Un `let` dentro de la clausura liga desde su fin
//! hasta el fin de su bloque.
//!
//! Nombres sintéticos; nada compila un crate real.

use mcview_extract::extract_rust;
use mcview_facts::FileFacts;

fn facts(src: &str) -> FileFacts {
    extract_rust(src).expect("the fixture parses")
}

fn sitios<'a>(f: &'a FileFacts, nombre: &str) -> Vec<&'a mcview_facts::RefSite> {
    f.ref_sites.iter().filter(|r| r.name == nombre).collect()
}

#[test]
fn el_parametro_de_la_clausura_y_su_lectura_no_son_usos() {
    let src = r#"
pub struct A;
impl A { pub fn name(&self) {} }
pub fn legit(added: &[String], w: &[&str]) -> bool {
    added.iter().any(|name| w.contains(&name.as_str()))
}
"#;
    let f = facts(src);
    assert_eq!(
        sitios(&f, "name").len(),
        0,
        "ni la ligadura |name| ni su lectura cuentan: {:?}",
        f.ref_sites
    );
}

#[test]
fn el_parametro_tipado_tambien_liga() {
    let src = r#"
pub fn name() -> u32 { 0 }
pub fn usa(v: &[String]) -> usize {
    v.iter().map(|name: &String| name.len()).sum()
}
"#;
    let f = facts(src);
    assert_eq!(sitios(&f, "name").len(), 0, "{:?}", f.ref_sites);
}

#[test]
fn patrones_de_tupla_y_de_struct_ligan_sus_nombres() {
    let src = r#"
pub fn alfa() -> u32 { 0 }
pub fn beta() -> u32 { 0 }
pub fn equis() -> u32 { 0 }
pub struct Punto { pub equis: u32 }
pub fn usa(pares: &[(u32, u32)], puntos: &[Punto]) -> u32 {
    let a: u32 = pares.iter().map(|(alfa, beta)| alfa + beta).sum();
    let b: u32 = puntos.iter().map(|Punto { equis, .. }| equis).sum();
    a + b
}
"#;
    let f = facts(src);
    for n in ["alfa", "beta", "equis"] {
        assert_eq!(
            sitios(&f, n).len(),
            0,
            "{n} ligado por la clausura no cuenta: {:?}",
            f.ref_sites
        );
    }
}

#[test]
fn fuera_de_la_clausura_el_nombre_sigue_contando() {
    let src = r#"
pub fn x() -> u32 { 0 }
pub fn otra(v: u32) -> u32 { v }
pub fn ayuda(v: u32) -> u32 { v }
pub fn usa(v: &[u32]) -> u32 {
    v.iter().for_each(|x| { otra(*x); });
    ayuda(x())
}
"#;
    let f = facts(src);
    assert_eq!(
        sitios(&f, "x").len(),
        1,
        "solo cuenta el uso de fuera: {:?}",
        f.ref_sites
    );
}

#[test]
fn receptor_campo_y_argumento_del_parametro_no_emiten() {
    let src = r#"
pub fn x() -> u32 { 0 }
pub fn otra(v: u32) -> u32 { v }
pub struct Punto { pub campo: u32 }
impl Punto { pub fn m(&self) -> u32 { 0 } }
pub fn usa(v: &[Punto], uno: Punto) -> u32 {
    let mut total = 0;
    v.iter().for_each(|x| {
        total += otra(x.campo);
        total += x.m();
        total += otra(uno.campo);
    });
    total += uno.m();
    total
}
"#;
    let f = facts(src);
    assert_eq!(
        sitios(&f, "x").len(),
        0,
        "x.campo, x.m() como receptor y f(x) son la variable: {:?}",
        f.ref_sites
    );
    assert_eq!(sitios(&f, "m").len(), 2, "el método sigue: {:?}", f.ref_sites);
}

#[test]
fn la_clausura_anidada_hereda_la_ligadura_de_afuera() {
    let src = r#"
pub fn x() -> u32 { 0 }
pub fn usa(v: &[u32], w: &[u32]) -> u32 {
    let mut total = 0;
    v.iter().for_each(|x| {
        w.iter().for_each(|_y| { total += *x; });
    });
    total
}
"#;
    let f = facts(src);
    assert_eq!(sitios(&f, "x").len(), 0, "{:?}", f.ref_sites);
}

#[test]
fn las_rutas_y_el_metodo_siguen_contando_aunque_ligue() {
    let src = r#"
pub fn x() {}
pub mod modulo {
    pub fn m() {}
    pub fn x() {}
}
pub struct Tipo;
impl Tipo {
    pub fn x() {}
    pub fn m() {}
}
pub fn otra() {}
pub fn usa(v: &[u32], y: Tipo) -> u32 {
    let mut total = 0;
    v.iter().for_each(|x| {
        otra();
        modulo::m();
        Tipo::x();
        let _ = y.x();
        total += 1;
    });
    total
}
"#;
    let f = facts(src);
    assert!(
        !sitios(&f, "m").is_empty(),
        "la ruta x::m() y la ruta Tipo::m siguen: {:?}",
        f.ref_sites
    );
    assert!(
        sitios(&f, "x").iter().any(|r| !r.path.is_empty() || !r.lexico),
        "Tipo::x y y.x() siguen contando aunque |x| ligue: {:?}",
        f.ref_sites
    );
    // El llamamiento pelado a la variable ligada no cuenta como `x` pelado.
    assert!(
        sitios(&f, "x").iter().all(|r| !r.lexico || !r.path.is_empty()),
        "ningún sitio pelado de x dentro de la clausura: {:?}",
        f.ref_sites
    );
}

#[test]
fn el_metodo_de_otro_receptor_sigue_con_parametro_homonimo() {
    let src = r#"
pub struct A;
impl A { pub fn name(&self) {} }
pub fn usa(v: &[String], y: A) {
    v.iter().for_each(|name| { y.name(); let _ = name.len(); });
}
"#;
    let f = facts(src);
    let todos = sitios(&f, "name");
    let metodos: Vec<_> = todos.iter().filter(|r| !r.lexico).collect();
    assert_eq!(metodos.len(), 1, "y.name() sigue: {:?}", f.ref_sites);
    assert_eq!(
        sitios(&f, "name").len(),
        1,
        "solo el método, ni ligadura ni lectura: {:?}",
        f.ref_sites
    );
}

#[test]
fn llamar_a_la_variable_ligada_no_cuenta() {
    let src = r#"
pub fn x() {}
pub fn usa(v: &[fn()]) {
    v.iter().for_each(|x| x());
}
pub fn fuera() { x(); }
"#;
    let f = facts(src);
    assert_eq!(
        sitios(&f, "x").len(),
        1,
        "dentro llama a la variable; fuera sigue la fn: {:?}",
        f.ref_sites
    );
}

#[test]
fn un_let_dentro_de_la_clausura_liga_hasta_el_fin_de_su_bloque() {
    let src = r#"
pub fn x() -> u32 { 0 }
pub fn otra(v: u32) -> u32 { v }
pub fn usa(v: &[u32]) -> u32 {
    let mut total = 0;
    v.iter().for_each(|y| {
        total += otra(x());
        let x = *y;
        total += otra(x);
        {
            let x = 0;
            total += otra(x);
        }
        total += otra(x);
    });
    total += otra(x());
    total
}
"#;
    let f = facts(src);
    assert_eq!(
        sitios(&f, "x").len(),
        2,
        "cuentan el uso anterior al let en la clausura y el de fuera; no los posteriores en el bloque: {:?}",
        f.ref_sites
    );
}

#[test]
fn el_let_de_un_bloque_interior_no_tapa_fuera_de_el() {
    let src = r#"
pub fn x() -> u32 { 0 }
pub fn otra(v: u32) -> u32 { v }
pub fn usa(v: &[u32]) -> u32 {
    let mut total = 0;
    v.iter().for_each(|y| {
        {
            let x = *y;
            total += otra(x);
        }
        total += otra(x());
    });
    total
}
"#;
    let f = facts(src);
    assert_eq!(
        sitios(&f, "x").len(),
        1,
        "solo el uso tras cerrar el bloque interior: {:?}",
        f.ref_sites
    );
}
