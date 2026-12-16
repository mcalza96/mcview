//! Candados T-RUST-19AP (nivel grafo, alias `#` de `package.json`): el
//! import subpath (`#lib/…`, con condiciones `source`/`default`) resuelve
//! al archivo fuente y lo importado queda vivo. Los hechos entran por el
//! extractor real y el grafo se arma con `build` sobre un árbol temporal
//! con `package.json`: solo API previa al fix, así que en main caen por
//! aserción sobre DEAD/aristas, no por compilación.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mcview_facts::Config;
use mcview_graph::build;

const LIB_A: &str = "export function f() {\n\treturn 1;\n}\n";
const LIB_B: &str = "export function f() {\n\treturn 2;\n}\n";

fn arbol(nom: &str, ficheros: Vec<(&str, &str)>) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-19ap-{nom}-{}", std::process::id()));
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
    let aristas: BTreeSet<String> = g.edges.get(&dueno).cloned().unwrap_or_default();
    assert_eq!(
        aristas,
        BTreeSet::from([id_a.clone()]),
        "arista solo a lib/a, aristas de {dueno}: {aristas:?}"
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

// (d) `"imports": { "#lib/*": "./src/lib/*" }` + import ⇒ f de lib/a viva.
#[test]
fn imports_simple_resuelve_al_archivo_fuente() {
    const PAGE: &str = "import { f } from \"#lib/a.ts\";\n\
                        export function page() {\n\
                        \treturn f();\n\
                        }\n";
    let dir = arbol(
        "simple",
        vec![
            ("package.json", "{\"imports\": {\"#lib/*\": \"./src/lib/*\"}}\n"),
            ("src/app/page.ts", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = build(
        &hechos(vec![
            ("src/app/page.ts", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ]),
        &config(&dir, vec![("bin", vec!["src/app/page.ts:page".to_owned()])]),
    );
    solo_a_lib_a(&g, "src/app/page.ts", "src/lib/a.ts", "src/lib/b.ts");
    let _ = std::fs::remove_dir_all(&dir);
}

// (e) condiciones `{ "source": "./src/*.ts", "default": "./dist/*.js" }` ⇒
// resuelve a `src` (la fuente), no al compilado.
#[test]
fn imports_con_condiciones_prefiere_la_fuente() {
    const PAGE: &str = "import { f } from \"#lib/a.ts\";\n\
                        export function page() {\n\
                        \treturn f();\n\
                        }\n";
    let dir = arbol(
        "cond",
        vec![
            (
                "package.json",
                "{\"imports\": {\"#lib/*\": {\"source\": \"./src/lib/*\", \"default\": \"./dist/lib/*\"}}}\n",
            ),
            ("src/app/page.ts", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
            ("dist/lib/a.js", LIB_A),
        ],
    );
    let g = build(
        &hechos(vec![
            ("src/app/page.ts", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ]),
        &config(&dir, vec![("bin", vec!["src/app/page.ts:page".to_owned()])]),
    );
    solo_a_lib_a(&g, "src/app/page.ts", "src/lib/a.ts", "src/lib/b.ts");
    let _ = std::fs::remove_dir_all(&dir);
}

// (f) la reexportación `export { f } from '#lib/a.ts'` también cuenta.
#[test]
fn reexport_desde_alias_resuelve_al_dueno() {
    const BARREL: &str = "export { f } from \"#lib/a.ts\";\n";
    const PAGE: &str = "import { f } from \"./barrel.ts\";\n\
                        export function page() {\n\
                        \treturn f();\n\
                        }\n";
    let dir = arbol(
        "reexp",
        vec![
            ("package.json", "{\"imports\": {\"#lib/*\": \"./src/lib/*\"}}\n"),
            ("src/app/page.ts", PAGE),
            ("src/app/barrel.ts", BARREL),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = build(
        &hechos(vec![
            ("src/app/page.ts", PAGE),
            ("src/app/barrel.ts", BARREL),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ]),
        &config(&dir, vec![("bin", vec!["src/app/page.ts:page".to_owned()])]),
    );
    solo_a_lib_a(&g, "src/app/page.ts", "src/lib/a.ts", "src/lib/b.ts");
    let _ = std::fs::remove_dir_all(&dir);
}
