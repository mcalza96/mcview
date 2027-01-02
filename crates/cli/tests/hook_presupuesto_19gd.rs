//! T-RUST-19GD devolución 1: one timeout budget for the whole shell
//! command (write attempt included), and option values are not mistaken
//! for the first file read.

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
    std::fs::write(d.join("app/a.py"), "def alpha(rows):\n    return rows\n").unwrap();
    std::fs::write(
        d.join("app/b.py"),
        "from app.a import alpha\n\ndef beta(rows):\n    return alpha(rows)\n",
    )
    .unwrap();
    run_ok(&d, &["--init"]);
    for (file, fun) in [
        ("c.py", "gamma"),
        ("d.py", "delta"),
        ("e.py", "epsilon"),
        ("f.py", "zeta"),
        ("lista.py", "lista_patterns"),
    ] {
        std::fs::write(d.join("app").join(file), format!("def {fun}():\n    return 1\n"))
            .unwrap();
    }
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

fn pre_bash_env(dir: &Path, session: &str, command: &str, env: &[(&str, &str)]) -> String {
    hook_env(dir, &bash_event(session, command), env)
}

fn pre_bash(dir: &Path, session: &str, command: &str) -> String {
    hook_env(dir, &bash_event(session, command), &[])
}

fn seen_names(dir: &Path, session: &str) -> Vec<String> {
    let file = dir.join(".mcview/hooks").join(format!("{session}.seen"));
    std::fs::read_to_string(file)
        .map(|s| {
            s.lines()
                .filter(|l| !l.is_empty())
                .filter_map(|l| Path::new(l).file_name().map(|n| n.to_string_lossy().into_owned()))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn hook_budget_is_shared_and_marks_only_attempted_files() {
    let d = project("19gd-presupuesto");
    let command = "cat app/a.py app/b.py app/c.py app/d.py app/e.py app/f.py";
    // Whether 1 ms is enough for the first view is the machine's business.
    // What must hold either way is that the files never attempted are not
    // marked seen, which a budget per file broke for every file.
    let only_a = |out: &str| out.is_empty() || out.contains("mcview orientation for app/a.py");
    let out = pre_bash_env(&d.0, "p1", command, &[("MCVIEW_HOOK_TIMEOUT_MS", "1")]);
    assert!(only_a(&out), "{out}");
    let seen = seen_names(&d.0, "p1");
    assert!(seen.len() <= 1, "only the attempted file may be marked: {seen:?}");
    if let Some(one) = seen.first() {
        assert_eq!(one, "a.py");
    }
    // With a normal budget the first unmarked file in the command orients.
    let expected = if seen.is_empty() { "app/a.py" } else { "app/b.py" };
    let out = pre_bash(&d.0, "p1", command);
    assert!(out.contains(&format!("mcview orientation for {expected}")), "{out}");

    // The write attempted first spends the same budget: the read behind
    // it is never attempted, so it is not marked seen either.
    let d = project("19gd-presupuesto-escritura");
    let out = pre_bash_env(
        &d.0,
        "p2",
        "cat app/c.py | tee app/a.py",
        &[("MCVIEW_HOOK_TIMEOUT_MS", "1")],
    );
    assert!(only_a(&out), "{out}");
    let seen = seen_names(&d.0, "p2");
    assert!(seen.len() <= 1, "{seen:?}");
    assert!(!seen.iter().any(|n| n == "c.py"), "read not attempted: {seen:?}");
}

#[test]
fn hook_option_values_are_not_the_first_file_read() {
    let d = project("19gd-opciones");
    let cases: &[(&str, &str)] = &[
        ("cat-n", "cat -n app/a.py"),
        ("head-n", "head -n 5 app/a.py"),
        ("grep-A", "grep -A 2 alpha app/a.py"),
        ("grep-e", "grep -e alpha app/a.py"),
        ("grep-e-attached", "grep -ealpha app/a.py"),
        ("grep-e-attached-e", "grep -ename app/a.py"),
        ("grep-ne", "grep -ne alpha app/a.py"),
        ("grep-regexp-eq", "grep --regexp=alpha app/a.py"),
        ("grep-f", "grep -f lista.py app/a.py"),
        ("sed-f", "sed -f lista.py app/a.py"),
        ("awk-f", "awk -f lista.py app/a.py"),
    ];
    for (label, command) in cases {
        let out = pre_bash(&d.0, &format!("op-{label}"), command);
        assert!(
            out.contains("mcview orientation for app/a.py"),
            "{label} ({command}): {out}"
        );
        assert!(
            !out.contains("mcview orientation for lista.py"),
            "{label} (-f's file is patterns, not the read): {out}"
        );
    }
}

#[test]
fn hook_redirection_target_is_not_a_read() {
    let d = project("19gd-redireccion");
    // The file after `>` is written, never read: these answer exactly as
    // with terminal reads turned off.
    let cases: &[(&str, &str)] = &[
        ("heredoc", "cat > app/a.py <<'E'\nx = 1\nE"),
        ("heredoc-append", "cat >> app/a.py <<'E'\nx = 1\nE"),
        ("heredoc-attached", "cat >app/a.py <<'E'\nx = 1\nE"),
        ("other-source", "cat notes.txt > app/a.py"),
        ("stderr", "grep alpha notes.txt 2> app/a.py"),
    ];
    for (label, command) in cases {
        let with = pre_bash(&d.0, &format!("on-{label}"), command);
        let without = pre_bash_env(
            &d.0,
            &format!("off-{label}"),
            command,
            &[("MCVIEW_HOOK_READS", "0")],
        );
        assert_eq!(with, without, "{label} ({command})");
    }
    // A redirection does not hide the file that is read.
    for (label, command) in [
        ("discard", "cat 2>/dev/null app/a.py"),
        ("discard-spaced", "grep 2> /dev/null alpha app/a.py"),
        ("merge", "cat app/a.py 2>&1 | head -5"),
    ] {
        let out = pre_bash(&d.0, &format!("re-{label}"), command);
        assert!(out.contains("mcview orientation for app/a.py"), "{label} ({command}): {out}");
    }
}

/// Time enough for every view, so only the count of files decides.
const UNHURRIED: &[(&str, &str)] = &[("MCVIEW_HOOK_TIMEOUT_MS", "60000")];

fn shown(out: &str) -> usize {
    out.matches("mcview orientation for ").count()
}

#[test]
fn a_command_orients_three_files_and_the_next_one_the_rest() {
    let d = project("19gd-varios");
    let command = "cat app/a.py app/b.py app/c.py app/d.py app/e.py";
    let out = pre_bash_env(&d.0, "v1", command, UNHURRIED);
    assert_eq!(shown(&out), 3, "{out}");
    assert_eq!(seen_names(&d.0, "v1").len(), 3, "only what was shown is marked: {out}");
    assert!(out.contains("2 more files of this command not shown here"), "{out}");
    let next = pre_bash_env(&d.0, "v1", command, UNHURRIED);
    assert_eq!(shown(&next), 2, "the rest: {next}");
    assert!(!next.contains("mcview orientation for app/a.py"), "{next}");
}

/// Whatever the time allows, a file marked as seen was shown; only the first
/// one is marked when its own view ran out of time.
#[test]
fn a_file_cut_by_the_time_of_others_is_not_marked_seen() {
    let d = project("19gd-cortado");
    for ms in (10..=200).step_by(10) {
        let session = format!("ms{ms}");
        let limit = ms.to_string();
        let out = pre_bash_env(
            &d.0,
            &session,
            "cat app/a.py app/b.py app/c.py",
            &[("MCVIEW_HOOK_TIMEOUT_MS", &limit)],
        );
        for name in seen_names(&d.0, &session) {
            assert!(
                name == "a.py" || out.contains(&format!("mcview orientation for app/{name}:")),
                "{ms} ms: {name} marked without being shown: {out}"
            );
        }
    }
}

#[test]
fn files_without_orientation_do_not_take_the_turn_of_code() {
    let d = project("19gd-documentos");
    let mut docs = Vec::new();
    for i in 0..5 {
        let doc = format!("nota{i}.md");
        std::fs::write(d.join(&doc), "a\n").unwrap();
        docs.push(doc);
    }
    let command = format!("sed -i s/a/b/ {}; cat app/a.py", docs.join(" "));
    let out = pre_bash_env(&d.0, "s", &command, UNHURRIED);
    assert!(out.contains("mcview orientation for app/a.py"), "{out}");
    assert!(!out.contains("not shown here"), "a document is not a missing file: {out}");
}

#[test]
fn files_out_of_the_index_do_not_take_the_turn_of_others() {
    let d = project("19gd-fuera");
    let toml = std::fs::read_to_string(d.join("mcview.toml")).unwrap();
    std::fs::write(d.join("mcview.toml"), format!("{toml}\n[exclude]\ndirs = [\"gen\"]\n")).unwrap();
    std::fs::create_dir_all(d.join("gen")).unwrap();
    for i in 0..4 {
        std::fs::write(d.join(format!("gen/g{i}.py")), format!("def g{i}():\n    return {i}\n")).unwrap();
    }
    run_ok(&d, &["--reindex"]);
    let out = pre_bash_env(&d.0, "s", "cat gen/g0.py gen/g1.py gen/g2.py gen/g3.py app/a.py", UNHURRIED);
    assert!(out.contains("mcview orientation for app/a.py"), "{out}");
}

#[test]
fn a_notice_that_does_not_fit_with_others_still_comes() {
    let d = fixture("19gd-largo");
    std::fs::create_dir_all(d.join("core")).unwrap();
    std::fs::write(d.join("core/util.py"), "def shared(rows):\n    return rows\n").unwrap();
    std::fs::write(d.join("core/z.py"), "def other():\n    return 1\n").unwrap();
    let deep = ["x".repeat(60), "y".repeat(60), "z".repeat(60)].join("/");
    std::fs::create_dir_all(d.join(&deep)).unwrap();
    for i in 0..8 {
        std::fs::write(
            d.join(&deep).join(format!("user{i}.py")),
            format!("from core.util import shared\n\ndef use{i}(rows):\n    return shared(rows)\n"),
        )
        .unwrap();
    }
    run_ok(&d, &["--init"]);
    run_ok(&d, &["--reindex"]);
    let out = pre_bash_env(&d.0, "s", "cat core/util.py core/z.py", UNHURRIED);
    assert!(out.contains("mcview orientation for core/util.py"), "{out}");
    assert_eq!(seen_names(&d.0, "s").len(), shown(&out), "{out}");
}
