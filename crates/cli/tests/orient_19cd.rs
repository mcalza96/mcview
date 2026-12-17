//! T-RUST-19CD: `--orient` of a module or file lists, per public
//! function, its firm callers from outside the target.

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
    let d = std::env::temp_dir().join(format!("mcview-19cd-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let files = [
        ("Cargo.toml", "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
        ("src/lib.rs", "pub mod dec;\npub mod app;\n"),
        (
            "src/dec.rs",
            "pub fn decide(x: u32) -> bool {\n    x > 2\n}\n\npub fn unused_rule(x: u32) -> bool {\n    x == 0\n}\n",
        ),
        (
            "src/app.rs",
            "use crate::dec::decide;\n\npub fn a() -> bool {\n    decide(1)\n}\n\npub fn b() -> bool {\n    decide(2)\n}\n\npub fn c() -> bool {\n    decide(3)\n}\n",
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

#[test]
fn orient_of_a_file_counts_callers_per_function() {
    let w = workspace("json");
    let v = json(&w.0, &["--orient", "src/dec.rs", "--no-twins"]);
    let fns = v["public_functions"].as_array().unwrap_or_else(|| panic!("{v}"));
    let get = |n: &str| fns.iter().find(|f| f["symbol"] == n).unwrap_or_else(|| panic!("{n}: {v}"));
    assert_eq!(get("decide")["callers"], 3, "{v}");
    assert_eq!(get("decide")["first"].as_array().unwrap().len(), 3, "{v}");
    assert!(get("decide")["first"][0].as_str().unwrap().starts_with("src/app.rs:"), "{v}");
    assert_eq!(get("unused_rule")["callers"], 0, "{v}");
    assert_eq!(fns[0]["symbol"], "decide", "most called first: {v}");
}

#[test]
fn the_text_names_the_section() {
    let w = workspace("text");
    let out = Command::new(bin())
        .args(["--orient", "src/dec.rs", "--no-twins"])
        .env("MCVIEW_EXTRACT_NO_CACHE", "1")
        .current_dir(&w.0)
        .output()
        .unwrap();
    let t = String::from_utf8_lossy(&out.stdout);
    assert!(t.contains("PUBLIC FUNCTIONS"), "{t}");
    assert!(t.contains("decide"), "{t}");
}

#[test]
fn a_symbol_target_has_no_section() {
    let w = workspace("sym");
    let v = json(&w.0, &["--orient", "src/dec.rs:decide", "--no-twins"]);
    assert!(v.get("public_functions").is_none(), "{v}");
}
