//! `orient`, `exists` and `diff` build their answer in one function each: the
//! terminal and MCP print it or shorten it, and never ask the index for it
//! again. What MCP adds on its own is listed here, field by field.

mod common;
use common::*;
use serde_json::{json, Value};

/// The function that builds each answer, and what only it may call.
const PLACES: [(&str, &str, &[&str]); 5] = [
    (
        "cmd_orient.rs",
        "orient_answer",
        &[".orient_with(", ".flow_for(", ".crossings_for(", "homonimo_procedencia("],
    ),
    ("cmd_orient.rs", "impact_answer", &[".impact(", ".impact_full(", ".impact_scope("]),
    ("cmd_exists.rs", "name_answer", &[".files_writing_name("]),
    ("cmd_exists.rs", "content_answer", &["::exists_language(", "::exists_from_config("]),
    ("cmd_diff.rs", "diff_answer", &["::snapshot_of(", "changed_symbols("]),
];

/// Other ways to ask the index for the same.
const DETOURS: [&str; 5] = [
    ".orient(",
    "Index::orient",
    "Index::impact",
    "Index::flow_for",
    "Index::files_writing_name",
];

/// `(file, code)` of the command line, without comment lines.
fn sources() -> Vec<(String, String)> {
    let dir = repo_root().join("crates/cli/src");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "rs") {
            let code = std::fs::read_to_string(&path).unwrap();
            let code: Vec<&str> =
                code.lines().filter(|l| !l.trim_start().starts_with("//")).collect();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            out.push((name, code.join("\n") + "\n"));
        }
    }
    out
}

#[test]
fn only_one_function_asks_for_each_answer() {
    let mut code = sources();
    for name in ["mcp.rs", "cmd_orient.rs", "cmd_exists.rs", "cmd_diff.rs"] {
        assert!(code.iter().any(|(f, _)| f == name), "{name} is not read");
    }
    for (file, function, calls) in PLACES {
        let (_, text) = code.iter_mut().find(|(f, _)| f == file).unwrap();
        let start = text.find(&format!("fn {function}(")).unwrap_or_else(|| panic!("no {function}"));
        let end = start + text[start..].find("\n}\n").unwrap();
        let body: String = text.drain(start..end).collect();
        for call in calls {
            assert!(body.contains(call), "{file}: {function} does not call {call}");
        }
        for side in ["println!", "eprintln!", "process::exit"] {
            assert!(!body.contains(side), "{file}: {function} uses {side}");
        }
    }
    let calls = PLACES.iter().flat_map(|(_, _, calls)| calls.iter()).chain(&DETOURS);
    for call in calls {
        for (file, text) in &code {
            for line in text.lines().filter(|l| l.contains(call)) {
                let definition = line.contains(&format!("fn {call}"));
                assert!(definition, "{file} asks for an answer on its own: {}", line.trim());
            }
        }
    }
}

/// A Python program with a route, a twin, a use from tests and a draft's twin.
fn project(name: &str) -> Dir {
    let d = fixture(name);
    write(
        &d,
        "mcview.toml",
        "[project]\nname = \"par\"\nroot = \".\"\nlanguage = \"python\"\n\n\
         [roots]\nentry_points = [\"src/main.py:main\"]\ndirs = [\"tests/\"]\n\n\
         [areas]\ntest = [\"tests/\"]\n",
    );
    let body = "(a, b):\n    x = a + b\n    y = x * 2\n    z = y - a\n    return z\n";
    write(&d, "src/a.py", &format!("def crate_up{body}"));
    write(&d, "src/b.py", &format!("def wrap_up{body}"));
    write(&d, "src/main.py", "from src.a import crate_up\n\ndef main():\n    return crate_up(1, 2)\n");
    write(&d, "src/notes.py", "LABEL = \"crate_up\"\n");
    write(&d, "tests/test_a.py", "from src.a import crate_up\n\ndef test_it():\n    crate_up(1, 2)\n");
    d
}

/// The MCP answer without the fields `own` names: each one must be there.
fn without(mut v: Value, own: &[&str]) -> Value {
    let fields = v.as_object_mut().unwrap();
    for field in own {
        assert!(fields.shift_remove(*field).is_some(), "MCP does not give {field}: {fields:?}");
    }
    v
}

/// The same value with its fields in the same order.
fn assert_same(mcp: Value, terminal: Value, what: &str) {
    let text = |v: &Value| serde_json::to_string_pretty(v).unwrap();
    assert!(mcp == terminal && text(&mcp) == text(&terminal), "{what}: {mcp}\n{terminal}");
}

