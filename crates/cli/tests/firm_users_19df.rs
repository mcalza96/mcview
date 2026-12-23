//! T-RUST-19DF: the text output starts with the firm-users line, and its
//! numbers are exactly the ones `--json` carries.
//!
//! Fixture lock (the review's case): `decide` is used by `app.rs`, by a test
//! inside `src/solo.rs` (`#[cfg(test)]`) and by `tests/t.rs`; `local` (same
//! file as `decide`) calls `decide`; nobody calls `local`. So a file target
//! counts 3 files with 1 production, the symbol `decide` counts 4 with 2
//! (its own file through `local`), and `local` counts 0.

mod common;
use common::*;
use std::path::Path;
use std::process::{Command, Stdio};

fn workspace(name: &str) -> Dir {
    let d = fixture(name);
    write(
        &d,
        "Cargo.toml",
        "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(
        &d,
        "src/lib.rs",
        "pub mod dec;\npub mod app;\npub mod solo;\n",
    );
    write(
        &d,
        "src/dec.rs",
        "pub fn decide(x: u32) -> bool {\n    x > 2\n}\n\npub fn local(x: u32) -> bool {\n    decide(x)\n}\n",
    );
    write(
        &d,
        "src/app.rs",
        "use crate::dec::decide;\n\npub fn a() -> bool {\n    decide(1)\n}\n",
    );
    write(
        &d,
        "src/solo.rs",
        "use crate::dec::decide;\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn s() {\n        assert!(decide(3));\n    }\n}\n",
    );
    write(
        &d,
        "tests/t.rs",
        "use fx::dec::decide;\n\n#[test]\nfn t() {\n    assert!(decide(3));\n}\n",
    );
    init(&d);
    Dir(d)
}

fn init(d: &Path) {
    let st = Command::new(bin())
        .arg("--init")
        .current_dir(d)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "--init");
}

/// `(firm_users, firm_users_production)` for one target.
fn counts(dir: &Path, target: &str) -> (u64, u64) {
    let v = json(dir, &["--orient", target, "--no-twins"]);
    let n = |key: &str| {
        v[key]
            .as_u64()
            .unwrap_or_else(|| panic!("no {key} for {target}: {v}"))
    };
    (n("firm_users"), n("firm_users_production"))
}

#[test]
fn the_text_starts_with_the_firm_users_line_of_the_json() {
    let w = workspace("text");
    let v = json(&w.0, &["--orient", "src/dec.rs", "--no-twins"]);
    let firm = v["firm_users"]
        .as_u64()
        .unwrap_or_else(|| panic!("no firm_users: {v}"));
    let prod = v["firm_users_production"]
        .as_u64()
        .unwrap_or_else(|| panic!("no firm_users_production: {v}"));
    assert!(firm >= 1, "app.rs uses decide: {v}");

    let out = Command::new(bin())
        .args(["--orient", "src/dec.rs", "--no-twins"])
        .env("MCVIEW_EXTRACT_NO_CACHE", "1")
        .current_dir(&w.0)
        .output()
        .unwrap();
    let t = String::from_utf8_lossy(&out.stdout);
    let first = t.lines().next().unwrap_or("");
    assert_eq!(
        first,
        format!("firm users: {firm} ({prod} in production)"),
        "{t}"
    );
}

#[test]
fn a_symbol_target_counts_users_of_that_symbol_not_of_its_file() {
    let w = workspace("symbol");
    // File target: app.rs, solo.rs and tests/t.rs use decide; only app.rs is
    // production (solo.rs's use sits under `#[cfg(test)]`).
    assert_eq!(counts(&w.0, "src/dec.rs"), (3, 1), "file target");
    // Symbol target: app.rs, solo.rs, tests/t.rs and dec.rs itself (local);
    // production is app.rs and dec.rs (local is product code).
    assert_eq!(counts(&w.0, "decide"), (4, 2), "decide");
    // Nobody calls local: its own file's calls are not users of local.
    assert_eq!(counts(&w.0, "local"), (0, 0), "local");
    assert_eq!(
        counts(&w.0, "src/dec.rs:local"),
        counts(&w.0, "local"),
        "file:symbol agrees with the bare name"
    );
}

#[test]
fn deleting_the_product_and_test_users_leaves_only_the_inline_test() {
    let w = workspace("only-inline");
    std::fs::remove_file(w.0.join("src/app.rs")).unwrap();
    std::fs::remove_file(w.0.join("tests/t.rs")).unwrap();
    write(&w.0, "src/lib.rs", "pub mod dec;\npub mod solo;\n");
    // solo.rs's `#[cfg(test)]` symbol is the only user left: firm, not
    // production.
    assert_eq!(counts(&w.0, "src/dec.rs"), (1, 0));
}

