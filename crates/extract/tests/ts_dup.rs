//! T-RUST-18L: TypeScript twins share one skeleton (the dup-ts case).
//!
//! `aportes/casos/dup-ts` (the same 5-statement `sumPositive` in
//! `src/a.ts`, `src/b.ts` and `src/c.ts`) yields 0 groups because the
//! TypeScript extractor emits no body shapes: `skeletons` comes out empty
//! and `duplicates::analyze` has nothing to queue. The contract under
//! test is the facts JSON (`skeletons` per function, no `blocks` — the
//! Python oracle's `TSProject` has no blocks override, so `core.blocks`
//! finds no Python def and yields `[]`), read here as plain
//! `serde_json::Value`: on main the `skeletons` key does not exist, so
//! every case below falls as an assertion on the result
//! (`assert!`/`assert_eq!`), never as an exception nor as an import error.
//! With the fix, the three copies share one non-empty skeleton with at
//! least 4 top-level statements, and no nested blocks are transported.

use mcview_extract::extract_file;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/ts_dup_fixture")
}

fn facts_json(rel: &str) -> serde_json::Value {
    let src =
        std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("missing {rel}: {e}"));
    let facts =
        extract_file(Path::new(rel), &src).unwrap_or_else(|| panic!("{rel}: registry gives no facts"));
    serde_json::to_value(&facts).expect("facts serialize to JSON")
}

/// The transported skeleton of `name`: `None` = no entry at all (main,
/// where the extractor carries no fingerprints).
fn skeleton_of(v: &serde_json::Value, name: &str) -> Option<String> {
    v.get("skeletons")?.as_array()?.iter().find_map(|e| {
        if e.get("name")?.as_str()? == name {
            e.get("skeleton")?.as_str().map(str::to_owned)
        } else {
            None
        }
    })
}

/// Top-level statements in a transported skeleton: `|`-separated shapes
/// (the `Module([...])` row only exists on the Python side), mirroring
/// `duplicates::statement_count` for the non-Python row.
fn statement_count(skeleton: &str) -> usize {
    if skeleton.is_empty() {
        return 0;
    }
    skeleton.matches('|').count() + 1
}

#[test]
fn identical_typescript_copies_share_one_skeleton() {
    let mut skeletons = Vec::new();
    for rel in ["a.ts", "b.ts", "c.ts"] {
        let v = facts_json(rel);
        let got = skeleton_of(&v, "sumPositive");
        assert!(
            got.is_some(),
            "{rel}: sumPositive carries a skeleton, fue: {v}"
        );
        let esq = got.expect("asserted present");
        assert!(!esq.is_empty(), "{rel}: skeleton non-empty");
        assert!(
            statement_count(&esq) >= 4,
            "{rel}: at least 4 top-level statements, fue: {esq}"
        );
        skeletons.push(esq);
    }
    assert_eq!(
        skeletons[0], skeletons[1],
        "a.ts and b.ts share their skeleton"
    );
    assert_eq!(
        skeletons[1], skeletons[2],
        "b.ts and c.ts share their skeleton"
    );
}

#[test]
fn typescript_transports_no_nested_blocks_like_the_oracle() {
    for rel in ["a.ts", "b.ts", "c.ts"] {
        let v = facts_json(rel);
        let blocks = v
            .get("blocks")
            .and_then(|b| b.as_array())
            .map(Vec::len)
            .unwrap_or(0);
        assert_eq!(blocks, 0, "{rel}: no nested blocks, fue: {v}");
    }
}
