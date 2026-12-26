//! `--sequence X --all` tells what is reached by calls from what is reached
//! only by going on past a type, and removes nothing from the reach.

mod common;
use common::*;
use serde_json::Value;
use std::process::{Command, Stdio};

/// `turn` runs `by_call` and names `Worker`, a trait `Other` implements
/// with a method that calls `far`: only the type leads to `far`.
/// `both` hangs from the trait too, but `turn` also calls it.
fn workspace(name: &str) -> Dir {
    let d = fixture(name);
    let files = [
        ("Cargo.toml", "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
        (
            "src/lib.rs",
            "pub trait Worker {\n    fn work(&self);\n}\n\npub struct Other;\n\nimpl Worker for Other {\n    fn work(&self) {\n        far();\n        both();\n    }\n}\n\npub fn far() {}\n\npub fn both() {}\n\npub fn by_call() {}\n\npub fn turn(_w: &dyn Worker) {\n    by_call();\n    both();\n}\n\npub fn plain() {\n    by_call();\n}\n",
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
    d
}

/// The names the text of `--full` lists, with whether each is marked.
fn listed(w: &Dir, entry: &str) -> Vec<(String, bool)> {
    let out = Command::new(bin())
        .args(["--sequence", entry, "--all", "--full"])
        .current_dir(&w.0)
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    let list = text.split("EVERY REACHED SYMBOL").nth(1).expect("the full list");
    list.lines()
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let id = l.trim().trim_end_matches("  ~type");
            (id.rsplit(':').next().unwrap().to_owned(), l.ends_with("  ~type"))
        })
        .collect()
}

fn names(v: &Value, key: &str) -> Vec<String> {
    let mut out: Vec<String> = v[key]
        .as_array()
        .unwrap_or_else(|| panic!("no {key}: {v}"))
        .iter()
        .map(|x| x.as_str().unwrap().rsplit(':').next().unwrap().to_owned())
        .collect();
    out.sort();
    out
}

#[test]
fn what_only_a_type_leads_to_is_told_apart_and_kept() {
    let w = workspace("past_types");
    let v = json(&w.0, &["--sequence", "src/lib.rs:turn", "--all", "--full"]);
    let all = names(&v, "reachable_ids");
    let listed = listed(&w, "src/lib.rs:turn");
    assert_eq!(listed.len(), all.len(), "{listed:?}");
    let past: Vec<String> = listed.into_iter().filter(|x| x.1).map(|x| x.0).collect();
    assert_eq!(v["through_types"].as_u64().unwrap() as usize, past.len(), "{v}");
    assert!(past.contains(&"far".to_owned()), "{v}");
    for direct in ["Worker", "both", "by_call", "turn"] {
        assert!(all.contains(&direct.to_owned()), "{direct}: {v}");
        assert!(!past.contains(&direct.to_owned()), "{direct}: {v}");
    }
    assert!(past.iter().all(|x| all.contains(x)), "nothing leaves the reach: {v}");
    for s in v["symbols"].as_array().unwrap() {
        let marked = s.get("through_type").is_some();
        assert_eq!(marked, past.contains(&s["name"].as_str().unwrap().to_owned()), "{s}");
    }
}

#[test]
fn silent_without_types_with_weak_and_without_full() {
    let w = workspace("past_types_silent");
    for args in [
        &["--sequence", "src/lib.rs:plain", "--all", "--full"][..],
        &["--sequence", "src/lib.rs:turn", "--all", "--full", "--weak"][..],
    ] {
        let v = json(&w.0, args);
        assert!(v.get("through_types").is_none(), "{v}");
    }
    assert!(listed(&w, "src/lib.rs:plain").iter().all(|x| !x.1));
    let v = json(&w.0, &["--sequence", "src/lib.rs:turn", "--all"]);
    assert!(v.get("through_types").is_some(), "{v}");
}

#[test]
fn the_type_as_entry_is_not_past_itself() {
    let w = workspace("past_types_entry");
    let v = json(&w.0, &["--sequence", "src/lib.rs:Worker", "--all", "--full"]);
    assert!(names(&v, "reachable_ids").contains(&"far".to_owned()), "{v}");
    assert!(v.get("through_types").is_none(), "{v}");
}
