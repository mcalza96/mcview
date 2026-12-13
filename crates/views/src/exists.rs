//! The "does this already exist?" query — the query half of
//! `graph/index.py`, over exported entries (the index BUILD — walking
//! files in `os.walk` order — lives in `mcview-index`, which owns the
//! project walk; this crate only answers the query).
//!
//! An index entry is one function/class of one indexed file with its
//! skeleton already filtered by the index's own minimum (`SIGNATURE_K` /
//! the hardcoded 4 statements of `graph/index.py`, applied by whoever
//! builds the entries from the facts). `query` answers by name (first 3
//! per name) and by shape (exact fingerprint, else the best bottom-k
//! MinHash estimate at or over the threshold), never comparing a file
//! against itself (`file == rel` skipped, string equality, as Python).
//! Index order is the caller's walk order and decides ties, exactly as
//! the insertion order of Python's dict decides them there.

use crate::atlas::py_round;
use crate::duplicates::{blake2b, ngrams};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// `SIGNATURE_K` in `graph/index.py`: hashes kept per sketch.
pub const SIGNATURE_K: usize = 48;
/// `query`'s default threshold.
pub const DEFAULT_THRESHOLD: f64 = 0.75;

/// One indexed (or querying) function/class: `_analyze_source`'s dict —
/// `skeleton` present only for functions over the index minimum.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IndexEntry {
    pub name: String,
    pub file: String,
    pub line: u32,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skeleton: Option<String>,
}

impl IndexEntry {
    /// `"file:line"` — the `already_in` of every match.
    pub fn loc(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }
}

/// One `by_name` match (`{"name", "kind", "already_in"}`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NameMatch {
    pub name: String,
    pub kind: String,
    pub already_in: String,
}

/// One `by_shape` match (`{"name", "jaccard", "kind", "already_in"}`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShapeMatch {
    pub name: String,
    pub jaccard: f64,
    pub kind: String,
    pub already_in: String,
}

/// `query`'s result dict, key for key.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExistsResult {
    pub new: usize,
    pub by_name: Vec<NameMatch>,
    pub by_shape: Vec<ShapeMatch>,
}

/// `_h`: the 8-byte BLAKE2b of a gram as a big-endian integer.
fn hash8(data: &[u8]) -> u64 {
    blake2b(data, 8)
        .iter()
        .fold(0u64, |acc, b| (acc << 8) | u64::from(*b))
}

/// `signature_of`: the `k` smallest gram fingerprints of a skeleton.
pub fn signature_of(skeleton: &str, k: usize) -> Vec<u64> {
    let mut hs: Vec<u64> = ngrams(skeleton).iter().map(|g| hash8(g.as_bytes())).collect();
    hs.sort_unstable();
    hs.dedup();
    hs.truncate(k);
    hs
}

/// `jaccard` over two bottom-k sketches (the truncated-union estimate).
pub fn jaccard(a: &[u64], b: &[u64]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let sa: BTreeSet<u64> = a.iter().copied().collect();
    let sb: BTreeSet<u64> = b.iter().copied().collect();
    let union: Vec<u64> = sa
        .union(&sb)
        .copied()
        .take(a.len().min(b.len()))
        .collect();
    if union.is_empty() {
        return 0.0;
    }
    let common = union.iter().filter(|x| sa.contains(x) && sb.contains(x)).count();
    common as f64 / union.len() as f64
}

