//! T-RUST-19BR: el índice no entra en una subcarpeta que es otro árbol git
//! (worktree enlazado, submódulo o repo anidado). La raíz misma sí se indexa.

use mcview_facts::{Config, DEFAULT_IGNORED};
use mcview_index::Index;
use std::path::{Path, PathBuf};

struct TempRoot(PathBuf);

impl TempRoot {
    fn new(tag: &str) -> TempRoot {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "mcview-nested-git-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp root");
        TempRoot(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("parent");
    }
    std::fs::write(&path, body).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
}

fn config(root: &Path) -> Config {
    Config {
        root: root.to_path_buf(),
        language: "python".to_owned(),
        ignored_dirs: DEFAULT_IGNORED.iter().map(|s| s.to_string()).collect(),
        ..Config::default()
    }
}

fn indexed(root: &Path) -> Vec<String> {
    let index = Index::from_config(config(root)).expect("index opens");
    index.facts().keys().cloned().collect()
}

/// (a) `sub/.git` como archivo (worktree enlazado o submódulo): `sub` es otro
/// árbol y no se indexa.
#[test]
fn a_linked_worktree_git_file_is_pruned() {
    let root = TempRoot::new("gitfile");
    write(root.path(), "src/a.py", "x = 1\n");
    write(root.path(), "sub/.git", "gitdir: /tmp/elsewhere\n");
    write(root.path(), "sub/src/a.py", "y = 2\n");
    assert_eq!(indexed(root.path()), vec!["src/a.py".to_owned()]);
}

/// (b) `sub/.git/` como carpeta (repo anidado): igual.
#[test]
fn b_nested_repo_git_dir_is_pruned() {
    let root = TempRoot::new("gitdir");
    write(root.path(), "src/a.py", "x = 1\n");
    write(root.path(), "sub/.git/HEAD", "ref: refs/heads/main\n");
    write(root.path(), "sub/src/a.py", "y = 2\n");
    assert_eq!(indexed(root.path()), vec!["src/a.py".to_owned()]);
}

/// (c) La raíz misma con `.git` se indexa como hoy (la regla es solo para
/// subcarpetas).
#[test]
fn c_root_with_git_is_indexed() {
    let root = TempRoot::new("rootgit");
    write(root.path(), ".git/HEAD", "ref: refs/heads/main\n");
    write(root.path(), "src/a.py", "x = 1\n");
    write(root.path(), "sub/src/a.py", "y = 2\n");
    assert_eq!(
        indexed(root.path()),
        vec!["src/a.py".to_owned(), "sub/src/a.py".to_owned()]
    );
}

/// (d) Una carpeta `.claude` sin `.git` adentro se indexa: la regla es el
/// `.git`, no el nombre de la carpeta.
#[test]
fn d_dot_folder_without_git_is_indexed() {
    let root = TempRoot::new("claude");
    write(root.path(), "src/a.py", "x = 1\n");
    write(root.path(), ".claude/notes/a.py", "y = 2\n");
    assert_eq!(
        indexed(root.path()),
        vec![".claude/notes/a.py".to_owned(), "src/a.py".to_owned()]
    );
}
