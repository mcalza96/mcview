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
        g.symbols[&macro_id].kind, "function",
        "macro_rules! sigue marcándose function (kind público estable)"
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

// --- Devolución 1 -------------------------------------------------------

const INNER_TOML: &str = "[package]\nname = \"inner19ec\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n";
const FACADE_TOML: &str = "[package]\nname = \"facade19ec\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ninner19ec = { path = \"../inner19ec\" }\n";

fn facade_app_toml() -> String {
    app_toml("facade19ec = { path = \"../facade19ec\" }\n")
}

// A. `facade` reexporta con glob lo de `inner`; `app` usa el nombre vía facade.
#[test]
fn reexport_glob_entre_crates_conserva_el_uso() {
    let (_d, g) = workspace(
        "reexportglob",
        &[
            ("Cargo.toml", RAIZ),
            ("crates/homecrate19ec/Cargo.toml", HOMECRATE_TOML),
            ("crates/gpui19ec/Cargo.toml", GPUI_TOML),
            ("crates/inner19ec/Cargo.toml", INNER_TOML),
            ("crates/facade19ec/Cargo.toml", FACADE_TOML),
            ("crates/app19ec/Cargo.toml", facade_app_toml().as_str()),
            ("crates/inner19ec/src/lib.rs", "pub mod deep;\n"),
            ("crates/inner19ec/src/deep.rs", "pub struct GlobThing19ec;\n"),
            ("crates/facade19ec/src/lib.rs", "pub use inner19ec::deep::*;\n"),
            (
                "crates/app19ec/src/main.rs",
                "use facade19ec::GlobThing19ec;\n\npub fn arrancar() -> u32 {\n    let _t: Option<GlobThing19ec> = None;\n    1\n}\n\nfn main() {\n    arrancar();\n}\n",
            ),
        ],
        ("bin", "crates/app19ec/src/main.rs:arrancar"),
    );
    let src = id_de(&g, "crates/app19ec/src/main.rs", "arrancar");
    let dst = id_de(&g, "crates/inner19ec/src/deep.rs", "GlobThing19ec");
    assert!(
        aristas(&g, &src).contains(&dst),
        "GlobThing reexportado vía facade conserva su uso: {:?}",
        aristas(&g, &src)
    );
}

// B. `facade` reexporta el módulo `shapes` de `inner`; `app` trae el trait
// vía `shapes::` y llama a su método por receptor.
#[test]
fn reexport_modulo_trait_y_metodo_conservan_su_uso() {
    let (_d, g) = workspace(
        "reexportmod",
        &[
            ("Cargo.toml", RAIZ),
            ("crates/homecrate19ec/Cargo.toml", HOMECRATE_TOML),
            ("crates/gpui19ec/Cargo.toml", GPUI_TOML),
            ("crates/inner19ec/Cargo.toml", INNER_TOML),
            ("crates/facade19ec/Cargo.toml", FACADE_TOML),
            ("crates/app19ec/Cargo.toml", facade_app_toml().as_str()),
            ("crates/inner19ec/src/lib.rs", "pub mod shapes;\n"),
            (
                "crates/inner19ec/src/shapes.rs",
                "pub trait DrawThing19ec {\n    fn draw_it19ec(&self) -> u32;\n}\n\npub struct Cuadrito19ec;\n\nimpl DrawThing19ec for Cuadrito19ec {\n    fn draw_it19ec(&self) -> u32 {\n        1\n    }\n}\n",
            ),
            ("crates/facade19ec/src/lib.rs", "pub use inner19ec::shapes;\n"),
            (
                "crates/app19ec/src/main.rs",
                "use facade19ec::shapes;\nuse shapes::DrawThing19ec;\n\npub fn arrancar(q: &dyn DrawThing19ec) -> u32 {\n    q.draw_it19ec()\n}\n",
            ),
        ],
        ("bin", "crates/app19ec/src/main.rs:arrancar"),
    );
    let src = id_de(&g, "crates/app19ec/src/main.rs", "arrancar");
    let trait_id = id_de(&g, "crates/inner19ec/src/shapes.rs", "DrawThing19ec");
    let metodos: Vec<String> = g
        .symbols
        .values()
        .filter(|s| s.file == "crates/inner19ec/src/shapes.rs" && s.name == "draw_it19ec")
        .map(|s| s.id())
        .collect();
    assert!(
        aristas(&g, &src).contains(&trait_id),
        "el trait reexportado vía shapes conserva su uso: {:?}",
        aristas(&g, &src)
    );
    assert!(
        metodos.iter().any(|m| aristas(&g, &src).contains(m)),
        "el método del trait reexportado conserva su uso: {:?} vs {:?}",
        metodos,
        aristas(&g, &src)
    );
}

