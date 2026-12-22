//! T-RUST-19DJ: `changed_symbols[].untouched_arms` names the sibling
//! `match`/`if` arms the diff did not touch, with their line and pattern.

mod common;
use common::*;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn git(dir: &Path, args: &[&str]) {
    let st = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "git {args:?}");
}

/// A committed fixture: the base every test diffs against.
fn base(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let d = fixture(name);
    write(&d, "Cargo.toml", "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
    for (p, t) in files {
        write(&d, p, t);
    }
    let st = Command::new(bin())
        .arg("--init")
        .current_dir(&d)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "--init");
    git(&d, &["init", "-q"]);
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-q", "-m", "base"]);
    d
}

fn edit(dir: &Path, rel: &str, from: &str, to: &str) {
    let p = dir.join(rel);
    let src = std::fs::read_to_string(&p).unwrap();
    let src = src.replace(from, to);
    std::fs::write(p, src).unwrap();
}

const RUST: &str = "\
pub enum Estado { A, B, C }

pub fn decide(e: Estado) -> u32 {
    match e {
        Estado::A => 1,
        Estado::B => 2,
        Estado::C => 3,
    }
}

pub fn plain(x: u32) -> u32 {
    x + 1
}
";

#[test]
fn a_changed_match_arm_lists_its_untouched_siblings() {
    let d = base("19dj-match", &[("src/lib.rs", RUST)]);
    edit(&d, "src/lib.rs", "Estado::A => 1,", "Estado::A => 10,");
    edit(&d, "src/lib.rs", "    x + 1\n", "    x + 2\n");

    let v = json(&d, &["--diff", "HEAD"]);
    let cs = v["changed_symbols"].as_array().unwrap_or_else(|| panic!("{v}"));
    let get = |n: &str| cs.iter().find(|f| f["symbol"] == n).unwrap_or_else(|| panic!("{n}: {v}"));
    assert_eq!(get("decide")["change"], "body", "{v}");
    assert_eq!(
        get("decide")["untouched_arms"],
        json!([
            {"loc": "src/lib.rs:6", "arm": "Estado::B"},
            {"loc": "src/lib.rs:7", "arm": "Estado::C"},
        ]),
        "{v}"
    );
    // A change outside every `match`/`if` has nothing to report.
    assert_eq!(get("plain")["untouched_arms"], json!([]), "{v}");
}

#[test]
fn an_if_else_reports_its_untouched_branch_and_other_languages_have_no_field() {
    let rs = "\
pub fn fondo(final_: bool) -> bool {
    if final_ {
        true
    } else {
        false
    }
}
";
    let py = "def suma(x):\n    return x + 1\n";
    let d = base("19dj-if", &[("src/lib.rs", rs), ("src/app.py", py)]);
    edit(&d, "src/lib.rs", "        true\n", "        false\n");
    edit(&d, "src/app.py", "x + 1", "x + 2");

    let v = json(&d, &["--diff", "HEAD"]);
    let cs = v["changed_symbols"].as_array().unwrap_or_else(|| panic!("{v}"));
    let get = |n: &str| cs.iter().find(|f| f["symbol"] == n).unwrap_or_else(|| panic!("{n}: {v}"));
    assert_eq!(
        get("fondo")["untouched_arms"],
        json!([{"loc": "src/lib.rs:4", "arm": "else"}]),
        "{v}"
    );
    // Rust knows arms; Python keeps the field absent, not a false empty.
    assert!(get("suma").get("untouched_arms").is_none(), "{v}");
}

/// The `untouched_arms` of the changed symbol `name` in a fresh diff.
fn arms(dir: &Path, name: &str) -> serde_json::Value {
    let v = json(dir, &["--diff", "HEAD"]);
    let cs = v["changed_symbols"]
        .as_array()
        .unwrap_or_else(|| panic!("{v}"));
    cs.iter()
        .find(|f| f["symbol"] == name)
        .map(|f| f["untouched_arms"].clone())
        .unwrap_or_else(|| panic!("{name}: {v}"))
}

