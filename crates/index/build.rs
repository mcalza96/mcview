//! T-RUST-19CK: derive the derived-index cache key from the code that
//! computes the derivations.
//!
//! The derived blob (graph, PageRank, duplicates) is keyed by the files'
//! facts and the config. A change in how edges are resolved
//! (`crates/graph`), how views derive (`crates/views`) or how the index
//! assembles them (`crates/index`) leaves those keys equal, so an upgraded
//! mcview kept serving the old edges until some file of the repository
//! changed. This script hashes the contents of those sources (plus
//! `crates/facts`, the shared types) in fixed path order, like
//! `crates/extract/build.rs` does for the facts cache, and exposes the
//! digest as `INDEX_CODE_HASH`.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

fn main() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let roots = [
        manifest.join("src"),
        manifest.join("../graph/src"),
        manifest.join("../views/src"),
        manifest.join("../facts/src"),
    ];
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for (i, root) in roots.iter().enumerate() {
        let mut found = Vec::new();
        collect_files(root, &mut found);
        for path in found {
            let rel = path
                .strip_prefix(root)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            files.push((format!("{i}/{rel}"), path));
        }
        println!("cargo::rerun-if-changed={}", root.display());
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut h = Sha256::new();
    for (_, path) in &files {
        match std::fs::read(path) {
            Ok(bytes) => {
                // Line endings do not change the code: a checkout with CRLF
                // (Windows) must give the hash a LF checkout gives.
                let bytes: Vec<u8> = bytes.into_iter().filter(|b| *b != b'\r').collect();
                h.update((bytes.len() as u64).to_le_bytes());
                h.update(&bytes);
            }
            Err(e) => panic!("T-RUST-19CK: cannot read {}: {e}", path.display()),
        }
        println!("cargo::rerun-if-changed={}", path.display());
    }
    let digest: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    println!("cargo::rustc-env=INDEX_CODE_HASH={digest}");
}
