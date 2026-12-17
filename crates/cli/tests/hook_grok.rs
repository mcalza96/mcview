//! `mcview hook` under Grok: Grok sends the event in camelCase (`toolName`,
//! `toolInput`, `sessionId`), also to the hooks it loads from Claude's
//! settings files. Before this the hook read only snake_case and stayed
//! silent in every Grok session.

use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

fn run(dir: &Path, prog: &Path, args: &[&str]) {
    let st = Command::new(prog)
        .args(args)
        .current_dir(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "{prog:?} {args:?}");
}

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn project(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("mcview-hookgrok-{name}-{}", std::process::id()));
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
    run(&d, &bin(), &["--init"]);
    run(&d, &bin(), &["--reindex"]);
    Dir(d)
}

fn hook(ev: &Value) -> String {
    let mut child = Command::new(bin())
        .arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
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

/// The `PreToolUse` event as Grok's hook guide prints it.
fn grok_edit(dir: &Path, session: &str, path: &str) -> Value {
    json!({
        "hookEventName": "pre_tool_use",
        "sessionId": session,
        "cwd": dir.to_str().unwrap(),
        "workspaceRoot": dir.to_str().unwrap(),
        "permissionMode": "default",
        "toolName": "search_replace",
        "toolInput": {"file_path": path},
        "toolUseId": "t1",
        "toolInputTruncated": false,
    })
}

#[test]
fn a_grok_edit_event_gets_the_orientation() {
    let d = project("edit");
    let out = hook(&grok_edit(&d.0, "g1", "app/util.py"));
    assert!(
        out.contains("mcview orientation for app/util.py"),
        "{out:?}"
    );
    assert!(out.contains("app/main.py"), "{out:?}");
}

#[test]
fn the_grok_session_id_keeps_one_orientation_per_file() {
    let d = project("seen");
    assert!(!hook(&grok_edit(&d.0, "g2", "app/util.py")).is_empty());
    let again = hook(&grok_edit(&d.0, "g2", "app/util.py"));
    assert!(!again.contains("Used by"), "{again:?}");
}

#[test]
fn snake_case_still_wins_when_both_are_sent() {
    let d = project("both");
    let mut ev = grok_edit(&d.0, "g3", "app/util.py");
    ev["hook_event_name"] = Value::from("PreToolUse");
    ev["tool_name"] = Value::from("Edit");
    ev["tool_input"] = json!({"file_path": "app/main.py"});
    let out = hook(&ev);
    assert!(
        out.contains("mcview orientation for app/main.py"),
        "{out:?}"
    );
}
