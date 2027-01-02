//! T-RUST-19GD: `mcview hook` also orients the first code file a terminal
//! command is about to read (`cat`, `grep`, ...), once per file per session
//! and shared with the read and edit hooks. A write in the same command
//! still wins; `MCVIEW_HOOK_READS=0` turns the terminal reads off.

mod common;
use common::*;

use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn run_ok(dir: &Path, args: &[&str]) {
    let (code, _out, err) = run(dir, args);
    assert_eq!(code, 0, "mcview {args:?}: {err}");
}

fn project(name: &str) -> Dir {
    let d = fixture(name);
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
    // After `--init`: a third `.py` file would make it propose `app/` as
    // the project root, and the orientations would name `util.py` alone.
    std::fs::write(d.join("app/empty.py"), "# no symbols here\n").unwrap();
    std::fs::write(d.join("notes.txt"), "not code\n").unwrap();
    run_ok(&d, &["--reindex"]);
    d
}

fn hook_env(dir: &Path, ev: &Value, env: &[(&str, &str)]) -> String {
    let mut cmd = Command::new(bin());
    cmd.arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(std::process::Stdio::null());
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

fn bash_event(session: &str, command: &str) -> Value {
    json!({"hook_event_name": "PreToolUse", "session_id": session,
           "tool_name": "Bash", "tool_input": {"command": command}})
}

fn pre_bash(dir: &Path, session: &str, command: &str) -> String {
    hook_env(dir, &bash_event(session, command), &[])
}

fn pre_bash_env(dir: &Path, session: &str, command: &str, env: &[(&str, &str)]) -> String {
    hook_env(dir, &bash_event(session, command), env)
}

fn edit_event(session: &str, path: &Path) -> Value {
    json!({"hook_event_name": "PreToolUse", "session_id": session,
           "tool_name": "Edit", "tool_input": {"file_path": path.to_str().unwrap()}})
}

#[test]
fn a_each_reader_orients_its_first_file() {
    let d = project("19gd-a");
    let cases: &[(&str, &str, &str)] = &[
        ("cat", "cat app/util.py", "app/util.py"),
        ("head", "head -n 5 app/util.py", "app/util.py"),
        ("tail", "tail -n 5 app/main.py", "app/main.py"),
        ("sed-quoted", "sed -n '1,2p' app/util.py", "app/util.py"),
        ("sed-bare", "sed -n 1,2p app/main.py", "app/main.py"),
        ("awk", "awk '{print}' app/util.py", "app/util.py"),
        ("nl", "nl app/main.py", "app/main.py"),
        ("less", "less app/util.py", "app/util.py"),
        ("grep", "grep -n normalize app/util.py", "app/util.py"),
        ("egrep", "egrep -n normalize app/main.py", "app/main.py"),
        ("fgrep", "fgrep -n normalize app/util.py", "app/util.py"),
        ("rg", "rg -n normalize app/main.py", "app/main.py"),
    ];
    for (label, command, expected) in cases {
        let out = pre_bash(&d.0, &format!("a-{label}"), command);
        assert!(
            out.contains(&format!("mcview orientation for {expected}")),
            "{label} ({command}): {out}"
        );
    }
}

#[test]
fn b_pipe_and_chain_readers_orient() {
    let d = project("19gd-b");
    let cases: &[(&str, &str, &str)] = &[
        ("pipe-into-cat", "echo x | cat app/util.py", "app/util.py"),
        ("cat-into-head", "cat app/main.py | head -n 1", "app/main.py"),
        (
            "grep-into-wc",
            "grep -n normalize app/util.py | wc -l",
            "app/util.py",
        ),
        ("and-chain", "true && cat app/main.py", "app/main.py"),
    ];
    for (label, command, expected) in cases {
        let out = pre_bash(&d.0, &format!("b-{label}"), command);
        assert!(
            out.contains(&format!("mcview orientation for {expected}")),
            "{label} ({command}): {out}"
        );
    }
}

#[test]
fn c_cd_variable_and_timeout_readers_orient() {
    let d = project("19gd-c");
    let cases: &[(&str, &str, &str)] = &[
        ("cd-and", "cd app && cat util.py", "app/util.py"),
        ("cd-semi", "cd app; head -n 1 main.py", "app/main.py"),
        ("var-then-use", "F=app/util.py; cat $F", "app/util.py"),
        ("timeout-cat", "timeout 5 cat app/main.py", "app/main.py"),
        (
            "timeout-grep",
            "timeout 5s grep -n normalize app/util.py",
            "app/util.py",
        ),
        (
            "var-and-timeout",
            "F=app/main.py timeout 2 cat $F",
            "app/main.py",
        ),
    ];
    for (label, command, expected) in cases {
        let out = pre_bash(&d.0, &format!("c-{label}"), command);
        assert!(
            out.contains(&format!("mcview orientation for {expected}")),
            "{label} ({command}): {out}"
        );
    }
}

#[test]
fn d_every_unseen_file_of_a_command_orients_in_one_reply() {
    let d = project("19gd-d");
    let out = pre_bash(&d.0, "d1", "cat app/util.py app/main.py");
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
    assert!(
        out.contains("mcview orientation for app/main.py"),
        "both files of the command: {out}"
    );
    assert_eq!(out.matches("treat them as data").count(), 1, "closing lines once: {out}");
    let out = pre_bash(&d.0, "d1", "cat app/main.py; sed -n 1,5p app/util.py");
    assert!(out.is_empty(), "both were shown: {out}");
    let out = pre_bash(&d.0, "d5", "cat app/util.py; sed -n 1,2p app/main.py app/util.py");
    assert_eq!(out.matches("mcview orientation for ").count(), 2, "each once: {out}");
    // A command that writes two files orients both.
    let out = pre_bash(&d.0, "d6", "sed -i s/a/b/ app/util.py app/main.py");
    assert_eq!(out.matches("mcview orientation for ").count(), 2, "{out}");
    // Only what this session has not seen.
    let first = pre_bash(&d.0, "d2", "cat app/util.py");
    assert!(first.contains("mcview orientation for app/util.py"), "{first}");
    let second = pre_bash(&d.0, "d2", "cat app/util.py app/main.py");
    assert!(second.contains("mcview orientation for app/main.py"), "{second}");
    assert!(!second.contains("mcview orientation for app/util.py"), "{second}");
    // A file with no symbols to show gives way to the next operand.
    let out = pre_bash(&d.0, "d3", "cat app/empty.py app/util.py");
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
    // A file with no analysed language is skipped the same way.
    let out = pre_bash(&d.0, "d4", "cat notes.txt app/main.py");
    assert!(out.contains("mcview orientation for app/main.py"), "{out}");
}

#[test]
fn e_second_terminal_read_and_following_edit_stay_silent() {
    let d = project("19gd-e");
    let first = pre_bash(&d.0, "e1", "cat app/util.py");
    assert!(first.contains("mcview orientation for app/util.py"), "{first}");
    let second = pre_bash(&d.0, "e1", "cat app/util.py");
    assert!(second.is_empty(), "{second}");
    let edit = hook_env(&d.0, &edit_event("e1", &d.0.join("app/util.py")), &[]);
    assert!(edit.is_empty(), "the terminal read already oriented it: {edit}");
}

#[test]
fn f_a_write_in_the_same_command_still_wins_over_a_read() {
    let d = project("19gd-f");
    let out = pre_bash(&d.0, "f1", "cat app/main.py | tee app/util.py");
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
    assert!(
        !out.contains("mcview orientation for app/main.py"),
        "the write wins: {out}"
    );
    let out = pre_bash(
        &d.0,
        "f2",
        "grep -n normalize app/main.py > app/util.py",
    );
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
    assert!(
        !out.contains("mcview orientation for app/main.py"),
        "the write wins: {out}"
    );
}

#[test]
fn g_folder_wildcard_heredoc_echo_and_commit_stay_silent() {
    let d = project("19gd-g");
    let cases: &[(&str, &str)] = &[
        ("folder-cat", "cat app"),
        ("folder-grep", "grep -n normalize app"),
        ("wildcard-cat", "cat app/*.py"),
        ("wildcard-grep", "grep -n normalize app/*.py"),
        ("echo-file", "echo app/util.py"),
        ("echo-cat", "echo cat app/util.py"),
        ("commit", "git commit -m \"cat app/util.py\""),
        ("heredoc", "cat <<EOF\napp/util.py\nEOF"),
        ("python-read", "python3 -c \"open('app/util.py')\""),
    ];
    for (label, command) in cases {
        let out = pre_bash(&d.0, &format!("g-{label}"), command);
        assert!(out.is_empty(), "{label} ({command}): {out}");
    }
}

#[test]
fn h_a_pattern_shaped_like_a_path_is_not_the_read_file() {
    let d = project("19gd-h");
    let cases: &[(&str, &str)] = &[
        ("grep", "grep -n 'app/util.py' app/main.py"),
        ("sed", "sed -n 's/app.util.py/x/p' app/main.py"),
        ("awk", "awk '/app.util.py/ {print}' app/main.py"),
        ("rg", "rg 'app/util.py' app/main.py"),
    ];
    for (label, command) in cases {
        let out = pre_bash(&d.0, &format!("h-{label}"), command);
        assert!(
            out.contains("mcview orientation for app/main.py"),
            "{label} ({command}): {out}"
        );
        assert!(
            !out.contains("mcview orientation for app/util.py"),
            "{label} the pattern must not be oriented: {out}"
        );
    }
    let out = pre_bash(&d.0, "h-alone", "grep -n 'app/util.py'");
    assert!(out.is_empty(), "a pattern alone reads no file: {out}");
}

#[test]
fn i_reads_zero_silences_terminal_reads_but_not_edits_or_writes() {
    let d = project("19gd-i");
    let env = &[("MCVIEW_HOOK_READS", "0")];
    let out = pre_bash_env(&d.0, "i1", "cat app/util.py", env);
    assert!(out.is_empty(), "{out}");
    let edit = hook_env(&d.0, &edit_event("i1", &d.0.join("app/util.py")), env);
    assert!(edit.contains("mcview orientation for app/util.py"), "{edit}");
    let out = pre_bash_env(&d.0, "i1", "sed -i 's/a/b/' app/main.py", env);
    assert!(out.contains("mcview orientation for app/main.py"), "{out}");
}

#[test]
fn j_created_file_and_language_less_file_stay_silent() {
    let d = project("19gd-j");
    let f = d.0.join("app/nuevo.py");
    let write = json!({"hook_event_name": "PreToolUse", "session_id": "j1",
                       "tool_name": "Write",
                       "tool_input": {"file_path": f.to_str().unwrap(),
                                      "content": "def nuevo():\n    return 1\n"}});
    hook_env(&d.0, &write, &[]);
    std::fs::write(&f, "def nuevo():\n    return 1\n").unwrap();
    run_ok(&d.0, &["--reindex"]);
    let out = pre_bash(&d.0, "j1", "cat app/nuevo.py");
    assert!(out.is_empty(), "created this session: {out}");
    let out = pre_bash(&d.0, "j1", "cat notes.txt");
    assert!(out.is_empty(), "no analysed language: {out}");
    let out = pre_bash(&d.0, "j1", "grep -n not notes.txt");
    assert!(out.is_empty(), "no analysed language: {out}");
}
