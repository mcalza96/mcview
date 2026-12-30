//! The "does this already exist?" query — the query half of
//! `graph/index.py`, over exported entries (the index BUILD — walking
//! files in `os.walk` order — lives in `mcview-index`, which owns the
//! project walk; this crate only answers the query).
//!
//! An index entry is one function/class of one indexed file with its
//! skeleton already filtered by the minimum statements of a function
//! (`[duplicates] min_statements`, never under
//! `duplicates::MIN_STATEMENTS_FN`), applied by whoever builds the entries
//! from the facts. `query` answers by name (first 3
//! per name) and by shape (exact fingerprint, else the best bottom-k
//! MinHash estimate at or over the threshold), never comparing a file
//! against itself (`file == rel` skipped, string equality, as Python).
//! A function under that minimum has no shape to estimate: it matches only a
//! function with the same whole skeleton and the same names, and
//! `too_small` lists the ones left without that match.
//! Index order is the caller's walk order and decides ties, exactly as
//! the insertion order of Python's dict decides them there.

use crate::atlas::py_round;
use crate::duplicates::{blake2b, statements};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// `SIGNATURE_K` in `graph/index.py`: hashes kept per sketch.
pub const SIGNATURE_K: usize = 48;
/// `query`'s shape threshold. Fixed on purpose: a pre-write warning that
/// fires too often is ignored, and `[duplicates] jaccard_threshold` tunes
/// the census (`--duplicates`), not this query.
pub const DEFAULT_THRESHOLD: f64 = 0.75;

/// One indexed (or querying) function/class: `_analyze_source`'s dict —
/// `skeleton` present only for functions over the minimum statements.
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
    /// 8-byte BLAKE2b of `skeleton` as hex, precomputed (T-OPT-07). The
    /// query used to recompute it for every symbol of the repo on every
    /// call; the exists memo stores it next to the entries, with the same
    /// invalidation as the facts cache. `None` means «not prepared» and
    /// the query derives it on the spot, exactly as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    /// Bottom-k MinHash sketch of `skeleton`, precomputed (T-OPT-07),
    /// stored and read like [`fingerprint`](Self::fingerprint).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<Vec<u64>>,
    /// The project keeps this file out of duplicates (`[duplicates]
    /// exclude`): never a match, but its refs still count for how rare a
    /// name is. Set per query, never stored.
    #[serde(skip)]
    pub excluded: bool,
}

impl IndexEntry {
    /// `"file:line"` — the `already_in` of every match.
    pub fn loc(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }

    /// Fill [`fingerprint`](Self::fingerprint) and
    /// [`signature`](Self::signature) from the skeleton, once. Idempotent:
    /// an entry that already carries them is left untouched.
    pub fn prepare(&mut self) {
        let Some(skel) = self.skeleton.as_deref().filter(|s| !s.is_empty()) else {
            self.fingerprint = None;
            self.signature = None;
            return;
        };
        if self.fingerprint.is_none() {
            self.fingerprint = Some(crate::duplicates::blake2b_hex(skel.as_bytes(), 8));
        }
        if self.signature.is_none() {
            self.signature = Some(signature_of(skel, SIGNATURE_K));
        }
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
    /// `jaccard`: the share of the smaller ref set that is shared. The
    /// idf-weighted cosine decides the match and the order (T-RUST-19DH
    /// retorno); this field keeps the old, readable number.
    #[serde(default)]
    pub overlap: f64,
}

/// `query`'s result dict, key for key.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExistsResult {
    pub new: usize,
    pub by_name: Vec<NameMatch>,
    pub by_shape: Vec<ShapeMatch>,
    /// Functions of the candidate under the minimum statements: compared by
    /// name and references, never by shape. Without them «nothing similar»
    /// would read as «checked and not found».
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub too_small: Vec<String>,
    /// Functions of the candidate laid out like an existing one that works
    /// on other names: not offered as a match, counted so the answer does
    /// not read as «no function looks like this».
    #[serde(default, skip_serializing_if = "is_zero")]
    pub other_names: usize,
    /// T-RUST-19GR punto C: total number of existing definitions per
    /// matched name. `by_name` keeps its first 3 places per name, as
    /// always, and the JSON does not change (this field is never
    /// serialized); the CLI text groups by this total instead of
    /// pretending the cap is the count.
    #[serde(skip)]
    pub name_totals: BTreeMap<String, usize>,
}

pub(crate) fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// `_h`: the 8-byte BLAKE2b of a gram as a big-endian integer.
fn hash8(data: &[u8]) -> u64 {
    blake2b(data, 8)
        .iter()
        .fold(0u64, |acc, b| (acc << 8) | u64::from(*b))
}

/// `signature_of`: the `k` smallest gram fingerprints of a skeleton.
/// One pass with a bounded ordered set (T-OPT-07): the old form built every
/// gram string, hashed them all and sorted the lot; keeping only the `k`
/// smallest hashes gives the same bottom-k sketch with `O(n log k)`.
pub fn signature_of(skeleton: &str, k: usize) -> Vec<u64> {
    let mut hs: BTreeSet<u64> = BTreeSet::new();
    crate::duplicates::for_each_ngram(skeleton, |g| {
        hs.insert(hash8(g.as_bytes()));
        if hs.len() > k {
            hs.pop_last();
        }
    });
    hs.into_iter().collect()
}

/// `jaccard` over two bottom-k sketches (the truncated-union estimate).
/// Both sketches are sorted and unique by construction, so a linear merge
/// over the slices computes the same union prefix and the same common
/// count as the old pair of `BTreeSet`s, with no allocation (T-OPT-07).
/// Any other input (unsorted or with repeats) keeps the exact old
/// semantics through [`jaccard_sets`].
pub fn jaccard(a: &[u64], b: &[u64]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let sorted_unique = |v: &[u64]| v.windows(2).all(|w| w[0] < w[1]);
    if !sorted_unique(a) || !sorted_unique(b) {
        return jaccard_sets(a, b);
    }
    let m = a.len().min(b.len());
    let (mut i, mut j, mut taken, mut common) = (0usize, 0usize, 0usize, 0usize);
    while taken < m {
        match (a.get(i), b.get(j)) {
            (Some(&x), Some(&y)) if x < y => {
                i += 1;
                taken += 1;
            }
            (Some(&x), Some(&y)) if y < x => {
                j += 1;
                taken += 1;
            }
            (Some(_), Some(_)) => {
                i += 1;
                j += 1;
                taken += 1;
                common += 1;
            }
            (Some(_), None) => {
                i += 1;
                taken += 1;
            }
            (None, Some(_)) => {
                j += 1;
                taken += 1;
            }
            (None, None) => break,
        }
    }
    common as f64 / taken as f64
}