#[test]
fn a_python_test_file_is_firm_but_not_production() {
    let d = fixture("python");
    write(&d, "pkg/target.py", "def target():\n    return 1\n");
    write(
        &d,
        "src/a.py",
        "from pkg.target import target\n\ndef a():\n    return target()\n",
    );
    write(
        &d,
        "tests/test_a.py",
        "from pkg.target import target\n\ndef test_a():\n    assert target()\n",
    );
    init(&d);
    // One product file and one test file both call target.
    assert_eq!(counts(&d, "pkg/target.py"), (2, 1));
    let _ = d;
}

#[test]
fn a_module_level_python_use_is_production_for_file_and_symbol() {
    let d = fixture("python-module");
    write(
        &d,
        "pkg/target.py",
        "def target():\n    return 1\n\ndef otra():\n    return 2\n",
    );
    write(
        &d,
        "pkg/config.py",
        "from pkg.target import target\n\nVALOR = target()\n",
    );
    write(
        &d,
        "pkg/main.py",
        "from pkg.target import target\n\nif __name__ == \"__main__\":\n    target()\n",
    );
    // The tests/ area must exist when the config is proposed (--init), or
    // the file added below would not be declared as a test area.
    std::fs::create_dir_all(d.join("tests")).unwrap();
    init(&d);
    // The import and its use sit at module level: the origin is the file,
    // and both files are product files.
    assert_eq!(counts(&d, "pkg/target.py"), (2, 2), "file target");
    assert_eq!(counts(&d, "target"), (2, 2), "symbol target");
    // Nobody uses otra: a module reference to the file is not a use of it.
    assert_eq!(counts(&d, "otra"), (0, 0));
    write(
        &d,
        "tests/test_mod.py",
        "from pkg.target import target\n\nassert target() == 1\n",
    );
    // The test file is a firm user, not production.
    assert_eq!(counts(&d, "pkg/target.py"), (3, 2), "file target + test");
    assert_eq!(counts(&d, "target"), (3, 2), "symbol target + test");
}

#[test]
fn a_module_level_typescript_use_is_production_for_file_and_symbol() {
    let d = fixture("typescript-module");
    write(
        &d,
        "src/target.ts",
        "export function target(): number {\n  return 1;\n}\n\nexport function otra(): number {\n  return 2;\n}\n",
    );
    write(
        &d,
        "src/config.ts",
        "import { target } from './target';\n\nexport const VALOR = target();\n",
    );
    write(
        &d,
        "src/main.ts",
        "import { target } from './target';\n\nconsole.log(target());\n",
    );
    init(&d);
    // src/ is the project root: paths are relative to it.
    assert_eq!(counts(&d, "target.ts"), (2, 2), "file target");
    assert_eq!(counts(&d, "target"), (2, 2), "symbol target");
    assert_eq!(counts(&d, "otra"), (0, 0));
}

/// AUD-25: la masa y los usuarios de producción usan la misma regla de
/// «producto». Un archivo del área `test` no pesa en el mapa aunque no sea
/// raíz (`pruebas/`) o cuelgue de `product_dirs` (`src/pruebas/`).
#[test]
fn el_area_test_no_tiene_masa_ni_cuenta_como_usuario_de_produccion() {
    let d = Dir(fixture("area-test-masa"));
    write(&d.0, "src/core.py", "def util():\n    return 1\n");
    write(&d.0, "src/app.py", "from src.core import util\n\ndef main():\n    return util()\n");
    for f in ["pruebas/caso.py", "src/pruebas/caso.py"] {
        write(&d.0, f, "from src.core import util\n\ndef revisa():\n    return util()\n");
    }
    let mapa = |areas: &str| -> Vec<String> {
        let toml = format!(
            "[project]\nname = \"g\"\nroot = \".\"\n[roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n{areas}"
        );
        write(&d.0, "mcview.toml", &toml);
        let de = |v: &serde_json::Value| -> Vec<String> {
            let filas = v["files"].as_array().unwrap_or_else(|| panic!("{v}"));
            let mut fs: Vec<String> =
                filas.iter().map(|f| f["file"].as_str().unwrap().to_owned()).collect();
            fs.sort();
            fs
        };
        let cli = de(&json(&d.0, &["--map"]));
        assert_eq!(cli, de(&mcp(&d.0, "mcview_map", serde_json::json!({}))));
        cli
    };
    let todos = ["pruebas/caso.py", "src/app.py", "src/core.py", "src/pruebas/caso.py"];
    assert_eq!(mapa(""), todos);
    assert_eq!(counts(&d.0, "src/core.py:util"), (3, 3));
    assert_eq!(mapa("[areas]\ntest = [\"pruebas/\", \"src/pruebas/\"]\n"), ["src/app.py", "src/core.py"]);
    assert_eq!(counts(&d.0, "src/core.py:util"), (3, 1));
}
