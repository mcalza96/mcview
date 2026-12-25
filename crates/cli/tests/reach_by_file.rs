//! `mcview_process` with `all` and `full` lists every reached symbol once,
//! under its file, and sets apart the files that declare no code. `--calls`
//! includes what the functions written inside the target call.

mod common;
use common::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn project(name: &str, files: &[(&str, &str)]) -> Dir {
    let d = fixture(name);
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

/// `turn` calls `step` and names `Worker` and `Shape`; `Worker` leads to
/// `Other`, and `shape.rs` holds nothing but a type.
fn rust(name: &str) -> Dir {
    project(
        name,
        &[
            ("Cargo.toml", "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
            ("src/lib.rs", "pub mod shape;\npub mod step;\npub mod worker;\npub mod other;\n\npub fn turn(_w: &dyn crate::worker::Worker, _s: &crate::shape::Shape) {\n    crate::step::step();\n}\n"),
            ("src/shape.rs", "pub struct Shape {\n    pub side: u32,\n}\n"),
            ("src/step.rs", "pub fn step() {}\n"),
            ("src/worker.rs", "pub trait Worker {\n    fn work(&self);\n}\n\npub fn unrelated() {}\n"),
            ("src/other.rs", "pub struct Other;\n\nimpl crate::worker::Worker for Other {\n    fn work(&self) {\n        far();\n    }\n}\n\npub fn far() {}\n"),
        ],
    )
}

fn mcp(dir: &std::path::Path, tool: &str, arguments: Value) -> String {
    let mut child = Command::new(bin())
        .arg("--mcp")
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}})).unwrap();
    stdout.read_line(&mut line).unwrap();
    writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": tool, "arguments": arguments}}))
    .unwrap();
    line.clear();
    stdout.read_line(&mut line).unwrap();
    let _ = child.kill();
    let _ = child.wait();
    let r: Value = serde_json::from_str(&line).unwrap();
    r["result"]["content"][0]["text"].as_str().unwrap().to_owned()
}

fn files(v: &Value, part: &str) -> Vec<String> {
    v[part].as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default()
}

#[test]
fn every_reached_symbol_is_listed_once_under_its_file() {
    let d = rust("by_file");
    let cli = json(&d.0, &["--sequence", "src/lib.rs:turn", "--all", "--full"]);
    let want: BTreeSet<String> = cli["reachable_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_owned())
        .collect();
    let text = mcp(&d.0, "mcview_process", json!({"target": "src/lib.rs:turn", "all": true, "full": true}));
    let v: Value = serde_json::from_str(&text).unwrap();
    let mut got = Vec::new();
    for part in ["files", "files_to_check", "files_only_types"] {
        for (f, names) in v[part].as_object().unwrap_or_else(|| panic!("no {part}: {v}")) {
            for n in names.as_array().unwrap() {
                got.push(format!("{f}:{}", n.as_str().unwrap().trim_end_matches('~')));
            }
        }
    }
    assert_eq!(got.len() as u64, v["reachable"].as_u64().unwrap(), "{v}");
    assert_eq!(got.into_iter().collect::<BTreeSet<_>>(), want, "{v}");
    assert!(v.get("reachable_ids").is_none() && v.get("symbols").is_none(), "{v}");
}

#[test]
fn only_a_file_without_code_is_set_apart() {
    let d = rust("apart");
    let text = mcp(&d.0, "mcview_process", json!({"target": "src/lib.rs:turn", "all": true, "full": true}));
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(files(&v, "files"), ["src/lib.rs", "src/step.rs"], "{v}");
    assert_eq!(files(&v, "files_to_check"), ["src/other.rs", "src/worker.rs"], "{v}");
    assert_eq!(files(&v, "files_only_types"), ["src/shape.rs"], "{v}");
    let other = v["files_to_check"]["src/other.rs"].to_string();
    assert!(other.contains(":far~"), "{v}");
    assert_eq!(text.lines().filter(|l| l.contains("src/step.rs")).count(), 1, "one line per file: {text}");
}

#[test]
fn without_full_the_answer_keeps_its_shape() {
    let d = rust("plain_all");
    let v: Value =
        serde_json::from_str(&mcp(&d.0, "mcview_process", json!({"target": "src/lib.rs:turn", "all": true}))).unwrap();
    assert!(v["symbols"].is_array() && v.get("files").is_none(), "{v}");
}

/// Calls of `outer` as `(name, within)`.
fn rows(d: &Dir, target: &str) -> Vec<(String, Option<String>)> {
    let v = json(&d.0, &["--calls", target]);
    v["calls"]
        .as_array()
        .unwrap_or_else(|| panic!("{v}"))
        .iter()
        .map(|c| (c["name"].as_str().unwrap().to_owned(), c["within"].as_str().map(str::to_owned)))
        .collect()
}

#[test]
fn calls_written_in_inner_functions_belong_to_the_outer_one() {
    let pair = |n: &str, w: Option<&str>| (n.to_owned(), w.map(str::to_owned));
    let ts = project(
        "inner_ts",
        &[
            ("package.json", "{\"name\": \"fx\"}\n"),
            ("tsconfig.json", "{}\n"),
            ("src/a.ts", "export function one() {}\nexport function two() {}\n\nexport function outer() {\n  function pick() {\n    one();\n  }\n  pick();\n  two();\n}\n\nexport function next() {\n  one();\n}\n"),
        ],
    );
    assert_eq!(rows(&ts, "src/a.ts:outer"), [pair("one", Some("pick")), pair("pick", None), pair("two", None)]);
    assert_eq!(rows(&ts, "src/a.ts:next"), [pair("one", None)]);
    let py = project(
        "inner_py",
        &[
            ("pyproject.toml", "[project]\nname = \"fx\"\nversion = \"0\"\n"),
            ("a.py", "def one():\n    pass\n\n\ndef outer():\n    def pick():\n        one()\n    pick()\n"),
        ],
    );
    assert_eq!(rows(&py, "a.py:outer"), [pair("one", Some("pick")), pair("pick", None)]);
}