/// Like [`jaccard`] but gives up as soon as even a perfect remainder
/// cannot reach `floor` (T-OPT-07, the «maximum possible» discard):
/// `None` then, `Some(exact value)` otherwise. `floor` is the threshold
/// and the best score so far, so a skipped pair could neither be reported
/// nor become the best one, ties included.
pub fn jaccard_at_least(a: &[u64], b: &[u64], floor: f64) -> Option<f64> {
    if a.is_empty() || b.is_empty() {
        return (0.0 >= floor).then_some(0.0);
    }
    let sorted_unique = |v: &[u64]| v.windows(2).all(|w| w[0] < w[1]);
    if !sorted_unique(a) || !sorted_unique(b) {
        let j = jaccard_sets(a, b);
        return (j >= floor).then_some(j);
    }
    let m = a.len().min(b.len());
    // Cheap bound before merging: the prefix ends at or below the smaller
    // sketch's last element, so a common element can only be one of the
    // other sketch's elements under it. A size-only bound cannot be tighter
    // (a subset sketch estimates 1.0 whatever the sizes), but this one is
    // exact-safe and discards sketches that live in different ranges.
    let (small, big) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let cap = big.partition_point(|&x| x <= small[m - 1]);
    if (cap as f64 / m as f64) < floor {
        return None;
    }
    let (mut i, mut j, mut taken, mut common) = (0usize, 0usize, 0usize, 0usize);
    while taken < m {
        // Upper bound of the final score if every remaining slot were common.
        if ((common + (m - taken)) as f64 / m as f64) < floor {
            return None;
        }
        match (a.get(i), b.get(j)) {
            (Some(&x), Some(&y)) if x < y => {
                i += 1;
                taken += 1;
            }
            (Some(&x), Some(&y)) if y < x => {
                j += 1;
                taken += 1;
            }
            (Some(_), Some(_)) => {
                i += 1;
                j += 1;
                taken += 1;
                common += 1;
            }
            (Some(_), None) => {
                i += 1;
                taken += 1;
            }
            (None, Some(_)) => {
                j += 1;
                taken += 1;
            }
            (None, None) => break,
        }
    }
    let value = common as f64 / taken as f64;
    (value >= floor).then_some(value)
}

/// The old set-based estimate, kept for inputs that are not sorted
/// unique slices (as Python: `sorted(set(a) | set(b))[:min(len(a), len(b))]`).
fn jaccard_sets(a: &[u64], b: &[u64]) -> f64 {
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

/// Inverse document frequency of a referenced name, smoothed so a tiny
/// corpus still has weights: `ln((N + 1) / (df + 0.5))`, with `N` the
/// indexed symbols and `df` how many of them reference the name. It is
/// the reference formula `ln(N / (1 + df))` with the same asymptotics
/// (a name every symbol uses weighs ~0, a name one symbol uses weighs
/// ~ln N) but no zero or negative weight when `df >= N` and a defined
/// value when the corpus is a single symbol.
fn idf(n: usize, df: usize) -> f64 {
    (((n + 1) as f64) / (df as f64 + 0.5)).ln()
}

/// Cosine over two ref sets with each shared name weighted by [`idf`]:
/// `Σ w² / (‖a‖·‖b‖)` for the names both sets contain. Sharing five
/// generic names (`map`, `clone`, `to_owned`) adds little; sharing one
/// distinctive field (`strong_edges`) adds a lot. The norms come from the
/// caller so each set is weighed once. Returns `(cosine, shared, heaviest
/// shared weight)`.
fn weighted_cosine(
    a: &[String],
    b: &[String],
    a_norm: f64,
    b_norm: f64,
    b_w: &[f64],
) -> (f64, usize, f64) {
    if a_norm == 0.0 || b_norm == 0.0 {
        return (0.0, 0, 0.0);
    }
    let (mut i, mut j, mut dot, mut shared, mut top) = (0usize, 0usize, 0.0f64, 0usize, 0.0f64);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                let w = b_w[j];
                dot += w * w;
                top = top.max(w);
                shared += 1;
                i += 1;
                j += 1;
            }
        }
    }
    (dot / (a_norm * b_norm), shared, top)
}

/// Minimum shared names before a weighted match counts as evidence: a
/// couple of names in two tiny sets would otherwise score high. The
/// weight, not the count, is what separates a copy from a coincidence.
pub const MIN_SHARED_REFS: usize = 8;

/// Minimum weighted precision of a refs match: the share of the
/// candidate's ref mass (idf²) that the old symbol contains. A rewrite
/// that drops refs still counts; a draft that merely borrows a few names
/// does not.
pub const MIN_REF_PRECISION: f64 = 0.85;

/// Minimum lead in weighted cosine over the next old symbol: the winner
/// must be clearly closer than the runner-up. Precision says the old symbol
/// contains the draft; the cosine lead says it is *the* one, not a tie.
pub const MIN_LEAD_COS: f64 = 0.15;

/// A match must share at least one name this distinctive: a weight of
/// half the maximum idf (roughly, a name used by at most the square root
/// of the indexed symbols). Rarity-weighted precision alone still lets a
/// set made only of generic names score 1.0 against its own kind.
pub const ANCHOR_DIVISOR: f64 = 2.0;

/// How many refs matches one candidate reports: enough to show the family
/// around a rewrite, few enough to stay a warning.
pub const REFS_TOP: usize = 5;

/// How alike two tied entries must be, on both signals, to count as
/// versions of one same function: the skeleton sketches and the ref sets
/// each at or over this. A copy that gained a line or swapped a call keeps
/// both high; two different functions with a shared vocabulary do not.
pub const MIN_COPY_SIMILARITY: f64 = 0.9;

/// How many statements one copy may have more than the other: a copy that
/// gained a line. Counted, not divided: the same inserted statement is one
/// unit in a short function and in a long one, while a proportion shrinks
/// with the function's size.
pub const MAX_COPY_ADDED_STATEMENTS: usize = 1;

