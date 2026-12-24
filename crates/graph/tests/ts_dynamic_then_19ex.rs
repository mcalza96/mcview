//! Candados T-RUST-19EX (nivel grafo): un componente con carga diferida
//! (`dynamic`/`lazy` con `import("…").then((m) => …)`) no se confunde con la
//! constante local que lo recibe aunque se llamen igual. Los hechos entran
//! por el extractor real (`extract_typescript` vía `hechos`) y el grafo se
//! arma con `build`: solo API previa al fix, así que en main caen por
//! aserción sobre la arista firme, no por compilación.

mod common;
use common::*;

use mcview_graph::build;

const BADGE: &str = "export function Badge() {\n\treturn 1;\n}\n";

#[test]
fn miembro_directo_homonimo_queda_firme() {
    let same = "import dynamic from \"next/dynamic\";\n\
                const Badge = dynamic(() => import(\"./Badge\").then((m) => m.Badge), { ssr: false });\n\
                export function Same() {\n\
                \treturn <Badge />;\n\
                }\n";
    let g = build(
        &hechos(vec![("src/Badge.tsx", BADGE), ("src/Same.tsx", same)]),
        &config(vec![("bin", vec!["src/Same.tsx:Same".to_owned()])]),
    );
    // El JSX va a la constante local (linea 2 de Same), no al componente.
    let dueno_same = "src/Same.tsx:3:Same";
    assert!(
        g.strong_edges
            .get(dueno_same)
            .is_some_and(|v| v.contains("src/Same.tsx:2:Badge")),
        "<Badge /> usa la constante local, fuertes de {dueno_same}: {:?}",
        g.strong_edges.get(dueno_same)
    );
    // Y m.Badge va firme, desde la constante que contiene el import(), solo
    // al Badge del modulo importado.
    let dueno_local = "src/Same.tsx:2:Badge";
    assert!(
        g.strong_edges
            .get(dueno_local)
            .is_some_and(|v| v.contains("src/Badge.tsx:1:Badge")),
        "m.Badge es uso firme del export del modulo, fuertes de {dueno_local}: {:?}",
        g.strong_edges.get(dueno_local)
    );
    let niveles = g.levels();
    assert!(
        niveles
            .get("ALIVE_PRODUCT")
            .is_some_and(|v| v.contains("src/Badge.tsx:1:Badge")),
        "el componente importado vive via la raiz Same, niveles: {niveles:?}"
    );
}

#[test]
fn objeto_default_en_lazy_queda_firme() {
    let same = "import { lazy } from \"react\";\n\
                const Badge = lazy(() => import(\"./Badge\").then((m) => ({ default: m.Badge })));\n\
                export function Same() {\n\
                \treturn <Badge />;\n\
                }\n";
    let g = build(
        &hechos(vec![("src/Badge.tsx", BADGE), ("src/Same.tsx", same)]),
        &config(vec![("bin", vec!["src/Same.tsx:Same".to_owned()])]),
    );
    assert!(
        g.strong_edges
            .get("src/Same.tsx:2:Badge")
            .is_some_and(|v| v.contains("src/Badge.tsx:1:Badge")),
        "({{ default: m.Badge }}) en lazy es uso firme, fuertes: {:?}",
        g.strong_edges.get("src/Same.tsx:2:Badge")
    );
}

#[test]
fn desestructurado_homonimo_queda_firme() {
    let same = "import dynamic from \"next/dynamic\";\n\
                const Badge = dynamic(() => import(\"./Badge\").then(({ Badge }) => Badge));\n\
                export function Same() {\n\
                \treturn <Badge />;\n\
                }\n";
    let g = build(
        &hechos(vec![("src/Badge.tsx", BADGE), ("src/Same.tsx", same)]),
        &config(vec![("bin", vec!["src/Same.tsx:Same".to_owned()])]),
    );
    assert!(
        g.strong_edges
            .get("src/Same.tsx:2:Badge")
            .is_some_and(|v| v.contains("src/Badge.tsx:1:Badge")),
        "({{ Badge }}) es uso firme del modulo, fuertes: {:?}",
        g.strong_edges.get("src/Same.tsx:2:Badge")
    );
}

#[test]
fn funcion_con_return_homonimo_queda_firme() {
    let same = "import dynamic from \"next/dynamic\";\n\
                const Badge = dynamic(() => import(\"./Badge\").then(function (m) {\n\
                \treturn m.Badge;\n\
                }));\n\
                export function Same() {\n\
                \treturn <Badge />;\n\
                }\n";
    let g = build(
        &hechos(vec![("src/Badge.tsx", BADGE), ("src/Same.tsx", same)]),
        &config(vec![("bin", vec!["src/Same.tsx:Same".to_owned()])]),
    );
    assert!(
        g.strong_edges
            .get("src/Same.tsx:2:Badge")
            .is_some_and(|v| v.contains("src/Badge.tsx:1:Badge")),
        "function con return es uso firme, fuertes: {:?}",
        g.strong_edges.get("src/Same.tsx:2:Badge")
    );
}

