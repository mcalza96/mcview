//! Compare integration tests against versioned goldens, or rewrite them when
//! `MCVIEW_BLESS=1` (T-RUST-19BZ). One helper for every parity target.
//!
//! A golden is a snapshot of mcview's own output: with `MCVIEW_BLESS=1` a
//! mismatching comparison updates the snapshot instead of failing, and the
//! file is written back only when something actually changed (so a bless run
//! over unchanged output leaves `git status` clean). Without the variable the
//! helper asserts exactly like the `assert_eq!` it replaces.

use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fmt::Debug;
use std::path::{Path, PathBuf};

/// Whether the current process may rewrite golden files on disk.
pub fn bless() -> bool {
    std::env::var_os("MCVIEW_BLESS").is_some_and(|v| v == "1")
}

/// Write `bytes` to `path`, creating parent dirs. Skips the write when the
/// content is already identical (keeps `git status` clean when Rust output
/// matches the versioned golden).
pub fn write_if_changed(path: &Path, bytes: &[u8]) {
    if std::fs::read(path).ok().as_deref() == Some(bytes) {
        return;
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("bless: create_dir_all");
    }
    std::fs::write(path, bytes).expect("bless: write golden");
}

/// If bless: rewrite `path` with `actual`. Otherwise require an exact byte
/// match with what is on disk.
pub fn assert_bytes(path: &Path, actual: &[u8], label: &str) {
    if bless() {
        write_if_changed(path, actual);
        return;
    }
    let expected = std::fs::read(path).unwrap_or_else(|e| {
        panic!("missing golden {} ({label}): {e}", path.display());
    });
    assert_eq!(
        expected, actual,
        "{label}: bytes differ for {}",
        path.display()
    );
}

/// A JSON golden opened once and compared field by field: in bless mode a
/// mismatch records the actual value in place of the golden's, and `Drop`
/// rewrites the file only if something was recorded.
pub struct Golden<T> {
    path: PathBuf,
    value: T,
    dirty: bool,
    /// How to render `value` back as golden bytes, fixed by `open` (where
    /// `T: Serialize` is known) so `Drop` needs no bound on `T`.
    to_bytes: fn(&T) -> Vec<u8>,
}

impl<T: DeserializeOwned + Serialize> Golden<T> {
    /// Parse the golden at `path` as `T` (panics with the path when missing or
    /// malformed, like the hand-written loaders this replaces).
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("missing golden {}: {e}", path.display()));
        let value = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("golden {} deserialize: {e}", path.display()));
        Golden {
            path,
            value,
            dirty: false,
            to_bytes: |v| {
                let mut bytes = serde_json::to_vec_pretty(v).expect("bless: serialize golden");
                bytes.push(b'\n');
                bytes
            },
        }
    }
}

impl<T> Golden<T> {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn value(&self) -> &T {
        &self.value
    }

    pub fn value_mut(&mut self) -> &mut T {
        &mut self.value
    }

    /// Compare `actual` against the golden field reached by `field`, exactly
    /// like `assert_eq!`. With `MCVIEW_BLESS=1` a mismatch stores `actual` in
    /// that field instead of failing and marks the golden for rewrite.
    pub fn check<U, F>(&mut self, field: F, actual: U, label: &str)
    where
        F: FnOnce(&mut T) -> &mut U,
        U: PartialEq + Debug,
    {
        let path = self.path.clone();
        self.check_with(field, actual, move |expected, actual| {
            panic!(
                "{label} (golden {})\nexpected: {expected:?}\nactual:   {actual:?}",
                path.display()
            )
        });
    }

    /// Compare a golden list as a SET (order and duplicates ignored, like the
    /// `assert_set_diff_empty` it replaces). On bless the field is rewritten
    /// as the sorted, deduplicated actual list.
    pub fn check_set<U, F>(&mut self, mut field: F, actual: &std::collections::BTreeSet<U>, label: &str)
    where
        F: FnMut(&mut T) -> &mut Vec<U>,
        U: Ord + Clone + Debug,
    {
        let expected: std::collections::BTreeSet<U> =
            field(&mut self.value).iter().cloned().collect();
        if &expected == actual {
            return;
        }
        if bless() {
            *field(&mut self.value) = actual.iter().cloned().collect();
            self.dirty = true;
            return;
        }
        assert_eq!(
            expected, *actual,
            "{label} (golden {})",
            self.path.display()
        );
    }

