//! T-RUST-19CF: a `use super::*;` in a test module (or any glob over
//! `std`/`core`/`alloc`) does not make the file's receiver calls bind
//! firmly to project functions of the same name: `(0..3).collect()` is not
//! a use of the project's `fn collect`. A glob over a project module keeps
//! resolving plain calls as before.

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

fn project(name: &str, files: &[(&str, &str)]) -> Dir {
    let d = std::env::temp_dir().join(format!("mcview-19cf-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let mut all = vec![
        (
            "Cargo.toml",
            "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        ),
        ("src/lib.rs", "pub mod a;\npub mod b;\npub mod util;\npub mod c;\npub mod table;\n"),
        ("src/a.rs", "pub fn collect(n: u32) -> u32 {\n    n\n}\n"),
        ("src/util.rs", "pub fn helper() -> u32 {\n    1\n}\n"),
        ("src/c.rs", "use crate::util::*;\n\npub fn llama() -> u32 {\n    helper()\n}\n"),
    ];
    all.extend_from_slice(files);
    for (p, t) in all {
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

/// Files listed as users of `target` with firm evidence.
fn firm_users(dir: &Path, target: &str) -> Vec<String> {
    let out = Command::new(bin())
        .args(["--orient", target, "--no-twins", "--json"])
        .env("MCVIEW_EXTRACT_NO_CACHE", "1")
        .current_dir(dir)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&out.stdout)));
    v["incoming"]
        .as_array()
        .unwrap_or_else(|| panic!("no `incoming` in {v}"))
        .iter()
        .map(|u| u["file"].as_str().unwrap().to_owned())
        .collect()
}

const B_WITH_TEST_GLOB: &str = "pub fn usa() -> Vec<u32> {\n    (0..3).collect()\n}\n\n\
#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn t() {\n        assert_eq!(usa().len(), 3);\n    }\n}\n";

#[test]
fn a_test_glob_does_not_bind_collect_to_the_project_fn() {
    let p = project("tests", &[("src/b.rs", B_WITH_TEST_GLOB)]);
    let users = firm_users(&p.0, "src/a.rs");
    assert!(
        !users.iter().any(|u| u == "src/b.rs"),
        "`(0..3).collect()` is not a use of fn collect: {users:?}"
    );
}

#[test]
fn a_std_glob_does_not_bind_collect_either() {
    let b = "use std::collections::*;\n\npub fn usa() -> Vec<u32> {\n    (0..3).collect()\n}\n";
    let p = project("std", &[("src/b.rs", b)]);
    let users = firm_users(&p.0, "src/a.rs");
    assert!(!users.iter().any(|u| u == "src/b.rs"), "{users:?}");
}

#[test]
fn a_project_glob_still_resolves_a_plain_call() {
    let p = project("crate", &[("src/b.rs", B_WITH_TEST_GLOB)]);
    let users = firm_users(&p.0, "src/util.rs");
    assert!(
        users.iter().any(|u| u == "src/c.rs"),
        "`use crate::util::*` + `helper()` stays firm: {users:?}"
    );
}

#[test]
fn a_project_glob_keeps_a_receiver_call_as_weak_evidence() {
    // A project type's own `insert` called through a receiver, with its
    // module brought in by a glob: never firm (above), never dead either.
    let table = "pub struct Table {\n    pub n: u32,\n}\n\nimpl Table {\n    pub fn insert(&mut self, x: u32) {\n        self.n += x;\n    }\n}\n";
    let b = "use crate::table::*;\n\npub fn usa() -> u32 {\n    let mut t = Table { n: 0 };\n    t.insert(1);\n    t.n\n}\n";
    let p = project("weak", &[("src/table.rs", table), ("src/b.rs", b)]);
    let reach = |weak: bool| -> Vec<String> {
        let mut args = vec!["--json", "--sequence", "src/b.rs:usa", "--all", "--full"];
        if weak {
            args.push("--weak");
        }
        let out = Command::new(bin())
            .args(&args)
            .env("MCVIEW_EXTRACT_NO_CACHE", "1")
            .current_dir(&p.0)
            .output()
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        v["reachable_ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().to_owned())
            .collect()
    };
    let insert = "src/table.rs:6:insert".to_owned();
    assert!(!reach(false).contains(&insert), "never firm");
    assert!(reach(true).contains(&insert), "but still an edge, weak");
}
