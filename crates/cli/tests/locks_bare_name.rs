//! In `--locks` and `--propose`, a bare name is that symbol, not every symbol
//! of its file: it answers the same as `file::symbol`, in the terminal and MCP.

mod common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

/// `abre` calls `paso`, which calls `cierra`. Nobody calls `aparte`, next to
/// `abre`, nor `vigila`, next to `cierra`.
const PYTHON: [(&str, &str); 2] = [
    (
        "src/main.py",
        "from src.caja import paso\n\n\ndef abre():\n    return paso()\n\n\ndef aparte():\n    return 1\n",
    ),
    (
        "src/caja.py",
        "def paso():\n    return cierra()\n\n\ndef cierra():\n    return 2\n\n\ndef vigila():\n    return 3\n",
    ),
];
const TYPESCRIPT: [(&str, &str); 2] = [
    (
        "src/main.ts",
        "import { paso } from \"./caja\";\n\nexport function abre() {\n  return paso();\n}\n\n\
         export function aparte() {\n  return 1;\n}\n",
    ),
    (
        "src/caja.ts",
        "export function paso() {\n  return cierra();\n}\n\nexport function cierra() {\n  return 2;\n}\n\n\
         export function vigila() {\n  return 3;\n}\n",
    ),
];
const RUST: [(&str, &str); 3] = [
    ("Cargo.toml", "[package]\nname = \"mini\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
    (
        "src/main.rs",
        "mod caja;\n\nfn main() {\n    abre();\n}\n\nfn abre() -> i32 {\n    caja::paso()\n}\n\n\
         fn aparte() -> i32 {\n    1\n}\n",
    ),
    (
        "src/caja.rs",
        "pub fn paso() -> i32 {\n    cierra()\n}\n\npub fn cierra() -> i32 {\n    2\n}\n\n\
         pub fn vigila() -> i32 {\n    3\n}\n",
    ),
];

fn project(tag: &str, language: &str, files: &[(&str, &str)]) -> Dir {
    let dir = fixture(tag);
    for (path, text) in files {
        write(&dir, path, text);
    }
    declare(&dir, language, "");
    dir
}

/// Writes the config with these `[[locks]]`.
fn declare(dir: &Path, language: &str, locks: &str) {
    write(
        dir,
        "mcview.toml",
        &format!(
            "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"{language}\"\n\n\
             [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n\n\
             [modules]\n\"Zona\" = [\"src/\"]\n\n{locks}"
        ),
    );
}

/// The only declared lock: (verdict, exit code). MCP gives the same row.
fn verdict(dir: &Path) -> (String, i32) {
    let (code, out, err) = run(dir, &["--locks", "--json"]);
    let cli: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out} {err}"));
    assert_eq!(mcp(dir, "mcview_locks", json!({}))["locks"], cli["locks"]);
    assert_eq!(cli["locks"].as_array().unwrap().len(), 1, "{cli}");
    (cli["locks"][0]["verdict"].as_str().unwrap().to_owned(), code)
}

fn assert_lock(dir: &Path, language: &str, ends: (&str, &str), rule: &str, expected: (&str, i32)) {
    let (src, dst) = ends;
    declare(dir, language, &format!("[[locks]]\nsrc = \"{src}\"\ndst = \"{dst}\"\n{rule}\n"));
    let (got, code) = verdict(dir);
    assert_eq!((got.as_str(), code), expected, "{language}: {src} → {dst}, {rule}");
}

fn assert_requires(language: &str, ext: &str, files: &[(&str, &str)]) {
    let dir = project(&format!("locks-bare-{ext}"), language, files);
    let (abre, cierra) = (format!("src/main.{ext}::abre"), format!("src/caja.{ext}::cierra"));
    for ends in [(abre.as_str(), cierra.as_str()), ("abre", "cierra")] {
        for (name, file, expected) in [
            ("vigila", "caja", ("BROKEN", 1)),
            ("aparte", "main", ("BROKEN", 1)),
            ("cierra", "caja", ("PASS", 0)),
        ] {
            for guarantee in [format!("src/{file}.{ext}::{name}"), name.to_owned()] {
                let rule = format!("requires = \"{guarantee}\"");
                assert_lock(&dir, language, ends, &rule, expected);
            }
        }
    }
}

#[test]
fn requires_a_bare_name_in_python() {
    assert_requires("python", "py", &PYTHON);
}

#[test]
fn requires_a_bare_name_in_typescript() {
    assert_requires("typescript", "ts", &TYPESCRIPT);
}

#[test]
fn requires_a_bare_name_in_rust() {
    assert_requires("rust", "rs", &RUST);
}

#[test]
fn crosses_a_bare_name() {
    let dir = project("locks-bare-crosses", "python", &PYTHON);
    let ends = ("src/main.py::abre", "src/caja.py::cierra");
    for (name, file, expected) in [
        ("vigila", "caja", ("BROKEN", 1)),
        ("aparte", "main", ("BROKEN", 1)),
        ("paso", "caja", ("PASS", 0)),
    ] {
        for guarantee in [format!("src/{file}.py::{name}"), name.to_owned()] {
            assert_lock(&dir, "python", ends, &format!("crosses = \"{guarantee}\""), expected);
        }
    }
}