/// How many referenced names each side may change: a swapped call changes
/// one on each side, an added call one on one side. Two different
/// functions keep names of their own on both sides.
pub const MAX_COPY_REFS_CHANGED: usize = 2;

/// One refs match that passed the evidence rule, kept with its scores so
/// the family can be ranked before it becomes a [`ShapeMatch`].
struct RefHit {
    idx: usize,
    cos: f64,
    prec: f64,
    shape: f64,
    shared: usize,
}

/// Share of all the names two bodies use that both use, for the same layout
/// to mean the same function. A skeleton erases every name, so a run of
/// guard clauses or a table of fields looks like any other; what the body
/// calls tells them apart. Set on 94 pairs read by hand in 37 projects of
/// the four languages: copies share two thirds, lookalikes a quarter.
pub(crate) const MIN_NAME_OVERLAP: f64 = 0.4;

/// Whether two bodies with the same layout also work on the same names.
/// Both lists sorted and without repeats. Two bodies that use no name at
/// all have nothing against the match.
pub(crate) fn names_agree(a: &[String], b: &[String]) -> bool {
    (a.is_empty() && b.is_empty()) || refs_jaccard(a, b) >= MIN_NAME_OVERLAP
}

/// Jaccard of two sorted ref sets: names both keep over names either uses.
pub(crate) fn refs_jaccard(a: &[String], b: &[String]) -> f64 {
    let (mut i, mut j, mut shared) = (0usize, 0usize, 0usize);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                shared += 1;
                i += 1;
                j += 1;
            }
        }
    }
    let union = a.len() + b.len() - shared;
    if union == 0 {
        1.0
    } else {
        shared as f64 / union as f64
    }
}

/// What one sorted set has that the other does not, both ways, in one
/// merge: `(only in a, only in b)`. The absolute size of an edit, where a
/// Jaccard gives only its share of the union.
fn set_change<T: Ord>(a: &[T], b: &[T]) -> (usize, usize) {
    let (mut i, mut j, mut only_a, mut only_b) = (0usize, 0usize, 0usize, 0usize);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => {
                only_a += 1;
                i += 1;
            }
            std::cmp::Ordering::Greater => {
                only_b += 1;
                j += 1;
            }
            std::cmp::Ordering::Equal => {
                i += 1;
                j += 1;
            }
        }
    }
    (only_a + a.len() - i, only_b + b.len() - j)
}

/// Whether one statement list is the other in order plus at most
/// [`MAX_COPY_ADDED_STATEMENTS`]: the longer keeps every statement of the
/// shorter. A function that swaps statements instead of adding one is a
/// different function that shares a style.
fn statements_contained(a: &str, b: &str) -> bool {
    let (sa, sb) = (statements(a), statements(b));
    let (short, long) = if sa.len() <= sb.len() {
        (&sa, &sb)
    } else {
        (&sb, &sa)
    };
    if long.len() - short.len() > MAX_COPY_ADDED_STATEMENTS {
        return false;
    }
    // Longest common subsequence of the two statement lists; the shorter is
    // contained when it equals the shorter's length.
    let mut lcs = vec![0usize; short.len() + 1];
    for x in long {
        let mut prev = 0;
        for (j, y) in short.iter().enumerate() {
            let cur = lcs[j + 1];
            lcs[j + 1] = if x == y {
                prev + 1
            } else {
                lcs[j + 1].max(lcs[j])
            };
            prev = cur;
        }
    }
    lcs[short.len()] == short.len()
}

/// Whether two indexed symbols are versions of one same function. Two ways:
/// either both signals are alike at or over [`MIN_COPY_SIMILARITY`], as
/// before, or it is a small edit: one statement list keeps the other in
/// order with at most [`MAX_COPY_ADDED_STATEMENTS`] statement more and the
/// refs unchanged, or the statements are identical and the ref sets differ
/// by at most [`MAX_COPY_REFS_CHANGED`] names on each side. The second way
/// counts the edit instead of dividing it by the function's size. Without a
/// skeleton on both sides there is no shape evidence, and only the old
/// exact equality answers.
fn same_original(
    a: &IndexEntry,
    a_sig: Option<&[u64]>,
    b: &IndexEntry,
    b_sig: Option<&[u64]>,
) -> bool {
    let (Some(x), Some(y)) = (a_sig, b_sig) else {
        return a.refs == b.refs && a.skeleton == b.skeleton;
    };
    let shape = if a.skeleton == b.skeleton {
        1.0
    } else {
        jaccard(x, y)
    };
    let refs_j = refs_jaccard(&a.refs, &b.refs);
    if shape >= MIN_COPY_SIMILARITY && refs_j >= MIN_COPY_SIMILARITY {
        return true;
    }
    let (refs_a, refs_b) = set_change(&a.refs, &b.refs);
    let refs_tight = refs_a <= MAX_COPY_REFS_CHANGED && refs_b <= MAX_COPY_REFS_CHANGED;
    match (a.skeleton.as_deref(), b.skeleton.as_deref()) {
        // Same statements: a swapped call is the whole edit.
        (Some(_), Some(_)) if a.skeleton == b.skeleton => refs_tight,
        // One statement added: a copy of the same body, so the names it
        // calls are exactly the same.
        (Some(sa), Some(sb)) => refs_a == 0 && refs_b == 0 && statements_contained(sa, sb),
        _ => false,
    }
}

