//! Candados T-RUST-19B (fila TypeScript, nivel hechos): el import estático
//! no relativo (`@/…`, bare) deja el especificador en `path` y el
//! renombre/default en `alias`; el relativo sigue como hoy (la verdad
//! etiquetada solo cubre relativos y no se toca). Solo usa la API previa al
//! fix (`extract_typescript`, `ref_sites`), así que en main caen por
//! aserción sobre el resultado, no por compilación.

use mcview_extract::{extract_typescript, RefSite};
use std::collections::BTreeMap;

fn hechos(src: &str) -> mcview_facts::FileFacts {
    extract_typescript(src).unwrap_or_else(|| panic!("no hubo hechos para el fixture"))
}

fn sitios(src: &str) -> Vec<RefSite> {
    hechos(src).ref_sites
}

fn rutas_de(src: &str, nombre: &str) -> Vec<String> {
    sitios(src)
        .iter()
        .filter(|r| r.name == nombre)
        .map(|r| r.path.clone())
        .collect()
}

#[test]
fn estatico_no_relativo_anota_el_spec_en_path() {
    // `import { f } from "@/lib/a"` + uso: el enlace y el uso llevan el
    // especificador; sin renombre no hay alias. En main `path` va vacío:
    // rojo por aserción, no por excepción.
    let src = "import { f } from \"@/lib/a\";\n\
               export function page() {\n\
               \treturn f();\n\
               }\n";
    assert_eq!(
        rutas_de(src, "f"),
        vec!["@/lib/a".to_owned(), "@/lib/a".to_owned()],
        "enlace y uso de f llevan el spec, hubo {:?}",
        sitios(src)
    );
    assert!(
        hechos(src).alias.is_empty(),
        "sin renombre no hay alias, hubo {:?}",
        hechos(src).alias
    );
}

#[test]
fn renombre_y_default_van_al_alias() {
    // `import { f as g }` usa g pero el archivo destino define f; el
    // default viaja como `default` (la misma convención del 18M). En main
    // el alias está vacío y los paths también: rojo por aserción.
    let src = "import { f as g } from \"@/lib/a\";\n\
               import D from \"@/lib/x\";\n\
               export function page() {\n\
               \treturn g() + D;\n\
               }\n";
    let alias = hechos(src).alias;
    let mut esperado = BTreeMap::new();
    esperado.insert("g".to_owned(), "f".to_owned());
    esperado.insert("D".to_owned(), "default".to_owned());
    assert_eq!(alias, esperado, "renombre y default en alias");
    assert_eq!(
        rutas_de(src, "g"),
        vec!["@/lib/a".to_owned(), "@/lib/a".to_owned()],
        "enlace y uso de g llevan el spec, hubo {:?}",
        sitios(src)
    );
    assert_eq!(
        rutas_de(src, "D"),
        vec!["@/lib/x".to_owned(), "@/lib/x".to_owned()],
        "enlace y uso de D llevan el spec, hubo {:?}",
        sitios(src)
    );
}

#[test]
fn relativo_no_se_anota() {
    // Candado de no-regresión: el import relativo sigue con `path` vacío y
    // sin alias (vale en main y con el fix; fija lo que el extractor NO
    // debe emitir para no mover la verdad etiquetada).
    let src = "import { Greeter } from \"./util\";\n\
               export function run() {\n\
               \treturn Greeter;\n\
               }\n";
    assert!(
        sitios(src).iter().all(|r| r.path.is_empty()),
        "relativo sin paths, hubo {:?}",
        sitios(src)
    );
    assert!(
        hechos(src).alias.is_empty(),
        "relativo sin alias, hubo {:?}",
        hechos(src).alias
    );
}

#[test]
fn namespace_no_se_anota_y_bare_si() {
    // `import * as m` es objeto módulo (sus usos son `m.x`, atributo) y no
    // se anota; el default de un bare (`react`) sí, con alias a `default`.
    // En main el sitio de R va sin path: rojo por aserción.
    let src = "import * as m from \"@/lib/m\";\n\
               import R from \"react\";\n\
               export function page() {\n\
               \treturn R;\n\
               }\n";
    assert!(
        rutas_de(src, "m").iter().all(|p| p.is_empty()),
        "namespace sin paths, hubo {:?}",
        sitios(src)
    );
    assert!(
        !hechos(src).alias.contains_key("m"),
        "namespace sin alias, hubo {:?}",
        hechos(src).alias
    );
    assert_eq!(
        rutas_de(src, "R").last().cloned().unwrap_or_default(),
        "react".to_owned(),
        "el uso de R lleva el bare, hubo {:?}",
        sitios(src)
    );
    assert_eq!(
        hechos(src).alias.get("R").cloned().unwrap_or_default(),
        "default".to_owned(),
        "default bare en alias, hubo {:?}",
        hechos(src).alias
    );
}
