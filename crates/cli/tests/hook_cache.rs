//! `mcview hook` keeps the orientations it computed, so the next session
//! (or a worktree reading the same index) gets them without opening it.

use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn project(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("mcview-hookc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("app")).unwrap();
    std::fs::write(d.join("app/util.py"), "def f(rows):\n    return [r for r in rows]\n").unwrap();
    std::fs::write(d.join("app/main.py"), "from app.util import f\n\ndef run(x):\n    return f(x)\n")
        .unwrap();
    for args in [&["--init"][..], &["--reindex"][..]] {
        let st = Command::new(bin())
            .args(args)
            .current_dir(&d)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(st.success());
    }
    Dir(d)
}

fn hook(dir: &Path, ev: Value, env: &[(&str, &str)]) -> String {
    let mut cmd = Command::new(bin());
    cmd.arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().unwrap();
    let mut ev = ev;
    ev["cwd"] = Value::from(dir.to_str().unwrap());
    child.stdin.take().unwrap().write_all(ev.to_string().as_bytes()).unwrap();
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
}

fn edit(dir: &Path, session: &str, env: &[(&str, &str)]) -> String {
    let f = dir.join("app/util.py");
    hook(
        dir,
        json!({"hook_event_name": "PreToolUse", "tool_name": "Edit", "session_id": session,
               "tool_input": {"file_path": f.to_str().unwrap()}}),
        env,
    )
}

fn stored(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir.join(".mcview/hooks/orient"))
        .map(|r| r.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

#[test]
fn a_the_next_session_gets_the_stored_orientation() {
    let p = project("a");
    let first = edit(&p.0, "s1", &[]);
    assert!(first.contains("mcview orientation for app/util.py"), "{first}");
    assert_eq!(stored(&p.0).len(), 1);
    // A tampered entry proves the second reply comes from the store.
    let file = &stored(&p.0)[0];
    let mut v: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    v["view"]["symbols"] = Value::from(77);
    std::fs::write(file, v.to_string()).unwrap();
    let second = edit(&p.0, "s2", &[]);
    assert!(second.contains("77 symbols"), "{second}");
}

#[test]
fn b_a_changed_index_past_the_grace_is_recomputed() {
    let p = project("b");
    edit(&p.0, "s1", &[]);
    let file = stored(&p.0)[0].clone();
    let mut v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    v["view"]["symbols"] = Value::from(77);
    v["state"] = Value::from("otro índice");
    std::fs::write(&file, v.to_string()).unwrap();
    let young = edit(&p.0, "s2", &[]);
    assert!(young.contains("77 symbols"), "within the grace: {young}");
    let old = edit(&p.0, "s3", &[("MCVIEW_HOOK_CACHE_SECS", "0")]);
    assert!(!old.contains("77 symbols") && old.contains("app/util.py"), "{old}");
}

#[test]
fn c_session_start_refreshes_at_most_once_per_interval() {
    let p = project("c");
    let start = json!({"hook_event_name": "SessionStart", "source": "startup", "session_id": "s"});
    hook(&p.0, start.clone(), &[]);
    let stamp = p.0.join(".mcview/hooks/refresh.stamp");
    let first = std::fs::read_to_string(&stamp).unwrap();
    std::fs::write(&stamp, "1").unwrap();
    hook(&p.0, start.clone(), &[]);
    let second = std::fs::read_to_string(&stamp).unwrap();
    assert_ne!(second, "1", "an old stamp lets a new refresh start");
    assert!(!first.is_empty());
    let now = second.clone();
    hook(&p.0, start, &[]);
    assert_eq!(std::fs::read_to_string(&stamp).unwrap(), now, "a recent stamp skips it");
}
