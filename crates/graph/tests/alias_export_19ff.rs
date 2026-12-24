//! Candados T-RUST-19FF (nivel grafo): importar el nombre exportado
//! con otro nombre (`export { a as b }` en el archivo que define `a`,
//! también `as default` y a través de reexports) es un uso firme de
//! `a`, y quien importa una función sobrecargada llega a su cuerpo.
//! Los hechos entran por el extractor real (`extract_typescript`).

mod common;
use common::*;

use mcview_graph::build;

// Punto 3: `import { publica }` de un archivo con
// `export { interna as publica }` enlaza firme a `interna`.
#[test]
fn import_del_alias_enlaza_firme_al_local() {
    let mut cfg = config(vec![]);
    cfg.root_dirs = vec!["app.ts".to_owned()];
    cfg.product_dirs = vec!["app.ts".to_owned()];
    let g = build(
        &hechos(vec![
            (
                "base.ts",
                "function interna(v: number): number {\n\treturn v;\n}\nexport { interna as publica };\n",
            ),
            (
                "app.ts",
                "import { publica } from \"./base\";\nexport function corre(): number {\n\treturn publica(1);\n}\n",
            ),
        ]),
        &cfg,
    );
    let destino = "base.ts:1:interna";
    let origen = "app.ts:2:corre";
    assert!(
        g.strong_edges
            .get(origen)
            .is_some_and(|v| v.contains(destino)),
        "firme {origen} -> {destino}: fuertes {:?} débiles {:?}",
        g.strong_edges.get(origen),
        g.edges.get(origen)
    );
    assert!(!dead(&g).contains(destino), "`interna` no muere tras el import alias: {:?}", dead(&g));
}

// Punto 3: `export { a as default }` + import default = uso firme de `a`.
#[test]
fn alias_default_enlaza_firme_al_local() {
    let mut cfg = config(vec![]);
    cfg.root_dirs = vec!["app.ts".to_owned()];
    cfg.product_dirs = vec!["app.ts".to_owned()];
    let g = build(
        &hechos(vec![
            (
                "base.ts",
                "function unica(v: number): number {\n\treturn v;\n}\nexport { unica as default };\n",
            ),
            (
                "app.ts",
                "import todo from \"./base\";\nexport function corre(): number {\n\treturn todo(1);\n}\n",
            ),
        ]),
        &cfg,
    );
    let destino = "base.ts:1:unica";
    let origen = "app.ts:2:corre";
    assert!(
        g.strong_edges
            .get(origen)
            .is_some_and(|v| v.contains(destino)),
        "firme {origen} -> {destino}: fuertes {:?} débiles {:?}",
        g.strong_edges.get(origen),
        g.edges.get(origen)
    );
    assert!(!dead(&g).contains(destino), "`unica` no muere tras el import default: {:?}", dead(&g));
}

// Punto 3: a través de un archivo que reexporta el nombre exportado.
#[test]
fn alias_a_traves_de_reexport_enlaza_firme() {
    let mut cfg = config(vec![]);
    cfg.root_dirs = vec!["app.ts".to_owned()];
    cfg.product_dirs = vec!["app.ts".to_owned()];
    let g = build(
        &hechos(vec![
            (
                "base.ts",
                "function interna(v: number): number {\n\treturn v;\n}\nexport { interna as publica };\n",
            ),
            ("barril.ts", "export { publica as visible } from \"./base\";\n"),
            (
                "app.ts",
                "import { visible } from \"./barril\";\nexport function corre(): number {\n\treturn visible(1);\n}\n",
            ),
        ]),
        &cfg,
    );
    let destino = "base.ts:1:interna";
    let origen = "app.ts:2:corre";
    assert!(
        g.strong_edges
            .get(origen)
            .is_some_and(|v| v.contains(destino)),
        "firme por el barrel {origen} -> {destino}: fuertes {:?} débiles {:?}",
        g.strong_edges.get(origen),
        g.edges.get(origen)
    );
    assert!(!dead(&g).contains(destino), "`interna` no muere tras el barrel: {:?}", dead(&g));
}

// Puntos 1 + 3 juntos (grafo): quien importa una función con
// sobrecargas llega firme a su cuerpo, su único símbolo.
#[test]
fn import_de_sobrecargada_llega_firme_al_cuerpo() {
    let mut cfg = config(vec![]);
    cfg.root_dirs = vec!["app.ts".to_owned()];
    cfg.product_dirs = vec!["app.ts".to_owned()];
    let g = build(
        &hechos(vec![
            (
                "base.ts",
                "export function recorta(v: string): string;\nexport function recorta(v: number): number;\nexport function recorta(v: unknown) {\n\treturn v;\n}\n",
            ),
            (
                "app.ts",
                "import { recorta } from \"./base\";\nexport function corre(): number {\n\treturn recorta(1);\n}\n",
            ),
        ]),
        &cfg,
    );
    let cuerpo = "base.ts:3:recorta";
    let origen = "app.ts:2:corre";
    assert!(
        g.strong_edges
            .get(origen)
            .is_some_and(|v| v.contains(cuerpo)),
        "firme {origen} -> {cuerpo}: fuertes {:?} débiles {:?}",
        g.strong_edges.get(origen),
        g.edges.get(origen)
    );
    let firmas: Vec<&str> = g
        .symbols
        .keys()
        .filter(|id| id.contains("recorta"))
        .map(|id| id.as_str())
        .collect();
    assert_eq!(firmas, vec![cuerpo], "un solo símbolo recorta, el del cuerpo: {firmas:?}");
    assert!(!dead(&g).contains(cuerpo), "el cuerpo no muere tras el import: {:?}", dead(&g));
}
