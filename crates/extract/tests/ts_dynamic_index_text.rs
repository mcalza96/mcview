//! Candados T-RUST-18V (fila TypeScript, nivel hechos): con índice dinámico
//! (`controlador[nombre]` sobre un módulo importado) cada literal de texto
//! deja un sitio con su nombre y la ruta del módulo; sin índice dinámico los
//! textos no dejan nada. Solo usa la API previa al fix (`extract_typescript`,
//! `ref_sites`), así que en main caen por aserción sobre el resultado, no
//! por compilación.

use mcview_extract::{extract_typescript, RefSite};

fn facts(src: &str) -> Vec<RefSite> {
    let f = extract_typescript(src).unwrap_or_else(|| panic!("no hubo hechos para el fixture"));
    assert!(
        f.symbols.len() + f.ref_sites.len() > 0 || src.is_empty(),
        "el extractor no vio nada en {src:?}"
    );
    f.ref_sites
}

#[test]
fn indice_dinamico_mas_texto_emite_sitio_con_nombre_y_ruta() {
    // El patrón del ticket: `await import("./admin")` + `controlador[nombre]`
    // + el texto `"verDominio"`. En main el texto no deja sitio con ruta:
    // cae por aserción, no por excepción.
    let src = "export async function despachar(nombre: string) {\n\
               \tconst controlador = await import(\"./admin\");\n\
               \tcuenta(\"get\", \"/x\", \"verDominio\");\n\
               \treturn controlador[nombre]();\n\
               }\n";
    let sitios = facts(src);
    assert!(
        sitios
            .iter()
            .any(|r| r.name == "verDominio" && r.path == "./admin" && !r.lexico),
        "el texto con índice dinámico deja sitio con nombre y ruta, hubo {sitios:?}"
    );
}

#[test]
fn indice_dinamico_sobre_import_estatico_emite_sitio() {
    // La T0 cubre el módulo estático: `import * as admin` + `admin[nombre]`
    // + `"verDominio"` deja el mismo sitio. En main, rojo por aserción.
    let src = "import * as admin from \"./admin\";\n\
               export function despachar(nombre: string) {\n\
               \tcuenta(\"verDominio\");\n\
               \treturn admin[nombre]();\n\
               }\n";
    let sitios = facts(src);
    assert!(
        sitios
            .iter()
            .any(|r| r.name == "verDominio" && r.path == "./admin" && !r.lexico),
        "el texto con índice dinámico estático deja sitio, hubo {sitios:?}"
    );
}

#[test]
fn sin_indice_dinamico_el_texto_no_emite_sitio_con_ruta() {
    // Candado de no-regresión: el mismo texto sin `controlador[nombre]` no
    // deja ningún sitio que nombre el texto (vale en main; fija lo que el
    // extractor NO debe emitir).
    let src = "export function f() {\n\
               \tcuenta(\"get\", \"/x\", \"verDominio\");\n\
               \treturn 1;\n\
               }\n";
    let sitios = facts(src);
    assert!(
        sitios.iter().all(|r| r.name != "verDominio" || r.path.is_empty()),
        "sin índice dinámico el texto no nombra nada con ruta, hubo {sitios:?}"
    );
}

#[test]
fn indice_literal_emite_sitio_atributo() {
    // `admin["verDominio"]` es `admin.verDominio` con otra sintaxis: el mismo
    // sitio no léxico de peso atributo. En main el índice literal no deja
    // nada: rojo por aserción.
    let src = "import * as admin from \"./admin\";\n\
               export function f() {\n\
               \treturn admin[\"verDominio\"]();\n\
               }\n";
    let sitios = facts(src);
    assert!(
        sitios.iter().any(|r| r.name == "verDominio"
            && r.path.is_empty()
            && !r.lexico
            && (r.fuerza - 0.25).abs() < 1e-9),
        "el índice literal deja sitio atributo no léxico, hubo {sitios:?}"
    );
}