#[test]
fn cannot_reach_between_bare_names() {
    let dir = project("locks-bare-reach", "python", &PYTHON);
    for (src, dst, expected) in [
        ("aparte", "cierra", ("PASS", 0)),
        ("abre", "vigila", ("PASS", 0)),
        ("abre", "cierra", ("BROKEN", 1)),
    ] {
        let (long_src, long_dst) = (format!("src/main.py::{src}"), format!("src/caja.py::{dst}"));
        for ends in [(long_src.as_str(), long_dst.as_str()), (src, dst)] {
            assert_lock(&dir, "python", ends, "cannot_reach = true", expected);
        }
    }
}

/// A file, a folder or a declared module is still all of its symbols.
#[test]
fn a_file_or_a_module_keeps_its_verdict() {
    let dir = project("locks-bare-area", "python", &PYTHON);
    for (ends, rule, expected) in [
        (("src/main.py", "src/caja.py"), "cannot_reach = true", ("BROKEN", 1)),
        (("src/caja.py", "src/main.py"), "cannot_reach = true", ("PASS", 0)),
        (("Zona", "src/caja.py"), "cannot_reach = true", ("BROKEN", 1)),
        (("src/main.py", "src/caja.py::cierra"), "requires = \"src/caja.py\"", ("PASS", 0)),
        (("src/main.py", "src/caja.py::cierra"), "crosses = \"src/caja.py\"", ("EMPTY", 0)),
        (("src/", "src/caja.py::cierra"), "crosses = \"src/main.py\"", ("BROKEN", 1)),
    ] {
        assert_lock(&dir, "python", ends, rule, expected);
    }
}

/// `--propose`: (answer, exit code). MCP gives the same answer.
fn proposal(dir: &Path, from: &str, to: &str) -> (Value, i32) {
    let (code, out, err) = run(dir, &["--propose", from, to, "--json"]);
    let cli: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out} {err}"));
    let mut served = mcp(dir, "mcview_locks", json!({"from": from, "to": to}));
    for own in ["_seconds", "caveat"] {
        served.as_object_mut().unwrap().remove(own);
    }
    assert_eq!(served, cli, "{from} → {to}");
    (cli, code)
}

/// Every block of the answer, pasted as it is, passes.
fn assert_blocks_pass(dir: &Path, answer: &Value) {
    let toml = answer["toml"].as_str().unwrap();
    declare(dir, "python", toml);
    let (code, out, _) = run(dir, &["--locks", "--json"]);
    let report: Value = serde_json::from_str(&out).unwrap();
    let blocks = answer["candidates"].as_array().unwrap().len();
    assert!(blocks > 0, "{answer}");
    assert_eq!((&report["count"], code), (&json!({"PASS": blocks}), 0), "{toml}\n{report}");
}

#[test]
fn propose_answers_bare_names_as_it_does_paths() {
    let dir = project("locks-bare-propose", "python", &PYTHON);
    for (from, to) in [("abre", "cierra"), ("abre", "paso"), ("aparte", "cierra"), ("abre", "vigila")] {
        let (long_from, long_to) = (format!("src/main.py::{from}"), format!("src/caja.py::{to}"));
        let (bare, bare_code) = proposal(&dir, from, to);
        let (long, long_code) = proposal(&dir, &long_from, &long_to);
        let long = long.to_string().replace(&long_from, from).replace(&long_to, to);
        assert_eq!((bare.to_string(), bare_code), (long, long_code), "{from} → {to}");
    }
    let (answer, _) = proposal(&dir, "abre", "cierra");
    assert_eq!(answer["candidates"][0]["guarantee"], "paso", "{answer}");
    assert!(answer["toml"].as_str().unwrap().contains("= \"paso\"\n"), "{answer}");
    assert_blocks_pass(&dir, &answer);
}

/// The step has the same name as the end it protects: the bare name would
/// take both and verify nothing, so the block names the file.
#[test]
fn propose_names_the_file_when_the_bare_name_would_not_pass() {
    let dir = project(
        "locks-bare-homonym",
        "python",
        &[
            ("src/main.py", "from src import caja\n\n\ndef abre():\n    return caja.guarda()\n"),
            ("src/caja.py", "from src import disco\n\n\ndef guarda():\n    return disco.guarda()\n"),
            ("src/disco.py", "def guarda():\n    return 1\n"),
        ],
    );
    let ends = ("abre", "src/disco.py::guarda");
    assert_lock(&dir, "python", ends, "crosses = \"guarda\"", ("EMPTY", 0));
    let (answer, _) = proposal(&dir, ends.0, ends.1);
    assert_eq!(answer["candidates"][0]["guarantee"], "guarda", "{answer}");
    assert!(answer["toml"].as_str().unwrap().contains("= \"src/caja.py::guarda\"\n"), "{answer}");
    assert_blocks_pass(&dir, &answer);
}
