//! Config parity against python's `extraction/config.py:load`.
//!
//! The oracle-era expected values were read off `load("mcview.toml")` on the
//! oracle commit (see the T-RUST-01 report for the literal dump); since
//! T-RUST-13A the repo `mcview.toml` is the Rust crates map, asserted as
//! such below, and the frozen Python config for the goldens lives in
//! `crates/extract/tests/corpus/corpus.toml`.

use mcview_facts::{both_layout_configs, discover, split_surface_target, Config, DEFAULT_IGNORED};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    // Lexically normalised, like the reader's `root` (`../..` resolved).
    let mut out = PathBuf::new();
    for component in PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .components()
    {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn temp_dir(label: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("mcview-facts-test-{}-{label}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create parent");
    }
    std::fs::write(path, text).expect("write file");
}

#[test]
fn repo_mcview_toml_is_the_rust_map() {
    // T-RUST-13A: el `mcview.toml` del repo es el mapa único de los crates
    // Rust (antes, mcview.rust.toml). La config Python que ejercen los
    // goldens vive congelada en `crates/extract/tests/corpus/corpus.toml`.
    let root = repo_root();
    let cfg = Config::load(&root.join("mcview.toml")).expect("load repo mcview.toml");

    assert_eq!(cfg.name, "mcview-rust");
    assert_eq!(cfg.root, root);
    assert_eq!(cfg.language, "rust");
    assert!(cfg.root_decorators.is_empty());
    assert!(cfg.route_methods.is_empty());
    assert!(cfg.route_objects.is_empty());
    assert!(cfg.route_object_prefixes.is_empty());
    // T-RUST-16A: `xtask/src/main.rs` (el gate) y los examples de cada
    // crate son raíces — los prefijos son literales, sin glob.
    assert_eq!(
        cfg.root_dirs,
        vec![
            "crates/cli/src/main.rs",
            "crates/extract/src/main.rs",
            "xtask/src/main.rs",
            "crates/cli/tests/",
            "crates/extract/tests/",
            "crates/facts/tests/",
            "crates/graph/tests/",
            "crates/views/tests/",
            "crates/extract/examples/",
            "crates/index/examples/",
            "crates/views/examples/"
        ]
    );
    assert_eq!(
        cfg.product_dirs,
        vec![
            "crates/cli/src/main.rs",
            "crates/extract/src/main.rs"
        ]
    );
    // T-RUST-16A: fixtures con código muerto a propósito, fuera del
    // análisis del repo (sus tests corren sobre otra raíz).
    assert_eq!(
        cfg.excluded_patterns,
        vec!["^selfcheck/(rust_fixture|rust_homonym|rust_init_fixture)/"]
    );

    let mut expected_ignored: BTreeSet<String> =
        DEFAULT_IGNORED.iter().map(|s| s.to_string()).collect();
    for dir in [
        "target/",
        "selfcheck/",
        "views/",
        "graph/",
        "render/",
        "extraction/",
        "scripts/",
        "skills/",
        "docs/",
        "crates/views/tests/golden/",
    ] {
        expected_ignored.insert(dir.to_owned());
    }
    assert_eq!(cfg.ignored_dirs, expected_ignored);

    let expected_modules: BTreeMap<String, Vec<String>> = [
        ("CLI", vec!["crates/cli/"]),
        ("Extraccion", vec!["crates/extract/"]),
        ("Hechos", vec!["crates/facts/"]),
        ("Grafo", vec!["crates/graph/"]),
        ("Indice", vec!["crates/index/"]),
        ("Vistas", vec!["crates/views/"]),
        // T-RUST-19CG: el gate y el corpus sintético que mide, declarados.
        ("Herramientas", vec!["xtask/src", "scripts/corpus_sintetico"]),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.iter().map(|s| s.to_string()).collect()))
    .collect();
    assert_eq!(cfg.modules, expected_modules);

    let tests = vec![
        "crates/cli/tests/",
        "crates/extract/tests/",
        "crates/facts/tests/",
        "crates/graph/tests/",
        "crates/views/tests/",
    ];
    let expected_areas: BTreeMap<String, Vec<String>> = [
        (
            "test",
            tests.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        ),
        (
            "auxiliary",
            vec![
                "crates/extract/examples/".to_owned(),
                "crates/views/examples/".to_owned(),
            ],
        ),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    assert_eq!(cfg.areas, expected_areas);

    assert!(cfg.crosscutting_modules.is_empty());
    assert_eq!(
        cfg.exclude_duplicates,
        vec![
            "crates/cli/tests/",
            "crates/extract/tests/",
            "crates/facts/tests/",
            "crates/graph/tests/",
            "crates/views/tests/"
        ]
    );
    assert!(cfg.locks.is_empty());
    // T-RUST-19CG: las puertas de entrada declaradas en el mcview.toml del
    // repo; cada una apunta a un `archivo:símbolo` que `--sequence` resuelve.
    let expected_surfaces: BTreeMap<String, Vec<String>> = [
        ("diff", vec!["crates/cli/src/cmd_diff.rs:run"]),
        ("hook", vec!["crates/cli/src/cmd_hook.rs:run"]),
        ("init", vec!["crates/cli/src/init/mod.rs:run"]),
        ("mcp", vec!["crates/cli/src/mcp.rs:serve"]),
        ("orient", vec!["crates/cli/src/cmd_orient.rs:run"]),
        ("sequence", vec!["crates/cli/src/cmd_sequence.rs:run"]),
        ("status", vec!["crates/cli/src/cmd_status.rs:run"]),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.iter().map(|s| s.to_string()).collect()))
    .collect();
    assert_eq!(cfg.surfaces, expected_surfaces);
    assert!(cfg.observability.is_empty());
    assert!(cfg.transport.is_empty());
    assert_eq!(cfg.dispatch, toml::Value::Table(toml::map::Map::new()));
    assert_eq!(cfg.seams, toml::Value::Table(toml::map::Map::new()));

    let services = cfg.services.as_table().expect("services table");
    assert!(services.is_empty());

    assert_eq!(cfg.min_statements, 4);
    assert_eq!(cfg.min_statements_block, 3);
    assert_eq!(cfg.jaccard_threshold, 0.80);

    assert_eq!(cfg.module_of("crates/extract/src/lib.rs"), "Extraccion");
    assert_eq!(cfg.module_of("crates/views/src/lib.rs"), "Vistas");
    assert_eq!(cfg.module_of("crates/index/src/lib.rs"), "Indice");
    assert_eq!(cfg.module_of("a/b/c.py"), "a/b");
    assert_eq!(cfg.area_of("crates/cli/tests/x.rs"), "test");
    assert_eq!(cfg.area_of("crates/extract/src/lib.rs"), "core");
    assert!(cfg.is_root_dir("crates/cli/tests/x.rs"));
    assert!(cfg.is_root_dir("xtask/src/main.rs"));
    assert!(cfg.is_root_dir("crates/extract/examples/parity.rs"));
    assert!(!cfg.is_product_dir("crates/cli/tests/x.rs"));
    assert!(cfg.is_product_dir("crates/cli/src/main.rs"));
    assert_eq!(cfg.root_reason(""), None);
    assert_eq!(cfg.root_reason("task"), None);
    assert_eq!(cfg.root_reason("app.get"), None);
}

