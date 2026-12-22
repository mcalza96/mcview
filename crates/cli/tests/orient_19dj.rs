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
