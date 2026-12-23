//! T-RUST-10A (b)+(c) locks: the parallel cached run is byte-identical
//! to the serial uncached one, a one-file change invalidates exactly that
//! file, and identical content at two paths never cross-serves facts (the
//! Rust extractor is path-aware, so the cache key carries a path tag).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

mod common;
use common::hechos_y_avisos;

fn temp_project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mcview-cache-parity-{}-{tag}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    // `a/m.rs` and `b/m.rs` hold IDENTICAL bytes on purpose: their facts
    // differ only through the path (module fields), which is exactly the
    // cross-serve hazard the path tag in the cache key exists for.
    let shared = "pub mod inner {\n    pub fn f() {}\n}\npub fn g() { inner::f(); }\n";
    for (rel, body) in [
        ("src/a/m.rs", shared),
        ("src/b/m.rs", shared),
        ("src/lib.rs", "pub fn entrada() {}\n"),
        ("mcview.toml", "[project]\nname = \"t\"\nlanguage = \"rust\"\n"),
    ] {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdirs");
        std::fs::write(&p, body).expect("write fixture file");
    }
    dir
}

fn facts(root: &Path, envs: &[(&str, &str)]) -> Vec<u8> {
    hechos_y_avisos(root, envs).0
}

const NO_CACHE_SERIAL: &[(&str, &str)] =
    &[("MCVIEW_EXTRACT_NO_CACHE", "1"), ("RAYON_NUM_THREADS", "1")];

#[test]
fn serial_cached_and_warm_outputs_are_byte_identical() {
    let root = temp_project("parity");
    let serial = facts(&root, NO_CACHE_SERIAL);
    assert!(
        !root.join(".mcview").exists(),
        "the no-cache oracle must not write a cache"
    );

    let cold = facts(&root, &[]);
    let warm = facts(&root, &[]);
    assert_eq!(cold, serial, "cold parallel+cached != serial uncached");
    assert_eq!(warm, serial, "warm cached != serial uncached");

    let map: BTreeMap<String, serde_json::Value> =
        serde_json::from_slice(&serial).expect("facts parse");

    // Identical bytes at a/ and b/ kept their own path-derived facts.
    let fa = &map["src/a/m.rs"];
    let fb = &map["src/b/m.rs"];
    assert_ne!(fa, fb, "path-aware facts collapsed across paths");
    assert_eq!(fa["symbols"][0]["module"], "a::m::inner");
    assert_eq!(fb["symbols"][0]["module"], "b::m::inner");

    let mut names: Vec<String> = std::fs::read_dir(root.join(".mcview/cache"))
        .expect("cache dir exists after the cold run")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["pack.frm"], "one packed file, no per-file entries");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn one_changed_file_invalidates_and_matches_uncached() {
    let root = temp_project("change");
    let before = facts(&root, &[]);
    let target = root.join("src/lib.rs");
    std::fs::write(&target, "pub fn entrada() {}\npub fn nueva() {}\n")
        .expect("edit one file");

    let after_cached = facts(&root, &[]);
    let after_serial = facts(&root, NO_CACHE_SERIAL);
    assert_ne!(after_cached, before, "the change must show through the cache");
    assert_eq!(
        after_cached, after_serial,
        "after one change, cached != uncached on the same tree"
    );

    // Restoring the bytes restores the original output (content-keyed hit).
    std::fs::write(&target, "pub fn entrada() {}\n").expect("restore");
    assert_eq!(facts(&root, &[]), before, "restored tree != original output");

    let _ = std::fs::remove_dir_all(&root);
}
