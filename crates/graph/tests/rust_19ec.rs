//! T-RUST-19EC: un nombre importado de otro crate no apunta a un homónimo
//! del proyecto.
//!
//! Filas del Why (issue 232), en workspace temporal en disco (`crates/*`
//! con `Cargo.toml` por crate, para que el contexto de crates del grafo
//! (`RsCtx`) y la lectura de fuentes del llamante trabajen como en un
//! proyecto real):
//!
//! 1. `use serde_json::{Value, json}` + `json!(…)` no enlaza a la `fn json`
//!    privada homónima de otro crate; una macro del proyecto llamada
//!    `json` sí recibe la arista de su invocación.
//! 2. `use gpui_sim::{Task as Gt}` (crate del workspace que no define
//!    `Task` en lo analizado) no enlaza al `Task` homónimo de otro crate,
//!    ni en posición de tipo; con el `use` apuntando al símbolo del
//!    proyecto, la arista es firme.
//! 3. `ChangeKind::Delete` resuelve por `ChangeKind`, nunca a un símbolo
//!    homónimo `Delete` del mismo crate.
//! 4. Un símbolo privado no recibe aristas desde otro crate (comparado
//!    con su gemelo `pub`, que sí las recibe).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mcview_extract::extract_rust_for_path;
use mcview_facts::{Config, FileFacts};
use mcview_graph::{build, Graph};

fn config(root: PathBuf, superficie: (&str, &str)) -> Config {
    Config {
        name: "fixture".to_owned(),
        root,
        language: "rust".to_owned(),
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
        surfaces: BTreeMap::from([(
            superficie.0.to_owned(),
            vec![superficie.1.to_owned()],
        )]),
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
        latency_sinks: Default::default(),
    }
}

/// Escribe un workspace temporal y devuelve (dir, grafo). `superficie` es
/// el `bin`→objetivo de la config (p. ej. `crates/app19ec/src/main.rs:
/// arrancar`).
fn workspace(nombre: &str, files: &[(&str, &str)], superficie: (&str, &str)) -> (PathBuf, Graph) {
    let d = std::env::temp_dir().join(format!("mcview-19ec-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    for (p, t) in files {
        let path = d.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, t).unwrap();
    }
    let mut map: BTreeMap<String, FileFacts> = BTreeMap::new();
    for (p, t) in files {
        if p.ends_with(".rs") {
            let f = extract_rust_for_path(p, t)
                .unwrap_or_else(|| panic!("{p}: el fixture parsea"));
            map.insert((*p).to_owned(), f);
        }
    }
    let g = build(&map, &config(d.clone(), superficie));
    (d, g)
}

fn id_de(g: &Graph, rel: &str, nombre: &str) -> String {
    g.symbols
        .values()
        .find(|s| s.file == rel && s.name == nombre)
        .unwrap_or_else(|| panic!("sin símbolo {nombre} en {rel}"))
        .id()
}

fn aristas(g: &Graph, src: &str) -> BTreeSet<String> {
    g.edges.get(src).cloned().unwrap_or_default()
}

fn firmes(g: &Graph, src: &str) -> BTreeSet<String> {
    g.strong_edges.get(src).cloned().unwrap_or_default()
}

const RAIZ: &str = "[workspace]\nmembers = [\"crates/app19ec\", \"crates/homecrate19ec\", \"crates/gpui19ec\"]\nresolver = \"2\"\n";
const HOMECRATE_TOML: &str = "[package]\nname = \"homecrate19ec\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n";
const GPUI_TOML: &str = "[package]\nname = \"gpui19ec\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n";

fn app_toml(deps: &str) -> String {
    format!("[package]\nname = \"app19ec\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n{deps}")
}

// 1a. `json!` importado de un crate externo no enlaza a la `fn json`
// privada homónima del proyecto.
#[test]
fn macro_importada_no_enlaza_a_fn_homonima() {
    let app = app_toml("homecrate19ec = { path = \"../homecrate19ec\" }\nserde_json = \"1\"\n");
    let (_d, g) = workspace(
        "macroext",
        &[
            ("Cargo.toml", RAIZ),
            ("crates/homecrate19ec/Cargo.toml", HOMECRATE_TOML),
            ("crates/gpui19ec/Cargo.toml", GPUI_TOML),
            ("crates/app19ec/Cargo.toml", app.as_str()),
            (
                "crates/homecrate19ec/src/lib.rs",
                "fn json(x: u32) -> u32 {\n    x + 1\n}\n\npub fn usa_json_real() -> u32 {\n    json(1)\n}\n",
            ),
            ("crates/gpui19ec/src/lib.rs", "pub fn nada19ec() -> u32 {\n    1\n}\n"),
            (
                "crates/app19ec/src/main.rs",
                "use serde_json::{Value, json};\n\npub fn arrancar() -> u32 {\n    let _v: Option<Value> = None;\n    let _j = json!({\"a\": 1});\n    1\n}\n\nfn main() {\n    arrancar();\n}\n",
            ),
        ],
        ("bin", "crates/app19ec/src/main.rs:arrancar"),
    );
    let src = id_de(&g, "crates/app19ec/src/main.rs", "arrancar");
    let dst = id_de(&g, "crates/homecrate19ec/src/lib.rs", "json");
    assert!(
        !aristas(&g, &src).contains(&dst),
        "json! de serde_json no enlaza a la fn homónima: {:?}",
        aristas(&g, &src)
    );
}

