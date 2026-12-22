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
    /// Names this symbol's body references (calls, method/field accesses,
    /// type uses), sorted and deduplicated (T-RUST-19DH). Shape alone misses
    /// a rewrite that keeps the logic but changes `filter/map` into `for`;
    /// these sets are the second signal. Empty when the file carried no
    /// refs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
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
    /// Which signal found it (T-RUST-19DH): `shape`, `calls` or `both`.
    #[serde(default)]
    pub signal: String,
    /// Calls/fields overlap behind a `calls` or `both` match, rounded like
    /// `jaccard`; `0.0` when the refs gave no evidence.
    #[serde(default)]
    pub overlap: f64,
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

/// How many names two sorted, deduplicated sets share.
fn intersection_len(a: &[String], b: &[String]) -> usize {
    let (mut i, mut j, mut n) = (0usize, 0usize, 0usize);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                n += 1;
                i += 1;
                j += 1;
            }
        }
    }
    n
}

/// How alike two ref sets are, given their intersection: `(jaccard,
/// overlap)`. Overlap is the share of the SMALLER set that is shared
/// (intersection / min), so a rewrite that drops refs still counts; the
/// caller applies [`MIN_SHARED_REFS`] so two tiny sets cannot match on a
/// couple of generic names (`unwrap`, `clone`).
fn refs_scores(inter: usize, a: usize, b: usize) -> (f64, f64) {
    let union = a + b - inter;
    let jaccard = if union == 0 { 0.0 } else { inter as f64 / union as f64 };
    let min = a.min(b);
    let overlap = if min == 0 { 0.0 } else { inter as f64 / min as f64 };
    (jaccard, overlap)
}

/// Minimum shared names before a refs overlap counts as evidence: a
/// handful of generic names (`new`, `map`, `to_owned`) is a coincidence of
/// vocabulary, not a copy. Below it a tiny old set would also score 1.0.
pub const MIN_SHARED_REFS: usize = 5;

/// How many refs matches one candidate reports: enough to show the family
/// around a rewrite, few enough to stay a warning.
pub const REFS_TOP: usize = 5;

