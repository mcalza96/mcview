//! T-RUST-19EY (extract): module-level `const` tables and their uses.
//!
//! The extractor records, per file, which names a non-function `const`
//! value names (`const_tables`) and where plausible constant names are
//! used in execution position —or, since T-RUST-19FL retorno 1, in type
//! position through `typeof`— (`const_uses`). Resolution to symbols is
//! the graph's job; here only the per-file facts are pinned.

mod common;
use common::*;

use mcview_facts::ConstTable;

fn tabla<'a>(facts: &'a mcview_facts::FileFacts, name: &str) -> &'a ConstTable {
    facts
        .const_tables
        .iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("tabla {name} en {:?}", facts.const_tables))
}

fn miembros(facts: &mcview_facts::FileFacts, name: &str) -> Vec<(String, u32)> {
    tabla(facts, name)
        .members
        .iter()
        .map(|m| (m.name.clone(), m.line))
        .collect()
}

#[test]
fn la_tabla_nombra_a_la_funcion_con_la_linea_real() {
    let f = hechos(
        "import { compute } from \"./calc\";\n\
         export const TABLE = { ret: { label: \"r\", run: compute } };\n\
         export function viaTable(k: \"ret\") { return TABLE[k].run(1); }\n",
    );
    assert_eq!(miembros(&f, "TABLE"), vec![("compute".to_owned(), 2)]);
    assert_eq!(tabla(&f, "TABLE").exports, vec!["TABLE".to_owned()]);
    // El uso dentro de `viaTable` sí es un uso de la constante.
    assert!(
        f.const_uses
            .iter()
            .any(|u| u.name == "TABLE" && u.line == 3 && u.spec.is_empty()),
        "usos: {:?}",
        f.const_uses
    );
}

#[test]
fn formas_del_valor_que_nombran_funciones() {
    let casos: Vec<(&str, &str)> = vec![
        ("objeto", "export const T = { run: compute };\n"),
        ("lista", "export const T = [compute];\n"),
        (
            "mapa",
            "export const T = new Map([[\"k\", compute]]);\n",
        ),
        (
            "as_const",
            "export const T = { run: compute } as const;\n",
        ),
        (
            "satisfies",
            "export const T = { run: compute } satisfies Record<string, unknown>;\n",
        ),
        (
            "flecha_adentro",
            "export const T = { run: (v: number) => compute(v) };\n",
        ),
        (
            "llamada_en_el_valor",
            "export const T = \"x\" + compute(1);\n",
        ),
        ("shorthand", "export const T = { compute };\n"),
    ];
    for (tag, src) in casos {
        let f = hechos(src);
        assert!(
            miembros(&f, "T").iter().any(|(n, l)| n == "compute" && *l == 1),
            "{tag}: miembros {:?}",
            tabla(&f, "T").members
        );
    }
}

#[test]
fn cadena_de_constantes_queda_en_los_hechos() {
    let f = hechos(
        "export function f() { return 1; }\n\
         export const A = { f };\n\
         export const B = { a: A };\n",
    );
    assert_eq!(miembros(&f, "A"), vec![("f".to_owned(), 2)]);
    assert_eq!(miembros(&f, "B"), vec![("A".to_owned(), 3)]);
    // El valor de B no cuenta como uso de A: es la definición de B.
    assert!(
        f.const_uses.iter().all(|u| u.name != "A"),
        "usos: {:?}",
        f.const_uses
    );
}

#[test]
fn let_var_y_const_dentro_de_funcion_quedan_fuera() {
    let f = hechos(
        "import { compute } from \"./calc\";\n\
         let L = { run: compute };\n\
         var V = { run: compute };\n\
         export function g() {\n\
         \tconst local = { run: compute };\n\
         \treturn local.run(1);\n\
         }\n",
    );
    assert!(
        f.const_tables.is_empty(),
        "tablas: {:?}",
        f.const_tables
    );
}

#[test]
fn una_constante_funcion_no_es_tabla() {
    let f = hechos(
        "import { compute } from \"./calc\";\n\
         export const flecha = (v: number) => compute(v);\n\
         export const expr = function (v: number) { return compute(v); };\n",
    );
    assert!(
        f.const_tables.is_empty(),
        "tablas: {:?}",
        f.const_tables
    );
}

#[test]
fn uso_solo_de_tipo_emite_const_use() {
    // T-RUST-19FL retorno 1: un `typeof TABLE` en un alias o en una
    // firma sí emite `ConstUse` (el grafo lo expande solo por `via`;
    // nunca mueve niveles). Antes se podaba como uso de tipo pelado
    // y la cadena se cortaba en el alias.
    let f = hechos(
        "import { compute } from \"./calc\";\n\
         export const TABLE = { run: compute };\n\
         type Alias = typeof TABLE;\n\
         export function soloTipo(x: typeof TABLE) { return x; }\n",
    );
    let lineas: Vec<u32> = f
        .const_uses
        .iter()
        .filter(|u| u.name == "TABLE")
        .map(|u| u.line)
        .collect();
    assert_eq!(lineas, vec![3, 4], "usos: {:?}", f.const_uses);
}

#[test]
fn parametro_y_local_homonimos_tapan_a_la_constante() {
    let f = hechos(
        "import { compute } from \"./calc\";\n\
         export const TABLE = { run: compute };\n\
         export function porParametro(TABLE: number) { return TABLE; }\n\
         export function porLocal() {\n\
         \tconst TABLE = { run: compute };\n\
         \treturn TABLE.run(1);\n\
         }\n\
         export function legitimo() { return TABLE.run(2); }\n",
    );
    let lineas: Vec<u32> = f
        .const_uses
        .iter()
        .filter(|u| u.name == "TABLE")
        .map(|u| u.line)
        .collect();
    assert_eq!(lineas, vec![8], "usos: {:?}", f.const_uses);
}

#[test]
fn importacion_sin_uso_no_registra_uso() {
    let f = hechos(
        "import { TABLE } from \"./table\";\n\
         export function nada() { return 1; }\n",
    );
    assert!(f.const_uses.is_empty(), "usos: {:?}", f.const_uses);
}

#[test]
fn espacio_de_nombres_anota_el_acceso_con_su_especificador() {
    let f = hechos(
        "import * as t from \"./table\";\n\
         export function usa() { return t.TABLE.ret.run(1); }\n",
    );
    assert!(
        f.const_uses.iter().any(|u| u.name == "TABLE"
            && u.line == 2
            && u.spec == "./table"),
        "usos: {:?}",
        f.const_uses
    );
}

#[test]
fn miembro_por_namespace_en_el_valor_lleva_especificador() {
    let f = hechos(
        "import * as ns from \"./calc\";\n\
         export const T = { run: ns.compute };\n",
    );
    let m = &tabla(&f, "T").members;
    assert!(
        m.iter()
            .any(|x| x.name == "compute" && x.line == 2 && x.spec == "./calc"),
        "miembros: {m:?}"
    );
}

#[test]
fn nombres_exportados_locales_de_la_tabla() {
    let f = hechos(
        "export const A = { f };\n\
         const B = { f };\n\
         export { B as C };\n\
         export function f() { return 1; }\n",
    );
    assert_eq!(tabla(&f, "A").exports, vec!["A".to_owned()]);
    assert_eq!(tabla(&f, "B").exports, vec!["C".to_owned()]);
}