// C. En el mismo crate: la raíz reexporta `base::raiz` y otro archivo llega
// por `crate::raiz::…`.
#[test]
fn reexport_en_el_mismo_crate_conserva_el_uso() {
    let (_d, g) = workspace(
        "reexportintra",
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
                "pub mod base;\npub mod uso;\npub(crate) use base::raiz;\n",
            ),
            (
                "crates/homecrate19ec/src/base.rs",
                "pub mod raiz {\n    pub const CONSTANTE19EC: u32 = 1;\n    pub fn funcion19ec() -> u32 {\n        1\n    }\n}\n",
            ),
            (
                "crates/homecrate19ec/src/uso.rs",
                "use crate::raiz::funcion19ec;\n\npub fn arrancar() -> u32 {\n    funcion19ec() + crate::raiz::CONSTANTE19EC\n}\n",
            ),
        ],
        ("bin", "crates/homecrate19ec/src/uso.rs:arrancar"),
    );
    let src = id_de(&g, "crates/homecrate19ec/src/uso.rs", "arrancar");
    let funcion = id_de(&g, "crates/homecrate19ec/src/base.rs", "funcion19ec");
    let constante = id_de(&g, "crates/homecrate19ec/src/base.rs", "CONSTANTE19EC");
    assert!(
        aristas(&g, &src).contains(&funcion),
        "funcion vía crate::raiz conserva su uso: {:?}",
        aristas(&g, &src)
    );
    assert!(
        aristas(&g, &src).contains(&constante),
        "CONSTANTE vía crate::raiz conserva su uso: {:?}",
        aristas(&g, &src)
    );
}

// D. `facade` reexporta una macro de `inner`; `app` la invoca vía facade.
#[test]
fn reexport_de_macro_conserva_su_invocacion() {
    let (_d, g) = workspace(
        "reexportmacro",
        &[
            ("Cargo.toml", RAIZ),
            ("crates/homecrate19ec/Cargo.toml", HOMECRATE_TOML),
            ("crates/gpui19ec/Cargo.toml", GPUI_TOML),
            ("crates/inner19ec/Cargo.toml", INNER_TOML),
            ("crates/facade19ec/Cargo.toml", FACADE_TOML),
            ("crates/app19ec/Cargo.toml", facade_app_toml().as_str()),
            (
                "crates/inner19ec/src/lib.rs",
                "#[macro_export]\nmacro_rules! say_thing19ec {\n    () => {\n        1\n    };\n}\n",
            ),
            (
                "crates/facade19ec/src/lib.rs",
                "pub use inner19ec::say_thing19ec;\n",
            ),
            (
                "crates/app19ec/src/main.rs",
                "use facade19ec::say_thing19ec;\n\npub fn arrancar() -> u32 {\n    say_thing19ec!()\n}\n\nfn main() {\n    arrancar();\n}\n",
            ),
        ],
        ("bin", "crates/app19ec/src/main.rs:arrancar"),
    );
    let src = id_de(&g, "crates/app19ec/src/main.rs", "arrancar");
    let dst = id_de(&g, "crates/inner19ec/src/lib.rs", "say_thing19ec");
    assert!(
        aristas(&g, &src).contains(&dst),
        "la invocación enlaza a la macro reexportada: {:?}",
        aristas(&g, &src)
    );
}