// 1b. Una macro del proyecto llamada `json` recibe la arista de `json!`
// (y el extractor la marca como macro, no como función).
#[test]
fn macro_del_proyecto_recibe_su_invocacion() {
    let app = app_toml("homecrate19ec = { path = \"../homecrate19ec\" }\n");
    let (_d, g) = workspace(
        "macropropia",
        &[
            ("Cargo.toml", RAIZ),
            ("crates/homecrate19ec/Cargo.toml", HOMECRATE_TOML),
            ("crates/gpui19ec/Cargo.toml", GPUI_TOML),
            ("crates/app19ec/Cargo.toml", app.as_str()),
            (
                "crates/homecrate19ec/src/lib.rs",
                "macro_rules! json {\n    ($x:expr) => {\n        $x\n    };\n}\n",
            ),
            ("crates/gpui19ec/src/lib.rs", "pub fn nada19ec() -> u32 {\n    1\n}\n"),
            (
                "crates/app19ec/src/main.rs",
                "pub fn arrancar() -> u32 {\n    json!(41) + 1\n}\n\nfn main() {\n    arrancar();\n}\n",
            ),
        ],
        ("bin", "crates/app19ec/src/main.rs:arrancar"),
    );
    let macro_id = id_de(&g, "crates/homecrate19ec/src/lib.rs", "json");
    assert_eq!(
        g.symbols[&macro_id].kind, "macro",
        "macro_rules! se marca macro, no función"
    );
    let src = id_de(&g, "crates/app19ec/src/main.rs", "arrancar");
    assert!(
        aristas(&g, &src).contains(&macro_id),
        "json! enlaza a la macro del proyecto: {:?}",
        aristas(&g, &src)
    );
}

// 2a. `Task` traído con llaves y alias de un crate del workspace que no
// lo define en lo analizado: sin arista al homónimo, ni en tipo.
#[test]
fn task_de_otro_crate_no_enlaza_al_homonimo() {
    let app = app_toml(
        "homecrate19ec = { path = \"../homecrate19ec\" }\ngpui19ec = { path = \"../gpui19ec\" }\n",
    );
    let (_d, g) = workspace(
        "taskext",
        &[
            ("Cargo.toml", RAIZ),
            ("crates/homecrate19ec/Cargo.toml", HOMECRATE_TOML),
            ("crates/gpui19ec/Cargo.toml", GPUI_TOML),
            ("crates/app19ec/Cargo.toml", app.as_str()),
            (
                "crates/homecrate19ec/src/lib.rs",
                "pub struct Task;\n",
            ),
            (
                "crates/gpui19ec/src/lib.rs",
                "pub fn nada19ec() -> u32 {\n    1\n}\n",
            ),
            (
                "crates/app19ec/src/main.rs",
                "use gpui19ec::{nada19ec, Task as Gt};\n\npub fn arrancar() -> u32 {\n    let _t: Option<Gt> = None;\n    nada19ec()\n}\n\nfn main() {\n    arrancar();\n}\n",
            ),
        ],
        ("bin", "crates/app19ec/src/main.rs:arrancar"),
    );
    let src = id_de(&g, "crates/app19ec/src/main.rs", "arrancar");
    let dst = id_de(&g, "crates/homecrate19ec/src/lib.rs", "Task");
    assert!(
        !aristas(&g, &src).contains(&dst),
        "Task de gpui19ec no enlaza al homónimo: {:?}",
        aristas(&g, &src)
    );
}

