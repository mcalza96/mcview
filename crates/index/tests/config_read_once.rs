//! The index reads `mcview.toml` once: the config and the fingerprint that
//! names its cache always come from the same text.
#![cfg(unix)]

use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[test]
fn the_config_and_its_fingerprint_come_from_one_read() {
    let dir = mcview_golden::tmp_test::fixture("index-read-once");
    std::fs::write(dir.join("taller.py"), "def lijar():\n    return 1\n").unwrap();
    // A pipe hands its text to one reader at a time, so it counts the reads.
    let config = dir.join("mcview.toml");
    assert!(std::process::Command::new("mkfifo").arg(&config).status().unwrap().success());
    let reads = Arc::new(AtomicUsize::new(0));
    let (pipe, count) = (config.clone(), reads.clone());
    std::thread::spawn(move || {
        while let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(&pipe) {
            count.fetch_add(1, Ordering::SeqCst);
            let _ = f.write_all(b"[project]\nname = \"t\"\nroot = \".\"\nlanguage = \"python\"\n");
            drop(f);
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    });
    let opened = mcview_index::Index::open(&config);
    let seen = reads.load(Ordering::SeqCst);
    assert!(opened.is_ok(), "{:?}", opened.err());
    assert_eq!(seen, 1, "mcview.toml was read {seen} times");
}