#[test]
fn dos_modulos_con_el_mismo_nombre_solo_va_al_importado() {
    let same = "import dynamic from \"next/dynamic\";\n\
                const Badge = dynamic(() => import(\"./a/Badge\").then((m) => m.Badge));\n\
                export function Same() {\n\
                \treturn <Badge />;\n\
                }\n";
    let g = build(
        &hechos(vec![
            ("src/a/Badge.tsx", BADGE),
            ("src/b/Badge.tsx", BADGE),
            ("src/Same.tsx", same),
        ]),
        &config(vec![("bin", vec!["src/Same.tsx:Same".to_owned()])]),
    );
    assert!(
        g.strong_edges
            .get("src/Same.tsx:2:Badge")
            .is_some_and(|v| v.contains("src/a/Badge.tsx:1:Badge")),
        "el uso va solo al modulo del import(), fuertes: {:?}",
        g.strong_edges.get("src/Same.tsx:2:Badge")
    );
    assert!(
        dead(&g).contains("src/b/Badge.tsx:1:Badge"),
        "la homonima del otro modulo sigue muerta, DEAD trae {:?}",
        dead(&g)
    );
}

#[test]
fn modulo_que_no_exporta_el_nombre_no_revive_a_la_homonima() {
    let same = "import dynamic from \"next/dynamic\";\n\
                const Badge = dynamic(() => import(\"./Vacio\").then((m) => m.Badge));\n\
                export function Same() {\n\
                \treturn <Badge />;\n\
                }\n";
    let vacio = "export function Otro() {\n\treturn 2;\n}\n";
    let g = build(
        &hechos(vec![
            ("src/Badge.tsx", BADGE),
            ("src/Vacio.tsx", vacio),
            ("src/Same.tsx", same),
        ]),
        &config(vec![("bin", vec!["src/Same.tsx:Same".to_owned()])]),
    );
    assert!(
        dead(&g).contains("src/Badge.tsx:1:Badge"),
        "sin export Badge en el modulo importado no hay enlace inventado, DEAD trae {:?}",
        dead(&g)
    );
}

#[test]
fn import_no_literal_no_es_firme() {
    let same = "import dynamic from \"next/dynamic\";\n\
                const Badge = dynamic(() => import(cualquiera).then((m) => m.Badge));\n\
                export function Same() {\n\
                \treturn <Badge />;\n\
                }\n";
    let g = build(
        &hechos(vec![("src/Badge.tsx", BADGE), ("src/Same.tsx", same)]),
        &config(vec![("bin", vec!["src/Same.tsx:Same".to_owned()])]),
    );
    let niveles = g.levels();
    assert!(
        !niveles
            .get("ALIVE_PRODUCT")
            .is_some_and(|v| v.contains("src/Badge.tsx:1:Badge")),
        "sin literal no hay uso firme del componente, niveles: {niveles:?}"
    );
}

#[test]
fn m_tapado_no_llega_al_modulo() {
    let same = "import dynamic from \"next/dynamic\";\n\
                const Badge = dynamic(() => import(\"./Badge\").then((m) => {\n\
                \tconst elegir = (m) => m.Badge;\n\
                \treturn elegir;\n\
                }));\n\
                export function Same() {\n\
                \treturn <Badge />;\n\
                }\n";
    let g = build(
        &hechos(vec![("src/Badge.tsx", BADGE), ("src/Same.tsx", same)]),
        &config(vec![("bin", vec!["src/Same.tsx:Same".to_owned()])]),
    );
    let niveles = g.levels();
    assert!(
        !niveles
            .get("ALIVE_PRODUCT")
            .is_some_and(|v| v.contains("src/Badge.tsx:1:Badge")),
        "el m tapado no es el modulo: sin uso firme, niveles: {niveles:?}"
    );
}

#[test]
fn then_sobre_algo_que_no_es_import_no_es_firme() {
    let same = "import dynamic from \"next/dynamic\";\n\
                const Badge = dynamic(() => promesa.then((m) => m.Badge));\n\
                export function Same() {\n\
                \treturn <Badge />;\n\
                }\n";
    let g = build(
        &hechos(vec![("src/Badge.tsx", BADGE), ("src/Same.tsx", same)]),
        &config(vec![("bin", vec!["src/Same.tsx:Same".to_owned()])]),
    );
    let niveles = g.levels();
    assert!(
        !niveles
            .get("ALIVE_PRODUCT")
            .is_some_and(|v| v.contains("src/Badge.tsx:1:Badge")),
        "algo.then no inventa el enlace, niveles: {niveles:?}"
    );
}

#[test]
fn alias_tsconfig_resuelve_el_modulo() {
    let dir = fixture("then-alias-19ex");
    for (rel, contenido) in [
        (
            "tsconfig.json",
            "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"src/*\"]}}}",
        ),
        ("src/Badge.tsx", BADGE),
    ] {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().expect("rel con padre")).expect("mkdir");
        std::fs::write(p, contenido).expect("write");
    }
    let same = "import dynamic from \"next/dynamic\";\n\
                const Badge = dynamic(() => import(\"@/Badge\").then((m) => m.Badge));\n\
                export function Same() {\n\
                \treturn <Badge />;\n\
                }\n";
    let cfg = config_en(
        &dir,
        vec![("bin", vec!["src/Same.tsx:Same".to_owned()])],
    );
    let g = build(&hechos(vec![("src/Badge.tsx", BADGE), ("src/Same.tsx", same)]), &cfg);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        g.strong_edges
            .get("src/Same.tsx:2:Badge")
            .is_some_and(|v| v.contains("src/Badge.tsx:1:Badge")),
        "el alias @/ se resuelve por tsconfig, fuertes: {:?}",
        g.strong_edges.get("src/Same.tsx:2:Badge")
    );
}