#[test]
fn ts_fixture_mcview_toml_loads() {
    // The fixture ships only its .ts sources: a versioned mcview.toml nested
    // inside the tool is what python's check_portability forbids (a copied
    // tool must not carry another project's config). So the fixture's toml
    // is written to a temp dir here — same in-code pattern check_portability
    // uses for its own test project — pointing root at the fixture tree.
    let fixture = repo_root().join("crates/facts/tests/ts_fixture");
    let dir = temp_dir("ts-fixture-config");
    let path = dir.join("mcview.toml");
    write(
        &path,
        &format!(
            "[project]\nname = \"ts_fixture\"\nroot = '{}'\nlanguage = \"typescript\"\n\n\
             [roots]\ndirs = [\"src/main.ts\"]\nproduct_dirs = [\"src/main.ts\"]\n\n\
             [modules]\n\"Fixture\" = [\"src/\"]\n",
            fixture.display()
        ),
    );
    let cfg = Config::load(&path).expect("load fixture toml");

    assert_eq!(cfg.name, "ts_fixture");
    assert_eq!(cfg.root, fixture);
    assert_eq!(cfg.language, "typescript");
    assert_eq!(cfg.root_dirs, vec!["src/main.ts"]);
    assert_eq!(cfg.product_dirs, vec!["src/main.ts"]);
    assert_eq!(cfg.module_of("src/main.ts"), "Fixture");
    assert!(cfg.is_root_dir("src/main.ts"));
    assert!(!cfg.is_root_dir("src/util.ts"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn root_reason_and_surface_split_match_python() {
    let dir = temp_dir("root-reason");
    let path = dir.join("mcview.toml");
    write(
        &path,
        "[project]\nname = \"demo\"\nroot = \".\"\n\n\
         [roots]\ndecorators = [\"task\"]\nroute_methods = [\"get\", \"post\"]\n\
         route_objects = [\"app\"]\nroute_object_suffixes = [\"api\"]\n",
    );
    let cfg = Config::load(&path).expect("load demo toml");

    assert_eq!(cfg.root_reason("task"), Some("task".to_owned()));
    assert_eq!(cfg.root_reason("app.get"), Some("http_route".to_owned()));
    assert_eq!(
        cfg.root_reason("myapi.post"),
        Some("http_route".to_owned()),
        "suffix rule: base ends with a declared suffix"
    );
    assert_eq!(
        cfg.root_reason("app.call_tool"),
        Some("protocol_handler".to_owned())
    );
    assert_eq!(cfg.root_reason("other.get"), None);
    assert_eq!(cfg.root_reason(""), None);

    assert_eq!(
        split_surface_target("cli.py:main"),
        ("cli.py".to_owned(), "main".to_owned())
    );
    assert_eq!(
        split_surface_target("_handle_text"),
        ("".to_owned(), "_handle_text".to_owned())
    );
    assert_eq!(
        split_surface_target(":main"),
        ("".to_owned(), ":main".to_owned())
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn discover_and_both_layout_configs_cover_both_layouts() {
    let base = temp_dir("both-layouts");
    let tool = base.join("tool");
    let deep = tool.join("sub/deep");

    // Tool-is-the-project layout (config at its own root) and the copied-in
    // layout (config at the parent), with a basename collision to dedupe.
    write(&tool.join("mcview.toml"), "[project]\nname = \"tool\"\n");
    write(
        &tool.join("mcview.extra.toml"),
        "[project]\nname = \"extra\"\n",
    );
    write(&base.join("mcview.toml"), "[project]\nname = \"parent\"\n");
    write(
        &base.join("mcview.parent.toml"),
        "[project]\nname = \"p\"\n",
    );
    write(
        &base.join("mcview.workspace.toml"),
        "[project]\nname = \"w\"\n",
    );
    std::fs::create_dir_all(&deep).expect("create deep dir");

    let found = both_layout_configs(&tool);
    assert_eq!(
        found,
        vec![
            tool.join("mcview.extra.toml"),
            tool.join("mcview.toml"),
            base.join("mcview.parent.toml"),
            base.join("mcview.workspace.toml"),
        ],
        "tool root first (sorted), parent next, basenames deduplicated"
    );

    assert_eq!(discover(None, Some(&deep)), Some(tool.join("mcview.toml")));
    assert_eq!(
        discover(Some("extra"), Some(&deep)),
        Some(tool.join("mcview.extra.toml"))
    );
    assert_eq!(
        discover(Some("zzz-absent-9876"), Some(&deep)),
        None,
        "absent named config walks up to the filesystem root and finds nothing"
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn latency_next_supabase_toml_validates_with_its_sinks() {
    // T-RUST-19I: el toml que `--init` genera para un repo Next con
    // Supabase pasa la validación de config (`Config::load`) con sus sinks.
    let dir = temp_dir("latency-next-supabase");
    write(
        &dir.join("mcview.toml"),
        "[project]\nname = \"web\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         # Network seams: calls that leave the process, derived from package.json deps — edit freely, `--init --force` keeps your hand-edited [latency].\n\
         [latency]\nsinks = [\n  { patron = \"fetch\", clase = \"http\" },\n  { patron = \"ky.*\", clase = \"http\" },\n  { patron = \"*.from\", clase = \"db\" },\n  { patron = \"*.rpc\", clase = \"db\" },\n  { patron = \"*.auth.getUser\", clase = \"auth\" },\n  { patron = \"*.auth.getSession\", clase = \"auth\" },\n  { patron = \"*.storage.from\", clase = \"db\" },\n]\n",
    );
    let cfg = Config::load(&dir.join("mcview.toml")).expect("load generated toml");
    let got: Vec<(&str, &str)> = cfg
        .latency_sinks
        .iter()
        .map(|s| (s.patron.as_str(), s.clase.as_str()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("fetch", "http"),
            ("ky.*", "http"),
            ("*.from", "db"),
            ("*.rpc", "db"),
            ("*.auth.getUser", "auth"),
            ("*.auth.getSession", "auth"),
            ("*.storage.from", "db"),
        ],
        "los sinks del generado sobreviven la validación"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn latency_malformed_entries_are_undeclared_never_an_error() {
    // T-RUST-19I: la validación es permisiva como el resto de secciones:
    // entradas sin `patron`+`clase` en string se ignoran, nunca es error.
    let dir = temp_dir("latency-malformed");
    write(
        &dir.join("mcview.toml"),
        "[project]\nname = \"x\"\n\n[latency]\nsinks = [\n  { patron = \"fetch\", clase = \"http\" },\n  { patron = 7 },\n  \"bare-string\",\n  { clase = \"db\" },\n]\n",
    );
    let cfg = Config::load(&dir.join("mcview.toml")).expect("load tolerates junk");
    let got: Vec<(&str, &str)> = cfg
        .latency_sinks
        .iter()
        .map(|s| (s.patron.as_str(), s.clase.as_str()))
        .collect();
    assert_eq!(got, vec![("fetch", "http")], "solo la entrada sana: {got:?}");

    write(&dir.join("mcview.toml"), "[project]\nname = \"x\"\n");
    let cfg = Config::load(&dir.join("mcview.toml")).expect("load without section");
    assert!(cfg.latency_sinks.is_empty(), "sin sección no hay sinks");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn roots_plugin_entrypoints_declara_puntos_de_carga() {
    // T-RUST-19AR: `[roots] plugin_entrypoints` declara los nombres que el
    // anfitrión carga por nombre. Lista o escalar (como el resto de listas);
    // sin sección queda vacío.
    let dir = temp_dir("plugin-entrypoints");
    write(
        &dir.join("mcview.toml"),
        "[project]\nname = \"x\"\n\n[roots]\nplugin_entrypoints = [\"PLUGIN_ENTRY\", \"arranca\"]\n",
    );
    let cfg = Config::load(&dir.join("mcview.toml")).expect("load plugin_entrypoints");
    assert_eq!(
        cfg.plugin_entrypoints,
        BTreeSet::from(["PLUGIN_ENTRY".to_owned(), "arranca".to_owned()]),
        "la lista declara los puntos de carga"
    );

    write(
        &dir.join("mcview.toml"),
        "[project]\nname = \"x\"\n\n[roots]\nplugin_entrypoints = \"SOLO_UNO\"\n",
    );
    let cfg = Config::load(&dir.join("mcview.toml")).expect("load escalar");
    assert_eq!(
        cfg.plugin_entrypoints,
        BTreeSet::from(["SOLO_UNO".to_owned()]),
        "el escalar vale como lista de uno"
    );

    write(&dir.join("mcview.toml"), "[project]\nname = \"x\"\n");
    let cfg = Config::load(&dir.join("mcview.toml")).expect("load sin clave");
    assert!(
        cfg.plugin_entrypoints.is_empty(),
        "sin clave no hay puntos de carga"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
