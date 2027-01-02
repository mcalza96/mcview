//! A hidden folder that git ignores holds what a tool wrote, not code of the
//! project: no command counts its source files.

mod common;
use common::*;
use std::fs;
use std::path::Path;

const TOTAL: &str = "export function orderTotal(lines: number[]) {\n  const open = lines.filter((n) => n > 0);\n  const sum = open.reduce((a, b) => a + b, 0);\n  const tax = Math.round(sum * 0.19);\n  return sum + tax;\n}\n";

fn put(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A project with one function and a compiled copy of it in `.output`.
fn project(dir: &Path) {
    put(
        dir,
        "mcview.toml",
        "[project]\nname = \"shop\"\nroot = \".\"\nlanguage = \"typescript\"\n\n[entrypoints]\ndirs = [\"src/main\"]\n",
    );
    put(dir, "src/total.ts", TOTAL);
    put(dir, "src/main.ts", "import { orderTotal } from \"./total\";\nexport function main() {\n  return orderTotal([1, 2]);\n}\n");
    put(dir, ".output/server/total.ts", TOTAL);
}

fn groups(dir: &Path) -> usize {
    let (code, out, err) = run(dir, &["--duplicates", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json");
    v["total"].as_u64().unwrap_or_else(|| panic!("no total: {out}")) as usize
}

#[test]
fn source_that_git_ignores_in_a_hidden_folder_is_not_of_the_project() {
    let dir = fixture("hidden-ignored");
    project(&dir);
    assert_eq!(groups(&dir), 1, "without git the folder stays in");

    git_en(&dir, &["init", "-q", "."]);
    assert_eq!(groups(&dir), 1, "git does not ignore it");

    put(&dir, ".gitignore", ".output\n.mcview\n");
    assert_eq!(groups(&dir), 0, "git ignores it");

    put(&dir, ".preview/total.ts", TOTAL);
    assert_eq!(groups(&dir), 1, "a new file in a hidden folder that is not ignored counts");
}

#[test]
fn diff_does_not_count_a_build_written_to_a_hidden_folder() {
    let dir = fixture("hidden-ignored-diff");
    project(&dir);
    put(&dir, ".gitignore", ".output\n.mcview\n");
    git_en(&dir, &["init", "-q", "."]);
    git_en(&dir, &["add", "."]);
    git_en(&dir, &["commit", "-q", "-m", "start"]);
    put(&dir, "src/main.ts", "import { orderTotal } from \"./total\";\nexport function main() {\n  return orderTotal([1, 2, 3]);\n}\n");
    let (code, out, err) = run(&dir, &["--diff", "HEAD"]);
    assert_eq!(code, 0, "{err}");
    assert!(!out.contains(".output"), "{out}");
    let (_, json, _) = run(&dir, &["--diff", "HEAD", "--json"]);
    assert!(!json.contains(".output"), "{json}");
    let v: serde_json::Value = serde_json::from_str(&json).expect("json");
    assert_eq!(v["net_total"], 0, "{json}");
}

#[test]
fn a_tracked_file_and_a_folder_the_config_names_stay_in() {
    let dir = fixture("hidden-ignored-kept");
    project(&dir);
    put(&dir, ".gitignore", ".output\n.mcview\n");
    git_en(&dir, &["init", "-q", "."]);
    git_en(&dir, &["add", "-f", ".output/server/total.ts"]);
    put(&dir, ".output/server/other.ts", TOTAL);
    let (_, out, _) = run(&dir, &["--duplicates"]);
    assert!(out.contains(".output/server/total.ts"), "tracked: {out}");
    assert!(!out.contains(".output/server/other.ts"), "ignored beside it: {out}");

    git_en(&dir, &["rm", "-q", "--cached", ".output/server/total.ts"]);
    assert_eq!(groups(&dir), 0, "no longer tracked");
    let toml = fs::read_to_string(dir.join("mcview.toml")).unwrap();
    put(&dir, "mcview.toml", &format!("{toml}\n[roots]\ndirs = [\".output/\"]\n"));
    assert_eq!(groups(&dir), 1, "the config names it");
}

#[test]
fn diff_sees_a_file_deleted_from_a_hidden_folder() {
    let dir = fixture("hidden-deleted-diff");
    project(&dir);
    put(&dir, ".gitignore", ".output\n.mcview\n");
    put(&dir, ".scripts/extra.ts", "export function extra(a: number) {\n  return a + 1;\n}\n");
    git_en(&dir, &["init", "-q", "."]);
    git_en(&dir, &["add", "."]);
    git_en(&dir, &["commit", "-q", "-m", "start"]);
    git_en(&dir, &["rm", "-q", ".scripts/extra.ts"]);
    let (_, out, err) = run(&dir, &["--diff", "HEAD"]);
    assert!(out.contains("files touched: 1"), "{out}{err}");
}
