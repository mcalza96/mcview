//! Right after an edit the notice answers with the last complete index and
//! says so; the terminal and MCP never do. Windows keeps no snapshot to
//! answer from, so there the notice refreshes the index first, as always.

mod common;
use common::*;

use serde_json::{json, Value};
use std::path::Path;

const LINE: &str = "From the index before the latest edits; being updated.";

fn project(name: &str) -> Dir {
    let d = fixture(name);
    write(&d, "app/rates.py", "def rate(rows):\n    return [r for r in rows]\n\ndef tax(x):\n    return x\n");
    write(&d, "app/bill.py", "from app.rates import rate\n\ndef bill(x):\n    return rate(x)\n");
    for args in [&["--init"][..], &["--reindex"][..]] {
        assert_eq!(run(&d, args).0, 0);
    }
    d
}

/// Another file starts using `rate`: the index from before does not know.
fn add_user(d: &Path) {
    write(d, "app/quote.py", "from app.rates import rate\n\ndef quote(x):\n    return rate(x)\n");
}

/// What the notice says about `app/rates.py` the first time in `session`.
fn notice(d: &Path, session: &str) -> String {
    let file = d.join("app/rates.py");
    let (out, _) = hook_con_stderr(
        d,
        json!({"hook_event_name": "PreToolUse", "tool_name": "Edit", "session_id": session,
               "tool_input": {"file_path": file.to_str().unwrap()}}),
    );
    let reply: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out:?}"));
    let text = reply["hookSpecificOutput"]["additionalContext"].as_str().unwrap().to_owned();
    assert!(text.contains("mcview orientation for app/rates.py"), "{text}");
    text
}

#[cfg(unix)]
#[test]
fn after_an_edit_it_answers_with_the_last_index_and_says_so() {
    let d = project("saved-edit");
    add_user(&d);
    let text = notice(&d, "s1");
    assert!(text.contains(LINE), "{text}");
    assert!(text.contains("app/bill.py") && !text.contains("app/quote.py"), "{text}");
}

#[cfg(unix)]
#[test]
fn a_stored_orientation_from_before_the_edit_says_so_too() {
    let d = project("saved-card");
    assert!(!notice(&d, "s1").contains(LINE));
    add_user(&d);
    let text = notice(&d, "s2");
    assert!(text.contains(LINE) && !text.contains("app/quote.py"), "{text}");
}

#[cfg(unix)]
#[test]
fn a_symbol_no_longer_in_the_file_is_dropped() {
    let d = project("saved-gone");
    let before = notice(&d, "s1");
    assert!(before.contains("tax (app/rates.py:4)"), "{before}");
    write(&d, "app/rates.py", "def rate(rows):\n    return [r for r in rows]\n");
    let text = notice(&d, "s2");
    assert!(text.contains(LINE) && !text.contains("tax (app/rates.py:4)"), "{text}");
}

#[test]
fn an_index_up_to_date_says_nothing_about_it() {
    let d = project("saved-current");
    for session in ["s1", "s2"] {
        let text = notice(&d, session);
        assert!(!text.contains(LINE) && text.contains("app/bill.py"), "{text}");
    }
}

#[test]
fn without_a_usable_index_it_refreshes_first_as_always() {
    let meta = ".mcview/tree.meta";
    let pack = ".mcview/cache/pack.frm";
    type Break = fn(&Path, &str, &str);
    let cases: [(&str, Break); 4] = [
        ("saved-no-meta", |d, meta, _| {
            let _ = std::fs::remove_file(d.join(meta));
        }),
        ("saved-bad-meta", |d, meta, _| write(d, meta, "not a snapshot")),
        ("saved-bad-pack", |d, _, pack| write(d, pack, "not a pack")),
        ("saved-config", |d, _, _| {
            let text = std::fs::read_to_string(d.join("mcview.toml")).unwrap();
            write(d, "mcview.toml", &format!("{text}\n# changed\n"));
        }),
    ];
    for (name, damage) in cases {
        let d = project(name);
        add_user(&d);
        damage(&d, meta, pack);
        let text = notice(&d, "s1");
        assert!(!text.contains(LINE) && text.contains("app/quote.py"), "{name}: {text}");
    }
}