// 2a. `extdep.workspace = true`: el crate externo no está en el árbol.
#[test]
fn tarea_de_extdep_workspace_no_enlaza_al_homonimo() {
    let app = app_toml(
        "homecrate19ec = { path = \"../homecrate19ec\" }\nextdep.workspace = true\n",
    );
    let raiz = "[workspace]\nmembers = [\"crates/app19ec\", \"crates/homecrate19ec\"]\nresolver = \"2\"\n\n[workspace.dependencies]\nextdep = { path = \"../extdep-no-analizado\" }\n";
    let (_d, g) = workspace(
        "extdepws",
        &[
            ("Cargo.toml", raiz),
            ("crates/homecrate19ec/Cargo.toml", HOMECRATE_TOML),
            ("crates/gpui19ec/Cargo.toml", GPUI_TOML),
            ("crates/app19ec/Cargo.toml", app.as_str()),
            ("crates/homecrate19ec/src/lib.rs", "pub struct Tarea;\n"),
            ("crates/gpui19ec/src/lib.rs", "pub fn nada19ec() -> u32 {\n    1\n}\n"),
            (
                "crates/app19ec/src/main.rs",
                "use extdep::Tarea;\n\npub fn arrancar() -> u32 {\n    let _t: Option<(u32, Tarea)> = None;\n    1\n}\n\nfn main() {\n    arrancar();\n}\n",
            ),
        ],
        ("bin", "crates/app19ec/src/main.rs:arrancar"),
    );
    let src = id_de(&g, "crates/app19ec/src/main.rs", "arrancar");
    let dst = id_de(&g, "crates/homecrate19ec/src/lib.rs", "Tarea");
    assert!(
        !aristas(&g, &src).contains(&dst),
        "Tarea de extdep (workspace=true) no enlaza al homónimo: {:?}",
        aristas(&g, &src)
    );
}

// 2b. `[dependencies.extdep]` como tabla propia.
#[test]
fn tarea_de_extdep_tabla_no_enlaza_al_homonimo() {
    let app = "[package]\nname = \"app19ec\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nhomecrate19ec = { path = \"../homecrate19ec\" }\n\n[dependencies.extdep]\nversion = \"1\"\n";
    let (_d, g) = workspace(
        "extdeptabla",
        &[
            ("Cargo.toml", RAIZ),
            ("crates/homecrate19ec/Cargo.toml", HOMECRATE_TOML),
            ("crates/gpui19ec/Cargo.toml", GPUI_TOML),
            ("crates/app19ec/Cargo.toml", app),
            ("crates/homecrate19ec/src/lib.rs", "pub struct Tarea;\n"),
            ("crates/gpui19ec/src/lib.rs", "pub fn nada19ec() -> u32 {\n    1\n}\n"),
            (
                "crates/app19ec/src/main.rs",
                "use extdep::Tarea;\n\npub fn arrancar() -> u32 {\n    let _t: Option<(u32, Tarea)> = None;\n    1\n}\n\nfn main() {\n    arrancar();\n}\n",
            ),
        ],
        ("bin", "crates/app19ec/src/main.rs:arrancar"),
    );
    let src = id_de(&g, "crates/app19ec/src/main.rs", "arrancar");
    let dst = id_de(&g, "crates/homecrate19ec/src/lib.rs", "Tarea");
    assert!(
        !aristas(&g, &src).contains(&dst),
        "Tarea de extdep (tabla) no enlaza al homónimo: {:?}",
        aristas(&g, &src)
    );
}

// 4. La función llamada solo desde el cuerpo `$crate::…` de su macro
// homónima invocada en otro archivo no queda muerta.
#[test]
fn funcion_llamada_desde_el_cuerpo_de_su_macro_no_muere() {
    let (_d, g) = workspace(
        "macrobody",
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
                "pub mod apoyo;\npub mod uso;\n\nmacro_rules! revisa19ec {\n    ($a:expr) => {\n        $crate::apoyo::revisa19ec($a)\n    };\n}\n",
            ),
            (
                "crates/homecrate19ec/src/apoyo.rs",
                "pub(crate) fn revisa19ec(x: u32) -> u32 {\n    x + 1\n}\n",
            ),
            (
                "crates/homecrate19ec/src/uso.rs",
                "pub fn arrancar() -> u32 {\n    revisa19ec!(41)\n}\n",
            ),
        ],
        ("bin", "crates/homecrate19ec/src/uso.rs:arrancar"),
    );
    let src = id_de(&g, "crates/homecrate19ec/src/uso.rs", "arrancar");
    let funcion = id_de(&g, "crates/homecrate19ec/src/apoyo.rs", "revisa19ec");
    assert!(
        aristas(&g, &src).contains(&funcion),
        "la invocación enlaza a la fn del cuerpo $crate:: de la macro: {:?}",
        aristas(&g, &src)
    );
    let muertos = g.levels().get("DEAD_CANDIDATE").cloned().unwrap_or_default();
    assert!(
        !muertos.contains(&funcion),
        "la fn del cuerpo de la macro no es DEAD_CANDIDATE"
    );
}

