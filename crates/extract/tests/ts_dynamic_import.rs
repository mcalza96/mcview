//! Candados T-RUST-18M (fila TypeScript, nivel hechos): `import("<relativa>")`
//! emite un sitio con el literal en `path`; `import()` no literal no emite
//! nada. Solo usa la API previa al fix (`extract_typescript`, `ref_sites`),
//! así que en main falla por aserción sobre el resultado, no por compilación.

use mcview_extract::{extract_typescript, RefSite};

fn facts(src: &str) -> Vec<RefSite> {
    let f = extract_typescript(src).unwrap_or_else(|| panic!("no hubo hechos para el fixture"));
    assert!(
        f.symbols.len() + f.ref_sites.len() > 0 || src.is_empty(),
        "el extractor no vio nada en {src:?}"
    );
    f.ref_sites
}

fn rutas(src: &str) -> Vec<String> {
    facts(src)
        .iter()
        .filter(|r| !r.path.is_empty())
        .map(|r| r.path.clone())
        .collect()
}

#[test]
fn dinamico_literal_emite_sitio_con_ruta() {
    // El caso guía del ticket: `loadView: () => import("./View")`.
    let src = "export const csvRenderer = {\n\
               \tloadView: () => import(\"./View\"),\n\
               \tloadDiff: () => import(\"./Diff\"),\n\
               };\n";
    // En main no hay ningún sitio con ruta (la fila TS deja `path` vacío
    // siempre): cae por aserción, no por excepción.
    assert_eq!(
        rutas(src),
        vec!["./View".to_owned(), "./Diff".to_owned()],
        "cada import() literal deja un sitio con su ruta"
    );
}

#[test]
fn dinamico_no_literal_no_emite_sitio_con_ruta() {
    // Candado de no-empeora: lo no literal no revive nada (vale en main y
    // con el fix; fija lo que el gate NO debe marcar).
    for src in [
        "export const l = { load: (n) => import(n) };\n",
        "export const l = { load: (x) => import(`./${x}`) };\n",
        "import \"react\";\nimport React from \"react\";\n",
    ] {
        let dados = rutas(src);
        assert!(
            !dados.contains(&"./View".to_owned()),
            "sin literal no hay arista: {src:?} dio {dados:?}"
        );
    }
    // T-RUST-19J retorno 3, punto D: el literal no relativo (`@/…`,
    // absoluto, pelado) sí deja sitio con ruta; el que decide es el grafo
    // (por tsconfig, fail-closed sin calce). El extractor ya no tira el
    // literal, solo deja de inventar el calce.
    assert_eq!(
        rutas("export const v = import(\"/absoluto\")\n"),
        vec!["/absoluto"]
    );
    // `import("../sub")` sí es relativo: sitio con ruta (el destino no existe
    // en este fixture, pero el sitio debe estar para que el grafo lo intente).
    assert_eq!(
        rutas("export const w = import(\"../sub\")\n"),
        vec!["../sub"]
    );
}

#[test]
fn desestructuracion_simple_del_resultado_emite_sitio_no_lexico() {
    // `const { A } = await import("./content")`: A es el export nombrado del
    // módulo, no un local opaco — el sitio no es léxico para que el recorte
    // por locales del llamante no lo suprima (A está ligado en su scope).
    // T-RUST-19J retorno 3, punto D: además viaja con el `path` del módulo
    // (arista a A del módulo resuelto, no el pase global por nombre).
    let src = "export async function openBox() {\n\
               \tconst { A } = await import(\"./content\");\n\
               \treturn A;\n\
               }\n";
    let sitios = facts(src);
    let holen: Vec<&RefSite> = sitios.iter().filter(|r| r.name == "A").collect();
    assert!(
        holen.iter().any(|r| !r.lexico && r.path == "./content"),
        "el patrón simple deja un sitio no léxico para A con la ruta del módulo, hubo {sitios:?}"
    );
    assert!(
        sitios.iter().any(|r| r.path == "./content"),
        "el import() await también deja su sitio con ruta, hubo {sitios:?}"
    );
}
