//! The strict gate in Rust (T-RUST-14A): `cargo test --workspace`, the
//! three selfchecks (`check_dead_names`, `check_portability`,
//! `check_python_ratchet`, ported from their Python originals) and the
//! no-crate-generators rule, each run from the tree root.
//!
//! The observable contract is the Python gate's, byte for byte in
//! stdout: one `<code> <label>` line per run, the JUnit payload at
//! `<root>/.gate/junit.xml` always written (one testcase per run, a
//! `<failure>` when the run exits nonzero), exit 1 if any run is
//! nonzero and 0 only if all are. Labels keep their historic
//! `selfcheck/check_*.py` names so relay reads the same JUnit. The
//! gate entry point is this binary (`cargo run -p xtask`), as declared
//! in `.agent-relay/proyecto.toml` since T-RUST-14B. With a `corpus` first
//! argument it instead runs the external DEAD corpus measurement (T-RUST-18Q),
//! and with a `regresion` first argument the real-repo regression with fixed
//! truth (T-RUST-19G, separate command, never gate).

mod dead_names;
mod portability;
mod python_ratchet;
mod regresion;
mod util;
pub mod corpus;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The three checks, in the sorted order the Python glob produced.
const CHECK_LABELS: [&str; 3] = [
    "selfcheck/check_dead_names.py",
    "selfcheck/check_portability.py",
    "selfcheck/check_python_ratchet.py",
];

fn root_arg() -> PathBuf {
    if let Some(arg) = std::env::args().nth(1) {
        return PathBuf::from(arg);
    }
    // xtask lives at <root>/xtask; the manifest dir is the Python
    // __file__-derived root's equivalent when run through cargo.
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn run_silenced(argv: &[&str], root: &Path) -> i32 {
    match Command::new(argv[0])
        .args(&argv[1..])
        .current_dir(root)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        Ok(status) => util::exit_code(status),
        Err(_) => 127,
    }
}

fn run_check(label: &str, root: &Path) -> i32 {
    // The Python gate ran each check as a subprocess with DEVNULL
    // stdout; the ported checks return their lines and the gate drops
    // them the same way.
    let (code, _lines) = match label {
        "selfcheck/check_dead_names.py" => dead_names::check(root),
        "selfcheck/check_portability.py" => portability::check(root),
        "selfcheck/check_python_ratchet.py" => python_ratchet::check(root),
        _ => (2, Vec::new()),
    };
    code
}

fn no_crate_generators(root: &Path) -> i32 {
    let mut hallados: Vec<String> = Vec::new();
    let crates = root.join("crates");
    if let Ok(entries) = std::fs::read_dir(&crates) {
        for entry in entries.flatten() {
            let tests = entry.path().join("tests");
            if let Ok(gen_files) = std::fs::read_dir(&tests) {
                for gf in gen_files.flatten() {
                    let fname = gf.file_name().to_string_lossy().into_owned();
                    if fname.starts_with("gen_") && fname.ends_with(".py") {
                        let crate_name = entry.file_name().to_string_lossy().into_owned();
                        hallados.push(format!("crates/{crate_name}/tests/{fname}"));
                    }
                }
            }
        }
    }
    hallados.sort();
    for p in &hallados {
        println!("generador en crates: {p}");
    }
    if hallados.is_empty() {
        0
    } else {
        1
    }
}

fn xml_escape_attr(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#09;"),
            _ => out.push(c),
        }
    }
    out
}

fn xml_escape_text(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#13;"),
            _ => out.push(c),
        }
    }
    out
}

/// The JUnit payload with ElementTree's exact write shape (single-quoted
/// declaration, ` />` empty elements, no trailing newline).
fn junit_xml(results: &[(String, i32)]) -> String {
    let failures = results.iter().filter(|(_, c)| *c != 0).count();
    let mut xml = format!(
        "<?xml version='1.0' encoding='UTF-8'?>\n\
         <testsuites tests=\"{}\" failures=\"{failures}\" errors=\"0\" skipped=\"0\">\
         <testsuite name=\"selfcheck\" tests=\"{}\" failures=\"{failures}\" errors=\"0\" skipped=\"0\">",
        results.len(),
        results.len()
    );
    for (label, code) in results {
        let name = xml_escape_attr(label);
        if *code == 0 {
            xml.push_str(&format!(
                "<testcase classname=\"selfcheck\" name=\"{name}\" />"
            ));
        } else {
            xml.push_str(&format!(
                "<testcase classname=\"selfcheck\" name=\"{name}\">\
                 <failure message=\"exit {code}\">{} exit {code}</failure></testcase>",
                xml_escape_text(label)
            ));
        }
    }
    xml.push_str("</testsuite></testsuites>");
    xml
}

fn main() {
    // Subcomando de medición (T-RUST-18Q): `corpus <manifiesto>` corre la
    // medición del corpus externo; sin subcomando corre el gate estricto.
    let crudos: Vec<String> = std::env::args().skip(1).collect();
    if crudos.first().map(|s| s.as_str()) == Some("corpus") {
        std::process::exit(corpus::run(&crudos[1..]));
    }
    if crudos.first().map(|s| s.as_str()) == Some("regresion") {
        std::process::exit(regresion::run(&crudos[1..]));
    }
    let root = root_arg();
    let mut results: Vec<(String, i32)> = Vec::new();

    let code = run_silenced(&["cargo", "test", "--workspace"], &root);
    println!("{code} cargo-test");
    results.push(("cargo-test".to_owned(), code));

    for label in CHECK_LABELS {
        let code = run_check(label, &root);
        println!("{code} {label}");
        results.push((label.to_owned(), code));
    }

    let no_gen_code = no_crate_generators(&root);
    println!("{no_gen_code} no-crate-generators");
    results.push(("no-crate-generators".to_owned(), no_gen_code));

    let gate_dir = root.join(".gate");
    if std::fs::create_dir_all(&gate_dir).is_ok() {
        let _ = std::fs::write(gate_dir.join("junit.xml"), junit_xml(&results));
    }
    let failures = results.iter().filter(|(_, c)| *c != 0).count();
    std::process::exit(if failures > 0 { 1 } else { 0 });
}
