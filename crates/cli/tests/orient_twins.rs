//! `--orient` on a function: what of it is also written somewhere else, and
//! under which name. Each test fails on a brief that only looks for groups
//! starting at the function's first line and names them by their first name.

mod common;
use common::*;

use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// A loop long enough to count as a block of its own.
fn walk(items: &str) -> String {
    format!(
        "    for item in {items}:\n        if item.closed:\n            continue\n        amount = item.price * item.count\n        total += amount\n        seen.append(item.code)\n"
    )
}

fn project(name: &str) -> Dir {
    let d = fixture(name);
    let same = |f: &str| {
        format!("def {f}(rows):\n    out = []\n    for r in rows:\n        out.append(r.name)\n    out.sort()\n    return out\n")
    };
    write(&d, "a.py", &same("zeta_names"));
    write(&d, "b.py", &same("alpha_names"));
    write(
        &d,
        "orders.py",
        &format!("def close_orders(orders, log):\n    log.info('orders')\n    total = 0\n    seen = []\n{}    log.done(total)\n    return seen\n", walk("orders")),
    );
    write(
        &d,
        "bills.py",
        &format!("def sum_bills(bills):\n    total = 0\n    seen = []\n{}    return {{'total': total, 'seen': seen, 'n': len(bills)}}\n", walk("bills")),
    );
    for args in [&["--init"][..], &["--reindex"]] {
        let (code, _, err) = run(&d, args);
        assert_eq!(code, 0, "{err}");
    }
    d
}

fn twins(dir: &Path, target: &str) -> String {
    let (code, out, err) = run(dir, &["--orient", target]);
    assert_eq!(code, 0, "{err}");
    out.split("ALREADY EXISTS")
        .nth(1)
        .map_or(String::new(), |t| t.split("\n\n").next().unwrap().to_owned())
}

/// The `duplicates` of the same answer through MCP.
fn twins_mcp(dir: &Path, target: &str) -> Value {
    let mut child = Command::new(bin())
        .arg("--mcp")
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "mcview_orient", "arguments": {"target": target, "twins": true}}});
    writeln!(child.stdin.take().unwrap(), "{call}").unwrap();
    let out = child.wait_with_output().unwrap();
    let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    serde_json::from_str::<Value>(text).unwrap()["duplicates"].clone()
}

#[test]
fn a_block_repeated_in_another_function_is_shown() {
    let d = project("twins-block");
    for (asked, other, place) in [
        ("close_orders", "sum_bills", "bills.py:"),
        ("sum_bills", "close_orders", "orders.py:"),
    ] {
        let out = twins(&d, asked);
        assert!(out.contains(other), "{asked}: {out}");
        assert!(out.contains(place), "{asked}: {out}");
        let rows = twins_mcp(&d, asked);
        assert!(rows.to_string().contains(other), "{asked}: {rows}");
    }
}

#[test]
fn the_twin_is_named_from_either_side() {
    let d = project("twins-name");
    for (asked, other) in [("zeta_names", "alpha_names"), ("alpha_names", "zeta_names")] {
        let out = twins(&d, asked);
        assert!(out.contains(&format!("{asked}, {other}")), "{out}");
        let rows = twins_mcp(&d, asked);
        assert_eq!(rows[0]["what"], format!("{asked}, {other}"), "{rows}");
    }
}

#[test]
fn a_twin_is_not_lost_behind_the_others_of_its_file() {
    let d = project("twins-many");
    // Ten pairs in the file, one after another; the last is asked.
    let pair = |i: usize, f: &str| {
        let steps: String = (0..=i).map(|n| format!("    rows.step_{n}(rows.v{n} + {n})\n")).collect();
        format!("def {f}_{i}(rows):\n{steps}    rows.save()\n    rows.close()\n    return rows.total\n\n")
    };
    write(&d, "left.py", &(0..10).map(|i| pair(i, "left")).collect::<String>());
    write(&d, "right.py", &(0..10).map(|i| pair(i, "right")).collect::<String>());
    run(&d, &["--reindex"]);
    for i in 0..10 {
        let out = twins(&d, &format!("left_{i}"));
        assert!(out.contains(&format!("right_{i}")), "left_{i}: {out}");
    }
}

