//! T-RUST-18R locks: the cache key derives from the extractor's code.
//!
//! Each test recomputes the expected code hash at runtime by walking the
//! extractor sources (`crates/extract/src/**`, `crates/facts/src/**`:
//! contents only, fixed path order — the same rule `build.rs` applies),
//! using only the public [`mcview_extract::cache::cache_key`]. On main the
//! key carries a manual `-vN-` segment, so every `contains`/`==` assertion
//! below fails there with an assertion (never an import error); with the
//! fix they pass.

use mcview_extract::cache::cache_key;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Mirror of `crates/extract/build.rs`: all regular files under both
/// source trees, sorted by path, sha256 over length-prefixed contents.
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

fn code_hash_from_tree_with(
    override_first_file: Option<Vec<u8>>,
) -> (String, Vec<(String, PathBuf)>) {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let roots = [manifest.join("src"), manifest.join("../facts/src")];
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
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(!files.is_empty(), "extractor sources must exist under {manifest:?}");

    let mut h = Sha256::new();
    for (n, (_, path)) in files.iter().enumerate() {
        let bytes = std::fs::read(path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        let bytes = match &override_first_file {
            Some(replacement) if n == 0 => replacement.clone(),
            _ => bytes,
        };
        h.update((bytes.len() as u64).to_le_bytes());
        h.update(&bytes);
    }
    (hex(&h.finalize()), files)
}

fn code_hash_from_tree() -> String {
    code_hash_from_tree_with(None).0
}

/// Candado 1: un byte distinto en un `.rs` del extractor cambia el material
/// de la clave, y la clave lleva ese material.
#[test]
fn one_byte_in_extractor_source_changes_the_key() {
    let code = code_hash_from_tree();
    let (_, files) = code_hash_from_tree_with(None);
    // Flip one byte of the first source file (in memory — the tree on disk
    // is untouched) and re-hash: the digest must move.
    let first = std::fs::read(&files[0].1).expect("first source readable");
    let mut flipped = first.clone();
    flipped[0] ^= 0x01;
    let (moved_hash, _) = code_hash_from_tree_with(Some(flipped));
    assert_ne!(
        code, moved_hash,
        "one byte in {} must change the code hash",
        files[0].1.display()
    );
    // And the live key really embeds the unmoved hash: on main it carries
    // `-vN-` instead, so this fails there by assertion.
    let key = cache_key(b"fn main() {}", "src/lib.rs");
    assert!(
        key.contains(&code),
        "key must embed the extractor code hash {code}: {key}"
    );
}

/// Candado 2: los vectores FIPS del hash siguen fijos — el hash en sí no
/// cambia, solo de dónde sale el segmento del medio.
#[test]
fn content_hash_vectors_stay_pinned_inside_derived_key() {
    // FIPS 180-4 §B: sha256("") and sha256("abc"), hardcoded.
    const EMPTY: &str =
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    const ABC: &str =
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert_eq!(hex(&Sha256::digest(b"")), EMPTY, "sha2 itself is intact");
    assert_eq!(hex(&Sha256::digest(b"abc")), ABC, "sha2 itself is intact");

    let code = code_hash_from_tree();
    let tag: String = hex(&Sha256::digest("src/lib.rs".as_bytes()))[..16].to_string();
    assert_eq!(
        cache_key(b"", "src/lib.rs"),
        format!("{EMPTY}-{code}-{tag}"),
        "full derived key for empty content"
    );
    assert_eq!(
        cache_key(b"abc", "src/lib.rs"),
        format!("{ABC}-{code}-{tag}"),
        "full derived key for abc content"
    );
}

/// Candado 3: la clave es estable entre dos builds del mismo árbol.
#[test]
fn key_is_stable_across_recomputation() {
    // Two independent walks of the same tree give the same hash…
    let first = code_hash_from_tree();
    let second = code_hash_from_tree();
    assert_eq!(first, second, "same tree, same code hash");
    // …and the key built from it is deterministic.
    let key_a = cache_key(b"fn main() {}", "src/lib.rs");
    let key_b = cache_key(b"fn main() {}", "src/lib.rs");
    assert_eq!(key_a, key_b, "same inputs, same key");
    assert!(
        key_a.contains(&first),
        "stable key must embed the stable code hash {first}: {key_a}"
    );
}
