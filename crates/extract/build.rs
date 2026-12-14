//! T-RUST-18R: derive the cache key from the extractor's own code.
//!
//! This build script hashes every file under `crates/extract/src/**` and
//! `crates/facts/src/**` (contents only, in fixed path order — no mtimes,
//! no absolute paths, so two builds of the same tree give the same hash)
//! and exposes the sha256 hex digest as the `EXTRACTOR_CODE_HASH`
//! compile-time env var. `src/cache.rs` bakes it into every cache key, so
//! any extractor change invalidates old entries without a manual version
//! bump. No network: the only dependency is the already-vendored `sha2`.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries {
        let Ok(entry) = entry else { continue };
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
    let roots = [manifest.join("src"), manifest.join("../facts/src")];
    // (sort_tag, path): fixed order across roots and within each tree.
    // Only the order comes from paths; only contents are hashed.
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
                h.update((bytes.len() as u64).to_le_bytes());
                h.update(&bytes);
            }
            Err(e) => panic!("T-RUST-18R: cannot read {}: {e}", path.display()),
        }
        println!("cargo::rerun-if-changed={}", path.display());
    }
    let digest: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    println!("cargo::rustc-env=EXTRACTOR_CODE_HASH={digest}");
}
