//! Candados de la ronda de latencia: `--exists` y la base de `--diff` leen
//! la caché en vez de extraer todo de nuevo, sin cambiar la respuesta.
//!
//! - `--exists` con caché responde lo mismo que sin caché y no reescribe el
//!   pack del proyecto (lo lee, nunca lo barre).
//! - `--diff <ref>` guarda el resumen de la base por commit: la segunda
//!   llamada lo lee y responde igual; sin caché no se guarda nada.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

mod common;
use common::*;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git").args(args).current_dir(dir).output().expect("git runs");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn run_json(dir: &Path, args: &[&str], no_cache: bool) -> Value {
    let mut cmd = Command::new(bin());
    cmd.args(args).current_dir(dir);
    if no_cache {
        cmd.env("MCVIEW_EXTRACT_NO_CACHE", "1");
    } else {
        cmd.env_remove("MCVIEW_EXTRACT_NO_CACHE");
    }
    let out = cmd.output().expect("mcview runs");
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let mut v: Value = serde_json::from_slice(&out.stdout).expect("JSON válido");
    if let Some(o) = v.as_object_mut() {
        o.remove("seconds");
        o.remove("_seconds");
    }
    v
}

const CORE: &str = "def shared(a, b):\n    total = 0\n    for x in a:\n        if x > b:\n            total += x\n    return total\n\n\
def other():\n    return shared([1], 0)\n";

const CANDIDATE: &str = "def shared(items, limit):\n    acc = 0\n    for it in items:\n        if it > limit:\n            acc += it\n    return acc\n";

fn project(name: &str) -> PathBuf {
    let dir = fixture(name);
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "dev@example.com"]);
    git(&dir, &["config", "user.name", "dev"]);
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::write(dir.join("app/core.py"), CORE).unwrap();
    fs::write(dir.join("mcview.toml"), "language = \"python\"\n").unwrap();
    fs::write(dir.join(".gitignore"), ".mcview/\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "base"]);
    dir
}