/// `index.py:query`: does what is about to be written already exist?
/// `index` is `(file, entries)` pairs in walk order; `new` is the
/// candidate's entries; `rel` is excluded by string equality.
///
/// Two signals: the skeleton's shape (exact fingerprint first, else the
/// best bottom-k estimate at or over `threshold`) and, since T-RUST-19DH,
/// the calls/fields/types the body references. A rewrite can keep every
/// call and field while changing `filter`/`map` into `for`, so a refs match
/// is reported when one old symbol contains at least [`MIN_REF_PRECISION`]
/// of the candidate's weighted refs, with at least [`MIN_SHARED_REFS`]
/// shared names, one of them distinctive ([`ANCHOR_DIVISOR`]), and a
/// [`MIN_LEAD_COS`] lead over the next old symbol. Each shared name weighs
/// by its rarity in the indexed corpus, so a handful of generic names does
/// not match. `signal` says which signal found it.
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
    // order, with fingerprint and signature read from the entry when the
    // index prepared them (T-OPT-07) and derived here otherwise.
    struct Old<'a> {
        entry: &'a IndexEntry,
        signature: Option<Cow<'a, [u64]>>,
    }
    let mut olds: Vec<Old> = Vec::new();
    let mut by_name: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut by_fingerprint: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut by_small: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut n_corpus = 0usize;
    let mut df: HashMap<&str, usize> = HashMap::new();
    for (file, entries) in index {
        if file == rel {
            continue;
        }
        for e in entries {
            n_corpus += 1;
            for r in &e.refs {
                *df.entry(r.as_str()).or_default() += 1;
            }
            if e.excluded {
                continue;
            }
            let idx = olds.len();
            by_name.entry(e.name.clone()).or_default().push(idx);
            let signature = match &e.skeleton {
                Some(skel) if !skel.is_empty() => {
                    let h = match &e.fingerprint {
                        Some(h) => h.clone(),
                        None => crate::duplicates::blake2b_hex(skel.as_bytes(), 8),
                    };
                    by_fingerprint.entry(h).or_default().push(idx);
                    Some(match &e.signature {
                        Some(sig) => Cow::Borrowed(sig.as_slice()),
                        None => Cow::Owned(signature_of(skel, SIGNATURE_K)),
                    })
                }
                _ => {
                    // No skeleton but a fingerprint: under the floor.
                    if let Some(h) = &e.fingerprint {
                        by_small.entry(h.as_str()).or_default().push(idx);
                    }
                    None
                }
            };
            olds.push(Old {
                entry: e,
                signature,
            });
        }
    }

    // Rarity weights over the indexed refs (T-RUST-19DH retorno): a name
    // half the repo uses says little, `strong_edges` says a lot. `df`
    // counts entries, not occurrences, and the norms are per entry so the
    // cosine of each pair is one pass over the shared names.
    let weights: HashMap<&str, f64> =
        df.iter().map(|(&name, &n)| (name, idf(n_corpus, n))).collect();
    // Inverted index over the old refs: the candidate generation below.
    let mut by_ref: HashMap<&str, Vec<usize>> = HashMap::new();
    for (idx, old) in olds.iter().enumerate() {
        for r in &old.entry.refs {
            by_ref.entry(r.as_str()).or_default().push(idx);
        }
    }
    // A name the index never uses cannot be shared, so it carries no
    // similarity evidence and adds nothing to a norm: the vocabulary is
    // the index. Counting it at the maximum idf would punish every draft
    // that introduces a new name, which is most of them.
    let weigh = |refs: &[String]| -> Vec<f64> {
        refs.iter()
            .map(|r| weights.get(r.as_str()).copied().unwrap_or(0.0))
            .collect()
    };
    let norm_of = |ws: &[f64]| -> f64 { ws.iter().map(|w| w * w).sum::<f64>().sqrt() };
    let old_w: Vec<Vec<f64>> = olds.iter().map(|o| weigh(&o.entry.refs)).collect();
    let old_norms: Vec<f64> = old_w.iter().map(|ws| norm_of(ws)).collect();
    // The heaviest weight a name can have in this corpus: df = 1.
    let max_w = idf(n_corpus, 1);

    let mut other_names = 0usize;
    let mut too_small: Vec<String> = Vec::new();
    let mut name_match: Vec<NameMatch> = Vec::new();
    let mut name_totals: BTreeMap<String, usize> = BTreeMap::new();
    let mut shape_match: Vec<ShapeMatch> = Vec::new();
    // Scratch for the inverted-index pass, reused across the candidate's
    // symbols: a counter per old entry and the entries it touched.
    let mut count: Vec<u32> = vec![0; olds.len()];
    let mut touched: Vec<usize> = Vec::new();
    for s in new {
        if let Some(idxs) = by_name.get(&s.name) {
            name_totals.insert(s.name.clone(), idxs.len());
            // The index follows the directory's order on disk, which changes
            // from one copy to another: the three places shown must not.
            let mut places = idxs.clone();
            places.sort_by_key(|&i| (olds[i].entry.file.as_str(), olds[i].entry.line));
            for &idx in places.iter().take(3) {
                name_match.push(NameMatch {
                    name: s.name.clone(),
                    kind: s.kind.clone(),
                    already_in: olds[idx].entry.loc(),
                });
            }
        }
        let skel = s.skeleton.as_deref().filter(|k| !k.is_empty());
        if skel.is_none() && s.kind == "function" {
            let twin = s
                .fingerprint
                .as_deref()
                .and_then(|h| by_small.get(h))
                .and_then(|idxs| idxs.iter().find(|&&i| olds[i].entry.refs == s.refs));
            if let Some(&idx) = twin {
                shape_match.push(ShapeMatch {
                    name: s.name.clone(),
                    jaccard: 1.0,
                    kind: "identical".to_owned(),
                    already_in: olds[idx].entry.loc(),
                    signal: "both".to_owned(),
                    overlap: 1.0,
                });
                continue;
            }
            too_small.push(s.name.clone());
        }
        // Laid out like an existing function, but over other names.
        let mut lookalike = false;
        if let Some(skel) = skel {
            let h = match &s.fingerprint {
                Some(h) => h.clone(),
                None => crate::duplicates::blake2b_hex(skel.as_bytes(), 8),
            };
            if let Some(exact) = by_fingerprint.get(&h) {
                // Common shapes have many exact twins: name the one that also
                // uses the same names, the first in index order on a tie.
                let mut best = (exact[0], -1.0);
                for &i in exact {
                    let j = refs_jaccard(&olds[i].entry.refs, &s.refs);
                    if j > best.1 {
                        best = (i, j);
                    }
                }
                if names_agree(&olds[best.0].entry.refs, &s.refs) {
                    shape_match.push(ShapeMatch {
                        name: s.name.clone(),
                        jaccard: 1.0,
                        kind: "identical".to_owned(),
                        already_in: olds[best.0].entry.loc(),
                        signal: "shape".to_owned(),
                        overlap: 0.0,
                    });
                    continue;
                }
                lookalike = true;
            }
        }
        let sig_new: Option<Cow<[u64]>> = skel.map(|k| match &s.signature {
            Some(sig) => Cow::Borrowed(sig.as_slice()),
            None => Cow::Owned(signature_of(k, SIGNATURE_K)),
        });
        let mut best_shape = 0.0f64;
        let mut shape_idx: Option<usize> = None;
        // Every refs match that passed the evidence rule, kept with its
        // scores: the signal answers «check these», and the family is
        // ranked by cosine after requiring a clear lead. `overlap` stays
        // the unweighted share of the smaller set for the output.
        let mut ref_hits: Vec<RefHit> = Vec::new();
        let new_w = weigh(&s.refs);
        let new_norm = norm_of(&new_w);
        for (idx, old) in olds.iter().enumerate() {
            let (Some(a), Some(b)) = (sig_new.as_deref(), old.signature.as_deref()) else {
                continue;
            };
            // The pair can only matter if it reaches the threshold or beats
            // the best so far; stop the merge as soon as that is impossible.
            let floor = threshold.max(best_shape);
            if let Some(shape) = jaccard_at_least(a, b, floor) {
                if shape > best_shape {
                    if names_agree(&old.entry.refs, &s.refs) {
                        best_shape = shape;
                        shape_idx = Some(idx);
                    } else if shape >= threshold {
                        lookalike = true;
                    }
                }
            }
        }
        // Refs candidates come from the inverted index, not from every old
        // symbol: only entries sharing a name are counted, and only those
        // reaching the evidence floor pay for the weighted pass.
        for name in &s.refs {
            if let Some(idxs) = by_ref.get(name.as_str()) {
                for &idx in idxs {
                    if count[idx] == 0 {
                        touched.push(idx);
                    }
                    count[idx] += 1;
                }
            }
        }
        while let Some(idx) = touched.pop() {
            let shared = count[idx] as usize;
            count[idx] = 0;
            if shared < MIN_SHARED_REFS {
                continue;
            }
            let (cos, shared, top) =
                weighted_cosine(&s.refs, &olds[idx].entry.refs, new_norm, old_norms[idx], &old_w[idx]);
            let prec = if new_norm == 0.0 {
                0.0
            } else {
                cos * old_norms[idx] / new_norm
            };
            if prec >= MIN_REF_PRECISION && top * ANCHOR_DIVISOR >= max_w {
                let shape = match (sig_new.as_deref(), olds[idx].signature.as_deref()) {
                    (Some(a), Some(b)) => jaccard(a, b),
                    _ => 0.0,
                };
                ref_hits.push(RefHit {
                    idx,
                    cos,
                    prec,
                    shape,
                    shared,
                });
            }
        }
        let overlap_of = |shared: usize, old: usize| -> f64 {
            let min = s.refs.len().min(old);
            if min == 0 {
                0.0
            } else {
                shared as f64 / min as f64
            }
        };
        // Strongest cosine first: it is the measure the lead is checked on,
        // and the entry the user should look at first. Precision and shape
        // break ties.
        ref_hits.sort_by(|a, b| {
            b.cos
                .partial_cmp(&a.cos)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.prec.partial_cmp(&a.prec).unwrap_or(std::cmp::Ordering::Equal))
                .then_with(|| b.shape.partial_cmp(&a.shape).unwrap_or(std::cmp::Ordering::Equal))
                .then_with(|| a.idx.cmp(&b.idx))
        });
        // No clear winner: a list of tied lookalikes does not answer «this
        // already exists», it only buries the real one. The exception is a
        // tie between versions of the same original (a copy that gained a
        // line or swapped a call): there the tie *is* the answer, and every
        // copy is worth naming.
        if ref_hits.len() > 1 && ref_hits[0].cos < ref_hits[1].cos + MIN_LEAD_COS {
            let first_idx = ref_hits[0].idx;
            let second_idx = ref_hits[1].idx;
            if !same_original(
                &olds[first_idx].entry,
                olds[first_idx].signature.as_deref(),
                &olds[second_idx].entry,
                olds[second_idx].signature.as_deref(),
            ) {
                ref_hits.clear();
            } else {
                // Only the tied entries that are versions of the first:
                // the rest tie on shared vocabulary, not on being the
                // same function, and naming them buries the copies.
                ref_hits.retain(|h| {
                    h.idx == first_idx
                        || same_original(
                            &olds[first_idx].entry,
                            olds[first_idx].signature.as_deref(),
                            &olds[h.idx].entry,
                            olds[h.idx].signature.as_deref(),
                        )
                });
            }
        }
        ref_hits.truncate(REFS_TOP);
        if lookalike && best_shape < threshold && ref_hits.is_empty() {
            other_names += 1;
        }
        if best_shape >= threshold {
            if let Some(idx) = shape_idx {
                let both = ref_hits
                    .iter()
                    .find(|h| h.idx == idx)
                    .map(|h| overlap_of(h.shared, olds[idx].entry.refs.len()));
                shape_match.push(ShapeMatch {
                    name: s.name.clone(),
                    jaccard: py_round(best_shape, 2),
                    kind: "similar".to_owned(),
                    already_in: olds[idx].entry.loc(),
                    signal: if both.is_some() { "both" } else { "shape" }.to_owned(),
                    overlap: both.map(|o| py_round(o, 2)).unwrap_or(0.0),
                });
                ref_hits.retain(|h| h.idx != idx);
            }
        }
        for h in ref_hits {
            let idx = h.idx;
            let j = match (sig_new.as_deref(), olds[idx].signature.as_deref()) {
                (Some(a), Some(b)) => jaccard(a, b),
                _ => 0.0,
            };
            shape_match.push(ShapeMatch {
                name: s.name.clone(),
                jaccard: py_round(j, 2),
                kind: "similar".to_owned(),
                already_in: olds[idx].entry.loc(),
                signal: "calls".to_owned(),
                overlap: py_round(overlap_of(h.shared, olds[idx].entry.refs.len()), 2),
            });
        }
    }
    ExistsResult {
        new: new.len(),
        too_small,
        other_names,
        by_name: name_match,
        by_shape: shape_match,
        name_totals,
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
            fingerprint: None,
            signature: None,
            excluded: false,
        }
    }

    /// The same index with every entry prepared, as the exists memo serves
    /// it: the query must answer exactly the same as with raw entries.
    fn prepared(index: &[(String, Vec<IndexEntry>)]) -> Vec<(String, Vec<IndexEntry>)> {
        index
            .iter()
            .map(|(f, es)| {
                let mut es = es.clone();
                es.iter_mut().for_each(IndexEntry::prepare);
                (f.clone(), es)
            })
            .collect()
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
    fn name_places_do_not_depend_on_the_index_order() {
        let file = |f: &str, lines: &[u32]| {
            let es = lines
                .iter()
                .map(|&l| entry("dup", f, l, "function", None))
                .collect::<Vec<_>>();
            (f.to_owned(), es)
        };
        let mut index = vec![
            file("d.py", &[1]),
            file("b.py", &[20, 9]),
            file("a.py", &[5]),
            file("c.py", &[2]),
        ];
        let new = vec![entry("dup", "x.py", 1, "function", None)];
        let places = |ix: &[(String, Vec<IndexEntry>)]| {
            query(ix, &new, "x.py", DEFAULT_THRESHOLD)
                .by_name
                .iter()
                .map(|m| m.already_in.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(places(&index), ["a.py:5", "b.py:9", "b.py:20"]);
        index.reverse();
        assert_eq!(places(&index), ["a.py:5", "b.py:9", "b.py:20"]);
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

    /// An entry with refs and no skeleton: only the refs signal can see it.
    fn ref_entry(name: &str, file: &str, line: u32, names: &[&str]) -> IndexEntry {
        let mut e = entry(name, file, line, "function", None);
        e.refs = refs(names);
        e
    }

    /// The corpus both rarity tests share: twenty symbols all using the
    /// same generic vocabulary, plus the original at `orient.rs:700`.
    fn rare_corpus() -> Vec<(String, Vec<IndexEntry>)> {
        let common = ["clone", "collect", "iter", "len", "map", "push", "to_owned", "unwrap"];
        let mut index = Vec::new();
        for i in 0..20 {
            let mut names = common.to_vec();
            names.push(["alpha", "beta", "gamma", "delta", "epsilon"][i % 5]);
            index.push((format!("f{i}.rs"), vec![ref_entry(&format!("f{i}"), &format!("f{i}.rs"), 1, &names)]));
        }
        let mut original = common.to_vec();
        original.extend(["call_order", "strong_edges", "symbols"]);
        index.push(("orient.rs".to_owned(), vec![ref_entry("llamadores", "orient.rs", 700, &original)]));
        index
    }

    #[test]
    fn common_names_alone_do_not_warn() {
        let index = rare_corpus();
        // Shares only the generic vocabulary; its distinctive names are
        // nowhere in the corpus.
        let mut new = ref_entry("borrador", "draft.rs", 1, &[
            "clone", "collect", "iter", "len", "map", "push", "to_owned", "unwrap", "drain",
            "peek", "zip",
        ]);
        new.skeleton = Some(SKEL_FAR.to_owned());
        let r = query(&index, &[new], "draft.rs", DEFAULT_THRESHOLD);
        assert!(r.by_shape.is_empty(), "{r:?}");
    }

    #[test]
    fn rare_field_names_match_and_the_original_goes_first() {
        let index = rare_corpus();
        // Same generic vocabulary plus the original's distinctive fields.
        let mut new = ref_entry("reescritura", "draft.rs", 1, &[
            "call_order", "clone", "collect", "iter", "len", "map", "push", "strong_edges",
            "symbols", "to_owned", "unwrap",
        ]);
        new.skeleton = Some(SKEL_FAR.to_owned());
        let r = query(&index, &[new], "draft.rs", DEFAULT_THRESHOLD);
        assert!(!r.by_shape.is_empty(), "{r:?}");
        assert_eq!(r.by_shape[0].already_in, "orient.rs:700", "{r:?}");
        assert_eq!(r.by_shape[0].signal, "calls", "{r:?}");
    }

    /// `[duplicates] exclude` hides matches, it does not change how rare a
    /// name is: the other pairs keep their score.
    #[test]
    fn an_excluded_file_is_not_offered_but_still_weighs() {
        let names = [
            "call_order", "clone", "collect", "iter", "len", "map", "push", "strong_edges",
            "symbols", "to_owned", "unwrap",
        ];
        let mut index = rare_corpus();
        index.push(("tests/x.rs".to_owned(), vec![ref_entry("x", "tests/x.rs", 12, &names)]));
        let new = ref_entry("reescritura", "draft.rs", 1, &names);
        let all = query(&index, &[new.clone()], "draft.rs", DEFAULT_THRESHOLD);
        assert_eq!(all.by_shape.len(), 2, "{all:?}");
        index.last_mut().expect("x.rs").1[0].excluded = true;
        let r = query(&index, &[new], "draft.rs", DEFAULT_THRESHOLD);
        assert_eq!(r.by_shape.len(), 1, "{r:?}");
        assert_eq!(r.by_shape[0].already_in, "orient.rs:700");
        assert_eq!(r.by_shape[0].overlap, all.by_shape[0].overlap);
    }

    #[test]
    fn two_copies_of_the_original_both_warn() {
        // The same original twice: a copy elsewhere in the repo. Both tie
        // at the top, and a tie between copies is the answer, not noise.
        let mut index = rare_corpus();
        index.push((
            "zz_copia.rs".to_owned(),
            vec![ref_entry("quien_llama_de_afuera", "zz_copia.rs", 12, &[
                "call_order", "clone", "collect", "iter", "len", "map", "push", "strong_edges",
                "symbols", "to_owned", "unwrap",
            ])],
        ));
        let mut new = ref_entry("reescritura", "draft.rs", 1, &[
            "call_order", "clone", "collect", "iter", "len", "map", "push", "strong_edges",
            "symbols", "to_owned", "unwrap",
        ]);
        new.skeleton = Some(SKEL_FAR.to_owned());
        let r = query(&index, &[new], "draft.rs", DEFAULT_THRESHOLD);
        let locs: Vec<&str> = r.by_shape.iter().map(|m| m.already_in.as_str()).collect();
        assert_eq!(locs, ["orient.rs:700", "zz_copia.rs:12"], "{r:?}");
        assert!(r.by_shape.iter().all(|m| m.signal == "calls"), "{r:?}");
    }

    /// A long skeleton of `n` statements, one more at the end when
    /// `extra`: two versions of a function differ by an edit, not by shape.
    fn skel(n: usize, extra: bool) -> String {
        const KINDS: [&str; 5] = [
            "Let()",
            "If()",
            "For()",
            "Expr(value=Call(func=Name()))",
            "Return(value=Name())",
        ];
        let mut parts: Vec<&str> = (0..n).map(|i| KINDS[i % KINDS.len()]).collect();
        if extra {
            parts.push("Expr(value=MacroInvocation())");
        }
        parts.join("|")
    }

    const REWRITE_REFS: [&str; 20] = [
        "as_str", "call_order", "collect", "contains", "entry", "find", "firm_incoming", "graph",
        "insert", "loc", "map", "module_refs", "or_default", "origin_file", "production",
        "strong_edges", "symbol", "symbols", "to_owned", "targets",
    ];

    /// The original at `orient.rs:700` with a skeleton, plus one copy with
    /// `copia_skel`/`copia_refs`: the corpus where two entries tie at the top.
    fn copy_index(copia_refs: &[&str]) -> Vec<(String, Vec<IndexEntry>)> {
        let mut index = rare_corpus();
        let original = &mut index.last_mut().unwrap().1[0];
        original.skeleton = Some(skel(20, false));
        original.refs = refs(&REWRITE_REFS);
        let mut copia = ref_entry("quien_llama_de_afuera", "zz_copia.rs", 12, copia_refs);
        copia.skeleton = Some(skel(20, false));
        index.push(("zz_copia.rs".to_owned(), vec![copia]));
        index
    }

    /// A sketch and the same sketch with one hash swapped: the shape overlap
    /// of a copy that changed one statement (47 of 48 kept, jaccard ~0.96).
    fn near_sigs() -> (Vec<u64>, Vec<u64>) {
        let a: Vec<u64> = (0..SIGNATURE_K as u64).map(|i| i * 13 + 1).collect();
        let mut b = a.clone();
        b[SIGNATURE_K / 2] = 1_000_000;
        (a, b)
    }

    /// The draft that matches the original's calls and fields.
    fn rewrite() -> IndexEntry {
        let mut new = ref_entry("reescritura", "draft.rs", 1, &REWRITE_REFS);
        new.skeleton = Some(SKEL_FAR.to_owned());
        new
    }

    fn locs(r: &ExistsResult) -> Vec<&str> {
        r.by_shape.iter().map(|m| m.already_in.as_str()).collect()
    }

    #[test]
    fn a_copy_with_one_more_statement_still_names_both() {
        // The copy gained a statement (an `eprintln!`): same refs, one more
        // skeleton piece, so its sketch keeps almost every hash. It is a
        // version of the original, so the tie is the answer and both are
        // named.
        let (sig, sig_copia) = near_sigs();
        let mut index = rare_corpus();
        let original = &mut index.last_mut().unwrap().1[0];
        original.skeleton = Some(skel(20, false));
        original.signature = Some(sig);
        original.refs = refs(&REWRITE_REFS);
        let mut copia = ref_entry("quien_llama_de_afuera", "zz_copia.rs", 12, &REWRITE_REFS);
        copia.skeleton = Some(skel(20, true));
        copia.signature = Some(sig_copia);
        index.push(("zz_copia.rs".to_owned(), vec![copia]));
        let r = query(&index, &[rewrite()], "draft.rs", DEFAULT_THRESHOLD);
        assert_eq!(locs(&r), ["orient.rs:700", "zz_copia.rs:12"], "{r:?}");
    }

    #[test]
    fn a_copy_with_one_changed_call_still_names_both() {
        // `to_string()` instead of `to_owned()` in one branch: one ref
        // changed, the skeleton is the same. Still a version of the original.
        let mut copia: Vec<&str> = REWRITE_REFS.to_vec();
        copia[18] = "to_string";
        let index = copy_index(&copia);
        let r = query(&index, &[rewrite()], "draft.rs", DEFAULT_THRESHOLD);
        assert_eq!(locs(&r), ["orient.rs:700", "zz_copia.rs:12"], "{r:?}");
    }

    #[test]
    fn a_tie_between_different_functions_stays_silent() {
        // Two different functions that share the draft's vocabulary but
        // keep names of their own: neither contains the other, so the tie
        // says nothing about what already exists.
        let mut index = rare_corpus();
        index.pop(); // drop the original: only the two lookalikes compete
        let mut a: Vec<&str> = REWRITE_REFS.to_vec();
        a.extend(["sort", "dedup", "retain", "truncate", "split", "trim"]);
        let mut b: Vec<&str> = REWRITE_REFS.to_vec();
        b.extend(["min", "max", "sum", "zip", "rev", "last"]);
        let mut ea = ref_entry("procesa_a", "a.rs", 3, &a);
        ea.skeleton = Some(skel(20, false));
        let mut eb = ref_entry("procesa_b", "b.rs", 5, &b);
        eb.skeleton = Some(skel(20, false));
        index.push(("a.rs".to_owned(), vec![ea]));
        index.push(("b.rs".to_owned(), vec![eb]));
        let r = query(&index, &[rewrite()], "draft.rs", DEFAULT_THRESHOLD);
        assert!(r.by_shape.is_empty(), "{r:?}");
    }

    #[test]
    fn a_short_copy_with_one_more_statement_still_names_both() {
        // Four statements: the extra line is a large share of the windows,
        // so a proportion calls it a different function, while the edit is
        // the same few windows as in a long one. The absolute edit decides.
        let mut index = rare_corpus();
        let original = &mut index.last_mut().unwrap().1[0];
        original.skeleton = Some(skel(4, false));
        original.refs = refs(&REWRITE_REFS);
        let mut copia = ref_entry("quien_llama_de_afuera", "zz_copia.rs", 12, &REWRITE_REFS);
        copia.skeleton = Some(skel(4, true));
        index.push(("zz_copia.rs".to_owned(), vec![copia]));
        let r = query(&index, &[rewrite()], "draft.rs", DEFAULT_THRESHOLD);
        assert_eq!(locs(&r), ["orient.rs:700", "zz_copia.rs:12"], "{r:?}");
    }

    #[test]
    fn a_short_copy_with_one_changed_call_still_names_both() {
        // Ten refs: one swapped call is a fifth of the union, below the
        // proportion, but only one name changed on each side.
        let mut index = rare_corpus();
        let rare: Vec<String> = (0..10).map(|i| format!("raro_{i}")).collect();
        let rare_refs: Vec<&str> = rare.iter().map(String::as_str).collect();
        let original = &mut index.last_mut().unwrap().1[0];
        original.skeleton = Some(skel(6, false));
        original.refs = refs(&rare_refs);
        let mut cambiados: Vec<&str> = rare_refs[..9].to_vec();
        cambiados.push("otro_nombre");
        let mut copia = ref_entry("quien_llama_de_afuera", "zz_copia.rs", 12, &cambiados);
        copia.skeleton = Some(skel(6, false));
        index.push(("zz_copia.rs".to_owned(), vec![copia]));
        let mut borrador: Vec<&str> = rare_refs[..9].to_vec();
        borrador.push("nombre_nuevo");
        let mut new = ref_entry("reescritura", "draft.rs", 1, &borrador);
        new.skeleton = Some(SKEL_FAR.to_owned());
        let r = query(&index, &[new], "draft.rs", DEFAULT_THRESHOLD);
        assert_eq!(locs(&r), ["orient.rs:700", "zz_copia.rs:12"], "{r:?}");
    }

    #[test]
    fn a_three_way_tie_names_only_the_copies() {
        // Three entries tie inside MIN_LEAD_COS: two are versions of the
        // original and the third only borrows its vocabulary. The tie is
        // the answer for the copies; the lookalike is not named.
        let mut index = rare_corpus();
        let original = &mut index.last_mut().unwrap().1[0];
        original.skeleton = Some(skel(20, false));
        original.refs = refs(&REWRITE_REFS);
        let mut copia_refs: Vec<&str> = REWRITE_REFS.to_vec();
        copia_refs[18] = "to_string";
        let mut copia = ref_entry("quien_llama_de_afuera", "zz_copia.rs", 12, &copia_refs);
        copia.skeleton = Some(skel(20, false));
        index.push(("zz_copia.rs".to_owned(), vec![copia]));
        let mut otro_refs: Vec<&str> = REWRITE_REFS.to_vec();
        otro_refs.extend(["sort", "dedup", "retain", "truncate"]);
        let mut otro = ref_entry("procesa_otro", "otro.rs", 7, &otro_refs);
        otro.skeleton = Some(skel(20, false));
        index.push(("otro.rs".to_owned(), vec![otro]));
        let r = query(&index, &[rewrite()], "draft.rs", DEFAULT_THRESHOLD);
        assert_eq!(locs(&r), ["orient.rs:700", "zz_copia.rs:12"], "{r:?}");
    }

    #[test]
    fn prepared_entries_answer_exactly_like_raw_ones() {
        // The memo serves fingerprint and signature already computed; the
        // query must not depend on who prepared them (ties included).
        let mut index = rare_corpus();
        index.push((
            "zz_copia.rs".to_owned(),
            vec![ref_entry("quien_llama_de_afuera", "zz_copia.rs", 12, &[
                "call_order", "clone", "collect", "iter", "len", "map", "push", "strong_edges",
                "symbols", "to_owned", "unwrap",
            ])],
        ));
        index.push((
            "shape.rs".to_owned(),
            vec![entry("mismo", "shape.rs", 4, "function", Some(SKEL))],
        ));
        let mut new = vec![
            ref_entry("reescritura", "draft.rs", 1, &[
                "call_order", "clone", "collect", "iter", "len", "map", "push", "strong_edges",
                "symbols", "to_owned", "unwrap",
            ]),
            entry("mismo", "draft.rs", 2, "function", Some(SKEL)),
        ];
        new[0].skeleton = Some(SKEL_FAR.to_owned());
        let raw = query(&index, &new, "draft.rs", DEFAULT_THRESHOLD);
        let mut new_prep = new.clone();
        new_prep.iter_mut().for_each(IndexEntry::prepare);
        let prep = query(&prepared(&index), &new_prep, "draft.rs", DEFAULT_THRESHOLD);
        assert_eq!(raw, prep);
        assert!(!prep.by_shape.is_empty(), "{prep:?}");
    }

    #[test]
    fn signature_is_the_same_bottom_k_as_the_full_sort() {
        for skel in [
            SKEL,
            SKEL_SIMILAR,
            SKEL_FAR,
            "Module([For(), If(), Expr(value=Call(func=Attribute(value=Name(id='a'), attr='b')))])",
            "",
            "Module([])",
        ] {
            let mut hs: Vec<u64> = crate::duplicates::ngrams(skel)
                .iter()
                .map(|g| hash8(g.as_bytes()))
                .collect();
            hs.sort_unstable();
            hs.dedup();
            hs.truncate(SIGNATURE_K);
            assert_eq!(signature_of(skel, SIGNATURE_K), hs, "{skel}");
        }
    }

    /// The old set-based estimate, verbatim: the reference for the merge.
    fn jaccard_reference(a: &[u64], b: &[u64]) -> f64 {
        if a.is_empty() || b.is_empty() {
            return 0.0;
        }
        let sa: BTreeSet<u64> = a.iter().copied().collect();
        let sb: BTreeSet<u64> = b.iter().copied().collect();
        let union: Vec<u64> = sa.union(&sb).copied().take(a.len().min(b.len())).collect();
        if union.is_empty() {
            return 0.0;
        }
        let common = union.iter().filter(|x| sa.contains(x) && sb.contains(x)).count();
        common as f64 / union.len() as f64
    }

    fn sketch(seed: u64, len: usize) -> Vec<u64> {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut v: Vec<u64> = (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x % 1000
            })
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    #[test]
    fn jaccard_merge_matches_the_set_version() {
        for i in 1..40u64 {
            for j in 1..20u64 {
                let a = sketch(i, (i as usize * 7) % 50);
                let b = sketch(j * 3, (j as usize * 11) % 50);
                assert_eq!(jaccard(&a, &b), jaccard_reference(&a, &b), "{a:?} {b:?}");
                // Unsorted or repeated input keeps the old set semantics.
                let mut c = a.clone();
                c.extend([1, 1, 2]);
                assert_eq!(jaccard(&c, &b), jaccard_reference(&c, &b));
            }
        }
        assert_eq!(jaccard(&[], &[1]), 0.0);
    }

    #[test]
    fn jaccard_at_least_only_skips_below_the_floor() {
        for i in 1..40u64 {
            for j in 1..20u64 {
                let a = sketch(i, (i as usize * 7) % 50);
                let b = sketch(j * 3, (j as usize * 11) % 50);
                let exact = jaccard(&a, &b);
                for floor in [0.0, 0.1, 0.25, 0.5, 0.75, 1.0] {
                    match jaccard_at_least(&a, &b, floor) {
                        Some(v) => {
                            assert_eq!(v, exact);
                            assert!(v >= floor);
                        }
                        None => assert!(exact < floor, "{exact} >= {floor}: {a:?} {b:?}"),
                    }
                }
            }
        }
    }
}
