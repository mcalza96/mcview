//! Divergent homonyms — the same function name defined in 2+ files,
//! grouped by body shape (T-RUST-18N).
//!
//! The clones that matter most diverged (`widthOf`, `isRecord`,
//! `fetchCached`): exact copies were almost always noise. This view
//! groups same-name definitions by skeleton fingerprint and flags the
//! group when more than one body variant exists.
//!
//! Input is exported facts (name/file/line/skeleton per function), in
//! deterministic order; test exclusion and the trivial-name rule are
//! applied here, so every caller shares them:
//!
//! - one file only → not a homonym, dropped;
//! - no/empty skeleton → not comparable, dropped (there is no body
//!   variant to compare; e.g. bodiless declarations);
//! - single variant with every copy exactly 1 statement → trivial,
//!   dropped — but a DIVERGED 1-statement group is kept (the ticket's
//!   rule: divergence always shows).
//!
//! Fingerprints reuse `duplicates::blake2b_hex` with the oracle's `h[:8]`
//! convention; statement counts reuse `duplicates::statement_count`.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One function definition entering the analysis: the exported facts
/// row (name/file/line) plus its body skeleton for shape grouping.
#[derive(Clone, Debug, PartialEq)]
pub struct HomonymEntry {
    pub name: String,
    pub file: String,
    pub line: u32,
    pub skeleton: String,
}

/// One definition site of a homonym group, in the exported shape
/// (`name`/`file`/`line`, like `duplicates::DupSymbol`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomonymSymbol {
    pub name: String,
    pub file: String,
    pub line: u32,
}

impl HomonymSymbol {
    /// `"file:line"` — the `loc` property.
    pub fn loc(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }
}

/// One body variant: the copies sharing a skeleton fingerprint, in
/// `(file, line)` order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomonymVariant {
    pub fingerprint: String,
    pub symbols: Vec<HomonymSymbol>,
}

/// One homonym: a function name defined in 2+ files, its copies
/// grouped by body shape. `divergent` marks more than one variant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomonymGroup {
    pub name: String,
    pub files: Vec<String>,
    pub variants: Vec<HomonymVariant>,
    pub divergent: bool,
}

impl HomonymGroup {
    /// Total copies across variants.
    pub fn copies(&self) -> usize {
        self.variants.iter().map(|v| v.symbols.len()).sum()
    }
}

/// Group homonym entries by name and body shape (T-RUST-18N).
/// Entries arrive in deterministic caller order (walk order from the
/// index); groups come out sorted by name, variants in first-seen
/// order, symbols in `(file, line)` order.
pub fn analyze(entries: &[HomonymEntry]) -> Vec<HomonymGroup> {
    let mut by_name: BTreeMap<&str, Vec<&HomonymEntry>> = BTreeMap::new();
    for e in entries {
        if e.skeleton.is_empty() {
            continue;
        }
        by_name.entry(e.name.as_str()).or_default().push(e);
    }
    let mut out = Vec::new();
    for (name, defs) in by_name {
        let files: BTreeSet<&str> = defs.iter().map(|e| e.file.as_str()).collect();
        if files.len() < 2 {
            continue;
        }
        let mut order: Vec<String> = Vec::new();
        let mut variants: BTreeMap<String, Vec<HomonymSymbol>> = BTreeMap::new();
        let mut skel_of: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for e in defs {
            let fp = crate::duplicates::blake2b_hex(e.skeleton.as_bytes(), 16)[..8].to_owned();
            if !variants.contains_key(&fp) {
                order.push(fp.clone());
            }
            variants.entry(fp.clone()).or_default().push(HomonymSymbol {
                name: e.name.clone(),
                file: e.file.clone(),
                line: e.line,
            });
            skel_of.entry(fp).or_default().push(e.skeleton.clone());
        }
        for syms in variants.values_mut() {
            syms.sort_by(|a, b| a.file.cmp(&b.file).then_with(|| a.line.cmp(&b.line)));
        }
        let divergent = order.len() > 1;
        if !divergent
            && skel_of.values().all(|ss| {
                ss.iter()
                    .all(|s| crate::duplicates::statement_count(s) == 1)
            })
        {
            continue;
        }
        out.push(HomonymGroup {
            name: name.to_owned(),
            files: files.into_iter().map(str::to_owned).collect(),
            variants: order
                .into_iter()
                .map(|fp| HomonymVariant {
                    fingerprint: fp.clone(),
                    symbols: variants.remove(&fp).expect("variant just indexed"),
                })
                .collect(),
            divergent,
        });
    }
    out
}

/// The groups that TOUCH `files` (same contract as
/// `duplicates::for_files`): every group with at least one copy in
/// `files`, with ALL its places kept — no cap.
pub fn homonyms_of_target(groups: &[HomonymGroup], files: &BTreeSet<String>) -> Vec<HomonymGroup> {
    groups
        .iter()
        .filter(|g| {
            g.variants
                .iter()
                .flat_map(|v| &v.symbols)
                .any(|s| files.contains(&s.file))
        })
        .cloned()
        .collect()
}