#[test]
fn exists_reads_the_cache_and_answers_as_without_it() {
    let dir = project("exists");
    fs::write(dir.join("cand.py"), CANDIDATE).unwrap();
    // Warm the project's cache, then keep the pack bytes.
    run_json(&dir, &["--json"], false);
    let pack = dir.join(".mcview/cache/pack.frm");
    let before = fs::read(&pack).expect("el resumen dejó el pack");

    let cached = run_json(&dir, &["--exists", "cand.py", "--json"], false);
    let fresh = run_json(&dir, &["--exists", "cand.py", "--json"], true);
    assert_eq!(cached, fresh, "la caché no cambia la respuesta de --exists");
    assert!(
        cached["by_name"].as_array().is_some_and(|a| !a.is_empty()),
        "el homónimo del proyecto se encuentra: {cached}"
    );
    assert_eq!(fs::read(&pack).unwrap(), before, "--exists no reescribe el pack");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn exists_memo_answers_like_no_cache_and_follows_an_edited_file() {
    let dir = project("exists-memo");
    fs::write(dir.join("cand.py"), CANDIDATE).unwrap();
    // First run writes the memo, second reads it.
    let first = run_json(&dir, &["--exists", "cand.py", "--json"], false);
    let second = run_json(&dir, &["--exists", "cand.py", "--json"], false);
    assert_eq!(first, second, "el memo no cambia la respuesta");
    assert_eq!(
        second,
        run_json(&dir, &["--exists", "cand.py", "--json"], true),
        "el memo responde igual que sin caché"
    );
    assert!(
        fs::read_dir(dir.join(".mcview/exists"))
            .expect("el memo quedó escrito")
            .flatten()
            .any(|e| e.path().extension().is_some_and(|x| x == "ent")),
        "hay al menos un memo por archivo"
    );
    // Editing a file must show through: its key changes and only it is
    // recomputed, never serving the old entry.
    let stamps = |d: &Path| -> std::collections::BTreeMap<String, std::time::SystemTime> {
        fs::read_dir(d.join(".mcview/exists"))
            .unwrap()
            .flatten()
            .filter_map(|e| {
                Some((
                    e.file_name().to_string_lossy().into_owned(),
                    e.metadata().ok()?.modified().ok()?,
                ))
            })
            .collect()
    };
    let before = stamps(&dir);
    fs::write(dir.join("app/core.py"), CORE.replace("total += x", "total -= x")).unwrap();
    let cached = run_json(&dir, &["--exists", "cand.py", "--json"], false);
    let fresh = run_json(&dir, &["--exists", "cand.py", "--json"], true);
    assert_eq!(cached, fresh, "el memo viejo no se sirve tras editar");
    let after = stamps(&dir);
    let rewritten: Vec<&String> = after
        .iter()
        .filter(|(k, t)| before.get(*k) != Some(t))
        .map(|(k, _)| k)
        .collect();
    assert_eq!(
        rewritten.len(),
        1,
        "solo el memo del archivo editado se reescribe: {rewritten:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn excluded_dir_after_memo_leaves_the_answer() {
    let dir = project("exists-exclude");
    fs::create_dir_all(dir.join("gen")).unwrap();
    fs::write(dir.join("gen/dup.py"), CORE).unwrap();
    fs::write(dir.join("cand.py"), CANDIDATE).unwrap();
    // Primera consulta: gen/ entra y sus memos quedan escritos.
    let before = run_json(&dir, &["--exists", "cand.py", "--json"], false);
    assert!(
        before["by_name"].as_array().is_some_and(|a| a
            .iter()
            .any(|m| m["already_in"].as_str().is_some_and(|s| s.starts_with("gen/")))),
        "gen/dup.py se ve antes de excluir: {before}"
    );
    assert!(
        fs::read_dir(dir.join(".mcview/exists"))
            .expect("el memo quedó escrito")
            .flatten()
            .count()
            > 0,
        "hay memos antes de excluir"
    );
    // La carpeta pasa a la exclusión: su memo sigue en disco, pero no se
    // puede servir.
    fs::write(
        dir.join("mcview.toml"),
        "language = \"python\"\n\n[exclude]\ndirs = [\"gen/\"]\n",
    )
    .unwrap();
    let cached = run_json(&dir, &["--exists", "cand.py", "--json"], false);
    let fresh = run_json(&dir, &["--exists", "cand.py", "--json"], true);
    assert_eq!(
        cached, fresh,
        "un archivo excluido por carpeta no aparece aunque tenga memo"
    );
    assert!(
        cached["by_name"].as_array().is_some_and(|a| a
            .iter()
            .all(|m| !m["already_in"].as_str().is_some_and(|s| s.starts_with("gen/")))),
        "gen/dup.py ya no se ve: {cached}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reindex_sweeps_memos_of_deleted_files() {
    let dir = project("exists-gc");
    fs::write(dir.join("cand.py"), CANDIDATE).unwrap();
    fs::write(dir.join("app/extra.py"), CORE).unwrap();
    run_json(&dir, &["--exists", "cand.py", "--json"], false);
    let memos = |d: &Path| -> usize {
        fs::read_dir(d.join(".mcview/exists"))
            .expect("el memo quedó escrito")
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "ent"))
            .count()
    };
    assert_eq!(memos(&dir), 3, "un memo por archivo fuente");
    fs::remove_file(dir.join("app/extra.py")).unwrap();
    let (code, out, err) = run(&dir, &["--reindex"]);
    assert_eq!(code, 0, "reindex: {out}{err}");
    assert_eq!(
        memos(&dir),
        2,
        "el memo del archivo borrado se limpia en --reindex"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn diff_keeps_the_base_snapshot_by_commit() {
    let dir = project("diff");
    fs::write(dir.join("app/extra.py"), CANDIDATE).unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "extra"]);
    let memo = dir.join(".mcview/diff-base");

    let fresh = run_json(&dir, &["--diff", "HEAD~1", "--json"], true);
    assert!(!memo.exists(), "sin caché no se guarda la base");

    let first = run_json(&dir, &["--diff", "HEAD~1", "--json"], false);
    let saved: Vec<_> = fs::read_dir(&memo).expect("la base quedó guardada").flatten().collect();
    assert_eq!(saved.len(), 1, "un resumen por commit base");
    let second = run_json(&dir, &["--diff", "HEAD~1", "--json"], false);

    assert_eq!(first, fresh, "la base guardada no cambia la respuesta");
    assert_eq!(second, fresh, "leer la base guardada responde igual");
    let _ = fs::remove_dir_all(&dir);
}
