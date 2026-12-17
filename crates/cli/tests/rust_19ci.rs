//! T-RUST-19CI: cross-crate calls written with the package name
//! (`fx_a::util::compare`, `Store::snapshot_of` after `use fx_a::Store`)
//! resolve firmly. The extractor roots modules at the crate directory
//! (`a::util`) while code writes the package (`fx_a::util`), so those paths
//! never matched; and a homonym type in the caller's crate made the
//! imported `Store` ambiguous.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn workspace(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("mcview-19ci-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let files = [
        ("Cargo.toml", "[workspace]\nmembers = [\"crates/a\", \"crates/b\"]\n"),
        (
            "crates/a/Cargo.toml",
            "[package]\nname = \"fx-a\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        ),
        (
            "crates/a/src/lib.rs",
            "pub mod util;\n\npub struct Store;\n\nimpl Store {\n    pub fn snapshot_of(n: u32) -> u32 {\n        n + 1\n    }\n}\n",
        ),
        (
            "crates/a/src/util.rs",
            "pub fn compare(x: u32) -> u32 {\n    x * 2\n}\n",
        ),
        (
            "crates/b/Cargo.toml",
            "[package]\nname = \"fx-b\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nfx-a = { path = \"../a\" }\n",
        ),
        (
            "crates/b/src/lib.rs",
            "use fx_a::Store;\n\npub mod hook;\n\npub fn run() -> u32 {\n    let s = Store::snapshot_of(1);\n    fx_a::util::compare(s)\n}\n",
        ),
        (
            "crates/b/src/hook.rs",
            "pub struct Store {\n    pub n: u32,\n}\n\nimpl Store {\n    pub fn get(&self) -> u32 {\n        self.n\n    }\n}\n",
        ),
    ];
    for (p, t) in files {
        let path = d.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, t).unwrap();
    }
    let st = Command::new(bin())
        .arg("--init")
        .current_dir(&d)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "--init");
    Dir(d)
}

fn json(dir: &Path, args: &[&str]) -> Value {
    let out = Command::new(bin())
        .args(args)
        .arg("--json")
        .env("MCVIEW_EXTRACT_NO_CACHE", "1")
        .current_dir(dir)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("{args:?}: {}", String::from_utf8_lossy(&out.stdout)))
}

/// Files listed as firm users of `target`.
fn firm_users(dir: &Path, target: &str) -> Vec<String> {
    json(dir, &["--orient", target, "--no-twins"])["incoming"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["file"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_path_written_with_the_package_name_is_firm() {
    let w = workspace("ruta");
    let users = firm_users(&w.0, "crates/a/src/util.rs");
    assert!(
        users.iter().any(|u| u == "crates/b/src/lib.rs"),
        "`fx_a::util::compare(s)` is a firm use: {users:?}"
    );
}

#[test]
fn an_imported_type_wins_over_a_homonym_in_the_callers_crate() {
    let w = workspace("homonimo");
    let users = firm_users(&w.0, "crates/a/src/lib.rs");
    assert!(
        users.iter().any(|u| u == "crates/b/src/lib.rs"),
        "`Store::snapshot_of` after `use fx_a::Store` is firm: {users:?}"
    );
    let hook = firm_users(&w.0, "crates/b/src/hook.rs");
    assert!(
        !hook.iter().any(|u| u == "crates/b/src/lib.rs"),
        "the homonym `Store` gains no user: {hook:?}"
    );
}

#[test]
fn the_flow_reaches_both_calls_firmly() {
    let w = workspace("flujo");
    let r = json(&w.0, &["--sequence", "crates/b/src/lib.rs:run", "--all"]);
    assert!(
        r["reachable"].as_u64().unwrap() >= 3,
        "run, snapshot_of and compare: {r}"
    );
}
