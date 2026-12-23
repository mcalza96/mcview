//! T-RUST-19CE: `mcview hook` orients on the first read of a file, not only
//! before its first edit, and shares the once-per-file registry with the
//! edit hooks. `MCVIEW_HOOK_READS=0` turns the read hook off.

mod common;
use common::*;

use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Como `common::run`, pero exige éxito: aquí no se mira la salida, solo que
/// el comando termine bien.
fn run_ok(dir: &Path, args: &[&str]) {
    let (code, _out, err) = run(dir, args);
    assert_eq!(code, 0, "mcview {args:?}: {err}");
}

fn project(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("mcview-hookrd-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("app")).unwrap();
    std::fs::write(
        d.join("app/util.py"),
        "def normalize_rows(rows, key):\n    return [r for r in rows if key in r]\n",
    )
    .unwrap();
    std::fs::write(
        d.join("app/main.py"),
        "from app.util import normalize_rows\n\ndef run(rows):\n    return normalize_rows(rows, 'id')\n",
    )
    .unwrap();
    run_ok(&d, &["--init"]);
    run_ok(&d, &["--reindex"]);
    Dir(d)
}

fn hook_env(dir: &Path, ev: &Value, env: &[(&str, &str)]) -> String {
    let mut cmd = Command::new(bin());
    cmd.arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().unwrap();
    let mut ev = ev.clone();
    ev["cwd"] = Value::from(dir.to_str().unwrap());
    child
        .stdin
        .take()
        .unwrap()
        .write_all(ev.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    if text.trim().is_empty() {
        return String::new();
    }
    let v: Value = serde_json::from_str(text.trim()).unwrap();
    v["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap_or("")
        .to_owned()
}

fn hook(dir: &Path, ev: &Value) -> String {
    hook_env(dir, ev, &[])
}

fn read_event(session: &str, path: &Path) -> Value {
    json!({"hook_event_name": "PreToolUse", "session_id": session,
           "tool_name": "Read", "tool_input": {"file_path": path.to_str().unwrap()}})
}

fn edit_event(session: &str, path: &Path) -> Value {
    json!({"hook_event_name": "PreToolUse", "session_id": session,
           "tool_name": "Edit", "tool_input": {"file_path": path.to_str().unwrap()}})
}

#[test]
fn a_first_read_orients_and_the_second_read_and_the_edit_are_silent() {
    let d = project("a");
    let f = d.0.join("app/util.py");
    let first = hook(&d.0, &read_event("r1", &f));
    assert!(
        first.contains("mcview orientation for app/util.py"),
        "{first}"
    );
    assert!(first.contains("app/main.py"), "{first}");
    let second = hook(&d.0, &read_event("r1", &f));
    assert!(second.is_empty(), "{second}");
    let edit = hook(&d.0, &edit_event("r1", &f));
    assert!(edit.is_empty(), "the read already oriented it: {edit}");
}

#[test]
fn b_hook_reads_zero_turns_the_read_off_but_not_the_edit() {
    let d = project("b");
    let f = d.0.join("app/util.py");
    let off = hook_env(&d.0, &read_event("r2", &f), &[("MCVIEW_HOOK_READS", "0")]);
    assert!(off.is_empty(), "{off}");
    let edit = hook_env(&d.0, &edit_event("r2", &f), &[("MCVIEW_HOOK_READS", "0")]);
    assert!(
        edit.contains("mcview orientation for app/util.py"),
        "{edit}"
    );
}

#[test]
fn c_grok_camel_case_and_opencode_tool_names_get_the_read_orientation() {
    let d = project("c");
    let f = d.0.join("app/util.py");
    let grok = json!({"hookEventName": "pre_tool_use", "sessionId": "g1",
                      "toolName": "read_file",
                      "toolInput": {"file_path": f.to_str().unwrap()}});
    let out = hook(&d.0, &grok);
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
    let opencode = json!({"hook_event_name": "PreToolUse", "session_id": "o1",
                          "tool_name": "read", "tool_input": {"filePath": f.to_str().unwrap()}});
    let out = hook(&d.0, &opencode);
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
}

#[test]
fn d_a_file_created_this_session_is_not_oriented_when_read_back() {
    let d = project("d");
    let f = d.0.join("app/nuevo.py");
    let write = json!({"hook_event_name": "PreToolUse", "session_id": "n1",
                       "tool_name": "Write",
                       "tool_input": {"file_path": f.to_str().unwrap(),
                                      "content": "def nuevo():\n    return 1\n"}});
    // The hook runs before the tool writes: the file does not exist yet.
    hook(&d.0, &write);
    std::fs::write(&f, "def nuevo():\n    return 1\n").unwrap();
    run_ok(&d.0, &["--reindex"]);
    let out = hook(&d.0, &read_event("n1", &f));
    assert!(out.is_empty(), "{out}");
    let other = hook(&d.0, &read_event("n1", &d.0.join("app/main.py")));
    assert!(
        other.contains("mcview orientation for app/main.py"),
        "{other}"
    );
}

/// Codex edita con `apply_patch`: el archivo va en el texto del parche
/// (`*** Update File: <ruta>`), no en un `file_path`. La primera vez
/// orienta; la segunda, no.
#[test]
fn f_codex_apply_patch_orients_the_patched_file_once() {
    let d = project("f");
    let patch = "*** Begin Patch\n*** Update File: app/util.py\n@@ def normalize_rows(rows, key):\n-    return [r for r in rows if key in r]\n+    return rows\n*** End Patch\n";
    let ev = json!({"hook_event_name": "PreToolUse", "session_id": "cx1",
                    "tool_name": "apply_patch", "tool_input": {"command": patch}});
    let first = hook(&d.0, &ev);
    assert!(
        first.contains("mcview orientation for app/util.py"),
        "{first}"
    );
    let second = hook(&d.0, &ev);
    assert!(second.is_empty(), "{second}");
}

#[test]
fn e_setup_wires_read_for_claude_and_grok_and_the_plugin_handles_it() {
    let run = |who: &str| {
        let out = Command::new(bin())
            .args(["hook", "--setup", who])
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    let claude = run("claude");
    assert!(claude.contains("\"Read\""), "{claude}");
    let grok = run("grok");
    assert!(grok.contains("read_file"), "{grok}");
    let opencode = run("opencode");
    assert!(
        opencode.contains("const READ = new Set([\"read\"])"),
        "{opencode}"
    );
}
