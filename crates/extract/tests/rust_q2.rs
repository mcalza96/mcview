//! T-RUST-04Q2: the four false-DEAD classes over one invented fixture.
//!
//! The contract under test is the EXTRACTOR's facts (`ref_sites`, read as
//! plain values): on main every case below falls as an assertion on the
//! result — the sites are absent or carry `""` — never as an exception
//! nor as an import error. With the fix, expression-position names and
//! bare macro identifiers are sites, and trait-indicated method calls
//! carry the trait-qualified path.
//!
//! Names are invented (`huerto` theme): no production symbol appears here.
//!
//! Covered:
//! * T0: a const in `for`-value (`0..LIMITE_SURCOS`) and as a call
//!   argument (`.unwrap_or(LIMITE_SURCOS)`) is a same-file site; pattern
//!   bindings (`surco`, `_turno`) never are.
//! * T1: the bare call inside `format!` (`resume_surco(t)`) is a weak
//!   (0.25) same-file site; the macro name (`format`), string contents
//!   (`cosecha`) and keywords never are.
//! * T2: `self.regar()` in a trait default body, `r.regar()` on a generic
//!   (`<R: Regable>`) and on a `dyn Regable` receiver carry
//!   `Regable::regar`; the same call in an inherent `impl` (no trait to
//!   indicate) keeps `""`.

use mcview_extract::extract_rust;

const HUERTO: &str = r#"pub const LIMITE_SURCOS: u32 = 8;

pub fn cosecha(surcos: &[u32]) -> u32 {
    let mut total = 0;
    for surco in surcos {
        total += surco;
    }
    for _turno in 0..LIMITE_SURCOS {
        total += 1;
    }
    total
}

pub fn con_reserva(valor: Option<u32>) -> u32 {
    valor.unwrap_or(LIMITE_SURCOS)
}

pub fn resume_surco(datos: &str) -> String {
    datos.to_owned()
}

pub fn informe(turnos: &[&str]) -> String {
    let mut partes = Vec::new();
    for t in turnos {
        partes.push(format!("cosecha {}", resume_surco(t)));
    }
    partes.join(",")
}

/// `json!`-shaped body without the import (the extractor only reads
/// text): the callee after `"firmas":` is preceded by `:` and still a
/// use — the single-colon trap T1 once fell into.
pub fn informe_json(t: &str) -> String {
    json_bloque!({"firmas": resume_surco(t)})
}

pub trait Regable {
    fn regar(&self) -> u32;
    fn ciclo(&mut self) -> u32 {
        self.regar()
    }
}

pub struct Aspersor {
    pub caudal: u32,
}

impl Regable for Aspersor {
    fn regar(&self) -> u32 {
        self.caudal
    }
}

impl Aspersor {
    pub fn prueba(&self) -> u32 {
        self.regar()
    }
}

pub fn ronda<R: Regable>(r: &mut R) -> u32 {
    r.regar()
}

pub fn ronda_libre(r: &mut dyn Regable) -> u32 {
    r.regar()
}
"#;

fn sites_named<'a>(
    facts: &'a mcview_facts::FileFacts,
    name: &str,
) -> Vec<&'a mcview_facts::RefSite> {
    facts.ref_sites.iter().filter(|r| r.name == name).collect()
}

fn sites_on_line<'a>(
    facts: &'a mcview_facts::FileFacts,
    line: u32,
) -> Vec<&'a mcview_facts::RefSite> {
    facts.ref_sites.iter().filter(|r| r.line == line).collect()
}

#[test]
fn const_in_for_value_and_as_argument_are_same_file_sites() {
    let facts = extract_rust(HUERTO).expect("huerto parses");
    // `for _turno in 0..LIMITE_SURCOS` (line 8).
    let en_for: Vec<&mcview_facts::RefSite> = sites_named(&facts, "LIMITE_SURCOS")
        .into_iter()
        .filter(|r| r.line == 8)
        .collect();
    assert_eq!(en_for.len(), 1, "the for-value const is one site, got {en_for:?}");
    assert_eq!(en_for[0].path, "LIMITE_SURCOS", "same-file, got {:?}", en_for[0]);
    assert_eq!(en_for[0].fuerza, 1.0, "parsed code rides the firm channel");
    // `.unwrap_or(LIMITE_SURCOS)` (line 15).
    let en_arg: Vec<&mcview_facts::RefSite> = sites_named(&facts, "LIMITE_SURCOS")
        .into_iter()
        .filter(|r| r.line == 15)
        .collect();
    assert_eq!(en_arg.len(), 1, "the const argument is one site, got {en_arg:?}");
    assert_eq!(en_arg[0].path, "LIMITE_SURCOS", "same-file, got {:?}", en_arg[0]);
}

