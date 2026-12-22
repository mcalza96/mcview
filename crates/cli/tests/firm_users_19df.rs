//! T-RUST-19DF: the text output starts with the firm-users line, and its
//! numbers are exactly the ones `--json` carries.

mod common;
use common::*;
use std::process::{Command, Stdio};

fn workspace(name: &str) -> Dir {
    let d = fixture(name);
    write(
        &d,
        "Cargo.toml",
        "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(&d, "src/lib.rs", "pub mod dec;\npub mod app;\n");
    write(
        &d,
        "src/dec.rs",
        "pub fn decide(x: u32) -> bool {\n    x > 2\n}\n",
    );
    write(
        &d,
        "src/app.rs",
        "use crate::dec::decide;\n\npub fn a() -> bool {\n    decide(1)\n}\n",
    );
    write(
        &d,
        "tests/t.rs",
        "use fx::dec::decide;\n\n#[test]\nfn t() {\n    assert!(decide(3));\n}\n",
    );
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

#[test]
fn the_text_starts_with_the_firm_users_line_of_the_json() {
    let w = workspace("text");
    let v = json(&w.0, &["--orient", "src/dec.rs", "--no-twins"]);
    let firm = v["firm_users"]
        .as_u64()
        .unwrap_or_else(|| panic!("no firm_users: {v}"));
    let prod = v["firm_users_production"]
        .as_u64()
        .unwrap_or_else(|| panic!("no firm_users_production: {v}"));
    assert!(firm >= 1, "app.rs uses decide: {v}");

    let out = Command::new(bin())
        .args(["--orient", "src/dec.rs", "--no-twins"])
        .env("MCVIEW_EXTRACT_NO_CACHE", "1")
        .current_dir(&w.0)
        .output()
        .unwrap();
    let t = String::from_utf8_lossy(&out.stdout);
    let first = t.lines().next().unwrap_or("");
    assert_eq!(
        first,
        format!("firm users: {firm} ({prod} in production)"),
        "{t}"
    );
}
