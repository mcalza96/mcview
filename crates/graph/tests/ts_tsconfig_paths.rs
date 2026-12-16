//! Candados T-RUST-19B (nivel grafo): el import estático no relativo se
//! resuelve contra `tsconfig.json`/`jsconfig.json` (`paths`, `baseUrl`,
//! `extends`, tsconfig más cercano en monorepos) y la arista va solo al
//! símbolo importado de ESE archivo. Los hechos entran por el extractor
//! real (`extract_typescript`) y el grafo se arma con `build`: solo API
//! previa al fix, así que en main caen por aserción sobre DEAD/aristas,
//! no por compilación.
//!
//! Fixtures con nombres inventados que replican el patrón del ticket: una
//! página que importa `{ f }` desde `@/lib/a` con otra `f` en `lib/b`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mcview_facts::Config;
use mcview_graph::build;

const PAGE: &str = "import { f } from \"@/lib/a\";\n\
                    export function page() {\n\
                    \treturn f();\n\
                    }\n";
const LIB_A: &str = "export function f() {\n\treturn 1;\n}\n";
const LIB_B: &str = "export function f() {\n\treturn 2;\n}\n";
const TSCONFIG_ARROBA_SRC: &str =
    "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"src/*\"]}}}";
const TSCONFIG_BASEURL_SRC: &str =
    "{\"compilerOptions\": {\"baseUrl\": \"src\", \"paths\": {\"@/*\": [\"*\"]}}}";

fn arbol(nom: &str, ficheros: Vec<(&str, &str)>) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-19b-{nom}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (rel, contenido) in ficheros {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().expect("rel con padre")).expect("mkdir");
        std::fs::write(p, contenido).expect("write");
    }
    dir
}

fn config(dir: &PathBuf, surfaces: Vec<(&str, Vec<String>)>) -> Config {
    Config {
        name: "fixture".to_owned(),
        root: dir.clone(),
        language: "typescript".to_owned(),
        root_decorators: BTreeSet::new(),
        route_methods: BTreeSet::new(),
        route_objects: BTreeSet::new(),
        route_object_prefixes: Vec::new(),
        plugin_entrypoints: Default::default(),
        root_dirs: Vec::new(),
        product_dirs: Vec::new(),
        external_dirs: Vec::new(),
        excluded_patterns: Vec::new(),
        ignored_dirs: BTreeSet::new(),
        areas: BTreeMap::new(),
        modules: BTreeMap::new(),
        crosscutting_modules: Vec::new(),
        exclude_duplicates: Vec::new(),
        seams: toml::Value::Table(Default::default()),
        services: toml::Value::Table(Default::default()),
        observability: Vec::new(),
        transport: Vec::new(),
        locks: Vec::new(),
        surfaces: surfaces
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
        dispatch: toml::Value::Table(Default::default()),
        min_statements: 4,
        min_statements_block: 3,
        jaccard_threshold: 0.80,
        primitives: Default::default(),
        generated_dirs: mcview_facts::generated::DEFAULT_GENERATED_DIRS
            .iter()
            .map(|s| s.to_string())
            .collect(),
        generated_files: mcview_facts::generated::DEFAULT_GENERATED_FILES
            .iter()
            .map(|s| s.to_string())
            .collect(),
        ..Default::default()
    }
}

fn hechos(ficheros: Vec<(&str, &str)>) -> BTreeMap<String, mcview_facts::FileFacts> {
    ficheros
        .into_iter()
        .map(|(rel, src)| {
            let f = mcview_extract::extract_typescript(src)
                .unwrap_or_else(|| panic!("{rel}: el extractor no dio hechos"));
            (rel.to_owned(), f)
        })
        .collect()
}

fn dead(g: &mcview_graph::Graph) -> BTreeSet<String> {
    g.levels()
        .get("DEAD_CANDIDATE")
        .cloned()
        .unwrap_or_default()
}

fn solo_a_lib_a(g: &mcview_graph::Graph, pagina: &str, a: &str, b: &str) {
    let dueno = format!("{pagina}:2:page");
    let id_a = format!("{a}:1:f");
    let id_b = format!("{b}:1:f");
    // La arista del dueño va solo a lib/a (en main cae al pase por nombre
    // y abraza a ambas: rojo por aserción).
    let aristas: BTreeSet<String> = g.edges.get(&dueno).cloned().unwrap_or_default();
    assert_eq!(
        aristas,
        BTreeSet::from([id_a.clone()]),
        "arista solo a lib/a, aristas de {dueno}: {aristas:?}"
    );
    assert!(
        g.strong_edges
            .get(&dueno)
            .is_some_and(|v| v.contains(&id_a)),
        "destino único ⇒ arista firme, fuertes de {dueno}: {:?}",
        g.strong_edges.get(&dueno)
    );
    let muertos = dead(g);
    assert!(
        !muertos.contains(&id_a),
        "lib/a vive, DEAD trae {muertos:?}"
    );
    assert!(
        muertos.contains(&id_b),
        "la homónima de lib/b sigue DEAD, DEAD trae {muertos:?}"
    );
}

#[test]
fn arroba_paths_resuelve_solo_a_lib_a() {
    let dir = arbol(
        "arroba",
        vec![
            ("tsconfig.json", TSCONFIG_ARROBA_SRC),
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = build(
        &hechos(vec![
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ]),
        &config(&dir, vec![("bin", vec!["src/app/page.tsx:page".to_owned()])]),
    );
    solo_a_lib_a(&g, "src/app/page.tsx", "src/lib/a.ts", "src/lib/b.ts");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn base_url_como_raiz_de_paths() {
    // `baseUrl: "src"` + `@/*: ["*"]`: el substituto cuelga del baseUrl.
    // En main no hay tsconfig que valga y cae al pase por nombre.
    let dir = arbol(
        "baseurl",
        vec![
            ("tsconfig.json", TSCONFIG_BASEURL_SRC),
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = build(
        &hechos(vec![
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ]),
        &config(&dir, vec![("bin", vec!["src/app/page.tsx:page".to_owned()])]),
    );
    solo_a_lib_a(&g, "src/app/page.tsx", "src/lib/a.ts", "src/lib/b.ts");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn extends_hereda_paths_de_la_base() {
    // La hija no define `paths`: hereda los de la base vía `extends`.
    let dir = arbol(
        "extends",
        vec![
            ("base.json", TSCONFIG_ARROBA_SRC),
            ("tsconfig.json", "{\"extends\": \"./base.json\"}"),
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = build(
        &hechos(vec![
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ]),
        &config(&dir, vec![("bin", vec!["src/app/page.tsx:page".to_owned()])]),
    );
    solo_a_lib_a(&g, "src/app/page.tsx", "src/lib/a.ts", "src/lib/b.ts");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sin_tsconfig_igual_que_hoy() {
    // Candado de no-regresión: sin tsconfig aplicable el `@/` cae al pase
    // por nombre (vale en main y con el fix; fija lo que NO cambia).
    let dir = arbol(
        "sints",
        vec![
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = build(
        &hechos(vec![
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ]),
        &config(&dir, vec![("bin", vec!["src/app/page.tsx:page".to_owned()])]),
    );
    let dueno = "src/app/page.tsx:2:page".to_owned();
    let aristas: BTreeSet<String> = g.edges.get(&dueno).cloned().unwrap_or_default();
    assert!(
        aristas.contains("src/lib/a.ts:1:f") && aristas.contains("src/lib/b.ts:1:f"),
        "sin tsconfig el nombre abraza a ambas, aristas: {aristas:?}"
    );
    let muertos = dead(&g);
    assert!(
        !muertos.contains("src/lib/b.ts:1:f"),
        "sin tsconfig la homónima sigue viva, DEAD trae {muertos:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn monorepo_tsconfig_mas_cercano_manda() {
    // El tsconfig del paquete (`packages/web`, cortado por su
    // `package.json`) gana al de la raíz aunque ambos mapeen `@/*`.
    let dir = arbol(
        "monorepo",
        vec![
            (
                "tsconfig.json",
                "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"otro/*\"]}}}",
            ),
            ("otro/lib/a.ts", LIB_A),
            ("packages/web/package.json", "{}\n"),
            (
                "packages/web/tsconfig.json",
                "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"src/*\"]}}}",
            ),
            ("packages/web/src/app/page.tsx", PAGE),
            ("packages/web/src/lib/a.ts", LIB_A),
            ("packages/web/src/lib/b.ts", LIB_B),
        ],
    );
    let g = build(
        &hechos(vec![
            ("packages/web/src/app/page.tsx", PAGE),
            ("packages/web/src/lib/a.ts", LIB_A),
            ("packages/web/src/lib/b.ts", LIB_B),
            ("otro/lib/a.ts", LIB_A),
        ]),
        &config(
            &dir,
            vec![(
                "bin",
                vec!["packages/web/src/app/page.tsx:page".to_owned()],
            )],
        ),
    );
    solo_a_lib_a(
        &g,
        "packages/web/src/app/page.tsx",
        "packages/web/src/lib/a.ts",
        "packages/web/src/lib/b.ts",
    );
    let muertos = dead(&g);
    assert!(
        muertos.contains("otro/lib/a.ts:1:f"),
        "el señuelo de la raíz no revive, DEAD trae {muertos:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ciclo_de_extends_no_cuelga_y_cae_al_nombre() {
    // `a ⇄ b` sin `paths` en la cadena: la resolución corta el ciclo y cae
    // al pase por nombre (vale en main y con el fix; el punto es que
    // termina).
    let dir = arbol(
        "ciclo",
        vec![
            ("tsconfig.json", "{\"extends\": \"./mid.json\"}"),
            ("mid.json", "{\"extends\": \"./tsconfig.json\"}"),
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = build(
        &hechos(vec![
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ]),
        &config(&dir, vec![("bin", vec!["src/app/page.tsx:page".to_owned()])]),
    );
    let muertos = dead(&g);
    assert!(
        !muertos.contains("src/lib/b.ts:1:f"),
        "ciclo cortado ⇒ como hoy, ambas vivas, DEAD trae {muertos:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
