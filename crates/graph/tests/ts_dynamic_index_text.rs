//! Candados T-RUST-18V (nivel grafo): handlers resueltos por nombre en texto.
//! `controlador[nombre]` + el literal `"verDominio"` revive el export del
//! módulo importado (el patrón openship de `accounts.routes.ts` +
//! `admin.controller.ts`, con nombres inventados). Los hechos entran por el
//! extractor real (`extract_typescript`) y el grafo se arma con `build`:
//! solo API previa al fix, así que en main caen por aserción sobre DEAD,
//! no por compilación.

mod common;
use common::*;
use mcview_graph::build;



#[test]
fn texto_con_indice_dinamico_revive_export() {
    // El patrón del ticket: `await import("./admin")` + `controlador[nombre]()`
    // + el texto `"verDominio"` ⇒ `verDominio` vive. En main el texto no deja
    // sitio y el import() solo busca defaults: rojo por aserción sobre DEAD.
    let g = build(
        &hechos(vec![
            (
                "rutas.ts",
                "export async function despachar(nombre: string) {\n\
                 \tconst controlador = await import(\"./admin\");\n\
                 \tcuenta(\"get\", \"/x\", \"verDominio\");\n\
                 \treturn controlador[nombre]();\n\
                 }\n",
            ),
            (
                "admin.ts",
                "export function verDominio() {\n\
                 \treturn 1;\n\
                 }\n\
                 export function otro() {\n\
                 \treturn 2;\n\
                 }\n",
            ),
        ]),
        &config(vec![("raiz", vec!["rutas.ts:despachar".to_owned()])]),
    );
    let niveles = g.levels();
    let muertos = niveles.get("DEAD_CANDIDATE").cloned().unwrap_or_default();
    assert!(
        !muertos.contains("admin.ts:1:verDominio"),
        "verDominio vive por el texto con índice dinámico, DEAD trae {muertos:?}"
    );
    assert!(
        niveles
            .get("ALIVE_PRODUCT")
            .is_some_and(|v| v.contains("admin.ts:1:verDominio")),
        "verDominio es ALIVE_PRODUCT vía la raíz despachar, niveles {niveles:?}"
    );
    // …pero el export que ningún texto nombra sigue muerto: la regla no abre
    // la puerta a todo el módulo.
    assert!(
        muertos.contains("admin.ts:4:otro"),
        "otro sigue DEAD (ningún texto lo nombra), DEAD trae {muertos:?}"
    );
}

#[test]
fn texto_sin_indice_dinamico_no_revive() {
    // Candado de no-regresión: el mismo texto sin `controlador[nombre]` no
    // revive nada (vale en main y con el fix; fija lo que el grafo NO debe
    // revivir).
    let g = build(
        &hechos(vec![
            (
                "rutas.ts",
                "export async function despachar(nombre: string) {\n\
                 \tconst controlador = await import(\"./admin\");\n\
                 \tcuenta(\"get\", \"/x\", \"verDominio\");\n\
                 \treturn nombre;\n\
                 }\n",
            ),
            (
                "admin.ts",
                "export function verDominio() {\n\
                 \treturn 1;\n\
                 }\n",
            ),
        ]),
        &config(vec![("raiz", vec!["rutas.ts:despachar".to_owned()])]),
    );
    let muertos = dead(&g);
    assert!(
        muertos.contains("admin.ts:1:verDominio"),
        "sin índice dinámico el texto no revive, DEAD trae {muertos:?}"
    );
}

#[test]
fn indice_literal_es_paridad_con_punto() {
    // `admin["verDominio"]` revive igual que `admin.verDominio`. En main el
    // índice literal no deja ningún sitio: rojo por aserción sobre DEAD.
    let g = build(
        &hechos(vec![
            (
                "rutas.ts",
                "import * as admin from \"./admin\";\n\
                 export function traer() {\n\
                 \treturn admin[\"verDominio\"]();\n\
                 }\n",
            ),
            (
                "admin.ts",
                "export function verDominio() {\n\
                 \treturn 1;\n\
                 }\n",
            ),
        ]),
        &config(vec![("raiz", vec!["rutas.ts:traer".to_owned()])]),
    );
    let muertos = dead(&g);
    assert!(
        !muertos.contains("admin.ts:1:verDominio"),
        "verDominio vive por el índice literal, DEAD trae {muertos:?}"
    );
}

#[test]
fn indice_dinamico_sobre_import_estatico_revive() {
    // La T0 cubre el módulo estático también: `import * as admin` +
    // `admin[nombre]()` + el texto `"verDominio"` ⇒ vivo. En main, rojo por
    // aserción sobre DEAD.
    let g = build(
        &hechos(vec![
            (
                "rutas.ts",
                "import * as admin from \"./admin\";\n\
                 export function despachar(nombre: string) {\n\
                 \tcuenta(\"get\", \"/x\", \"verDominio\");\n\
                 \treturn admin[nombre]();\n\
                 }\n",
            ),
            (
                "admin.ts",
                "export function verDominio() {\n\
                 \treturn 1;\n\
                 }\n",
            ),
        ]),
        &config(vec![("raiz", vec!["rutas.ts:despachar".to_owned()])]),
    );
    let muertos = dead(&g);
    assert!(
        !muertos.contains("admin.ts:1:verDominio"),
        "verDominio vive por el texto con índice dinámico estático, DEAD trae {muertos:?}"
    );
}