#[test]
fn pattern_bindings_types_and_attrs_are_never_sites() {
    let facts = extract_rust(HUERTO).expect("huerto parses");
    // Binding OCCURRENCES (`for surco`, `for _turno`) are never sites;
    // the reads (`total += surco`) are emitted with an empty path, and the
    // bridge drops them through `locales` — the Python row's split.
    let surco: Vec<&mcview_facts::RefSite> = sites_named(&facts, "surco");
    assert!(
        surco.iter().all(|r| r.line != 5),
        "the `for surco` binding is never a site, got {surco:?}"
    );
    assert!(
        surco.iter().any(|r| r.line == 6 && r.path.is_empty()),
        "the `total += surco` read is emitted pathless, got {surco:?}"
    );
    assert!(
        sites_named(&facts, "_turno").is_empty(),
        "an unused binding leaves no site at all"
    );
    // `t` is only a macro-text candidate (T1, bridge-dropped as a local).
    let fuera_macro: Vec<&mcview_facts::RefSite> = sites_named(&facts, "t")
        .into_iter()
        .filter(|r| r.fuerza == 1.0)
        .collect();
    assert!(fuera_macro.is_empty(), "binding t is never a firm site, got {fuera_macro:?}");
    assert!(
        sites_named(&facts, "u32").is_empty(),
        "type annotations are never sites"
    );
    // El nombre del trait en su declaración (línea 37) y en la cabecera
    // del impl (línea 48) nunca es sitio: ambas declaran, no usan.
    // T-RUST-18F (b): la cota genérica (`<R: Regable>`, línea 60) y el
    // objeto dinámico (`&mut dyn Regable`, línea 64) sí son usos del
    // trait —sin esos sitios el trait salía DEAD aunque el código lo
    // usara—. Esta aserción reemplaza a la anterior («header y cotas
    // nunca son sitios»), que fijaba el bug del grupo b: lo que
    // bloqueaba de ruido (declaraciones) sigue bloqueado.
    assert!(
        sites_named(&facts, "Regable").iter().all(|r| r.line != 37),
        "the trait header declares, never a site"
    );
    assert!(
        sites_named(&facts, "Regable").iter().all(|r| r.line != 48),
        "the impl header declares, never a site"
    );
    assert!(
        sites_named(&facts, "Regable").iter().any(|r| r.line == 60),
        "the generic bound is a use of the trait"
    );
    assert!(
        sites_named(&facts, "Regable").iter().any(|r| r.line == 64),
        "dyn is a use of the trait"
    );
}

#[test]
fn bare_call_in_format_is_a_weak_same_file_site() {
    let facts = extract_rust(HUERTO).expect("huerto parses");
    // `format!("cosecha {}", resume_surco(t))` (line 25).
    let del_resumen: Vec<&mcview_facts::RefSite> = sites_named(&facts, "resume_surco")
        .into_iter()
        .filter(|r| r.line == 25)
        .collect();
    assert_eq!(del_resumen.len(), 1, "one bare-macro site, got {del_resumen:?}");
    assert_eq!(
        del_resumen[0].fuerza, 0.25,
        "macro text rides the weak channel, got {:?}",
        del_resumen[0]
    );
    assert_eq!(
        del_resumen[0].path, "resume_surco",
        "same-file resolves, got {:?}",
        del_resumen[0]
    );
    // `json_bloque!({"firmas": resume_surco(t)})` (line 34): the callee
    // after `"firmas":` is a use too — a single `:` never excludes.
    let en_json: Vec<&mcview_facts::RefSite> = sites_named(&facts, "resume_surco")
        .into_iter()
        .filter(|r| r.line == 34)
        .collect();
    assert_eq!(en_json.len(), 1, "one call after \"firmas\":, got {en_json:?}");
    assert_eq!(en_json[0].fuerza, 0.25, "weak channel, got {:?}", en_json[0]);
    assert_eq!(
        en_json[0].path, "resume_surco",
        "same-file resolves, got {:?}",
        en_json[0]
    );
}

#[test]
fn macro_noise_is_never_a_site() {
    let facts = extract_rust(HUERTO).expect("huerto parses");
    assert!(sites_named(&facts, "format").is_empty(), "macro names name no symbol");
    assert!(sites_named(&facts, "json_bloque").is_empty(), "macro names name no symbol");
    assert!(sites_named(&facts, "firmas").is_empty(), "macro string keys are blanked");
    assert!(
        sites_named(&facts, "cosecha").iter().all(|r| r.line != 25),
        "string contents are blanked before the scan"
    );
    for kw in ["for", "in", "mut", "let"] {
        assert!(
            sites_named(&facts, kw).is_empty(),
            "keyword {kw} is never a site"
        );
    }
}

#[test]
fn trait_indicated_method_calls_carry_the_trait_path() {
    let facts = extract_rust(HUERTO).expect("huerto parses");
    // `self.regar()` in the default body (line 40), `r.regar()` on the
    // generic (line 59) and on `dyn Regable` (line 63).
    for line in [40u32, 61, 65] {
        let sites: Vec<&mcview_facts::RefSite> = sites_on_line(&facts, line)
            .into_iter()
            .filter(|r| r.name == "regar")
            .collect();
        assert_eq!(sites.len(), 1, "line {line}: one regar site, got {sites:?}");
        assert_eq!(
            sites[0].path, "Regable::regar",
            "line {line}: through the trait, got {:?}",
            sites[0]
        );
    }
}

#[test]
fn inherent_impl_self_call_indicates_no_trait() {
    let facts = extract_rust(HUERTO).expect("huerto parses");
    // `self.regar()` in the inherent `impl Aspersor` (line 56): no trait
    // in scope, the old empty path stays — this locks the T2 boundary.
    let sites: Vec<&mcview_facts::RefSite> = sites_on_line(&facts, 56)
        .into_iter()
        .filter(|r| r.name == "regar")
        .collect();
    assert_eq!(sites.len(), 1, "one regar site, got {sites:?}");
    assert_eq!(sites[0].path, "", "no indicated trait, got {:?}", sites[0]);
}
