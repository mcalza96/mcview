//! One small program written in Rust, Go, TypeScript and Python
//! (`receiver_matrix.txt`). Two types have a method with the same name; the
//! type of the receiver decides which one each call uses, and the four
//! languages must give the same answer.

mod common;
use common::*;
use std::collections::BTreeSet;

const PROGRAM: &str = include_str!("receiver_matrix.txt");

/// `(path, content)` of the files of one language.
fn files(language: &str) -> Vec<(&'static str, String)> {
    PROGRAM
        .split("\n=== ")
        .skip(1)
        .filter_map(|block| {
            let (head, body) = block.split_once('\n').unwrap_or((block, ""));
            let (lang, path) = head.split_once(' ').expect("`=== language path`");
            (lang == language).then(|| (path, format!("{body}\n")))
        })
        .collect()
}

fn case(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.split('.').next().unwrap_or(name)
}

fn check(language: &str, target: &str) {
    let dir = fixture(&format!("matrix-{language}"));
    let files = files(language);
    for (path, content) in &files {
        write(&dir, path, content);
    }
    let config = format!(
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"{language}\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n"
    );
    write(&dir, "mcview.toml", &config);

    let expected: BTreeSet<&str> =
        files.iter().map(|(p, _)| case(p)).filter(|c| c.starts_with("yes_")).collect();
    assert_eq!(expected.len(), 10, "{language}: ten ways to reach the method");
    let traps = files.iter().filter(|(p, _)| case(p).starts_with("no_")).count();
    assert_eq!(traps, 4, "{language}: four calls that are not of this method");

    // `incoming` stops at eight files; the uses of the symbol are all there.
    let answer = json(&dir, &["--orient", target]);
    let uses = answer["symbol_targets"][0]["uses"].as_array().expect("uses of the method");
    // The file of the types is a user too when a type inherits the method.
    let got: BTreeSet<&str> = uses
        .iter()
        .map(|u| case(u["file"].as_str().unwrap()))
        .filter(|c| c.starts_with("yes_") || c.starts_with("no_"))
        .collect();
    assert_eq!(got, expected, "{language}: who calls {target}");
}

#[test]
fn rust_receivers() {
    check("rust", "src/things.rs::keep");
}

#[test]
fn go_receivers() {
    check("go", "src/things/things.go::Keep");
}

#[test]
fn typescript_receivers() {
    check("typescript", "src/things.ts::keep");
}

#[test]
fn python_receivers() {
    check("python", "src/pkg/things.py::keep");
}
