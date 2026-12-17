//! T-RUST-19CH: `--sequence X --all --full` lists every reached id, not
//! only the symbols above the visits floor.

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
    let d = std::env::temp_dir().join(format!("mcview-19ch-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let files = [
        ("Cargo.toml", "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
        ("src/lib.rs", "pub fn f0() -> u32 {\n    f1() + 1\n}\n\npub fn f1() -> u32 {\n    f2() + 1\n}\n\npub fn f2() -> u32 {\n    f3() + 1\n}\n\npub fn f3() -> u32 {\n    f4() + 1\n}\n\npub fn f4() -> u32 {\n    f5() + 1\n}\n\npub fn f5() -> u32 {\n    f6() + 1\n}\n\npub fn f6() -> u32 {\n    f7() + 1\n}\n\npub fn f7() -> u32 {\n    f8() + 1\n}\n\npub fn f8() -> u32 {\n    f9() + 1\n}\n\npub fn f9() -> u32 {\n    f10() + 1\n}\n\npub fn f10() -> u32 {\n    f11() + 1\n}\n\npub fn f11() -> u32 {\n    f12() + 1\n}\n\npub fn f12() -> u32 {\n    f13() + 1\n}\n\npub fn f13() -> u32 {\n    f14() + 1\n}\n\npub fn f14() -> u32 {\n    f15() + 1\n}\n\npub fn f15() -> u32 {\n    f16() + 1\n}\n\npub fn f16() -> u32 {\n    f17() + 1\n}\n\npub fn f17() -> u32 {\n    f18() + 1\n}\n\npub fn f18() -> u32 {\n    f19() + 1\n}\n\npub fn f19() -> u32 {\n    f20() + 1\n}\n\npub fn f20() -> u32 {\n    f21() + 1\n}\n\npub fn f21() -> u32 {\n    f22() + 1\n}\n\npub fn f22() -> u32 {\n    f23() + 1\n}\n\npub fn f23() -> u32 {\n    f24() + 1\n}\n\npub fn f24() -> u32 {\n    f25() + 1\n}\n\npub fn f25() -> u32 {\n    f26() + 1\n}\n\npub fn f26() -> u32 {\n    f27() + 1\n}\n\npub fn f27() -> u32 {\n    f28() + 1\n}\n\npub fn f28() -> u32 {\n    f29() + 1\n}\n\npub fn f29() -> u32 {\n    0\n}\n\npub fn new() -> u32 {\n    1\n}\n"),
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

fn ids(v: &Value) -> Vec<String> {
    v["reachable_ids"]
        .as_array()
        .unwrap_or_else(|| panic!("no reachable_ids: {v}"))
        .iter()
        .map(|x| x.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn full_lists_every_reached_symbol() {
    let w = workspace("full");
    let v = json(&w.0, &["--sequence", "src/lib.rs:f0", "--all", "--full"]);
    let all = ids(&v);
    assert_eq!(all.len() as u64, v["reachable"].as_u64().unwrap(), "{v}");
    assert!(all.len() >= 30, "the whole chain: {v}");
    let mut sorted = all.clone();
    sorted.sort();
    assert_eq!(all, sorted, "sorted");
    for s in v["symbols"].as_array().unwrap() {
        let id = s["id"].as_str().unwrap();
        assert!(all.iter().any(|x| x == id), "{id} listed above the floor but missing");
    }
}

#[test]
fn full_with_weak_matches_the_weak_reach() {
    let w = workspace("weak");
    let v = json(&w.0, &["--sequence", "src/lib.rs:f0", "--all", "--full", "--weak"]);
    assert_eq!(ids(&v).len() as u64, v["reachable"].as_u64().unwrap(), "{v}");
}

#[test]
fn without_full_the_json_has_no_ids() {
    let w = workspace("plain");
    let v = json(&w.0, &["--sequence", "src/lib.rs:f0", "--all"]);
    assert!(v.get("reachable_ids").is_none(), "{v}");
}
