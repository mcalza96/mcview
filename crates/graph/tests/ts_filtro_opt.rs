//! Candados T-OPT-03 (nivel grafo): el filtro TS memoizado por (nombre,
//! banderas) no pierde el archivo propio ni mezcla llamantes módulo y
//! script. Los hechos entran por el extractor real y el grafo se arma con
//! `build`, como en `ts_alcance_19c`.

mod common;
use common::*;

use std::collections::BTreeSet;

use mcview_graph::build;
use mcview_graph::Graph;

fn aristas_de(g: &Graph, id: &str) -> BTreeSet<String> {
    g.edges.get(id).cloned().unwrap_or_default()
}

// El archivo propio siempre vale, aunque el símbolo no pase el filtro que se
// aplica a los externos (nombre de una letra no ambiental): la memo por
// nombre no puede devolver una lista que lo excluya.
#[test]
fn archivo_propio_sobrevive_a_nombre_de_una_letra() {
    let g = build(
        &hechos(vec![
            (
                "src/a.ts",
                "export function h(): number {\n\treturn 1;\n}\nexport function usaA(): number {\n\treturn h();\n}\n",
            ),
            (
                "src/b.ts",
                "function h(): number {\n\treturn 2;\n}\nexport function usaB(): number {\n\treturn h();\n}\n",
            ),
        ]),
        &config(vec![]),
    );
    let a_h = "src/a.ts:1:h";
    let b_h = "src/b.ts:1:h";
    assert!(
        aristas_de(&g, "src/a.ts:4:usaA").contains(a_h),
        "a.ts usa su propio `h`, aristas: {:?}",
        aristas_de(&g, "src/a.ts:4:usaA")
    );
    assert!(
        aristas_de(&g, "src/b.ts:4:usaB").contains(b_h),
        "b.ts usa su propio `h`, aristas: {:?}",
        aristas_de(&g, "src/b.ts:4:usaB")
    );
    assert!(!aristas_de(&g, "src/a.ts:4:usaA").contains(b_h));
    assert!(!aristas_de(&g, "src/b.ts:4:usaB").contains(a_h));
}

// La lista externa memoizada se comparte entre archivos con las mismas
// banderas: cada llamante conserva el suyo y el externo que sí pasa el
// filtro (b.ts define `global` sin exportarla, así que el filtro externo la
// descarta; global.ts es script y pasa).
#[test]
fn memo_por_nombre_conserva_propio_y_externo() {
    let g = build(
        &hechos(vec![
            (
                "src/a.ts",
                "export function usaA(): number {\n\treturn global();\n}\n",
            ),
            (
                "src/b.ts",
                "function global(): number {\n\treturn 2;\n}\nexport function usaB(): number {\n\treturn global();\n}\n",
            ),
            (
                "src/global.ts",
                "function global(): number {\n\treturn 1;\n}\n",
            ),
        ]),
        &config(vec![]),
    );
    let b_global = "src/b.ts:1:global";
    let script_global = "src/global.ts:1:global";
    let de_a = aristas_de(&g, "src/a.ts:1:usaA");
    let de_b = aristas_de(&g, "src/b.ts:4:usaB");
    assert!(
        de_a.contains(script_global),
        "a.ts ve el script, aristas: {de_a:?}"
    );
    assert!(
        !de_a.contains(b_global),
        "la no exportada no cruza, aristas: {de_a:?}"
    );
    assert!(
        de_b.contains(b_global),
        "b.ts conserva la propia, aristas: {de_b:?}"
    );
    assert!(
        de_b.contains(script_global),
        "b.ts reusa el externo, aristas: {de_b:?}"
    );
}

// La memo distingue el llamante módulo del script: la lectura simple desde un
// módulo no abraza un tope de otro módulo, pero desde un script sí.
#[test]
fn memo_por_banderas_separa_llamante_modulo_de_script() {
    let g = build(
        &hechos(vec![
            (
                "src/defs.ts",
                "export function visible(): number {\n\treturn 1;\n}\n",
            ),
            (
                "src/mod.ts",
                "export function desdeModulo(): number {\n\treturn visible();\n}\n",
            ),
            (
                "src/script.ts",
                "function desdeScript(): number {\n\treturn visible();\n}\n",
            ),
        ]),
        &config(vec![]),
    );
    let visible = "src/defs.ts:1:visible";
    assert!(
        !aristas_de(&g, "src/mod.ts:1:desdeModulo").contains(visible),
        "un módulo no abraza topes de otro módulo"
    );
    assert!(
        aristas_de(&g, "src/script.ts:1:desdeScript").contains(visible),
        "un script sí abraza el tope exportado, aristas: {:?}",
        aristas_de(&g, "src/script.ts:1:desdeScript")
    );
}
