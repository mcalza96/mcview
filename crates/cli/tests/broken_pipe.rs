//! Regression test for #357: closing stdout early (e.g. `mcview ... | head -1`)
//! must not print a panic message to stderr.

mod common;
use common::*;

use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};

#[test]
fn closing_stdout_early_does_not_panic() {
    let dir = fixture("broken-pipe");
    std::fs::create_dir_all(dir.join("src")).expect("src dir");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"pipe\"\nroot = \".\"\nlanguage = \"python\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    let mut py = String::new();
    for i in 0..200 {
        py.push_str(&format!("def fn_{i}():\n    return {i}\n\n"));
    }
    write(&dir, "src/many.py", &py);

    let mut child = Command::new(bin())
        .args(["--status", "ALIVE_PRODUCT", "--limit", "5000"])
        .current_dir(&dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("mcview runs");

    let stdout = child.stdout.take().expect("stdout piped");
    let mut reader = BufReader::new(stdout);
    let mut first_line = String::new();
    let n = reader.read_line(&mut first_line).expect("read first line");
    assert!(n > 0, "expected at least one line on stdout");
    // Close the read end of the pipe while mcview still has many lines to print.
    drop(reader);

    let mut stderr = String::new();
    child
        .stderr
        .take()
        .expect("stderr piped")
        .read_to_string(&mut stderr)
        .expect("read stderr");
    let status = child.wait().expect("wait child");

    assert!(
        !stderr.contains("panicked") && !stderr.contains("failed printing to stdout"),
        "stderr should have no panic on broken pipe, got: {stderr}"
    );
    assert!(status.success(), "expected exit 0 on broken pipe, got {status:?}");
}

/// A full disk is not a closed pipe: the answer was lost and must not look
/// like a success.
#[cfg(target_os = "linux")]
#[test]
fn a_full_disk_is_still_an_error() {
    let full = std::fs::OpenOptions::new().write(true).open("/dev/full").expect("/dev/full");
    let out = Command::new(bin()).arg("--help").stdout(full).output().expect("mcview runs");
    assert!(!out.status.success(), "expected an error, got {:?}", out.status);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("failed printing to stdout"), "got: {stderr}");
}
