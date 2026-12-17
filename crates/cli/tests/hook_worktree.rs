//! T-RUST-19BQ: `mcview hook` inside a git worktree that has no index of
//! its own reads the main checkout's index.

use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

fn git(dir: &Path, args: &[&str]) {
    let st = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("git");
    assert!(st.success(), "git {args:?}");
}

fn mcview(dir: &Path, args: &[&str]) {
    let st = Command::new(bin())
        .args(args)
        .current_dir(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("mcview");
    assert!(st.success(), "mcview {args:?}");
}

/// Main checkout with an index, and a linked worktree without one.
struct Repo {
    base: PathBuf,
    main: PathBuf,
    wt: PathBuf,
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn repo(name: &str) -> Repo {
    let base = std::env::temp_dir().join(format!("mcview-hookwt-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let main = base.join("main");
    std::fs::create_dir_all(main.join("app")).unwrap();
    std::fs::write(
        main.join("app/util.py"),
        "def normalize_rows(rows, key):\n    return [r for r in rows if key in r]\n",
    )
    .unwrap();
    std::fs::write(
        main.join("app/main.py"),
        "from app.util import normalize_rows\n\ndef run(rows):\n    return normalize_rows(rows, 'id')\n",
    )
    .unwrap();
    std::fs::write(main.join(".gitignore"), ".mcview/\n").unwrap();
    git(&main, &["init", "-q", "."]);
    mcview(&main, &["--init"]);
    git(&main, &["add", "-A"]);
    git(&main, &["commit", "-q", "-m", "base"]);
    mcview(&main, &["--reindex"]);
    let wt = base.join("wt");
    git(&main, &["worktree", "add", "-q", wt.to_str().unwrap(), "-b", "wt"]);
    assert!(!wt.join(".mcview").exists());
    Repo { base, main, wt }
}

fn hook(event: &Value) -> String {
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
        .write_all(event.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

fn context(out: &str) -> String {
    if out.trim().is_empty() {
        return String::new();
    }
    let v: Value = serde_json::from_str(out).unwrap();
    v["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap_or("")
        .to_owned()
}

fn edit(dir: &Path, session: &str, file: &Path, content: Option<&str>) -> String {
    edit_env(dir, session, file, content, &[])
}

fn edit_env(
    dir: &Path,
    session: &str,
    file: &Path,
    content: Option<&str>,
    env: &[(&str, &str)],
) -> String {
    let mut input = serde_json::json!({"file_path": file.to_str().unwrap()});
    if let Some(c) = content {
        input["content"] = Value::from(c);
    }
    let event = serde_json::json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Edit",
        "session_id": session,
        "cwd": dir.to_str().unwrap(),
        "tool_input": input,
    });
    let mut cmd = Command::new(bin());
    cmd.arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(event.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    context(&String::from_utf8(out.stdout).unwrap())
}

#[test]
fn a_unchanged_worktree_file_gets_the_main_orientation() {
    let r = repo("a");
    let out = edit(&r.wt, "a", &r.wt.join("app/util.py"), None);
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
    assert!(!out.contains("differs"), "{out}");
}

#[test]
fn b_changed_worktree_file_says_it_differs() {
    let r = repo("b");
    let f = r.wt.join("app/util.py");
    std::fs::write(&f, "def normalize_rows(rows, key):\n    return list(rows)\n").unwrap();
    let out = edit(&r.wt, "b", &f, None);
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
    assert!(out.contains("worktree copy differs"), "{out}");
}

#[test]
fn i_a_symbol_gone_from_the_worktree_copy_is_not_named() {
    let r = repo("i");
    // The main checkout's index knows a symbol the worktree already deleted.
    std::fs::write(
        r.main.join("app/util.py"),
        "def normalize_rows(rows, key):\n    return [r for r in rows if key in r]\n\ndef quitada():\n    return 1\n",
    )
    .unwrap();
    std::fs::write(
        r.main.join("app/main.py"),
        "from app.util import normalize_rows, quitada\n\ndef run(rows):\n    quitada()\n    return normalize_rows(rows, 'id')\n",
    )
    .unwrap();
    mcview(&r.main, &["--reindex"]);
    // The worktree copy is still the committed one: no `quitada`.
    let out = edit(&r.wt, "i", &r.wt.join("app/util.py"), None);
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
    assert!(!out.contains("quitada"), "{out}");
    assert!(out.contains("worktree copy differs"), "{out}");
    assert!(
        out.contains("1 symbol listed by the index is gone here"),
        "{out}"
    );
}

#[test]
fn j_the_caveat_only_rides_the_first_orientation_of_a_session() {
    let r = repo("j");
    let first = edit(&r.wt, "j", &r.wt.join("app/util.py"), None);
    assert!(first.contains("Caveat:"), "{first}");
    let second = edit(&r.wt, "j", &r.wt.join("app/main.py"), None);
    assert!(second.contains("mcview orientation for app/main.py"), "{second}");
    assert!(!second.contains("Caveat:"), "{second}");
}

#[test]
fn k_verbose_keeps_the_caveat_on_every_orientation() {
    let r = repo("k");
    // The first orientation of the session takes the caveat away.
    edit(&r.wt, "k", &r.wt.join("app/util.py"), None);
    let out = edit_env(
        &r.wt,
        "k",
        &r.wt.join("app/main.py"),
        None,
        &[("MCVIEW_HOOK_VERBOSE", "1")],
    );
    assert!(out.contains("Caveat:"), "{out}");
    assert!(out.contains("Liveness:"), "{out}");
}

#[test]
fn c_file_only_in_the_worktree_is_named_and_new_python_still_checked() {
    let r = repo("c");
    let only = r.wt.join("app/extra.py");
    std::fs::write(&only, "X = 1\n").unwrap();
    let out = edit(&r.wt, "c", &only, None);
    assert!(out.contains("exists only in this worktree"), "{out}");
    let new = r.wt.join("app/new.py");
    let out = edit(
        &r.wt,
        "c",
        &new,
        Some("def normalize_rows(rows, key):\n    return rows\n"),
    );
    assert!(out.contains("already exists in app/util.py"), "{out}");
}

#[test]
fn d_worktree_with_its_own_index_uses_it() {
    let r = repo("d");
    let f = r.wt.join("app/util.py");
    std::fs::write(&f, "def normalize_rows(rows, key):\n    return list(rows)\n").unwrap();
    mcview(&r.wt, &["--reindex"]);
    let out = edit(&r.wt, "d", &f, None);
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
    assert!(!out.contains("differs"), "{out}");
    assert!(r.main.join(".mcview/cache").is_dir());
}

#[test]
fn e_outside_git_without_index_is_silent() {
    let base = std::env::temp_dir().join(format!("mcview-hookwt-e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("app")).unwrap();
    std::fs::write(base.join("app/util.py"), "def f():\n    return 1\n").unwrap();
    mcview(&base, &["--init"]);
    let out = edit(&base, "e", &base.join("app/util.py"), None);
    let _ = std::fs::remove_dir_all(&base);
    assert!(out.is_empty(), "{out}");
}

#[test]
fn f_setup_claude_has_no_precompact_and_grok_keeps_postcompact() {
    let run = |who: &str| {
        let out = Command::new(bin()).args(["hook", "--setup", who]).output().unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    let claude = run("claude");
    assert!(!claude.contains("PreCompact"), "{claude}");
    assert!(claude.contains("SessionStart"), "{claude}");
    assert!(run("grok").contains("PostCompact"));
}

#[test]
fn session_start_in_a_worktree_says_the_index_is_borrowed() {
    let r = repo("s");
    let out = context(&hook(&serde_json::json!({
        "hook_event_name": "SessionStart",
        "source": "startup",
        "session_id": "s",
        "cwd": r.wt.to_str().unwrap(),
    })));
    assert!(out.contains("uses the index of the main checkout"), "{out}");
}

fn shell(dir: &Path, session: &str, command: &str) -> String {
    context(&hook(&serde_json::json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Bash",
        "session_id": session,
        "cwd": dir.to_str().unwrap(),
        "tool_input": {"command": command},
    })))
}

fn pre_shell(dir: &Path, session: &str, command: &str) -> String {
    context(&hook(&serde_json::json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "session_id": session,
        "cwd": dir.to_str().unwrap(),
        "tool_input": {"command": command},
    })))
}

#[test]
fn g_shell_command_that_cds_into_a_worktree_is_seen_from_the_main_session() {
    let r = repo("g");
    // The session lives in the main checkout; the command edits a worktree.
    shell(&r.main, "g", "true");
    let f = r.wt.join("app/util.py");
    std::fs::write(&f, "def normalize_rows(rows, key):\n    return list(rows)\n").unwrap();
    let cmd = format!("cd {} && sed -i '' s/x/y/ app/util.py", r.wt.display());
    let out = shell(&r.main, "g", &cmd);
    assert!(out.contains("was changed by a shell command"), "{out}");
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
    assert!(out.contains("differs"), "{out}");
    assert!(shell(&r.main, "g", &cmd).is_empty(), "shown once");
}

#[test]
fn i_pre_bash_orients_a_file_in_a_worktree_from_the_main_session() {
    let r = repo("pre-wt");
    shell(&r.main, "pre-wt", "true");
    let cmd = format!("cd {} && sed -i '' s/x/y/ app/util.py", r.wt.display());
    let out = pre_shell(&r.main, "pre-wt", &cmd);
    assert!(out.contains("mcview orientation for app/util.py"), "{out}");
    assert!(pre_shell(&r.main, "pre-wt", &cmd).is_empty(), "shown once");
}

#[test]
fn h_absolute_path_in_the_command_counts_too() {
    let r = repo("h");
    shell(&r.main, "h", "true");
    let f = r.wt.join("app/main.py");
    std::fs::write(&f, "from app.util import normalize_rows\n\ndef run(rows):\n    return 1\n").unwrap();
    let out = shell(&r.main, "h", &format!("python3 fix.py {}", f.display()));
    assert!(out.contains("mcview orientation for app/main.py"), "{out}");
}