#[test]
fn orient_is_the_same_answer() {
    let d = project("one-answer-orient");
    for target in ["src/a.py", "src/a.py::crate_up"] {
        for flow in [false, true] {
            let mut args = vec!["--orient", target];
            if flow {
                args.push("--flow");
            }
            let twins = json(&d, &args);
            assert!(twins["duplicates"].as_array().is_some_and(|a| !a.is_empty()), "{twins}");
            assert_eq!(twins.get("flow").is_some(), flow, "{twins}");
            let ask = json!({"target": target, "full": true, "flow": flow, "twins": true});
            let own = ["caveat", "twins_caveat", "_seconds"];
            assert_same(without(mcp(&d, "mcview_orient", ask), &own), twins, target);

            // Twins are on by default in the terminal and off in MCP.
            args.push("--no-twins");
            let ask = json!({"target": target, "full": true, "flow": flow});
            let plain = without(mcp(&d, "mcview_orient", ask), &["caveat", "_seconds"]);
            assert_same(plain, json(&d, &args), target);
        }
    }
}

#[test]
fn impact_is_the_same_answer() {
    let d = project("one-answer-impact");
    let target = "src/a.py::crate_up";
    for full in [false, true] {
        let mut args = vec!["--orient", target, "--impact"];
        if full {
            args.push("--full");
        }
        let mut terminal = json(&d, &args);
        // MCP names these files in `other_files` only.
        for imp in terminal["impact"].as_array_mut().unwrap() {
            let other = imp.as_object_mut().unwrap().remove("other").unwrap();
            assert!(!other.as_array().unwrap().is_empty(), "the use from tests is missing");
        }
        let ask = json!({"target": target, "impact": true, "full": full});
        // The order of the fields is the one of the shortened answer.
        assert_eq!(without(mcp(&d, "mcview_orient", ask), &["caveat", "_seconds"]), terminal);
    }
}

#[test]
fn a_target_without_an_answer_gives_the_same_error() {
    let d = project("one-answer-unresolved");
    let chain = ["--impact", "--json"];
    let failure = &["caveat"][..];
    for (target, impact, own) in [
        ("src/gone.py", false, failure),
        ("src/gone.py", true, failure),
        // A file has no chain: for MCP that is an answer, and it is timed.
        ("src/a.py", true, &["caveat", "_seconds"][..]),
    ] {
        let mut args = vec!["--orient", target];
        args.extend(if impact { &chain[..] } else { &chain[1..] });
        let (rc, out, err) = run(&d, &args);
        assert_eq!((rc, err.as_str()), (2, ""), "{args:?}: {out}");
        let terminal: Value = serde_json::from_str(&out).unwrap();
        assert!(terminal["error"].is_string(), "{terminal}");
        let answer = mcp(&d, "mcview_orient", json!({"target": target, "impact": impact}));
        assert_same(without(answer, own), terminal, target);
    }
}

#[test]
fn exists_is_the_same_answer() {
    let d = project("one-answer-exists");
    for (name, field) in [("crate_up", "defined"), ("LABEL", "written_in"), ("nobody", "defined")] {
        let terminal = json(&d, &["--exists", name]);
        assert!(terminal[field].is_array(), "{terminal}");
        let answer = mcp(&d, "mcview_exists", json!({"name": name}));
        assert_same(without(answer, &["_seconds"]), terminal, name);
    }
    let twin = "def pile_up(a, b):\n    x = a + b\n    y = x * 2\n    z = y - a\n    return z\n\
                \n\ndef tiny(a):\n    return a\n";
    for (draft, content, own) in [
        ("draft.py", twin, &["language", "_seconds"][..]),
        ("empty.py", "# nothing yet\n", &["language", "note", "_seconds"][..]),
    ] {
        let dir = fixture("one-answer-draft");
        write(&dir, draft, content);
        let path = dir.join(draft).to_string_lossy().into_owned();
        let terminal = json(&d, &["--exists", &path]);
        assert_eq!(terminal.get("not_compared").is_some(), draft == "draft.py", "{terminal}");
        let answer = mcp(&d, "mcview_exists", json!({"content": content, "path": path}));
        assert_same(without(answer, own), terminal, draft);
    }
}

#[test]
fn diff_is_the_same_answer() {
    let d = project("one-answer-diff");
    git_en(&d, &["init", "-q"]);
    git_en(&d, &["add", "."]);
    git_en(&d, &["commit", "-qm", "base"]);
    write(&d, "src/a.py", "def crate_up(a, b):\n    return a * b\n");
    for from in [None, Some("main")] {
        let mut args = vec!["--diff", "HEAD"];
        let mut ask = json!({"ref": "HEAD"});
        if let Some(from) = from {
            args.extend(["--from", from]);
            ask["from"] = from.into();
        }
        let terminal = json(&d, &args);
        assert_eq!(terminal["changed_symbols"][0]["symbol"], "crate_up", "{terminal}");
        let answer = mcp(&d, "mcview_diff", ask);
        assert_same(without(answer, &["ref", "caveat", "_seconds"]), terminal, "diff");
    }
}