#[cfg(unix)]
#[test]
fn answering_from_the_last_index_writes_nothing() {
    let d = project("saved-read-only");
    add_user(&d);
    let before = contenido(&d.join(".mcview"));
    let (code, out, err) = run(&d, &["hook", "--saved-orient", "mcview.toml", "app/rates.py"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("app/bill.py") && !out.contains("app/quote.py"), "{out}");
    assert_eq!(contenido(&d.join(".mcview")), before);
}

#[test]
fn the_terminal_and_mcp_answer_with_the_edit() {
    let args = ["--orient", "app/rates.py", "--json"];
    let d = project("saved-terminal");
    add_user(&d);
    notice(&d, "s1");
    let (_, out, _) = run(&d, &args);
    assert!(out.contains("app/quote.py"), "{out}");

    let d = project("saved-mcp");
    add_user(&d);
    notice(&d, "s1");
    let out = mcp_text(&d, "mcview_orient", json!({"target": "app/rates.py"}));
    assert!(out.contains("app/quote.py"), "{out}");
}

/// Takes the place of a refresh at work: no other one may start.
fn refresh_at_work(d: &Path) -> std::fs::File {
    write(d, ".mcview/hooks/refresh.lock", "");
    let lock = std::fs::File::options().write(true).open(d.join(".mcview/hooks/refresh.lock")).unwrap();
    lock.try_lock().unwrap();
    lock
}

#[cfg(unix)]
#[test]
fn behind_the_notice_the_index_gets_up_to_date() {
    let d = project("renew-behind");
    notice(&d, "stored");
    add_user(&d);
    assert!(notice(&d, "s0").contains(LINE));
    // No clock decides the result: the limit only ends a test that fails.
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(120);
    for n in 1.. {
        let text = notice(&d, &format!("s{n}"));
        if !text.contains(LINE) {
            assert!(text.contains("app/quote.py"), "{text}");
            break;
        }
        assert!(std::time::Instant::now() < limit, "still old: {text}");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[test]
fn a_refresh_does_not_start_while_another_is_at_work() {
    let d = project("renew-once");
    add_user(&d);
    let other = refresh_at_work(&d);
    let before = contenido(&d.join(".mcview/cache"));
    assert_eq!(run(&d, &["hook", "--renew", "mcview.toml"]).0, 0);
    assert_eq!(contenido(&d.join(".mcview/cache")), before);
    drop(other);
    assert_eq!(run(&d, &["hook", "--renew", "mcview.toml"]).0, 0);
    assert_ne!(contenido(&d.join(".mcview/cache")), before);
}

#[test]
fn a_refresh_keeps_only_the_orientations_of_the_index_it_leaves() {
    let d = project("renew-cards");
    notice(&d, "s1");
    let cards = || std::fs::read_dir(d.join(".mcview/hooks/orient")).unwrap().count();
    assert_eq!(run(&d, &["hook", "--renew", "mcview.toml"]).0, 0);
    assert_eq!(cards(), 1, "nothing changed");
    add_user(&d);
    assert_eq!(run(&d, &["hook", "--renew", "mcview.toml"]).0, 0);
    assert_eq!(cards(), 0);
}

#[cfg(unix)]
#[test]
fn a_linked_refresh_lock_is_not_followed() {
    let d = project("renew-link");
    let outside = fixture("renew-link-outside");
    std::fs::create_dir_all(d.join(".mcview/hooks")).unwrap();
    enlace(&outside.join("target"), &d.join(".mcview/hooks/refresh.lock")).unwrap();
    add_user(&d);
    assert!(notice(&d, "s1").contains(LINE));
    assert_eq!(run(&d, &["hook", "--renew", "mcview.toml"]).0, 0);
    assert!(!outside.join("target").exists());
}

#[test]
fn the_help_does_not_list_what_the_hook_asks_itself() {
    let d = fixture("renew-help");
    std::fs::create_dir_all(&d).unwrap();
    for args in [&["hook", "--help"][..], &["--help"][..]] {
        let (_, out, _) = run(&d, args);
        assert!(!out.contains("--renew") && !out.contains("--saved-orient"), "{out}");
    }
}