#[test]
fn a_line_deleted_inside_a_match_arm_lists_the_other_arms() {
    let rs = "\
pub fn elige(x: u32) -> u32 {
    match x {
        1 => {
            avisa();
            registra();
            1
        }
        2 if true => 2,
        3 | 4 => 3,
    }
}
";
    let d = base("19dj-borra-match", &[("src/lib.rs", rs)]);
    edit(&d, "src/lib.rs", "            avisa();\n", "");

    assert_eq!(
        arms(&d, "elige"),
        json!([
            {"loc": "src/lib.rs:7", "arm": "2 if true"},
            {"loc": "src/lib.rs:8", "arm": "3 | 4"},
        ])
    );
}

#[test]
fn a_line_deleted_inside_an_if_branch_lists_the_else() {
    let rs = "\
pub fn mira(final_: bool) -> bool {
    if final_ {
        avisa();
        true
    } else {
        false
    }
}
";
    let d = base("19dj-borra-if", &[("src/lib.rs", rs)]);
    edit(&d, "src/lib.rs", "        avisa();\n", "");

    assert_eq!(
        arms(&d, "mira"),
        json!([{"loc": "src/lib.rs:4", "arm": "else"}])
    );
}

#[test]
fn a_line_deleted_outside_every_arm_still_reports_nothing() {
    let rs = "\
pub fn fuera(x: u32) -> u32 {
    let y = x + 1;
    if x > 0 {
        y
    } else {
        0
    }
}
";
    let d = base("19dj-borra-fuera", &[("src/lib.rs", rs)]);
    edit(&d, "src/lib.rs", "    let y = x + 1;\n", "");

    assert_eq!(arms(&d, "fuera"), json!([]));
}

const CADENA: &str = "\
pub fn cadena(x: u32) -> u32 {
    if x == 1 {
        10
    } else if x == 2 {
        20
    } else if x == 3 {
        30
    } else {
        40
    }
}
";

#[test]
fn changing_the_first_else_if_branch_lists_every_sibling() {
    let d = base("19dj-cadena-1", &[("src/lib.rs", CADENA)]);
    edit(&d, "src/lib.rs", "        10\n", "        11\n");

    assert_eq!(
        arms(&d, "cadena"),
        json!([
            {"loc": "src/lib.rs:4", "arm": "x == 2"},
            {"loc": "src/lib.rs:6", "arm": "x == 3"},
            {"loc": "src/lib.rs:8", "arm": "else"},
        ])
    );
}

#[test]
fn changing_a_middle_else_if_branch_lists_every_sibling() {
    let d = base("19dj-cadena-2", &[("src/lib.rs", CADENA)]);
    edit(&d, "src/lib.rs", "        20\n", "        21\n");

    assert_eq!(
        arms(&d, "cadena"),
        json!([
            {"loc": "src/lib.rs:2", "arm": "x == 1"},
            {"loc": "src/lib.rs:6", "arm": "x == 3"},
            {"loc": "src/lib.rs:8", "arm": "else"},
        ])
    );
}

#[test]
fn a_one_line_if_else_marks_only_the_arm_holding_the_change() {
    let rs = "\
pub fn corto(x: Option<i32>) -> i32 {
    if let Some(y) = x { y + 1 } else { 0 }
}
";
    let d = base("19dj-corto-if", &[("src/lib.rs", rs)]);
    edit(&d, "src/lib.rs", "y + 1", "y + 2");

    assert_eq!(
        arms(&d, "corto"),
        json!([{"loc": "src/lib.rs:2", "arm": "else"}])
    );
}

#[test]
fn a_one_line_match_marks_only_the_arm_holding_the_change() {
    let rs = "\
pub fn uno(x: u32) -> u32 {
    match x { 1 => 10, 2 => 20, 3 => 30 }
}
";
    let d = base("19dj-corto-match", &[("src/lib.rs", rs)]);
    edit(&d, "src/lib.rs", "2 => 20", "2 => 21");

    assert_eq!(
        arms(&d, "uno"),
        json!([
            {"loc": "src/lib.rs:2", "arm": "1"},
            {"loc": "src/lib.rs:2", "arm": "3"},
        ])
    );
}