    /// Compare a golden list-of-groups as a SET OF SETS (group order and
    /// member order ignored). On bless the field is rewritten as groups
    /// sorted by content.
    pub fn check_groups<U, F>(
        &mut self,
        mut field: F,
        actual: &std::collections::BTreeSet<std::collections::BTreeSet<U>>,
        label: &str,
    ) where
        F: FnMut(&mut T) -> &mut Vec<Vec<U>>,
        U: Ord + Clone + Debug,
    {
        let expected: std::collections::BTreeSet<std::collections::BTreeSet<U>> = field(
            &mut self.value,
        )
        .iter()
        .map(|g| g.iter().cloned().collect())
        .collect();
        if &expected == actual {
            return;
        }
        if bless() {
            *field(&mut self.value) = actual
                .iter()
                .map(|g| g.iter().cloned().collect())
                .collect();
            self.dirty = true;
            return;
        }
        assert_eq!(
            expected, *actual,
            "{label} (golden {})",
            self.path.display()
        );
    }

    /// `check` against a normalized expectation: compares `actual` with
    /// `expected` (e.g. both sorted) and, on bless, writes `actual` into the
    /// golden field. Keeps a golden whose raw order is not canonical stable
    /// when the normalized values agree.
    pub fn check_against<U, F>(&mut self, field: F, expected: &U, actual: U, label: &str)
    where
        F: FnOnce(&mut T) -> &mut U,
        U: PartialEq + Debug,
    {
        if &actual == expected {
            return;
        }
        if bless() {
            *field(&mut self.value) = actual;
            self.dirty = true;
            return;
        }
        assert_eq!(
            expected, &actual,
            "{label} (golden {})",
            self.path.display()
        );
    }

    /// `check` with the failure message left to the caller (for values too
    /// large to print whole, like a whole page: report the byte offset).
    pub fn check_with<U, F, E>(&mut self, field: F, actual: U, on_fail: E)
    where
        F: FnOnce(&mut T) -> &mut U,
        U: PartialEq,
        E: FnOnce(&U, &U),
    {
        let slot = field(&mut self.value);
        if *slot == actual {
            return;
        }
        if bless() {
            *slot = actual;
            self.dirty = true;
            return;
        }
        on_fail(slot, &actual);
    }
}

impl<T: Serialize + PartialEq + Clone + Debug> Golden<T> {
    /// Compare the whole golden at once (`assert_eq!` on the parsed value).
    pub fn check_all(&mut self, actual: &T, label: &str) {
        if self.value == *actual {
            return;
        }
        if bless() {
            self.value = actual.clone();
            self.dirty = true;
            return;
        }
        assert_eq!(self.value, *actual, "{label} (golden {})", self.path.display());
    }
}

impl Golden<serde_json::Value> {
    /// Compare `actual` against the JSON node at `pointer` (RFC 6901, e.g.
    /// "/route_real/main/trace"): bless rewrites just that node, so the
    /// rest of the document (inputs, other sections) is untouched.
    pub fn check_ptr(&mut self, pointer: &str, actual: serde_json::Value, label: &str) {
        self.check(
            |v| {
                v.pointer_mut(pointer)
                    .unwrap_or_else(|| panic!("golden lacks the JSON pointer {pointer}"))
            },
            actual,
            label,
        );
    }
}

impl<T> Golden<T> {
    /// Store `actual` in the golden field and mark it for rewrite. For
    /// bless-only paths whose comparison is custom (e.g. float-tolerant):
    /// callers decide when the actual value wins.
    pub fn set<U, F>(&mut self, field: F, actual: U)
    where
        F: FnOnce(&mut T) -> &mut U,
    {
        *field(&mut self.value) = actual;
        self.dirty = true;
    }

    /// Write the golden back if bless recorded a change. Idempotent.
    pub fn finish(&mut self) {
        if !self.dirty || !bless() {
            return;
        }
        let bytes = (self.to_bytes)(&self.value);
        write_if_changed(&self.path, &bytes);
        self.dirty = false;
    }
}

impl<T> Drop for Golden<T> {
    fn drop(&mut self) {
        // `finish` only writes in bless mode, after a recorded mismatch.
        self.finish();
    }
}
