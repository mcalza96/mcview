//! T-RUST-19EB (lado extractor): la variable que sale de un patrón de
//! struct o de variante con campos nombrados —y de una variante de tupla
//! de un enum del proyecto— recibe el tipo declarado del campo, igual que
//! un parámetro o un `let` anotado (19CO): el sitio de `x.m()` viaja como
//! `T::m`. Alcance: la variable vale solo en su brazo y se sombrea como
//! cualquier otra. Lo que no se puede afirmar (enum externo, campo
//! genérico, `Some(x)`, campo inexistente) sigue sin ruta.
//!
//! Nombres sintéticos con sufijo `_eb`; nada compila un crate real.

use mcview_extract::{extract_rust, extract_rust_for_path};
use mcview_facts::FileFacts;

fn facts(src: &str) -> FileFacts {
    extract_rust(src).expect("the fixture parses")
}

fn paths_de<'a>(f: &'a FileFacts, metodo: &str) -> Vec<&'a str> {
    f.ref_sites
        .iter()
        .filter(|r| r.name == metodo)
        .map(|r| r.path.as_str())
        .collect()
}

const BASE: &str = r#"
pub struct Attribution;
impl Attribution {
    pub fn snapshot(&self) {}
}
pub struct Otro;
impl Otro {
    pub fn snapshot(&self) {}
}
pub struct Punto { pub attribution: Attribution }
pub enum Verdict {
    Red { attribution: Attribution, tests: Vec<String> },
    Tupla(Attribution, i32),
}
"#;

#[test]
fn match_con_campo_nombrado_y_tupla_tipan_el_receptor() {
    let src = format!(
        "{BASE}
pub fn usa(v: Verdict) {{
    match v {{
        Verdict::Red {{ attribution, .. }} => attribution.snapshot(),
        Verdict::Red {{ attribution: renombre, .. }} => renombre.snapshot(),
        Verdict::Tupla(x, _) => x.snapshot(),
        _ => {{}}
    }}
}}
"
    );
    let f = facts(&src);
    assert_eq!(
        paths_de(&f, "snapshot"),
        vec!["Attribution::snapshot", "Attribution::snapshot", "Attribution::snapshot"],
        "{:?}",
        f.ref_sites
    );
}

#[test]
fn if_let_while_let_let_else_y_let_simple_tambien() {
    let src = format!(
        "{BASE}
pub fn por_if(v: Verdict) {{
    if let Verdict::Red {{ attribution: a, .. }} = v {{ a.snapshot(); }}
}}
pub fn por_while(p: Punto) -> bool {{
    while let Punto {{ attribution: a, .. }} = p {{ a.snapshot(); break; }}
    false
}}
pub fn por_let_else(v: Verdict) {{
    let Verdict::Tupla(z, _) = v else {{ return; }};
    z.snapshot();
}}
pub fn por_let(p: Punto) {{
    let Punto {{ attribution, .. }} = p;
    attribution.snapshot();
}}
"
    );
    let f = facts(&src);
    assert_eq!(
        paths_de(&f, "snapshot"),
        vec!["Attribution::snapshot"; 4],
        "{:?}",
        f.ref_sites
    );
}

#[test]
fn some_x_no_tipa_y_el_campo_generico_tampoco() {
    let src = r#"
pub struct Attribution;
impl Attribution { pub fn snapshot(&self) {} }
pub enum Caja<T> { Con { valor: T }, Tupla(T) }
pub fn por_some(opt: Option<Attribution>) {
    match opt { Some(x) => x.snapshot(), None => {} }
}
pub fn por_generico(c: Caja<Attribution>) {
    match c {
        Caja::Con { valor } => valor.snapshot(),
        Caja::Tupla(y) => y.snapshot(),
    }
}
"#;
    let f = facts(src);
    assert_eq!(
        paths_de(&f, "snapshot"),
        vec!["", "", ""],
        "Some es externo y T es genérico: sin ruta {:?}",
        f.ref_sites
    );
}

#[test]
fn enum_externo_y_campo_inexistente_no_tipan() {
    let src = format!(
        "{BASE}
pub fn por_externo(opt: Option<Attribution>) {{
    if let Option::Some(x) = opt {{ x.snapshot(); }}
}}
pub fn por_fantasma(v: Verdict) {{
    match v {{ Verdict::Red {{ fantasma: x, .. }} => x.snapshot(), _ => {{}} }}
}}
"
    );
    let f = facts(&src);
    assert_eq!(paths_de(&f, "snapshot"), vec!["", ""], "{:?}", f.ref_sites);
    assert!(
        f.pattern_receivers.is_empty(),
        "sin `use` ni definición no hay receptor diferido: {:?}",
        f.pattern_receivers
    );
}

#[test]
fn el_sombreado_dentro_del_brazo_gana_el_let_interior() {
    let src = format!(
        "{BASE}
pub fn usa(v: Verdict) {{
    match v {{
        Verdict::Red {{ attribution, .. }} => {{
            let attribution: Otro = Otro;
            attribution.snapshot();
        }}
        _ => {{}}
    }}
}}
"
    );
    let f = facts(&src);
    assert_eq!(paths_de(&f, "snapshot"), vec!["Otro::snapshot"], "{:?}", f.ref_sites);
}

