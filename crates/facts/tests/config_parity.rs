//! Config parity against python's `extraction/config.py:load`.
//!
//! The expected values below were read off `load("mcview.toml")` on the
//! oracle commit (see the T-RUST-01 report for the literal dump); the Rust
//! reader must produce the same values for the same toml.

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
fn repo_mcview_toml_matches_python_load() {
    let root = repo_root();
    let cfg = Config::load(&root.join("mcview.toml")).expect("load repo mcview.toml");

    assert_eq!(cfg.name, "mcview");
    assert_eq!(cfg.root, root);
    assert_eq!(cfg.language, "python");
    assert!(cfg.root_decorators.is_empty());
    assert!(cfg.route_methods.is_empty());
    assert!(cfg.route_objects.is_empty());
    assert!(cfg.route_object_prefixes.is_empty());
    assert_eq!(
        cfg.root_dirs,
        vec!["mcview.py", "mcp_server.py", "gate.py", "selfcheck/"]
    );
    assert_eq!(
        cfg.product_dirs,
        vec!["mcview.py", "mcp_server.py", "gate.py"]
    );
    assert_eq!(
        cfg.excluded_patterns,
        vec!["^selfcheck/oracle/"],
        "el oráculo (generadores + snapshot, T-RUST-03C) no se analiza a sí mismo"
    );

    let mut expected_ignored: BTreeSet<String> =
        DEFAULT_IGNORED.iter().map(|s| s.to_string()).collect();
    // `[exclude] dirs = ["crates"]` in the repo toml (retorno 1 de T-RUST-09):
    // no Python helper inside a crate enters the oracle inventory.
    expected_ignored.insert("crates".to_owned());
    assert_eq!(cfg.ignored_dirs, expected_ignored);

    let expected_modules: BTreeMap<String, Vec<String>> = [
        ("Extracción", vec!["extraction/"]),
        ("Grafo", vec!["graph/"]),
        ("Render", vec!["render/"]),
        ("Selfcheck", vec!["selfcheck/"]),
        ("Vistas", vec!["views/"]),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.iter().map(|s| s.to_string()).collect()))
    .collect();
    assert_eq!(cfg.modules, expected_modules);

    let expected_areas: BTreeMap<String, Vec<String>> = [
        ("auxiliary", vec!["scripts/", "skills/", "docs/"]),
        ("test", vec!["selfcheck/"]),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.iter().map(|s| s.to_string()).collect()))
    .collect();
    assert_eq!(cfg.areas, expected_areas);

    assert!(cfg.crosscutting_modules.is_empty());
    assert!(cfg.exclude_duplicates.is_empty());
    assert!(cfg.locks.is_empty());
    assert!(cfg.surfaces.is_empty());
    assert!(cfg.observability.is_empty());
    assert!(cfg.transport.is_empty());
    assert_eq!(cfg.dispatch, toml::Value::Table(toml::map::Map::new()));
    assert_eq!(cfg.seams, toml::Value::Table(toml::map::Map::new()));

    let services = cfg.services.as_table().expect("services table");
    assert_eq!(services.len(), 3);
    assert_eq!(services["mcview"].as_str(), Some("mcview.py"));
    assert_eq!(services["gate"].as_str(), Some("gate.py"));
    assert_eq!(services["mcp_server"].as_str(), Some("mcp_server.py"));

    assert_eq!(cfg.min_statements, 4);
    assert_eq!(cfg.min_statements_block, 3);
    assert_eq!(cfg.jaccard_threshold, 0.80);

    // The queries python's core makes, with python's own answers.
    assert_eq!(cfg.module_of("extraction/core.py"), "Extracción");
    assert_eq!(cfg.module_of("views/x.py"), "Vistas");
    assert_eq!(cfg.module_of("a/b/c.py"), "a/b");
    assert_eq!(cfg.area_of("selfcheck/x.py"), "test");
    assert_eq!(cfg.area_of("extraction/core.py"), "core");
    assert!(cfg.is_root_dir("selfcheck/x.py"));
    assert!(!cfg.is_product_dir("selfcheck/x.py"));
    assert!(cfg.is_product_dir("mcview.py"));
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
            "[project]\nname = \"ts_fixture\"\nroot = \"{}\"\nlanguage = \"typescript\"\n\n\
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
