//! `mcview hook` after a shell command: files changed outside the edit
//! tools (sed, heredocs, scripts) get their orientation afterwards.

mod common;
use common::*;
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};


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

fn git(dir: &Path, args: &[&str]) {
    let mut all = vec!["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"];
    all.extend_from_slice(args);
    run(dir, Path::new("git"), &all);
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
    std::fs::write(d.join(".gitignore"), ".mcview/\n").unwrap();
    git(&d, &["init", "-q", "."]);
    run(&d, &bin(), &["--init"]);
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-q", "-m", "base"]);
    run(&d, &bin(), &["--reindex"]);
    d
}

fn pre_bash(dir: &Path, command: &str) -> String {
    let ev = serde_json::json!({
        "hook_event_name": "PreToolUse",
        "session_id": "s1",
        "tool_name": "Bash",
        "cwd": dir.to_str().unwrap(),
        "tool_input": {"command": command},
    });
    let mut child = Command::new(bin())
        .arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(ev.to_string().as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    if text.trim().is_empty() {
        return String::new();
    }
    let v: Value = serde_json::from_str(&text).unwrap();
    v["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or("").to_owned()
}

fn hook(dir: &Path, event: &str, tool: Option<&str>) -> String {
    let mut ev = json!({"hook_event_name": event, "session_id": "s1", "source": "startup",
                        "cwd": dir.to_str().unwrap()});
    if let Some(t) = tool {
        ev["tool_name"] = Value::from(t);
        ev["tool_input"] = json!({"command": "sed -i '' s/x/y/ app/util.py"});
    }
    let mut child = Command::new(bin())
        .arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(ev.to_string().as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    if text.trim().is_empty() {
        return String::new();
    }
    let v: Value = serde_json::from_str(&text).unwrap();
    v["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or("").to_owned()
}

#[test]
fn a_file_changed_by_a_shell_command_gets_its_orientation_once() {
    let p = project("a");
    hook(&p.0, "SessionStart", None);
    std::fs::write(
        p.0.join("app/util.py"),
        "def normalize_rows(rows, key):\n    return list(rows)\n",
    )
    .unwrap();
    let out = hook(&p.0, "PostToolUse", Some("Bash"));
    assert!(out.contains("app/util.py was changed by a shell command"), "{out}");
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
    assert!(hook(&p.0, "PostToolUse", Some("Bash")).is_empty());
}

#[test]
fn b_files_changed_before_the_session_are_ignored() {
    let p = project("b");
    std::fs::write(p.0.join("app/util.py"), "def normalize_rows(rows, key):\n    return rows\n")
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    hook(&p.0, "SessionStart", None);
    assert!(hook(&p.0, "PostToolUse", Some("Bash")).is_empty());
}

#[test]
fn c_a_file_already_shown_before_its_edit_is_not_repeated() {
    let p = project("c");
    hook(&p.0, "SessionStart", None);
    let f = p.0.join("app/util.py");
    let ev = json!({"hook_event_name": "PreToolUse", "session_id": "s1", "tool_name": "Edit",
                        "cwd": p.0.to_str().unwrap(), "tool_input": {"file_path": f.to_str().unwrap()}});
    let mut child = Command::new(bin())
        .arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(ev.to_string().as_bytes()).unwrap();
    child.wait().unwrap();
    std::fs::write(&f, "def normalize_rows(rows, key):\n    return list(rows)\n").unwrap();
    assert!(hook(&p.0, "PostToolUse", Some("Bash")).is_empty());
}

#[test]
fn d_other_tools_after_use_are_ignored() {
    let p = project("d");
    hook(&p.0, "SessionStart", None);
    std::fs::write(p.0.join("app/util.py"), "def normalize_rows(rows, key):\n    return 1\n")
        .unwrap();
    assert!(hook(&p.0, "PostToolUse", Some("Read")).is_empty());
    assert!(!hook(&p.0, "PostToolUse", Some("run_terminal_command")).is_empty());
}

#[test]
fn e_setup_wires_pre_and_post_tool_use_on_bash() {
    for who in ["claude", "grok"] {
        let out = Command::new(bin()).args(["hook", "--setup", who]).output().unwrap();
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("PostToolUse") && text.contains("\"Bash\""), "{who}: {text}");
        assert!(
            text.contains("PreToolUse") && text.matches("\"Bash\"").count() >= 2,
            "{who}: {text}"
        );
    }
}

#[test]
fn g_sed_orients_the_target_file_before_bash_runs() {
    let p = project("g-sed");
    hook(&p.0, "SessionStart", None);
    let out = pre_bash(&p.0, "sed -i '' s/x/y/ app/util.py");
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
}

#[test]
fn h_python_heredoc_open_write_orients_before_bash() {
    let p = project("g-py");
    hook(&p.0, "SessionStart", None);
    let cmd = "python3 - <<'EOF'\nopen('app/main.py','w').write('x')\nEOF";
    let out = pre_bash(&p.0, cmd);
    assert!(out.contains("mcview orientation for app/main.py"), "{out}");
}

#[test]
fn i_reading_a_code_file_orients_and_other_read_only_commands_stay_silent() {
    let p = project("g-ro");
    hook(&p.0, "SessionStart", None);
    let out = pre_bash(&p.0, "cat app/util.py");
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
    // Another session, so `grep` meets the file for the first time.
    let q = project("g-ro-grep");
    hook(&q.0, "SessionStart", None);
    let out = pre_bash(&q.0, "grep -n normalize app/util.py");
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
    assert!(pre_bash(&p.0, "ls app").is_empty());
}

#[test]
fn j_pre_bash_skips_a_file_already_oriented_this_session() {
    let p = project("g-seen");
    hook(&p.0, "SessionStart", None);
    assert!(!pre_bash(&p.0, "sed -i '' s/x/y/ app/util.py").is_empty());
    assert!(pre_bash(&p.0, "sed -i '' s/x/y/ app/util.py").is_empty());
}

#[test]
fn f_files_mcview_cannot_orient_give_way_to_the_next() {
    let p = project("f");
    hook(&p.0, "SessionStart", None);
    std::fs::write(p.0.join("app/util.py"), "def normalize_rows(rows, key):\n    return 2\n")
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    std::fs::write(p.0.join("notes.txt"), "not code\n").unwrap();
    let out = hook(&p.0, "PostToolUse", Some("Bash"));
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
}

/// `PreToolUse` of the Write tool on a path that does not exist yet, then the
/// write itself.
fn write_tool(dir: &Path, rel: &str, content: &str) {
    let ev = json!({"hook_event_name": "PreToolUse", "session_id": "s1", "tool_name": "Write",
                    "cwd": dir.to_str().unwrap(),
                    "tool_input": {"file_path": dir.join(rel).to_str().unwrap(), "content": content}});
    let mut child = Command::new(bin())
        .arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(ev.to_string().as_bytes()).unwrap();
    child.wait().unwrap();
    std::fs::write(dir.join(rel), content).unwrap();
}

#[test]
fn k_a_file_created_by_the_write_tool_is_not_blamed_on_the_shell() {
    let p = project("k");
    hook(&p.0, "SessionStart", None);
    write_tool(&p.0, "app/nuevo.py", "def nuevo():\n    return 1\n");
    let out = hook(&p.0, "PostToolUse", Some("Bash"));
    assert!(out.is_empty(), "{out}");
    // A file the session did not create is still found.
    std::fs::write(p.0.join("app/util.py"), "def normalize_rows(rows, key):\n    return 3\n")
        .unwrap();
    let out = hook(&p.0, "PostToolUse", Some("Bash"));
    assert!(out.contains("app/util.py was changed by a shell command"), "{out}");
}

fn pre_bash_home(dir: &Path, command: &str, home: &Path) -> String {
    let ev = serde_json::json!({
        "hook_event_name": "PreToolUse",
        "session_id": "s1",
        "tool_name": "Bash",
        "cwd": dir.to_str().unwrap(),
        "tool_input": {"command": command},
    });
    let mut child = Command::new(bin())
        .arg("hook")
        .env("HOME", home)
        .env("USERPROFILE", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(ev.to_string().as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    if text.trim().is_empty() {
        return String::new();
    }
    let v: Value = serde_json::from_str(&text).unwrap();
    v["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or("").to_owned()
}

#[test]
fn l_a_file_created_by_a_redirection_is_not_oriented_afterwards() {
    let p = project("l");
    hook(&p.0, "SessionStart", None);
    // The second target counts too, though the first one takes the reply.
    let out = pre_bash(&p.0, "sed -i s/x/y/ app/util.py && echo 'def n(): pass' > app/nuevo.py");
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
    std::fs::write(p.0.join("app/nuevo.py"), "def n():\n    return 1\n").unwrap();
    let out = hook(&p.0, "PostToolUse", Some("Bash"));
    assert!(out.is_empty(), "{out}");
}

#[test]
fn m_python_heredoc_with_a_variable_open_write_warns_and_reads_do_not() {
    let p = project("m-pyvar");
    hook(&p.0, "SessionStart", None);
    let read = "python3 - <<'EOF'\np='app/main.py'\nopen(p)\nEOF";
    assert!(pre_bash(&p.0, read).is_empty());
    let read_mode = "python3 - <<'EOF'\np='app/main.py'\nopen(p,'r')\nEOF";
    assert!(pre_bash(&p.0, read_mode).is_empty());
    let write = "python3 - <<'EOF'\np='app/main.py'\nopen(p,'w').write('x')\nEOF";
    let out = pre_bash(&p.0, write);
    assert!(out.contains("mcview orientation for app/main.py"), "{out}");
}

#[test]
fn n_shell_variable_in_a_sed_target_warns() {
    let p = project("n-shellvar");
    hook(&p.0, "SessionStart", None);
    assert!(pre_bash(&p.0, "sed -i 's/a/b/' $NOPE99").is_empty());
    let out = pre_bash(&p.0, "F=app/util.py; sed -i 's/a/b/' $F");
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
}

#[test]
fn o_cd_with_tilde_and_home_destination_warn() {
    let p = project("o-tilde");
    hook(&p.0, "SessionStart", None);
    // The fixture's parent plays the home folder for the hook child, so
    // `~/<name>` is this very project and no real configuration is read.
    let name = p.0.file_name().unwrap().to_string_lossy().into_owned();
    let home = p.0.parent().unwrap().to_path_buf();
    let out = pre_bash_home(&p.0, &format!("cd ~/{name}; sed -i 's/a/b/' app/util.py"), &home);
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
    let out = pre_bash_home(&p.0, &format!("sed -i 's/a/b/' $HOME/{name}/app/main.py"), &home);
    assert!(out.contains("mcview orientation for app/main.py"), "{out}");
}

#[test]
fn p_cd_and_sed_on_separate_lines_resolve_together() {
    let p = project("p-newline");
    hook(&p.0, "SessionStart", None);
    let out = pre_bash(&p.0, "cd app\nsed -i 's/a/b/' util.py");
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
}

#[test]
fn q_python_dash_c_in_double_quotes_open_write_warns() {
    let p = project("q-dashc-double");
    hook(&p.0, "SessionStart", None);
    let out = pre_bash(&p.0, "python3 -c \"open('app/util.py','w').write('x')\"");
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
}

#[test]
fn r_python_dash_c_in_single_quotes_open_write_warns() {
    let p = project("r-dashc-single");
    hook(&p.0, "SessionStart", None);
    let out = pre_bash(&p.0, "python3 -c 'open(\"app/util.py\",\"w\")'");
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
}

#[test]
fn s_python_dash_c_path_write_text_warns() {
    let p = project("s-dashc-pathtxt");
    hook(&p.0, "SessionStart", None);
    let out = pre_bash(&p.0, "python3 -c \"Path('app/util.py').write_text('x')\"");
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
}

#[test]
fn t_python_dash_c_with_a_variable_warns_and_reads_do_not() {
    let p = project("t-dashc-var");
    hook(&p.0, "SessionStart", None);
    assert!(pre_bash(&p.0, "python3 -c \"p='app/util.py';open(p)\"").is_empty());
    assert!(pre_bash(&p.0, "python3 -c \"p='app/util.py';open(p,'r')\"").is_empty());
    let out = pre_bash(&p.0, "python3 -c \"p='app/util.py';open(p,'w')\"");
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
}

#[test]
fn u_python_comment_with_an_apostrophe_before_the_assignment_warns() {
    let p = project("u-pycomment");
    hook(&p.0, "SessionStart", None);
    let cmd = "python3 - <<'EOF'\n# don't touch\np='app/main.py'\nopen(p,'w')\nEOF";
    let out = pre_bash(&p.0, cmd);
    assert!(out.contains("mcview orientation for app/main.py"), "{out}");
}

#[test]
fn v_python_triple_quoted_string_with_an_apostrophe_warns() {
    let p = project("v-pytriple");
    hook(&p.0, "SessionStart", None);
    let cmd = "python3 - <<'EOF'\ns='''it's'''\np='app/util.py'\nopen(p,'w')\nEOF";
    let out = pre_bash(&p.0, cmd);
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
}
