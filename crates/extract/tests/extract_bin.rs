//! T-RUST-04P acceptance (1), first half: the `mcview-extract` binary is
//! byte-deterministic, its stdout deserializes to the `crates/facts`
//! contract (`relpath → FileFacts`, one entry per file), and the optional
//! config excludes what the `Config` says.

use mcview_extract::FileFacts;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> PathBuf {
    // The harness drops test executables under `target/.../out/`; walk up
    // from there until `mcview-extract` appears (usually `target/debug/`).
    let exe = std::env::current_exe().expect("test executable path");
    let mut dir: Option<&Path> = exe.parent();
    for _ in 0..8 {
        let Some(d) = dir else { break };
        let cand = d.join(format!("mcview-extract{}", std::env::consts::EXE_SUFFIX));
        if cand.is_file() {
            return cand;
        }
        dir = d.parent();
    }
    panic!("mcview-extract binary not found above {}", exe.display());
}

fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/rust_fixture")
}

fn run(root: &PathBuf, config: Option<&PathBuf>) -> (i32, Vec<u8>, String) {
    let mut cmd = Command::new(bin());
    cmd.arg(root);
    if let Some(c) = config {
        cmd.arg(c);
    }
    let out = cmd.output().expect("run mcview-extract");
    (
        out.status.code().unwrap_or(-1),
        out.stdout,
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn binary_is_byte_deterministic_over_the_fixture() {
    let root = fixture_root();
    let (c1, o1, _) = run(&root, None);
    let (c2, o2, _) = run(&root, None);
    assert_eq!(c1, 0, "first run exits 0");
    assert_eq!(c2, 0, "second run exits 0");
    assert!(!o1.is_empty(), "stdout carries the JSON map");
    assert_eq!(o1, o2, "two runs over the same root are byte-identical");
    assert!(o1.ends_with(b"\n"), "single trailing newline, like the oracle");
}

#[test]
fn binary_stdout_deserializes_to_file_facts_per_file() {
    let root = fixture_root();
    let (code, stdout, stderr) = run(&root, None);
    assert_eq!(code, 0, "exit 0 (stderr: {stderr})");
    let map: BTreeMap<String, FileFacts> =
        serde_json::from_slice(&stdout).expect("stdout is relpath → FileFacts");
    assert_eq!(
        map.keys().cloned().collect::<Vec<_>>(),
        vec!["src/lib.rs".to_owned(), "src/util.rs".to_owned()],
        "one entry per .rs file, sorted"
    );
    let lib = &map["src/lib.rs"];
    let names: Vec<&str> = lib.symbols.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["entrada", "helper", "Contador", "nuevo", "incrementar"],
        "lib.rs inventory through the binary"
    );
    assert_eq!(map["src/util.rs"].symbols.len(), 1, "util.rs has `doble`");
    assert_eq!(map["src/util.rs"].symbols[0].name, "doble");
}

#[test]
fn binary_without_config_skips_target_and_with_config_excludes_patterns() {
    let dir = std::env::temp_dir().join(format!("mcview-extract-bin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("target")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/a.rs"), "pub fn alfa() -> i32 { 1 }\n").unwrap();
    std::fs::write(
        dir.join("target/generado.rs"),
        "pub fn basura() -> i32 { 0 }\n",
    )
    .unwrap();

    // Without config: everything except `target/`.
    let (code, stdout, stderr) = run(&dir, None);
    assert_eq!(code, 0, "exit 0 (stderr: {stderr})");
    let map: BTreeMap<String, FileFacts> =
        serde_json::from_slice(&stdout).expect("stdout parses");
    assert!(
        map.contains_key("src/a.rs"),
        "sources are listed (got {:?})",
        map.keys().collect::<Vec<_>>()
    );
    assert!(
        !map.keys().any(|k| k.contains("target")),
        "build output never ships: {:?}",
        map.keys().collect::<Vec<_>>()
    );

    // With config: `[exclude] patterns` apply (regex search, like Python's
    // `re.search`); `ignored_dirs` prune the walk.
    let toml = "[project]\nname = \"t\"\nroot = \".\"\n\n[exclude]\npatterns = [\"src/a\"]\n";
    let cfg = dir.join("mcview.toml");
    std::fs::write(&cfg, toml).unwrap();
    let (code, stdout, stderr) = run(&dir, Some(&cfg));
    assert_eq!(code, 0, "exit 0 with config (stderr: {stderr})");
    let map: BTreeMap<String, FileFacts> =
        serde_json::from_slice(&stdout).expect("stdout parses with config");
    assert!(
        !map.contains_key("src/a.rs"),
        "the excluded pattern is gone: {:?}",
        map.keys().collect::<Vec<_>>()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn binary_rejects_a_missing_root_on_stderr() {
    let missing = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/no-existe");
    let (code, stdout, stderr) = run(&missing, None);
    assert_ne!(code, 0, "a missing root fails");
    assert!(stdout.is_empty(), "stdout stays clean: only errors on stderr");
    assert!(!stderr.is_empty(), "the error names the problem");
}
