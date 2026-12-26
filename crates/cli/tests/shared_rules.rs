//! Four rules that do not depend on the language, on one small program in
//! Rust, Go, TypeScript and Python (`shared_rules.txt`): a chain may span
//! several lines, a syntax error loses only what surrounds it, reading a
//! field is not calling a method, and what comes out of a library stays
//! outside the project. The four languages must give the same answer.

mod common;
use common::*;
use std::collections::BTreeSet;

const PROGRAM: &str = include_str!("shared_rules.txt");

const CASES: [&str; 5] =
    ["no_field_read", "no_from_outside", "yes_broken", "yes_maker", "yes_multiline"];

fn case(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.split('.').next().unwrap_or(name)
}

/// The cases that use `target`, as `--orient` lists them.
fn users(dir: &std::path::Path, target: &str) -> BTreeSet<String> {
    let answer = json(dir, &["--orient", target]);
    answer["symbol_targets"][0]["uses"]
        .as_array()
        .expect("uses of the symbol")
        .iter()
        .map(|u| case(u["file"].as_str().unwrap()).to_owned())
        .filter(|c| CASES.contains(&c.as_str()))
        .collect()
}

/// `keep` is the method; `maker` is what runs when a `Crate` is built, if the
/// language gives it a symbol of its own.
fn check(language: &str, keep: &str, maker: Option<&str>) {
    let dir = fixture(&format!("shared-rules-{language}"));
    let mut seen = BTreeSet::new();
    for block in PROGRAM.split("\n=== ").skip(1) {
        let (head, body) = block.split_once('\n').unwrap_or((block, ""));
        let (lang, path) = head.split_once(' ').expect("`=== language path`");
        if lang == language {
            write(&dir, path, &format!("{body}\n"));
            seen.insert(case(path));
        }
    }
    for c in CASES {
        assert!(seen.contains(c), "{language}: the program has no {c}");
    }
    let config = format!(
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"{language}\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n"
    );
    write(&dir, "mcview.toml", &config);

    let expected = ["yes_broken", "yes_multiline"].map(str::to_owned).into();
    assert_eq!(users(&dir, keep), expected, "{language}: who calls {keep}");
    if let Some(maker) = maker {
        let expected = ["yes_maker"].map(str::to_owned).into();
        assert_eq!(users(&dir, maker), expected, "{language}: who runs {maker}");
    }
}

#[test]
fn rust_rules() {
    check("rust", "src/things.rs::keep", Some("src/things.rs::new"));
}

#[test]
fn go_rules() {
    check("go", "src/things/things.go::Keep", Some("src/things/things.go::New"));
}

#[test]
fn typescript_rules() {
    // A TypeScript constructor is part of its class, not a symbol.
    check("typescript", "src/things.ts::keep", None);
}

#[test]
fn python_rules() {
    check("python", "src/pkg/things.py::keep", Some("src/pkg/things.py::__init__"));
}
