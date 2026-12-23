//! T-RUST-19BX: the flow starts at the symbol the user names, the question
//! when a name is ambiguous lists that name's symbols (never the product's
//! doors), and `--all` reaches through unambiguous edges unless asked.

mod common;
use common::*;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};


/// `app/svc.py` holds a light function next to a heavy one; `handle` is
/// defined twice; `start` calls `.save()`, a name two classes share.
fn project(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("mcview-19bx-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("app")).unwrap();
    let w = |p: &str, t: &str| std::fs::write(d.join(p), t).unwrap();
    w(
        "app/svc.py",
        "from app.store import Disk, Cloud\n\n\
         def light():\n    return step_one()\n\n\
         def step_one():\n    return 1\n\n\
         def heavy():\n    return step_two() + step_three()\n\n\
         def step_two():\n    return 2\n\n\
         def step_three():\n    return 3\n\n\
         def start(obj):\n    note()\n    return obj.save()\n\n\
         def note():\n    return 0\n",
    );
    w(
        "app/users.py",
        "from app.svc import heavy\n\n\
         def a():\n    return heavy()\n\n\
         def b():\n    return heavy()\n\n\
         def c():\n    return heavy()\n\n\
         def handle(x):\n    return a()\n",
    );
    w("app/other.py", "def handle(y):\n    return y\n");
    w(
        "app/store.py",
        "class Disk:\n    def save(self):\n        return write_disk()\n\n\
         class Cloud:\n    def save(self):\n        return write_cloud()\n\n\
         def write_disk():\n    return 1\n\n\
         def write_cloud():\n    return 2\n",
    );
    let run = |args: &[&str]| {
        let st = Command::new(bin())
            .args(args)
            .current_dir(&d)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(st.success(), "{args:?}");
    };
    run(&["--init"]);
    run(&["--reindex"]);
    Dir(d)
}

fn cli_json(dir: &Path, args: &[&str]) -> Value {
    let out = Command::new(bin())
        .args(args)
        .arg("--json")
        .current_dir(dir)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("{args:?}: {}", String::from_utf8_lossy(&out.stdout)))
}

fn mcp(dir: &Path, arguments: Value) -> Value {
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
    let mut send = |v: Value| {
        writeln!(stdin, "{v}").unwrap();
        stdin.flush().unwrap();
    };
    send(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {"protocolVersion": "2024-11-05", "capabilities": {},
                           "clientInfo": {"name": "t", "version": "1"}}}));
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    send(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": {"name": "mcview_process", "arguments": arguments}}));
    line.clear();
    stdout.read_line(&mut line).unwrap();
    let _ = child.kill();
    let _ = child.wait();
    let resp: Value = serde_json::from_str(&line).unwrap();
    serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn a_named_light_function_starts_the_walk_there() {
    let d = project("light");
    let v = cli_json(&d.0, &["--sequence", "light"]);
    assert_eq!(v["of_candidates"], 1, "{v}");
    assert!(v["starts_at"].as_str().unwrap().starts_with("svc.py:3"), "{v}");
    let m = mcp(&d.0, json!({"target": "light"}));
    assert!(m["starts_at"].as_str().unwrap().starts_with("svc.py:3"), "{m}");
    assert!(m.get("ask_the_user").is_none(), "{m}");
}

#[test]
fn an_ambiguous_name_asks_about_its_own_symbols_not_the_doors() {
    let d = project("homonyms");
    let m = mcp(&d.0, json!({"target": "handle"}));
    assert_eq!(m["of_candidates"], 2, "{m}");
    let cands: Vec<&str> = m["ask_the_user"]["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(cands.len(), 2, "{m}");
    assert!(cands.iter().all(|c| c.ends_with(":handle")), "{cands:?}");
    assert!(cands.contains(&"other.py::handle"), "{cands:?}");
    let exact = mcp(&d.0, json!({"target": "other.py:handle"}));
    assert_eq!(exact["of_candidates"], 1, "{exact}");
    assert!(exact.get("ask_the_user").is_none(), "{exact}");
}

#[test]
fn all_reaches_through_firm_edges_unless_weak_is_asked() {
    let d = project("reach");
    let firm = cli_json(&d.0, &["--sequence", "start", "--all"]);
    let weak = cli_json(&d.0, &["--sequence", "start", "--all", "--weak"]);
    let n_firm = firm["reachable"].as_u64().unwrap();
    let n_weak = weak["reachable"].as_u64().unwrap();
    assert!(n_weak > n_firm, "firm {firm}\nweak {weak}");
    assert_eq!(firm["reachable"], firm["unambiguous"], "{firm}");
    assert_eq!(firm["weak_only"].as_u64().unwrap(), n_weak - n_firm, "{firm}");
    assert!(weak.get("weak_only").is_none(), "{weak}");
    let m = mcp(&d.0, json!({"target": "start", "all": true}));
    assert_eq!(m["reachable"], firm["reachable"], "{m}");
    let mw = mcp(&d.0, json!({"target": "start", "all": true, "weak": true}));
    assert_eq!(mw["reachable"], weak["reachable"], "{mw}");
}

/// Declares `[surfaces]` (after `--init`) and reindexes.
fn with_surfaces(d: &Path) {
    let toml = d.join("mcview.toml");
    let mut t = std::fs::read_to_string(&toml).unwrap();
    t.push_str("\n[surfaces]\npaso = [\"svc.py:light\"]\notro = [\"svc.py:heavy\"]\n");
    std::fs::write(&toml, t).unwrap();
    let st = Command::new(bin())
        .arg("--reindex")
        .current_dir(d)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success());
}

#[test]
fn a_declared_surface_is_a_start_for_the_walk() {
    let d = project("surface");
    with_surfaces(&d.0);
    let v = cli_json(&d.0, &["--sequence", "paso"]);
    assert_eq!(v["of_candidates"], 1, "{v}");
    assert!(v["starts_at"].as_str().unwrap().starts_with("svc.py:3"), "{v}");
    let m = mcp(&d.0, json!({"target": "paso"}));
    assert!(m["starts_at"].as_str().unwrap().starts_with("svc.py:3"), "{m}");
    assert!(m.get("ask_the_user").is_none(), "{m}");
}

#[test]
fn with_surfaces_declared_the_walk_does_not_say_they_are_missing() {
    let d = project("declared");
    with_surfaces(&d.0);
    let out = Command::new(bin())
        .args(["--sequence", "svc.py"])
        .current_dir(&d.0)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!text.contains("no [surfaces] declared"), "{text}");
    assert!(text.contains("paso"), "{text}");
}

/// Without a census, `--runtime` says so. That notice must not break the JSON.
#[test]
fn the_missing_census_notice_stays_out_of_the_json() {
    const NOTICE: &str = "no runtime census in .mcview/";
    let d = project("census");
    for args in [
        &["--sequence", "light", "--runtime"][..],
        &["--sequence", "light", "--all", "--runtime"][..],
    ] {
        let (_, stdout, stderr) = run(&d.0, &[args, &["--json"]].concat());
        let v: Value = serde_json::from_str(&stdout)
            .unwrap_or_else(|e| panic!("{args:?}: {e}: {stdout}"));
        assert!(v.get("error").is_none(), "{args:?}: {v}");
        assert!(stderr.contains(NOTICE), "{args:?}: {stderr}");

        let (_, stdout, stderr) = run(&d.0, args);
        assert!(stdout.trim_start().starts_with(NOTICE), "{args:?}: {stdout}");
        assert!(!stderr.contains(NOTICE), "{args:?}: {stderr}");
    }
}
