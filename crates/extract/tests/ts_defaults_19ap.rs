//! Candados T-RUST-19AP (fila TypeScript, nivel hechos): la referencia en
//! el valor por defecto de un parámetro es un USO, no un nombre ligado.
//! Solo API previa al fix (`extract_typescript`), así que en main caen por
//! aserción sobre `locales`/`ref_sites`, no por compilación.

use mcview_extract::extract_typescript;
use std::collections::BTreeSet;

fn hechos(src: &str) -> mcview_facts::FileFacts {
    extract_typescript(src).unwrap_or_else(|| panic!("no hubo hechos para el fixture"))
}

fn locales_de(src: &str, nombre: &str) -> BTreeSet<String> {
    hechos(src)
        .locales
        .into_iter()
        .find(|l| l.name == nombre)
        .map(|l| l.names.into_iter().collect())
        .unwrap_or_default()
}

fn nombres_sitios(src: &str) -> Vec<String> {
    hechos(src).ref_sites.into_iter().map(|r| r.name).collect()
}

// (a) `function f({ g = h } = {})`, con h sin otro uso ⇒ h viva: `g` liga,
// `h` es uso (sitio) y NO local.
#[test]
fn defecto_destructurado_no_liga_el_valor() {
    let src = "function h() {\n\treturn 1;\n}\n\
               function f({ g = h } = {}) {\n\treturn g;\n}\n";
    let loc = locales_de(src, "f");
    assert!(
        loc.contains("g"),
        "`g` sigue ligado en f, locales: {loc:?}"
    );
    assert!(
        !loc.contains("h"),
        "`h` (valor por defecto) no es local de f, locales: {loc:?}"
    );
    assert!(
        nombres_sitios(src).contains(&"h".to_owned()),
        "`h` sale como sitio de referencia, sitios: {:?}",
        nombres_sitios(src)
    );
}

// (b) `const f = ({ x = mk({ a }) }) => x`, con `mk` solo llamada ahí ⇒
// `mk` viva: `x` liga; `mk` y `a` son usos, no locales.
#[test]
fn defecto_con_llamada_no_liga_ni_callee_ni_args() {
    let src = "function mk(o) {\n\treturn o;\n}\n\
               const f = ({ x = mk({ a }) }) => x;\n";
    let loc = locales_de(src, "f");
    assert!(
        loc.contains("x"),
        "`x` sigue ligado en f, locales: {loc:?}"
    );
    assert!(
        !loc.contains("mk"),
        "`mk` (callee del defecto) no es local de f, locales: {loc:?}"
    );
    assert!(
        !loc.contains("a"),
        "`a` (arg del defecto) no es local de f, locales: {loc:?}"
    );
    assert!(
        nombres_sitios(src).contains(&"mk".to_owned()),
        "`mk` sale como sitio de referencia, sitios: {:?}",
        nombres_sitios(src)
    );
}

// (c) parámetro por defecto en método de clase y en arrow ⇒ igual.
#[test]
fn defecto_en_metodo_y_en_arrow_tampoco_liga() {
    let src = "function q() {\n\treturn 1;\n}\n\
               function z() {\n\treturn 2;\n}\n\
               class C {\n\tm(p = q) {\n\t\treturn p;\n\t}\n}\n\
               const g = (w = z) => w;\n";
    let loc_g = locales_de(src, "g");
    assert!(
        loc_g.contains("w"),
        "`w` sigue ligado en g, locales: {loc_g:?}"
    );
    assert!(
        !loc_g.contains("z"),
        "`z` (defecto de la arrow) no es local de g, locales: {loc_g:?}"
    );
    let sitios = nombres_sitios(src);
    assert!(
        sitios.contains(&"q".to_owned()),
        "`q` (defecto del método) sale como sitio, sitios: {sitios:?}"
    );
    assert!(
        sitios.contains(&"z".to_owned()),
        "`z` (defecto de la arrow) sale como sitio, sitios: {sitios:?}"
    );
}