// Variante intra: `use base::raiz;` pelado en la raíz y `raiz` en su propio
// archivo `base/raiz.rs`.
#[test]
fn reexport_intra_raiz_en_archivo_propio() {
    let (_d, g) = workspace(
        "reexportintra2",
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
                "pub mod base;\npub mod uso;\nuse base::raiz;\n",
            ),
            ("crates/homecrate19ec/src/base.rs", "pub mod raiz;\n"),
            (
                "crates/homecrate19ec/src/base/raiz.rs",
                "pub const CONSTANTE19EC: u32 = 1;\n\npub fn funcion19ec() -> u32 {\n    1\n}\n",
            ),
            (
                "crates/homecrate19ec/src/uso.rs",
                "use crate::raiz::funcion19ec;\n\npub fn arrancar() -> u32 {\n    crate::raiz::funcion19ec() + crate::raiz::CONSTANTE19EC\n}\n",
            ),
        ],
        ("bin", "crates/homecrate19ec/src/uso.rs:arrancar"),
    );
    let src = id_de(&g, "crates/homecrate19ec/src/uso.rs", "arrancar");
    let funcion = id_de(&g, "crates/homecrate19ec/src/base/raiz.rs", "funcion19ec");
    let constante = id_de(&g, "crates/homecrate19ec/src/base/raiz.rs", "CONSTANTE19EC");
    assert!(
        aristas(&g, &src).contains(&funcion),
        "funcion (raiz.rs) vía crate::raiz: {:?}",
        aristas(&g, &src)
    );
    assert!(
        aristas(&g, &src).contains(&constante),
        "CONSTANTE (raiz.rs) vía crate::raiz: {:?}",
        aristas(&g, &src)
    );
}

// A2. La reexportación cruza varios crates: inner → facade → facade2 → app.
#[test]
fn reexport_transitivo_varios_crates_conserva_el_uso() {
    let facade2_toml = "[package]\nname = \"facade219ec\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nfacade19ec = { path = \"../facade19ec\" }\n";
    let app = app_toml("facade219ec = { path = \"../facade219ec\" }\n");
    let (_d, g) = workspace(
        "reexporttrans",
        &[
            ("Cargo.toml", RAIZ),
            ("crates/homecrate19ec/Cargo.toml", HOMECRATE_TOML),
            ("crates/gpui19ec/Cargo.toml", GPUI_TOML),
            ("crates/inner19ec/Cargo.toml", INNER_TOML),
            ("crates/facade19ec/Cargo.toml", FACADE_TOML),
            ("crates/facade219ec/Cargo.toml", facade2_toml),
            ("crates/app19ec/Cargo.toml", app.as_str()),
            ("crates/inner19ec/src/lib.rs", "pub mod deep;\n"),
            ("crates/inner19ec/src/deep.rs", "pub struct GlobThing19ec;\n"),
            ("crates/facade19ec/src/lib.rs", "pub use inner19ec::deep::*;\n"),
            ("crates/facade219ec/src/lib.rs", "pub use facade19ec::*;\n"),
            (
                "crates/app19ec/src/main.rs",
                "use facade219ec::GlobThing19ec;\n\npub fn arrancar() -> u32 {\n    let _t: Option<GlobThing19ec> = None;\n    1\n}\n\nfn main() {\n    arrancar();\n}\n",
            ),
        ],
        ("bin", "crates/app19ec/src/main.rs:arrancar"),
    );
    let src = id_de(&g, "crates/app19ec/src/main.rs", "arrancar");
    let dst = id_de(&g, "crates/inner19ec/src/deep.rs", "GlobThing19ec");
    assert!(
        aristas(&g, &src).contains(&dst),
        "GlobThing reexportado a través de dos facades conserva su uso: {:?}",
        aristas(&g, &src)
    );
}