/// `index.py:query`: does what is about to be written already exist?
/// `index` is `(file, entries)` pairs in walk order; `new` is the
/// candidate's entries; `rel` is excluded by string equality.
///
/// Two signals: the skeleton's shape (exact fingerprint first, else the
/// best bottom-k estimate at or over `threshold`) and, since T-RUST-19DH,
/// the calls/fields/types the body references. A rewrite can keep every
/// call and field while changing `filter`/`map` into `for`, so a refs
/// overlap at or over the same `threshold` (and at least
/// [`MIN_SHARED_REFS`] shared names) is reported too, with `signal`
/// saying which one found it.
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
            let signature = match &e.skeleton {
                Some(skel) if !skel.is_empty() => {
                    let h = crate::duplicates::blake2b_hex(skel.as_bytes(), 8);
                    by_fingerprint.entry(h).or_default().push(idx);
                    Some(signature_of(skel, SIGNATURE_K))
                }
                _ => None,
            };
            olds.push(Old {
                entry: e,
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
        let skel = s.skeleton.as_deref().filter(|k| !k.is_empty());
        if let Some(skel) = skel {
            let h = crate::duplicates::blake2b_hex(skel.as_bytes(), 8);
            if let Some(exact) = by_fingerprint.get(&h) {
                shape_match.push(ShapeMatch {
                    name: s.name.clone(),
                    jaccard: 1.0,
                    kind: "identical".to_owned(),
                    already_in: olds[exact[0]].entry.loc(),
                    signal: "shape".to_owned(),
                    overlap: 0.0,
                });
                continue;
            }
        }
        let sig_new = skel.map(|k| signature_of(k, SIGNATURE_K));
        let mut best_shape = 0.0f64;
        let mut shape_idx: Option<usize> = None;
        // Every refs match over the threshold, `(old index, overlap,
        // shape)`, kept as a list: the signal answers «check these», and
        // the real twin is not always the single best-scoring one. Among
        // equal overlaps the structurally closer entry goes first.
        let mut ref_hits: Vec<(usize, f64, f64)> = Vec::new();
        for (idx, old) in olds.iter().enumerate() {
            let shape = match (&sig_new, &old.signature) {
                (Some(a), Some(b)) => jaccard(a, b),
                _ => 0.0,
            };
            if shape > best_shape {
                best_shape = shape;
                shape_idx = Some(idx);
            }
            if !s.refs.is_empty() && !old.entry.refs.is_empty() {
                let inter = intersection_len(&s.refs, &old.entry.refs);
                // Below the evidence floor a pair is not even a candidate:
                // a handful of generic names is a coincidence of
                // vocabulary, and a tiny old set would score 1.0 on them.
                if inter >= MIN_SHARED_REFS {
                    let (_, overlap) = refs_scores(inter, s.refs.len(), old.entry.refs.len());
                    if overlap >= threshold {
                        ref_hits.push((idx, overlap, shape));
                    }
                }
            }
        }
        ref_hits.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal))
                .then_with(|| a.0.cmp(&b.0))
        });
        ref_hits.truncate(REFS_TOP);
        if best_shape >= threshold {
            if let Some(idx) = shape_idx {
                let both = ref_hits
                    .iter()
                    .find(|(i, ..)| *i == idx)
                    .map(|(_, o, _)| *o);
                shape_match.push(ShapeMatch {
                    name: s.name.clone(),
                    jaccard: py_round(best_shape, 2),
                    kind: "similar".to_owned(),
                    already_in: olds[idx].entry.loc(),
                    signal: if both.is_some() { "both" } else { "shape" }.to_owned(),
                    overlap: both.map(|o| py_round(o, 2)).unwrap_or(0.0),
                });
                ref_hits.retain(|(i, ..)| *i != idx);
            }
        }
        for (idx, overlap, _) in ref_hits {
            let j = match (&sig_new, &olds[idx].signature) {
                (Some(a), Some(b)) => jaccard(a, b),
                _ => 0.0,
            };
            shape_match.push(ShapeMatch {
                name: s.name.clone(),
                jaccard: py_round(j, 2),
                kind: "similar".to_owned(),
                already_in: olds[idx].entry.loc(),
                signal: "calls".to_owned(),
                overlap: py_round(overlap, 2),
            });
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
            refs: Vec::new(),
        }
    }

    /// A sorted ref set, as the index builder delivers it.
    fn refs(names: &[&str]) -> Vec<String> {
        let mut v: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
        v.sort();
        v.dedup();
        v
    }

    const SKEL: &str = "Module([Assign(), Assign(), Return(value=Name(id='_'))])";
    const SKEL_SIMILAR: &str =
        "Module([Assign(), Assign(), Assign(), Return(value=Name(id='_'))])";
    /// A skeleton far enough that shape alone answers nothing.
    const SKEL_FAR: &str = "Module([For(), If(), Expr(value=Call(func=Attribute()))])";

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

    #[test]
    fn refs_find_a_rewrite_the_shape_misses() {
        let mut old = entry("firm_callers_from_outside", "orient.rs", 700, "function", Some(SKEL));
        old.refs = refs(&[
            "as_str", "collect", "contains", "entry", "find", "graph", "insert", "loc", "map",
            "or_default", "strong_edges", "symbol", "symbols", "to_owned",
        ]);
        let index = vec![("orient.rs".to_owned(), vec![old])];
        // The rewrite: same calls and fields, a different shape.
        let mut new = entry("llamadores_externos", "draft.rs", 1, "function", Some(SKEL_FAR));
        new.refs = refs(&[
            "as_str", "contains", "entry", "graph", "insert", "loc", "map", "or_default", "push",
            "strong_edges", "symbol", "symbols", "to_owned", "unwrap_or_else",
        ]);
        let r = query(&index, &[new], "draft.rs", DEFAULT_THRESHOLD);
        assert_eq!(r.by_shape.len(), 1, "{r:?}");
        assert_eq!(r.by_shape[0].signal, "calls", "{r:?}");
        assert_eq!(r.by_shape[0].already_in, "orient.rs:700");
        assert!(r.by_shape[0].overlap >= DEFAULT_THRESHOLD, "{r:?}");
    }

    #[test]
    fn a_tiny_old_set_is_not_a_match() {
        // 3 shared names out of 3 old ones is overlap 1.0, but below the
        // evidence floor: a short helper must not shadow the real twin.
        let mut old = entry("helper_corto", "a.rs", 9, "function", None);
        old.refs = refs(&["entry", "or_default", "symbol"]);
        let index = vec![("a.rs".to_owned(), vec![old])];
        let mut new = entry("llamadores", "b.rs", 1, "function", Some(SKEL_FAR));
        new.refs = refs(&[
            "as_str", "contains", "entry", "graph", "insert", "loc", "map", "or_default", "symbol",
            "to_owned",
        ]);
        let r = query(&index, &[new], "b.rs", DEFAULT_THRESHOLD);
        assert!(r.by_shape.is_empty(), "{r:?}");
    }

    #[test]
    fn one_shared_ref_is_not_evidence() {
        let mut old = entry("viejo", "a.rs", 3, "function", Some(SKEL));
        old.refs = refs(&["clone", "len", "push"]);
        let index = vec![("a.rs".to_owned(), vec![old])];
        let mut new = entry("nuevo", "b.rs", 1, "function", Some(SKEL_FAR));
        new.refs = refs(&["clone", "otra_cosa", "y_otra"]);
        let r = query(&index, &[new], "b.rs", DEFAULT_THRESHOLD);
        assert!(r.by_shape.is_empty(), "{r:?}");
    }
}
