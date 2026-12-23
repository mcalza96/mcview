//! Config parity against python's `extraction/config.py:load`.
//!
//! The oracle-era expected values were read off `load("mcview.toml")` on the
//! oracle commit (see the T-RUST-01 report for the literal dump); since
//! T-RUST-13A the repo `mcview.toml` is the Rust crates map, asserted as
//! such below, and the frozen Python config for the goldens lives in
//! `crates/extract/tests/corpus/corpus.toml`.

use mcview_facts::{discover, split_surface_target, Config};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

mod common;
use common::*;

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

/// Whether `text` DEFINES `symbol`, not merely calls it: `fn symbol(` or
/// `fn symbol<`. A plain `symbol(...)` call is not a definition.
fn defines_symbol(text: &str, symbol: &str) -> bool {
    text.contains(&format!("fn {symbol}(")) || text.contains(&format!("fn {symbol}<"))
}

#[test]
fn surface_must_define_the_symbol_not_just_call_it() {
    let calls_only = "fn main() {\n    helper();\n    other::helper(1);\n}\n";
    assert!(defines_symbol(calls_only, "main"), "main sí se define");
    assert!(
        !defines_symbol(calls_only, "helper"),
        "una llamada a helper no cuenta como definición"
    );
    assert!(defines_symbol("fn helper(x: u8) {}\n", "helper"));
    assert!(defines_symbol("fn helper<T>(x: T) {}\n", "helper"));
}

#[test]
fn repo_mcview_toml_is_the_rust_map() {
    // T-RUST-13A: el `mcview.toml` del repo es el mapa único de los crates
    // Rust. T-RUST-19CP: se afirma sobre PROPIEDADES del mapa (toda entrada
    // declarada resuelve), no sobre su lista exacta: agregar una superficie,
    // una raíz o un módulo válido al toml no rompe este test.
    let root = repo_root();
    let cfg = Config::load(&root.join("mcview.toml")).expect("load repo mcview.toml");

    assert_eq!(cfg.name, "mcview-rust");
    assert_eq!(cfg.root, root);
    assert_eq!(cfg.language, "rust");

    // Las raíces y los productos declarados existen, y todo producto es raíz.
    for dir in &cfg.root_dirs {
        assert!(
            root.join(dir).exists(),
            "raíz declarada que no existe: {dir}"
        );
    }
    for dir in &cfg.product_dirs {
        assert!(
            root.join(dir).exists(),
            "producto declarado que no existe: {dir}"
        );
        assert!(
            cfg.root_dirs.contains(dir),
            "producto fuera de las raíces: {dir}"
        );
    }
    assert!(!cfg.root_dirs.is_empty() && !cfg.product_dirs.is_empty());

    // Cada módulo apunta a una ruta existente y esa ruta resuelve al módulo.
    for (nombre, dirs) in &cfg.modules {
        for dir in dirs {
            assert!(root.join(dir).exists(), "módulo {nombre}: no existe {dir}");
            assert_eq!(
                &cfg.module_of(&format!("{dir}/x.rs")),
                nombre,
                "module_of no resuelve {dir} a {nombre}"
            );
        }
    }

    // Cada área declarada existe y sus archivos caen en ella.
    for (nombre, dirs) in &cfg.areas {
        for dir in dirs {
            assert!(root.join(dir).exists(), "área {nombre}: no existe {dir}");
            assert_eq!(cfg.area_of(&format!("{dir}/x.rs")), nombre);
        }
    }

    // Cada superficie declarada resuelve: el archivo existe y define el símbolo.
    assert!(!cfg.surfaces.is_empty(), "el mapa declara superficies");
    for (nombre, targets) in &cfg.surfaces {
        for target in targets {
            let (file, symbol) = split_surface_target(target);
            assert!(
                !file.is_empty(),
                "superficie {nombre}: {target} sin archivo"
            );
            let path = root.join(&file);
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("superficie {nombre}: {file}: {e}"));
            assert!(
                defines_symbol(&text, &symbol),
                "superficie {nombre}: {file} no define {symbol}"
            );
        }
    }

    // Los excludes de duplicados apuntan a directorios existentes.
    for dir in &cfg.exclude_duplicates {
        assert!(
            root.join(dir).is_dir(),
            "exclude_duplicates inexistente: {dir}"
        );
    }

    // El directorio de build nunca entra al análisis.
    assert!(cfg.ignored_dirs.contains("target/"), "target/ ignorado");

    // Umbrales del análisis (comportamiento, no una foto del contenido).
    assert_eq!(cfg.min_statements, 4);
    assert_eq!(cfg.min_statements_block, 3);
    assert_eq!(cfg.jaccard_threshold, 0.80);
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
fn discover_covers_both_layouts() {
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
