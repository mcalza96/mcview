//! Regression locks for the thin CLI (T-RUST-07, recorte M-179).
//!
//! Each test asserts on the RESULT (exact messages / exact JSON shapes), not
//! on "it ran". They run the built binary over tiny synthetic fixtures, so
//! they stay fast and hermetic.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-cli-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_toml(dir: &std::path::Path) {
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::write(
        dir.join("app").join("main.py"),
        "def main():\n    helper()\n\ndef helper():\n    return 1\n",
    )
    .unwrap();
    fs::write(dir.join("app").join("tool.py"), "VALUE = 1\n").unwrap();
}

fn run(dir: &std::path::Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(bin())
        .args(args)
        .current_dir(dir)
        .output()
        .expect("mcview binary runs");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn missing_config_reports_literal_and_code_1() {
    let dir = fixture("nocfg");
    let (code, _out, err) = run(&dir, &[]);
    let cwd = fs::canonicalize(&dir).unwrap().to_string_lossy().into_owned();
    assert_eq!(code, 1, "config ausente sale con código 1");
    assert_eq!(
        err,
        format!(
            "could not find mcview.toml walking up from {cwd}.\n\
             Declaring the roots is mandatory: write a mcview.toml at the project \
             root, or pass --config <path>.\n"
        ),
        "mensaje de config ausente, literal"
    );
}

#[test]
fn missing_project_config_names_the_variant() {
    let dir = fixture("noproj");
    let (code, _out, err) = run(&dir, &["--project", "nose"]);
    assert_eq!(code, 1);
    assert!(
        err.starts_with("could not find mcview.nose.toml walking up from "),
        "nombra mcview.nose.toml, fue: {err:?}"
    );
}

#[test]
fn to_needs_the_workspace_weave_literal() {
    let dir = fixture("toweave");
    write_toml(&dir);
    let (code, out, _err) = run(&dir, &["--sequence", "main", "--to", "app/tool.py:VALUE"]);
    assert_eq!(code, 0, "--to sale con código 0 como Python");
    assert_eq!(
        out, "\n  «--to» needs the workspace weave\n\n",
        "literal de --to sin weave"
    );
}

#[test]
fn unknown_target_does_not_resolve() {
    let dir = fixture("noresolve");
    write_toml(&dir);
    let (code, out, _err) = run(&dir, &["--orient", "no-existe-xyz"]);
    assert_eq!(code, 0, "did not resolve sale con código 0 como Python");
    assert!(
        out.contains("did not resolve: no-existe-xyz"),
        "nombra el target, fue: {out:?}"
    );
    assert!(
        out.contains("declared modules: App"),
        "lista los módulos declarados, fue: {out:?}"
    );
}

#[test]
fn summary_json_shape_on_fixture() {
    let dir = fixture("sumjson");
    write_toml(&dir);
    let (code, out, _err) = run(&dir, &["--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    assert_eq!(v["project"], "mini");
    assert_eq!(v["symbols"], 2, "main, helper");
    assert_eq!(v["duplicates"], serde_json::Value::Null, "sin REDUNDANCY: null");
    for k in [
        "ALIVE_PRODUCT",
        "ALIVE_PRODUCT_WEAK",
        "ALIVE_NOT_PRODUCT",
        "ALIVE_BY_NESTING",
        "DEAD_CANDIDATE",
    ] {
        assert!(v["levels"][k].is_object(), "nivel {k} presente");
    }
}

#[test]
fn seams_undeclared_branch_is_literal() {
    let dir = fixture("seams");
    write_toml(&dir);
    let (code, out, _err) = run(&dir, &["--seams"]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "\n  mini: no `[seams]` in the .toml — nothing declared to detect.\n\
         \u{20} It is optional: without it the rest of the tool works the same.\n\n"
    );
}