#[test]
fn fuera_del_brazo_manda_el_parametro_y_dentro_el_patron() {
    let src = format!(
        "{BASE}
pub fn usa(attribution: Otro, v: Verdict) {{
    match v {{
        Verdict::Red {{ attribution, .. }} => attribution.snapshot(),
        _ => {{}}
    }}
    attribution.snapshot();
}}
"
    );
    let f = facts(&src);
    assert_eq!(
        paths_de(&f, "snapshot"),
        vec!["Attribution::snapshot", "Otro::snapshot"],
        "{:?} {}",
        f.ref_sites,
        "el patrón solo vale en su brazo"
    );
}

#[test]
fn reasignar_dentro_del_brazo_rompe_el_tipo() {
    let src = format!(
        "{BASE}
pub struct Fabrica;
impl Fabrica {{ pub fn fabrica() -> Otro {{ Otro }} }}
pub fn usa(v: Verdict) {{
    match v {{
        Verdict::Red {{ mut attribution, .. }} => {{
            attribution = Fabrica::fabrica();
            attribution.snapshot();
        }}
        _ => {{}}
    }}
}}
"
    );
    let f = facts(&src);
    assert_eq!(paths_de(&f, "snapshot"), vec![""], "{:?}", f.ref_sites);
}

/// Cross-file en dos pasos de extractor: el archivo del `match` no ve la
/// declaración del enum, así que deja el receptor diferido con la ruta
/// que el `use` decide; el archivo del enum exporta sus campos con el
/// tipo ya resuelto en su propio contexto.
#[test]
fn importado_deja_receptor_diferido_y_la_declaracion_exporta_el_campo() {
    let decl = extract_rust_for_path(
        "crates/fx/src/tipos.rs",
        "pub struct Attribution;\n\
         pub enum Verdict {\n    \
             Red { attribution: Attribution },\n    \
             Tupla(Attribution),\n}\n",
    )
    .expect("tipos parsea");
    assert!(
        decl.decl_fields.iter().any(|d| d.owner == "Verdict"
            && d.module == "fx::tipos"
            && d.variant == "Red"
            && d.field == "attribution"
            && d.index.is_none()
            && d.type_name == "Attribution"
            && d.type_path == "fx::tipos::Attribution"),
        "campos declarados: {:?}",
        decl.decl_fields
    );
    assert!(
        decl.decl_fields.iter().any(|d| d.owner == "Verdict"
            && d.variant == "Tupla"
            && d.field.is_empty()
            && d.index == Some(0)
            && d.type_path == "fx::tipos::Attribution"),
        "tupla declarada: {:?}",
        decl.decl_fields
    );

    let uso_src = "use crate::tipos::Verdict;\n\
        pub fn por_match(v: Verdict) {\n    \
        match v {\n        \
        Verdict::Red { attribution, .. } => attribution.snapshot(),\n        \
        Verdict::Tupla(x) => x.snapshot(),\n        \
        _ => {}\n    \
        }\n}\n";
    let uso = extract_rust_for_path("crates/fx/src/uso.rs", uso_src).expect("uso parsea");
    assert_eq!(
        paths_de(&uso, "snapshot"),
        vec!["", ""],
        "sin la declaración en el archivo el sitio no inventa ruta"
    );
    assert_eq!(uso.pattern_receivers.len(), 2, "{:?}", uso.pattern_receivers);
    let nombrado = &uso.pattern_receivers[0];
    assert_eq!(nombrado.receiver, "attribution");
    assert_eq!(nombrado.method, "snapshot");
    assert_eq!(nombrado.owner, "Verdict");
    assert_eq!(nombrado.owner_path, "fx::tipos::Verdict");
    assert_eq!(nombrado.variant, "Red");
    assert_eq!(nombrado.field, "attribution");
    assert_eq!(nombrado.index, None);
    let tupla = &uso.pattern_receivers[1];
    assert_eq!(tupla.receiver, "x");
    assert_eq!(tupla.variant, "Tupla");
    assert_eq!(tupla.field, "");
    assert_eq!(tupla.index, Some(0));
}

#[test]
fn el_match_dentro_de_un_let_con_patron_tambien_tipa_y_sombrea() {
    let src = format!(
        "{BASE}
pub fn usa(v: Verdict) -> u32 {{
    let (attribution, n) = match &v {{
        Verdict::Red {{ attribution, .. }} => (Some(attribution.snapshot()), 1),
        _ => (None, 2),
    }};
    attribution.map_or(n, |_| 0)
}}
pub fn sombra(o: Otro) {{
    let (_a, _b) = {{ let o = desconocido(); o.snapshot(); (1, 2) }};
}}
"
    );
    assert_eq!(
        paths_de(&facts(&src), "snapshot"),
        vec!["Attribution::snapshot", ""],
        "el patrón tipa dentro del valor del let, y un let interior sin tipo sombrea al parámetro"
    );
}

#[test]
fn el_parametro_de_una_clausura_sombrea_dentro_de_ella() {
    let src = format!(
        "{BASE}
pub fn patron(v: Verdict, otros: &[Otro], pares: &[(Otro, u8)]) {{
    if let Verdict::Red {{ attribution, .. }} = v {{
        otros.iter().for_each(|attribution| attribution.snapshot());
        pares.iter().for_each(|(attribution, _)| attribution.snapshot());
        attribution.snapshot();
    }}
}}
pub fn parametro(a: Attribution, otros: &[Otro]) {{
    otros.iter().for_each(|a| a.snapshot());
}}
"
    );
    assert_eq!(
        paths_de(&facts(&src), "snapshot"),
        vec!["", "", "Attribution::snapshot", ""],
        "la clausura liga su propio nombre; fuera de ella sigue mandando el patrón"
    );
}