/// `index.py:query`: does what is about to be written already exist?
/// `index` is `(file, entries)` pairs in walk order; `new` is the
/// candidate's entries; `rel` is excluded by string equality.
pub fn query(
    index: &[(String, Vec<IndexEntry>)],
    new: &[IndexEntry],
    rel: &str,
    threshold: f64,
) -> ExistsResult {
    if new.is_empty() {
        return ExistsResult::default();
    }
    // Flattened old entries (minus the candidate's own file) in index
    // order, with fingerprint and signature precomputed once.
    struct Old<'a> {
        entry: &'a IndexEntry,
        hash: Option<String>,
        signature: Option<Vec<u64>>,
    }
    let mut olds: Vec<Old> = Vec::new();
    let mut by_name: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut by_fingerprint: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (file, entries) in index {
        if file == rel {
            continue;
        }
        for e in entries {
            let idx = olds.len();
            by_name.entry(e.name.clone()).or_default().push(idx);
            let (hash, signature) = match &e.skeleton {
                Some(skel) if !skel.is_empty() => {
                    let h = crate::duplicates::blake2b_hex(skel.as_bytes(), 8);
                    by_fingerprint.entry(h.clone()).or_default().push(idx);
                    (Some(h), Some(signature_of(skel, SIGNATURE_K)))
                }
                _ => (None, None),
            };
            olds.push(Old {
                entry: e,
                hash,
                signature,
            });
        }
    }

    let mut name_match: Vec<NameMatch> = Vec::new();
    let mut shape_match: Vec<ShapeMatch> = Vec::new();
    for s in new {
        if let Some(idxs) = by_name.get(&s.name) {
            for &idx in idxs.iter().take(3) {
                name_match.push(NameMatch {
                    name: s.name.clone(),
                    kind: s.kind.clone(),
                    already_in: olds[idx].entry.loc(),
                });
            }
        }
        let Some(skel) = &s.skeleton else { continue };
        if skel.is_empty() {
            continue;
        }
        let h = crate::duplicates::blake2b_hex(skel.as_bytes(), 8);
        if let Some(exact) = by_fingerprint.get(&h) {
            shape_match.push(ShapeMatch {
                name: s.name.clone(),
                jaccard: 1.0,
                kind: "identical".to_owned(),
                already_in: olds[exact[0]].entry.loc(),
            });
            continue;
        }
        let sig_new = signature_of(skel, SIGNATURE_K);
        let mut best = 0.0f64;
        let mut where_idx: Option<usize> = None;
        for (idx, old) in olds.iter().enumerate() {
            let Some(sig_old) = &old.signature else {
                continue;
            };
            let _ = &old.hash;
            let j = jaccard(&sig_new, sig_old);
            if j > best {
                best = j;
                where_idx = Some(idx);
            }
        }
        if best >= threshold {
            if let Some(idx) = where_idx {
                shape_match.push(ShapeMatch {
                    name: s.name.clone(),
                    jaccard: py_round(best, 2),
                    kind: "similar".to_owned(),
                    already_in: olds[idx].entry.loc(),
                });
            }
        }
    }
    ExistsResult {
        new: new.len(),
        by_name: name_match,
        by_shape: shape_match,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, file: &str, line: u32, kind: &str, skeleton: Option<&str>) -> IndexEntry {
        IndexEntry {
            name: name.to_owned(),
            file: file.to_owned(),
            line,
            kind: kind.to_owned(),
            skeleton: skeleton.map(str::to_owned),
        }
    }

    const SKEL: &str = "Module([Assign(), Assign(), Return(value=Name(id='_'))])";
    const SKEL_SIMILAR: &str =
        "Module([Assign(), Assign(), Assign(), Return(value=Name(id='_'))])";

    #[test]
    fn identical_shape_and_name_match_exclude_self() {
        let index = vec![
            (
                "a.py".to_owned(),
                vec![entry("dup", "a.py", 3, "function", Some(SKEL))],
            ),
            (
                "b.py".to_owned(),
                vec![entry("other", "b.py", 7, "function", Some(SKEL))],
            ),
        ];
        let new = vec![entry("dup", "b.py", 1, "function", Some(SKEL))];
        let r = query(&index, &new, "b.py", DEFAULT_THRESHOLD);
        assert_eq!(r.new, 1);
        assert_eq!(r.by_name.len(), 1);
        assert_eq!(r.by_name[0].already_in, "a.py:3");
        assert_eq!(r.by_shape.len(), 1);
        assert_eq!(r.by_shape[0].kind, "identical");
        assert_eq!(r.by_shape[0].jaccard, 1.0);
        assert_eq!(r.by_shape[0].already_in, "a.py:3");
    }

    #[test]
    fn empty_candidate_is_zero() {
        let r = query(&[], &[], "x.py", DEFAULT_THRESHOLD);
        assert_eq!(r, ExistsResult::default());
    }

    #[test]
    fn signature_is_bottom_k_sorted_unique() {
        let sig = signature_of(SKEL, SIGNATURE_K);
        assert!(!sig.is_empty());
        let mut sorted = sig.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sig, sorted);
        assert_eq!(jaccard(&sig, &sig), 1.0);
        assert_eq!(jaccard(&[], &sig), 0.0);
        // A near-identical skeleton estimates high but not exact.
        let other = signature_of(SKEL_SIMILAR, SIGNATURE_K);
        let j = jaccard(&sig, &other);
        assert!(j > 0.5 && j < 1.0, "j={j}");
    }
}