#[test]
fn a_block_repeated_only_inside_the_function_is_not_a_twin() {
    let d = project("twins-own");
    let body = format!("def only_here(one, two):\n    total = 0\n    seen = []\n{}{}    return seen\n", walk("one"), walk("two"));
    write(&d, "orders.py", &body);
    write(&d, "bills.py", "def nothing():\n    return 1\n");
    run(&d, &["--reindex"]);
    assert_eq!(twins(&d, "only_here"), "");
}

#[test]
fn two_symbols_of_one_name_are_each_others_twin() {
    let d = project("twins-same-name");
    let body = "    out = []\n    for r in rows:\n        out.append(r.name)\n    out.sort()\n    return out\n";
    for f in ["a.py", "b.py"] {
        write(&d, f, &format!("def same_name(rows):\n{body}"));
    }
    run(&d, &["--reindex"]);
    let out = twins(&d, "same_name");
    assert!(out.contains("a.py:1") && out.contains("b.py:1"), "{out}");
    let rows = twins_mcp(&d, "same_name").to_string();
    assert!(rows.contains("a.py:1") && rows.contains("b.py:1"), "{rows}");
}

#[test]
fn the_twin_in_another_file_is_not_hidden_by_those_of_the_same_file() {
    let d = project("twins-near");
    let same = |f: &str| {
        format!("def {f}(rows):\n    out = []\n    for r in rows:\n        out.append(r.name)\n    out.sort()\n    return out\n\n\n")
    };
    write(&d, "a.py", &(0..7).map(|i| same(&format!("near_{i}"))).collect::<String>());
    write(&d, "b.py", &same("far"));
    run(&d, &["--reindex"]);
    let out = twins(&d, "near_3");
    assert!(out.contains("far") && out.contains("b.py:1"), "{out}");
    // One group is one row, also where the rest of the file is listed.
    let (_, json, _) = run(&d, &["--orient", "near_6", "--json"]);
    let brief: Value = serde_json::from_str(&json).unwrap();
    let whole = brief["duplicates"].as_array().unwrap().iter()
        .filter(|r| r["where"].to_string().contains("b.py:1\""))
        .count();
    assert_eq!(whole, 1, "{}", brief["duplicates"]);
}

#[test]
fn rows_left_out_are_counted() {
    let d = project("twins-rest");
    let class = |c: &str| {
        let methods: String = (0..11)
            .map(|i| {
                let steps: String = (0..=i).map(|n| format!("        rows.step_{i}_{n}(rows.v{n} + {n})\n")).collect();
                format!("    def m{i}(self, rows):\n{steps}        rows.save()\n        rows.close()\n        return rows.total\n\n")
            })
            .collect();
        format!("class {c}:\n{methods}")
    };
    write(&d, "a.py", &class("Left"));
    write(&d, "b.py", &class("Right"));
    run(&d, &["--reindex"]);
    let out = twins(&d, "Left");
    let shown = out.matches('×').count();
    let (_, json, _) = run(&d, &["--orient", "Left", "--json"]);
    let brief: Value = serde_json::from_str(&json).unwrap();
    // The class's twins; `--json` also lists likeness inside its file, which
    // depends on the order the folder gives its files.
    let all = brief["duplicates"].as_array().unwrap().iter()
        .filter(|r| r["where"].to_string().contains("b.py:"))
        .count();
    let last = out.trim_end().lines().last().unwrap_or("");
    assert!(shown == 8 && all > 8, "{shown} of {all}: {out}");
    assert!(
        last.contains(&format!("and {} more", all - shown)),
        "{shown} of {all}, and the last line is {last:?}: {}",
        brief["duplicates"]
    );
}
