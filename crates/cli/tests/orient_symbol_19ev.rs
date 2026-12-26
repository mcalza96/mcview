//! T-RUST-19EV: the text and JSON brief of a symbol answer for the
//! symbol (and the MCP `mcview_orient` tool carries the same section).
//!
//! `decide` and `vecina` share `src/dec.rs` but have different users:
//! `app.rs` calls `decide`, `otro.rs` calls `vecina`, a same-file helper
//! calls `decide`, and `huerfana` (also in `dec.rs`) has no users at all.

mod common;
use common::*;
use serde_json::json;
use std::path::Path;
use std::process::{Command, Stdio};

fn workspace() -> Dir {
    let d = fixture("symbol19ev");
    write(
        &d,
        "Cargo.toml",
        "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(
        &d,
        "src/lib.rs",
        "pub mod dec;\npub mod app;\npub mod otro;\n",
    );
    write(
        &d,
        "src/dec.rs",
        "pub fn decide(x: u32) -> bool {\n    x > 2\n}\n\nfn ayuda(x: u32) -> bool {\n    decide(x)\n}\n\npub fn vecina(x: u32) -> bool {\n    x > 1\n}\n\npub fn huerfana(x: u32) -> bool {\n    x > 0\n}\n",
    );
    write(
        &d,
        "src/app.rs",
        "use crate::dec::decide;\n\npub fn a() -> bool {\n    decide(1)\n}\n",
    );
    write(
        &d,
        "src/otro.rs",
        "use crate::dec::vecina;\n\npub fn b() -> bool {\n    vecina(1)\n}\n",
    );
    let st = Command::new(bin())
        .arg("--init")
        .current_dir(&d.0)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "--init");
    d
}

/// The symbol section of the text brief: from its header to the note
/// that announces the file sections.
fn symbol_section(dir: &Path, target: &str) -> String {
    let (code, out, err) = run(dir, &["--orient", target, "--no-twins"]);
    assert_eq!(code, 0, "{err}");
    let start = out
        .find("THE SYMBOL")
        .unwrap_or_else(|| panic!("symbol section in:\n{out}"));
    let end = out.find("(the rest of this brief").unwrap_or(out.len());
    out[start..end].to_owned()
}

fn use_files(v: &serde_json::Value) -> Vec<String> {
    v["symbol_targets"][0]["uses"]
        .as_array()
        .unwrap_or_else(|| panic!("symbol_targets.uses in {v}"))
        .iter()
        .map(|u| u["file"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_text_symbol_section_lists_only_that_symbols_users() {
    let w = workspace();
    let decide = symbol_section(&w.0, "decide");
    assert!(decide.contains("app.rs"), "{decide}");
    assert!(decide.contains("same file:"), "{decide}");
    assert!(!decide.contains("otro.rs"), "vecina's user stays out:\n{decide}");
    let vecina = symbol_section(&w.0, "vecina");
    assert!(vecina.contains("otro.rs"), "{vecina}");
    assert!(!vecina.contains("app.rs"), "decide's user stays out:\n{vecina}");
}

#[test]
fn an_unused_symbol_says_it_has_no_uses_in_text_and_json() {
    let w = workspace();
    let section = symbol_section(&w.0, "huerfana");
    assert!(
        section.contains("nobody uses this symbol"),
        "the brief says so:\n{section}"
    );
    let v = json(&w.0, &["--orient", "huerfana", "--no-twins"]);
    let t = &v["symbol_targets"][0];
    assert_eq!(t["symbol"], "huerfana", "{v}");
    assert!(!t["state"].as_str().unwrap_or("").is_empty(), "{v}");
    assert!(t["uses"].as_array().unwrap().is_empty(), "{v}");
    assert_eq!(v["firm_users"], 0, "{v}");
}

#[test]
fn the_json_symbol_uses_match_firm_users_and_the_mcp_tool() {
    let w = workspace();
    let v = json(&w.0, &["--orient", "decide", "--no-twins"]);
    let files = use_files(&v);
    assert!(files.iter().any(|f| f.ends_with("app.rs")), "{v}");
    assert!(
        !files.iter().any(|f| f.ends_with("otro.rs")),
        "vecina's user is not decide's: {v}"
    );
    let distinct: std::collections::BTreeSet<&str> =
        files.iter().map(|f| f.as_str()).collect();
    assert_eq!(distinct.len() as u64, v["firm_users"].as_u64().unwrap(), "{v}");
    let prod: std::collections::BTreeSet<&str> = v["symbol_targets"][0]["uses"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|u| u["product"].as_bool().unwrap_or(false))
        .map(|u| u["file"].as_str().unwrap())
        .collect();
    assert_eq!(
        prod.len() as u64,
        v["firm_users_production"].as_u64().unwrap(),
        "{v}"
    );
    // The MCP tool delivers the same symbol section.
    let p = mcp(
        &w.0,
        "mcview_orient",
        json!({"target": "decide", "twins": false}),
    );
    assert_eq!(use_files(&p), files, "MCP vs CLI: {p} vs {v}");
    assert_eq!(p["firm_users"], v["firm_users"], "MCP vs CLI: {p} vs {v}");
}
