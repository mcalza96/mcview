//! T-RUST-19DT retorno 1: el aviso de `[exclude].dirs` habla del árbol de
//! trabajo del usuario. La base de `--diff` se analiza en una copia (git
//! worktree) que no trae las carpetas ignoradas por git, así que ahí no avisa;
//! una entrada que de verdad no calza en el árbol del usuario sigue avisando
//! una sola vez.

mod common;
use common::*;

use std::path::{Path, PathBuf};
use std::process::Command;

struct Proyecto(PathBuf);

impl Drop for Proyecto {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// Repo git con `target/` ignorado y presente SOLO en el árbol de trabajo
/// (como en un proyecto real), más un cambio sin commitear para que `--diff`
/// tenga algo que comparar. `dirs` es el cuerpo del array de `[exclude].dirs`.
fn proyecto(tag: &str, dirs: &str) -> Proyecto {
    let dir = temp_base().join(format!("mcview-19dt-diff-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp root");
    git(&dir, &["init", "-q", "."]);
    git(&dir, &["config", "user.email", "dev@example.com"]);
    git(&dir, &["config", "user.name", "dev"]);
    write(
        &dir,
        "mcview.toml",
        &format!("[project]\nname = \"r\"\nroot = \".\"\n\n[exclude]\ndirs = [{dirs}]\n"),
    );
    write(&dir, "src/lib.rs", "pub fn a() -> i32 { 1 }\n");
    write(&dir, ".gitignore", "target\n");
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    // La copia de la base (git worktree) no lleva `target/`: solo el árbol de
    // trabajo lo tiene.
    write(&dir, "target/g.rs", "pub fn basura() -> i32 { 1 }\n");
    write(
        &dir,
        "src/lib.rs",
        "pub fn a() -> i32 { 1 }\npub fn b() -> i32 { a() }\n",
    );
    Proyecto(dir)
}

#[test]
fn diff_no_avisa_de_una_entrada_que_calza_en_el_arbol_del_usuario() {
    let dir = proyecto("calza", "\"target/\"");
    let (code, out, err) = run(&dir.0, &["--diff", "HEAD"]);
    assert_eq!(code, 0, "stderr: {err}\nstdout: {out}");
    assert!(
        !err.contains("matches no folder"),
        "la copia de la base no avisa: `target/` calza en el árbol del usuario\n{err}"
    );
    assert!(!out.is_empty(), "el diff sigue imprimiendo su salida");
}

#[test]
fn diff_avisa_una_vez_lo_que_de_verdad_no_calza() {
    let dir = proyecto("sobra", "\"target/\", \"no-existe/\"");
    let (code, out, err) = run(&dir.0, &["--diff", "HEAD"]);
    assert_eq!(code, 0, "stderr: {err}\nstdout: {out}");
    assert_eq!(
        err.matches("matches no folder").count(),
        1,
        "`no-existe/` avisa una sola vez: {err}"
    );
    assert!(
        err.contains("warning: [exclude].dirs: \"no-existe/\" matches no folder"),
        "el aviso nombra la entrada que sobra en inglés: {err}"
    );
    assert!(
        !err.contains("target/"),
        "`target/` calza en el árbol del usuario y no avisa: {err}"
    );
    assert!(!out.is_empty(), "el diff sigue imprimiendo su salida");
}
