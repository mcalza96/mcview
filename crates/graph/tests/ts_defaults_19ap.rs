//! Candados T-RUST-19AP (nivel grafo, valores por defecto): la referencia
//! en el valor por defecto de un parámetro es un uso y mantiene viva a la
//! función referenciada. Los hechos entran por el extractor real y el grafo
//! se arma con `build`: solo API previa al fix, así que en main caen por
//! aserción sobre DEAD/aristas, no por compilación.

mod common;
use common::*;
use mcview_graph::build;



// (a) `function f({ g = h } = {})`, con h sin otro uso ⇒ h viva.
#[test]
fn defecto_destructurado_mantiene_viva_a_h() {
    let g = build(
        &hechos(vec![(
            "src/a.ts",
            "export function h() {\n\treturn 1;\n}\n\
             export function f({ g = h } = {}) {\n\treturn g;\n}\n",
        )]),
        &config(vec![("bin", vec!["src/a.ts:f".to_owned()])]),
    );
    let h = "src/a.ts:1:h";
    let muertos = dead(&g);
    assert!(
        !muertos.contains(h),
        "`h` vive por el defecto de f, DEAD trae {muertos:?}"
    );
}

// (b) `const f = ({ x = mk({ a }) }) => x`, con `mk` solo llamada ahí ⇒
// `mk` viva.
#[test]
fn defecto_con_llamada_mantiene_vivo_a_mk() {
    let g = build(
        &hechos(vec![(
            "src/a.ts",
            "export function mk(o) {\n\treturn o;\n}\n\
             export const f = ({ x = mk({ a }) }) => x;\n",
        )]),
        &config(vec![("bin", vec!["src/a.ts:f".to_owned()])]),
    );
    let mk = "src/a.ts:1:mk";
    let muertos = dead(&g);
    assert!(
        !muertos.contains(mk),
        "`mk` vive por el defecto de f, DEAD trae {muertos:?}"
    );
}

// (c) parámetro por defecto en arrow ⇒ igual (el método va en el
// siguiente: la arrow aquí es símbolo directo).
#[test]
fn defecto_en_arrow_mantiene_vivo_al_referido() {
    let g = build(
        &hechos(vec![(
            "src/a.ts",
            "export function z() {\n\treturn 2;\n}\n\
             export const g = (w = z) => w;\n",
        )]),
        &config(vec![("bin", vec!["src/a.ts:g".to_owned()])]),
    );
    let z = "src/a.ts:1:z";
    let muertos = dead(&g);
    assert!(
        !muertos.contains(z),
        "`z` vive por el defecto de g, DEAD trae {muertos:?}"
    );
}

// (g) una función sin ningún uso, ni siquiera como valor por defecto ⇒
// sigue DEAD (el fix no revive de más).
#[test]
fn sin_ningun_uso_sigue_dead() {
    let g = build(
        &hechos(vec![(
            "src/a.ts",
            "export function sola() {\n\treturn 1;\n}\n\
             export function f(a) {\n\treturn a;\n}\n",
        )]),
        &config(vec![("bin", vec!["src/a.ts:f".to_owned()])]),
    );
    let muertos = dead(&g);
    assert!(
        muertos.contains("src/a.ts:1:sola"),
        "`sola` sin usos sigue DEAD, DEAD trae {muertos:?}"
    );
}