// 2b. Con el `use` apuntando al símbolo del proyecto, la arista es firme.
#[test]
fn task_del_proyecto_recibe_arista_firme() {
    let app = app_toml("homecrate19ec = { path = \"../homecrate19ec\" }\n");
    let (_d, g) = workspace(
        "taskpropia",
        &[
            ("Cargo.toml", RAIZ),
            ("crates/homecrate19ec/Cargo.toml", HOMECRATE_TOML),
            ("crates/gpui19ec/Cargo.toml", GPUI_TOML),
            ("crates/app19ec/Cargo.toml", app.as_str()),
            (
                "crates/homecrate19ec/src/lib.rs",
                "pub struct Task;\n",
            ),
            ("crates/gpui19ec/src/lib.rs", "pub fn nada19ec() -> u32 {\n    1\n}\n"),
            (
                "crates/app19ec/src/main.rs",
                "use homecrate19ec::Task;\n\npub fn arrancar() -> u32 {\n    let _t: Option<Task> = None;\n    1\n}\n\nfn main() {\n    arrancar();\n}\n",
            ),
        ],
        ("bin", "crates/app19ec/src/main.rs:arrancar"),
    );
    let src = id_de(&g, "crates/app19ec/src/main.rs", "arrancar");
    let dst = id_de(&g, "crates/homecrate19ec/src/lib.rs", "Task");
    assert!(
        firmes(&g, &src).contains(&dst),
        "use al símbolo del proyecto es firme: débiles {:?}",
        aristas(&g, &src)
    );
}

// 3. `ChangeKind::Delete` resuelve por `ChangeKind` (sitio calificador),
// nunca al símbolo homónimo `Delete` del mismo crate.
#[test]
fn variante_resuelve_por_el_tipo_no_por_el_homonimo() {
    let (_d, g) = workspace(
        "variante",
        &[
            ("Cargo.toml", RAIZ),
            ("crates/homecrate19ec/Cargo.toml", HOMECRATE_TOML),
            ("crates/gpui19ec/Cargo.toml", GPUI_TOML),
            (
                "crates/app19ec/Cargo.toml",
                app_toml("homecrate19ec = { path = \"../homecrate19ec\" }\n").as_str(),
            ),
            (
                "crates/homecrate19ec/src/lib.rs",
                "pub mod otro;\n\npub enum ChangeKind {\n    Delete,\n    Create,\n}\n",
            ),
            (
                "crates/homecrate19ec/src/otro.rs",
                "pub struct Delete;\n",
            ),
            (
                "crates/homecrate19ec/src/uso.rs",
                "use crate::ChangeKind;\n\npub fn arrancar() -> u32 {\n    let _d = ChangeKind::Delete;\n    1\n}\n",
            ),
        ],
        ("bin", "crates/homecrate19ec/src/uso.rs:arrancar"),
    );
    let src = id_de(&g, "crates/homecrate19ec/src/uso.rs", "arrancar");
    let homonimo = id_de(&g, "crates/homecrate19ec/src/otro.rs", "Delete");
    let tipo = id_de(&g, "crates/homecrate19ec/src/lib.rs", "ChangeKind");
    assert!(
        !aristas(&g, &src).contains(&homonimo),
        "ChangeKind::Delete no enlaza al struct homónimo: {:?}",
        aristas(&g, &src)
    );
    assert!(
        aristas(&g, &src).contains(&tipo),
        "ChangeKind::Delete sí usa a ChangeKind: {:?}",
        aristas(&g, &src)
    );
}

// 4. Un símbolo privado no recibe aristas desde otro crate; su gemelo
// `pub` sí.
#[test]
fn privado_no_recibe_aristas_de_otro_crate() {
    let app = app_toml("homecrate19ec = { path = \"../homecrate19ec\" }\n");
    let (_d, g) = workspace(
        "privado",
        &[
            ("Cargo.toml", RAIZ),
            ("crates/homecrate19ec/Cargo.toml", HOMECRATE_TOML),
            ("crates/gpui19ec/Cargo.toml", GPUI_TOML),
            ("crates/app19ec/Cargo.toml", app.as_str()),
            (
                "crates/homecrate19ec/src/lib.rs",
                "fn secreto19ec() -> u32 {\n    1\n}\n\npub fn publica19ec() -> u32 {\n    2\n}\n",
            ),
            ("crates/gpui19ec/src/lib.rs", "pub fn nada19ec() -> u32 {\n    1\n}\n"),
            (
                "crates/app19ec/src/main.rs",
                "pub fn arrancar() -> u32 {\n    secreto19ec() + publica19ec()\n}\n\nfn main() {\n    arrancar();\n}\n",
            ),
        ],
        ("bin", "crates/app19ec/src/main.rs:arrancar"),
    );
    let src = id_de(&g, "crates/app19ec/src/main.rs", "arrancar");
    let privado = id_de(&g, "crates/homecrate19ec/src/lib.rs", "secreto19ec");
    let publica = id_de(&g, "crates/homecrate19ec/src/lib.rs", "publica19ec");
    assert!(
        !aristas(&g, &src).contains(&privado),
        "la privada no recibe arista cross-crate: {:?}",
        aristas(&g, &src)
    );
    assert!(
        aristas(&g, &src).contains(&publica),
        "la pública sí recibe su arista: {:?}",
        aristas(&g, &src)
    );
}
