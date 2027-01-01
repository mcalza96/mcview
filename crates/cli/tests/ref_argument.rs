//! A ref that starts with `-` is not a ref: every command that takes one
//! says so, in both channels.

mod common;
use common::*;
use serde_json::json;

fn project(name: &str) -> Dir {
    let d = fixture(name);
    write(&d.0, "mcview.toml", "[project]\nname = \"ref\"\nroot = \".\"\nlanguage = \"python\"\n");
    write(&d.0, "taller.py", "def lijar(x):\n    return x + 1\n");
    git_en(&d.0, &["init", "-q"]);
    git_en(&d.0, &["add", "."]);
    git_en(&d.0, &["-c", "user.name=dev", "-c", "user.email=dev@example.com", "commit", "-q", "-m", "base"]);
    d
}

#[test]
fn the_terminal_rejects_it() {
    let d = project("ref-argument-cli");
    for args in [
        vec!["--diff", "-ref"],
        vec!["--diff", "-ref", "--json"],
        vec!["--debt", "--since", "-ref"],
        vec!["--diagram", "--since", "-ref"],
    ] {
        let (code, out, err) = run(&d.0, &args);
        assert_eq!(code, 1, "{args:?}: {out}");
        assert!(err.contains("a ref must not start with '-'"), "{args:?}: {err}");
    }
    let (code, _, err) = run(&d.0, &["--diff", "HEAD"]);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn the_mcp_rejects_it() {
    let d = project("ref-argument-mcp");
    let answer = mcp_text(&d.0, "mcview_diff", json!({"ref": "-ref"}));
    assert!(answer.contains("a ref must not start with '-'"), "{answer}");
}

#[test]
fn the_previous_branch_is_still_a_ref() {
    let d = project("ref-argument-previous");
    git_en(&d.0, &["checkout", "-q", "-b", "otra"]);
    let (code, _, err) = run(&d.0, &["--debt", "--since", "-"]);
    assert_eq!(code, 0, "{err}");
}
