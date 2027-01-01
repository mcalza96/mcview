//! Every `git` the product starts goes through `mcview_facts::git_in`,
//! so they all carry the same settings. Tests may start their own.

mod common;

use common::repo_root;
use std::fs;
use std::path::{Path, PathBuf};

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).expect("source folder").flatten() {
        let p = e.path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The text above the file's test module. `mod x;` under the same attribute
/// is only a declaration: what follows it is still product.
fn product(text: &str) -> &str {
    let mark = "\n#[cfg(test)]\nmod ";
    text.match_indices(mark)
        .find(|(at, _)| {
            let line = text[at + mark.len()..].lines().next().unwrap_or("");
            line.trim_end().ends_with('{')
        })
        .map_or(text, |(at, _)| &text[..at])
}

#[test]
fn only_git_in_starts_git() {
    let mut files = Vec::new();
    for e in fs::read_dir(repo_root().join("crates")).expect("crates").flatten() {
        let src = e.path().join("src");
        if src.is_dir() {
            sources(&src, &mut files);
        }
    }
    files.sort();
    let mut found = Vec::new();
    for f in &files {
        let text = fs::read_to_string(f).unwrap_or_default().replace("\r\n", "\n");
        for _ in product(&text).matches("Command::new(\"git\")") {
            found.push(f.file_name().unwrap().to_string_lossy().into_owned());
        }
    }
    assert_eq!(
        found,
        ["worktree.rs"],
        "start git with mcview_facts::git_in(dir), not Command::new"
    );
}

/// git starts its hooks with `GIT_DIR=.`, which means another folder once
/// the query moves to the project's: it does not choose the repository.
#[test]
fn an_inherited_relative_git_dir_does_not_choose_the_repository() {
    let tmp = common::fixture("relative-git-dir");
    let dir = tmp.path();
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git");
        assert!(ok.status.success(), "{args:?}");
    };
    fs::write(dir.join("a.py"), "def one():\n    return 1\n").unwrap();
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "x"]);
    for e in fs::read_dir(dir.join(".git")).unwrap().flatten() {
        fs::rename(e.path(), dir.join(e.file_name())).unwrap();
    }
    fs::remove_dir(dir.join(".git")).unwrap();
    git(&["--git-dir=.", "config", "core.worktree", "."]);
    let toml = "[project]\nname = \"x\"\nroot = \".\"\nlanguage = \"python\"\n";
    fs::write(dir.join("mcview.toml"), toml).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_mcview"))
        .args(["--diff", "HEAD"])
        .env("GIT_DIR", ".")
        .current_dir(dir)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("not inside a git repository"), "{said}");
}
