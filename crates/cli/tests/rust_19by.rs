//! T-RUST-19BY: a call written with an external path
//! (`std::time::Instant::now()`, `ext_crate::now()`) is never tied to a
//! project function that shares its last segment.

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
    let d = std::env::temp_dir().join(format!("mcview-19by-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let files = [
        ("Cargo.toml", "[workspace]\nmembers = [\"crates/a\", \"crates/b\"]\n"),
        (
            "crates/a/Cargo.toml",
            "[package]\nname = \"fx-a\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nextclock = \"1\"\n",
        ),
        (
            "crates/a/src/lib.rs",
            "pub mod util;\n\nuse std::time::Instant;\n\npub fn run() -> u64 {\n    let t = std::time::Instant::now();\n    let u = Instant::now();\n    let _ = extclock::now();\n    crate::util::helper() + t.elapsed().as_secs() + u.elapsed().as_secs()\n}\n",
        ),
        (
            "crates/a/src/util.rs",
            "pub fn helper() -> u64 {\n    1\n}\n",
        ),
        (
            "crates/a/tests/it/tmp_orphans.rs",
            "pub fn now() -> u32 {\n    7\n}\n",
        ),
        (
            "crates/b/Cargo.toml",
            "[package]\nname = \"fx-b\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nfx-a = { path = \"../a\" }\n",
        ),
        (
            "crates/b/src/lib.rs",
            "pub fn go() -> u64 {\n    fx_a::run()\n}\n",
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
fn an_external_path_does_not_reach_a_project_namesake() {
    let w = workspace("ext");
    let o = json(&w.0, &["--orient", "crates/a/tests/it/tmp_orphans.rs", "--no-twins"]);
    let firm: Vec<&str> = o["incoming"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|u| u["file"].as_str())
        .collect();
    assert!(
        !firm.contains(&"crates/a/src/lib.rs"),
        "std/extclock `now()` is not the test's `fn now`: {o}"
    );
    let r = json(&w.0, &["--sequence", "crates/a/src/lib.rs:run", "--all", "--weak"]);
    assert!(
        !r.to_string().contains("tmp_orphans"),
        "not even weakly: {r}"
    );
}

#[test]
fn workspace_and_crate_paths_still_resolve() {
    let w = workspace("ws");
    let util = firm_users(&w.0, "crates/a/src/util.rs");
    assert!(
        util.iter().any(|u| u == "crates/a/src/lib.rs"),
        "`crate::util::helper()` is firm: {util:?}"
    );
    let a = firm_users(&w.0, "crates/a/src/lib.rs");
    assert!(
        a.iter().any(|u| u == "crates/b/src/lib.rs"),
        "`fx_a::run()` is firm: {a:?}"
    );
}