// A3. Un facade que no reexporta nada de `inner` sigue sin enlazar a `inner`.
#[test]
fn facade_sin_reexport_no_enlaza_al_crate_no_reexportado() {
    let (_d, g) = workspace(
        "facadesinreexport",
        &[
            ("Cargo.toml", RAIZ),
            ("crates/homecrate19ec/Cargo.toml", HOMECRATE_TOML),
            ("crates/gpui19ec/Cargo.toml", GPUI_TOML),
            ("crates/inner19ec/Cargo.toml", INNER_TOML),
            ("crates/facade19ec/Cargo.toml", FACADE_TOML),
            ("crates/app19ec/Cargo.toml", facade_app_toml().as_str()),
            ("crates/inner19ec/src/lib.rs", "pub mod deep;\n"),
            ("crates/inner19ec/src/deep.rs", "pub struct GlobThing19ec;\n"),
            (
                "crates/facade19ec/src/lib.rs",
                "pub fn nada_facade19ec() -> u32 {\n    1\n}\n",
            ),
            (
                "crates/app19ec/src/main.rs",
                "use facade19ec::GlobThing19ec;\n\npub fn arrancar() -> u32 {\n    let _t: Option<GlobThing19ec> = None;\n    1\n}\n\nfn main() {\n    arrancar();\n}\n",
            ),
        ],
        ("bin", "crates/app19ec/src/main.rs:arrancar"),
    );
    let src = id_de(&g, "crates/app19ec/src/main.rs", "arrancar");
    let dst = id_de(&g, "crates/inner19ec/src/deep.rs", "GlobThing19ec");
    assert!(
        !aristas(&g, &src).contains(&dst),
        "sin reexport no hay arista al crate no reexportado: {:?}",
        aristas(&g, &src)
    );
}

// Devolución 2.1: el cuerpo de una macro con caracteres no ASCII (un
// comentario con `ñandú`) antes de su `$crate::…` no debe abortar el
// recorrido y la ruta igual se resuelve.
#[test]
fn macro_con_tildes_en_el_cuerpo_no_aborta_y_resuelve() {
    let (_d, g) = workspace(
        "macrotilde",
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
                "pub mod apoyo19ec;\npub mod uso19ec;\n\nmacro_rules! dice19ec {\n    () => { /* acción de ñandú */ $crate::apoyo19ec::hace19ec() };\n}\n",
            ),
            (
                "crates/homecrate19ec/src/apoyo19ec.rs",
                "pub(crate) fn hace19ec() -> u32 {\n    1\n}\n",
            ),
            (
                "crates/homecrate19ec/src/uso19ec.rs",
                "pub fn arrancar() -> u32 {\n    dice19ec!()\n}\n",
            ),
        ],
        ("bin", "crates/homecrate19ec/src/uso19ec.rs:arrancar"),
    );
    let src = id_de(&g, "crates/homecrate19ec/src/uso19ec.rs", "arrancar");
    let funcion = id_de(&g, "crates/homecrate19ec/src/apoyo19ec.rs", "hace19ec");
    assert!(
        aristas(&g, &src).contains(&funcion),
        "con tildes en el cuerpo, $crate::apoyo19ec::hace19ec enlaza: {:?}",
        aristas(&g, &src)
    );
}

// Devolución 2.2: proyecto de un solo crate (Cargo.toml y src/ en la
// raíz, sin crates/). La macro vive en src/apoyo19ec.rs junto a la fn
// homónima que su cuerpo invoca vía $crate::, y se invoca desde otro
// archivo: la fn no debe quedar muerta.
const SOLO_TOML: &str = "[package]\nname = \"solo19ec\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n";

