//! Candados T-RUST-19C (nivel grafo): el alcance desde una entrada de
//! producto no entra a archivos de test, y la resolución TS por nombre
//! respeta las reglas 0 (módulo ES) y 2 (una letra / locales). Los hechos
//! entran por el extractor real (`extract_typescript`) y el grafo se arma
//! con `build`: solo API previa al fix, así que en main caen por aserción
//! sobre aristas/DEAD, no por compilación.

use std::collections::{BTreeMap, BTreeSet};

use mcview_facts::Config;
use mcview_graph::build;

fn config(surfaces: Vec<(&str, Vec<String>)>) -> Config {
    Config {
        name: "fixture".to_owned(),
        root: std::path::PathBuf::from("."),
        language: "typescript".to_owned(),
        root_decorators: BTreeSet::new(),
        route_methods: BTreeSet::new(),
        route_objects: BTreeSet::new(),
        route_object_prefixes: Vec::new(),
        root_dirs: Vec::new(),
        product_dirs: Vec::new(),
        excluded_patterns: Vec::new(),
        ignored_dirs: BTreeSet::new(),
        areas: BTreeMap::from([("test".to_owned(), vec!["tests/".to_owned()])]),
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

fn aristas_de(g: &mcview_graph::Graph, id: &str) -> BTreeSet<String> {
    g.edges.get(id).cloned().unwrap_or_default()
}

// Regla 2 + regla 1: `p` de una letra, definida solo en `x.test.ts` y
// usada sin import desde producto, no se alcanza desde la entrada.
#[test]
fn una_letra_solo_en_test_no_se_alcanza_desde_producto() {
    let g = build(
        &hechos(vec![
            (
                "src/app.ts",
                "export function run(): number {\n\treturn p();\n}\n",
            ),
            (
                "tests/x.test.ts",
                "export function p(): number {\n\treturn 1;\n}\n",
            ),
        ]),
        &config(vec![("raiz", vec!["src/app.ts:run".to_owned()])]),
    );
    let dueno = "src/app.ts:1:run";
    let pe = "tests/x.test.ts:1:p";
    assert!(
        !aristas_de(&g, dueno).contains(pe),
        "`p` sin import no enlaza al test, aristas de {dueno}: {:?}",
        aristas_de(&g, dueno)
    );
    assert!(
        !g.weights.contains_key(&(dueno.to_owned(), pe.to_owned())),
        "`p` tampoco pesa desde producto"
    );
    assert!(
        dead(&g).contains(pe),
        "`p` queda muerta (nadie la alcanza), DEAD trae {:?}",
        dead(&g)
    );
    assert!(
        g.levels()
            .get("ALIVE_PRODUCT")
            .is_some_and(|v| v.contains(dueno)),
        "la entrada de producto sigue viva"
    );
}

// Regla 1 sin sobrematar: lo que el test importa de producto sigue vivo
// mientras producto lo use; y la arista test→producto existe.
#[test]
fn producto_importada_por_test_sigue_viva_si_producto_la_usa() {
    let g = build(
        &hechos(vec![
            (
                "src/lib.ts",
                "export function util(): number {\n\treturn 1;\n}\n",
            ),
            (
                "src/app.ts",
                "import { util } from \"./lib\";\nexport function run(): number {\n\treturn util();\n}\n",
            ),
            (
                "tests/y.test.ts",
                "import { util } from \"../src/lib\";\nexport function prueba(): number {\n\treturn util();\n}\n",
            ),
        ]),
        &config(vec![("raiz", vec!["src/app.ts:run".to_owned()])]),
    );
    let util = "src/lib.ts:1:util";
    let run = "src/app.ts:2:run";
    let prueba = "tests/y.test.ts:2:prueba";
    assert!(
        aristas_de(&g, run).contains(util),
        "producto→producto por import relativo, aristas de {run}: {:?}",
        aristas_de(&g, run)
    );
    assert!(
        aristas_de(&g, prueba).contains(util),
        "test→producto por import relativo queda intacta, aristas de {prueba}: {:?}",
        aristas_de(&g, prueba)
    );
    assert!(
        g.levels()
            .get("ALIVE_PRODUCT")
            .is_some_and(|v| v.contains(util)),
        "`util` vive por su uso en producto aunque el test la importe"
    );
    assert!(
        !dead(&g).contains(util),
        "`util` no muere, DEAD trae {:?}",
        dead(&g)
    );
}

// Regla 0 (M-530): `FormData` usado sin import en un módulo no enlaza con
// la `FormData` de otro archivo.
#[test]
fn formdata_sin_import_no_enlaza_a_otro_archivo() {
    let g = build(
        &hechos(vec![
            (
                "src/otro.ts",
                "export function algo(): number {\n\treturn 0;\n}\n",
            ),
            (
                "src/form.ts",
                "import { algo } from \"./otro\";\nexport function enviar(): number {\n\tconst f = new FormData();\n\treturn algo();\n}\n",
            ),
            (
                "src/b.tsx",
                "export function FormData(): number {\n\treturn 1;\n}\n",
            ),
        ]),
        &config(vec![("raiz", vec!["src/form.ts:enviar".to_owned()])]),
    );
    let enviar = "src/form.ts:2:enviar";
    let ajena = "src/b.tsx:1:FormData";
    assert!(
        !aristas_de(&g, enviar).contains(ajena),
        "sin import no hay arista a la FormData ajena, aristas de {enviar}: {:?}",
        aristas_de(&g, enviar)
    );
    assert!(
        aristas_de(&g, enviar).contains("src/otro.ts:1:algo"),
        "el import relativo sí enlaza, aristas de {enviar}: {:?}",
        aristas_de(&g, enviar)
    );
}

// Regla 0 con scripts: entre archivos sin import/export el nombre global
// sigue resolviendo (el `c.ts` del ticket).
#[test]
fn script_sin_modulo_sigue_resolviendo_por_nombre() {
    let g = build(
        &hechos(vec![
            (
                "src/c.ts",
                "function ayuda(): number {\n\treturn 1;\n}\n",
            ),
            (
                "src/e.ts",
                "function llama(): number {\n\treturn ayuda();\n}\n",
            ),
        ]),
        &config(vec![("raiz", vec!["src/e.ts:llama".to_owned()])]),
    );
    let llama = "src/e.ts:1:llama";
    let ayuda = "src/c.ts:1:ayuda";
    assert!(
        aristas_de(&g, llama).contains(ayuda),
        "script→script por nombre, aristas de {llama}: {:?}",
        aristas_de(&g, llama)
    );
    assert!(
        g.levels()
            .get("ALIVE_PRODUCT")
            .is_some_and(|v| v.contains(ayuda)),
        "`ayuda` vive por su uso en el script"
    );
}

// Regla 0 con ambientales: `declare global { function h }` resuelve desde
// un módulo que nunca la importa.
#[test]
fn global_ambiental_resuelve_desde_modulo_sin_import() {
    let g = build(
        &hechos(vec![
            (
                "src/global.d.ts",
                "declare global {\n\tfunction h(): void;\n}\n",
            ),
            (
                "src/otro.ts",
                "export function algo(): number {\n\treturn 0;\n}\n",
            ),
            (
                "src/app.ts",
                "import { algo } from \"./otro\";\nexport function corre(): number {\n\th();\n\treturn algo();\n}\n",
            ),
        ]),
        &config(vec![("raiz", vec!["src/app.ts:corre".to_owned()])]),
    );
    let corre = "src/app.ts:2:corre";
    let hache = "src/global.d.ts:2:h";
    assert!(
        aristas_de(&g, corre).contains(hache),
        "`h` ambiental enlaza sin import, aristas de {corre}: {:?}",
        aristas_de(&g, corre)
    );
    assert!(
        g.levels()
            .get("ALIVE_PRODUCT")
            .is_some_and(|v| v.contains(hache)),
        "`h` vive por su uso desde producto"
    );
}
