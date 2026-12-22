//! The strict gate in Rust (T-RUST-14A): `cargo test --workspace`, the
//! selfchecks (`check_dead_names`, `check_portability`,
//! `check_python_ratchet`, ported from their Python originals, plus
//! `check_golden_provenance` from T-RUST-19BZ) and the no-crate-generators
//! rule, each run from the tree root.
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
//! with a `regresion` first argument the real-repo regression with fixed
//! truth (T-RUST-19G), and with `latencia` the timing table of the README
//! (T-RUST-19CU); the last two are separate commands, never the gate.

mod dead_names;
mod golden_provenance;
mod latencia;
mod oraculo_rust;
mod portability;
mod python_ratchet;
mod regresion;
mod util;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use xtask::corpus;

/// The checks, in the sorted order the Python glob produced (the new
/// `check_golden_provenance` keeps its place in that order).
const CHECK_LABELS: [&str; 4] = [
    "selfcheck/check_dead_names.py",
    "selfcheck/check_golden_provenance",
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

/// `cargo test --workspace`, with its output kept (it used to be discarded):
/// when it fails, the lines that name the failing tests go to stderr, so a
/// CI log says WHICH test failed (owner OK, 2026-12-17). The exit code, and
/// so the verdict, is the same as before; a green run prints nothing more.
fn run_tests(root: &Path) -> i32 {
    let out = match Command::new("cargo")
        .args(["test", "--workspace"])
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
    {
        Ok(o) => o,
        Err(_) => return 127,
    };
    let code = util::exit_code(out.status);
    if code != 0 {
        for line in failure_lines(&String::from_utf8_lossy(&out.stdout))
            .into_iter()
            .chain(failure_lines(&String::from_utf8_lossy(&out.stderr)))
        {
            eprintln!("{line}");
        }
    }
    code
}

/// The lines of a `cargo test` output that say what failed: each `test …
/// FAILED`, each `---- name stdout ----` block (up to 20 lines of it), the
/// panics, the failing `test result` and the compile errors. At most 400.
fn failure_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_block = 0usize;
    for line in text.lines() {
        if line.starts_with("---- ") {
            in_block = 20;
            out.push(line.to_owned());
            continue;
        }
        let wanted = (line.starts_with("test ") && line.ends_with("FAILED"))
            || line.contains("panicked at")
            || line.starts_with("test result: FAILED")
            || line.starts_with("error")
            || line.starts_with("     Running ");
        // A failure block ends at the run's summary or at the next binary.
        if line.starts_with("test result") || line.starts_with("     Running ") {
            in_block = 0;
        }
        if in_block > 0 {
            in_block -= 1;
            out.push(line.to_owned());
        } else if wanted {
            out.push(line.to_owned());
        }
        if out.len() >= 400 {
            break;
        }
    }
    // A `Running` line alone says nothing: keep only those followed by a failure.
    let mut kept = Vec::new();
    for (i, l) in out.iter().enumerate() {
        let next_is_running = out.get(i + 1).is_none_or(|n| n.starts_with("     Running "));
        if l.starts_with("     Running ") && next_is_running {
            continue;
        }
        kept.push(l.clone());
    }
    kept
}

fn run_check(label: &str, root: &Path) -> i32 {
    // The Python gate ran each check as a subprocess with DEVNULL
    // stdout; the ported checks return their lines. Stdout keeps its
    // contract (one `<code> <label>` line per check) and the lines go to
    // stderr only when the check fails, so a CI log says WHY.
    let (code, lines) = match label {
        "selfcheck/check_dead_names.py" => dead_names::check(root),
        "selfcheck/check_golden_provenance" => golden_provenance::check(root),
        "selfcheck/check_portability.py" => portability::check(root),
        "selfcheck/check_python_ratchet.py" => python_ratchet::check(root),
        _ => (2, Vec::new()),
    };
    for line in failed_check_lines(code, &lines) {
        eprintln!("{line}");
    }
    code
}

/// The check's lines to report: all of them when it failed, none when it
/// passed (a green check stays as quiet as it was).
fn failed_check_lines<'a>(code: i32, lines: &'a [String]) -> &'a [String] {
    if code == 0 {
        &[]
    } else {
        lines
    }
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
    if crudos.first().map(|s| s.as_str()) == Some("latencia") {
        std::process::exit(latencia::run(&crudos[1..]));
    }
    if crudos.first().map(|s| s.as_str()) == Some("oraculo-rust") {
        std::process::exit(oraculo_rust::run(&crudos[1..]));
    }
    let root = root_arg();
    let mut results: Vec<(String, i32)> = Vec::new();

    let code = run_tests(&root);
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

#[cfg(test)]
mod tests {
    use super::{failed_check_lines, failure_lines};

    #[test]
    fn failed_check_lines_reports_only_failures() {
        let lines = vec!["  ✗ falta origin/main".to_owned()];
        assert!(failed_check_lines(0, &lines).is_empty(), "un check verde calla");
        assert_eq!(failed_check_lines(2, &lines), lines.as_slice());
    }

    #[test]
    fn failure_lines_name_the_failing_test_and_drop_the_green_ones() {
        let out = [
            "     Running tests/a.rs (target/a)",
            "running 2 tests",
            "test ok_one ... ok",
            "test bad_one ... FAILED",
            "",
            "failures:",
            "",
            "---- bad_one stdout ----",
            "thread 'bad_one' panicked at tests/a.rs:9:5:",
            "assertion failed",
            "",
            "test result: FAILED. 1 passed; 1 failed",
            "     Running tests/b.rs (target/b)",
            "test fine ... ok",
            "test result: ok. 1 passed",
        ]
        .join("\n");
        let got = failure_lines(&out);
        assert!(got.iter().any(|l| l == "test bad_one ... FAILED"), "{got:?}");
        assert!(got.iter().any(|l| l.starts_with("---- bad_one")), "{got:?}");
        assert!(got.iter().any(|l| l.contains("panicked at tests/a.rs:9:5")), "{got:?}");
        assert!(got.iter().any(|l| l.contains("tests/a.rs (target/a)")), "{got:?}");
        assert!(!got.iter().any(|l| l.contains("tests/b.rs")), "{got:?}");
        assert!(!got.iter().any(|l| l.contains("ok_one")), "{got:?}");
    }
}
