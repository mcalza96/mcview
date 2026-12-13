//! T-RUST-04S: fingerprints over a fixture with known clones.
//!
//! The contract under test is the BINARY's JSON (`skeletons` per function,
//! `blocks` per nested block), read here as plain `serde_json::Value`: on
//! main those keys do not exist, so every case below falls as an assertion
//! on the result (`assert!`/`assert_eq!`), never as an exception nor as an
//! import error. With the fix, the exact pair shares its skeleton, the near
//! pair differs, the shared `if` block matches across the two `procesa_*`
//! functions, and a bodyless trait declaration carries a null skeleton.

use mcview_extract::extract_file;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/rust_dup_fixture")
}

fn facts_json(rel: &str) -> serde_json::Value {
    let src =
        std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("missing {rel}: {e}"));
    let facts =
        extract_file(Path::new(rel), &src).unwrap_or_else(|| panic!("{rel}: registry gives no facts"));
    serde_json::to_value(&facts).expect("facts serialize to JSON")
}

/// `(skeleton entry present, its value)` for `name`: `None` = no entry at
/// all (main, where the binary carries no fingerprints); `Some(None)` = an
/// entry with a null skeleton (a bodyless declaration).
fn skeleton_of(v: &serde_json::Value, name: &str) -> Option<Option<String>> {
    v.get("skeletons")?.as_array()?.iter().find_map(|e| {
        if e.get("name")?.as_str()? == name {
            Some(match e.get("skeleton")? {
                serde_json::Value::String(s) => Some(s.clone()),
                _ => None,
            })
        } else {
            None
        }
    })
}

fn blocks_of(v: &serde_json::Value, name: &str) -> Vec<(String, String)> {
    v.get("blocks")
        .and_then(|b| b.as_array())
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.get("name").and_then(|n| n.as_str()) == Some(name))
        .filter_map(|e| {
            Some((
                e.get("label")?.as_str()?.to_owned(),
                e.get("skeleton")?.as_str()?.to_owned(),
            ))
        })
        .collect()
}

#[test]
fn exact_copies_share_their_skeleton() {
    let a = facts_json("exact_a.rs");
    let b = facts_json("exact_b.rs");
    assert!(a.get("skeletons").is_some(), "the binary carries skeletons, got {a}");
    assert!(b.get("skeletons").is_some(), "the binary carries skeletons, got {b}");
    let sa = skeleton_of(&a, "gemela_uno").expect("gemela_uno has a skeleton entry");
    let sb = skeleton_of(&b, "gemela_dos").expect("gemela_dos has a skeleton entry");
    assert!(sa.is_some(), "gemela_uno has a body, got null");
    assert_eq!(sa, sb, "renamed exact copies share their skeleton");
}

#[test]
fn near_copy_with_one_more_statement_differs() {
    let a = facts_json("exact_a.rs");
    let c = facts_json("cerca.rs");
    assert!(a.get("skeletons").is_some(), "the binary carries skeletons, got {a}");
    assert!(c.get("skeletons").is_some(), "the binary carries skeletons, got {c}");
    let sa = skeleton_of(&a, "gemela_uno").expect("gemela_uno has a skeleton entry");
    let sc = skeleton_of(&c, "cercana").expect("cercana has a skeleton entry");
    assert!(sa.is_some() && sc.is_some(), "both have bodies");
    assert_ne!(sa, sc, "one more statement changes the skeleton");
}

#[test]
fn shared_if_block_matches_across_different_functions() {
    let a = facts_json("exact_a.rs");
    let b = facts_json("exact_b.rs");
    assert!(a.get("blocks").is_some(), "the binary carries blocks, got {a}");
    assert!(b.get("blocks").is_some(), "the binary carries blocks, got {b}");
    let ba = blocks_of(&a, "procesa_a");
    let bb = blocks_of(&b, "procesa_b");
    assert!(ba.iter().any(|(l, _)| l == "if"), "procesa_a yields its if block, got {ba:?}");
    assert_eq!(ba, bb, "the same if body in different functions shares its blocks");
}

#[test]
fn bodyless_trait_declaration_carries_a_null_skeleton() {
    let c = facts_json("cerca.rs");
    assert!(c.get("skeletons").is_some(), "the binary carries skeletons, got {c}");
    assert_eq!(
        skeleton_of(&c, "declara"),
        Some(None),
        "a declaration without a body is a null skeleton, not a missing entry"
    );
}

#[test]
fn dup_fixture_extraction_is_deterministic() {
    for rel in ["exact_a.rs", "exact_b.rs", "cerca.rs"] {
        assert_eq!(facts_json(rel), facts_json(rel), "{rel}: two runs agree");
    }
}