#[test]
fn macro_dollar_crate_en_un_solo_crate_macro_en_apoyo() {
    let (_d, g) = workspace(
        "solocrateapoyo",
        &[
            ("Cargo.toml", SOLO_TOML),
            (
                "src/main.rs",
                "#[macro_use]\nmod apoyo19ec;\nmod uso19ec;\n\nfn main() {\n    uso19ec::arrancar();\n}\n",
            ),
            (
                "src/apoyo19ec.rs",
                "macro_rules! revisa19ec {\n    ($a:expr) => {\n        $crate::apoyo19ec::revisa19ec($a)\n    };\n}\n\npub(crate) fn revisa19ec(a: i32) -> i32 {\n    a + 1\n}\n",
            ),
            (
                "src/uso19ec.rs",
                "pub fn arrancar() -> i32 {\n    revisa19ec!(41)\n}\n",
            ),
        ],
        ("bin", "src/uso19ec.rs:arrancar"),
    );
    let src = id_de(&g, "src/uso19ec.rs", "arrancar");
    // La fn está en la línea 7 de apoyo19ec.rs (la macro, línea 1, comparte nombre).
    let funcion = "src/apoyo19ec.rs:7:revisa19ec".to_owned();
    assert!(
        aristas(&g, &src).contains(&funcion),
        "un solo crate: la invocación enlaza a la fn del cuerpo $crate::: {:?}",
        aristas(&g, &src)
    );
    let muertos = g.levels().get("DEAD_CANDIDATE").cloned().unwrap_or_default();
    assert!(
        !muertos.contains(&funcion),
        "un solo crate: la fn del cuerpo de la macro no es DEAD_CANDIDATE"
    );
}

#[test]
fn macro_dollar_crate_en_un_solo_crate_macro_en_main() {
    let (_d, g) = workspace(
        "solocratemain",
        &[
            ("Cargo.toml", SOLO_TOML),
            (
                "src/main.rs",
                "pub mod apoyo19ec;\npub mod uso19ec;\n\nmacro_rules! revisa19ec {\n    ($a:expr) => {\n        $crate::apoyo19ec::revisa_fn19ec($a)\n    };\n}\n\nfn main() {\n    uso19ec::arrancar();\n}\n",
            ),
            (
                "src/apoyo19ec.rs",
                "pub(crate) fn revisa_fn19ec(a: i32) -> i32 {\n    a + 1\n}\n",
            ),
            (
                "src/uso19ec.rs",
                "pub fn arrancar() -> i32 {\n    revisa19ec!(41)\n}\n",
            ),
        ],
        ("bin", "src/uso19ec.rs:arrancar"),
    );
    let src = id_de(&g, "src/uso19ec.rs", "arrancar");
    let funcion = id_de(&g, "src/apoyo19ec.rs", "revisa_fn19ec");
    assert!(
        aristas(&g, &src).contains(&funcion),
        "macro en main.rs: la invocación enlaza a la fn del cuerpo $crate::: {:?}",
        aristas(&g, &src)
    );
}

#[test]
fn macro_dollar_crate_en_un_solo_crate_macro_en_a_b() {
    let (_d, g) = workspace(
        "solocrateab",
        &[
            ("Cargo.toml", SOLO_TOML),
            (
                "src/main.rs",
                "pub mod a;\npub mod uso19ec;\n\nfn main() {\n    uso19ec::arrancar();\n}\n",
            ),
            ("src/a.rs", "pub mod b;\n"),
            (
                "src/a/b.rs",
                "macro_rules! revisa19ec {\n    ($a:expr) => {\n        $crate::a::b::revisa_fn19ec($a)\n    };\n}\n\npub(crate) fn revisa_fn19ec(a: i32) -> i32 {\n    a + 1\n}\n",
            ),
            (
                "src/uso19ec.rs",
                "pub fn arrancar() -> i32 {\n    revisa19ec!(41)\n}\n",
            ),
        ],
        ("bin", "src/uso19ec.rs:arrancar"),
    );
    let src = id_de(&g, "src/uso19ec.rs", "arrancar");
    let funcion = id_de(&g, "src/a/b.rs", "revisa_fn19ec");
    assert!(
        aristas(&g, &src).contains(&funcion),
        "macro en src/a/b.rs: la invocación enlaza a la fn del cuerpo $crate::: {:?}",
        aristas(&g, &src)
    );
}
