//! Per-file facts contract: the serializable mirror of Python's
//! `extraction/core.py:FileFacts`.
//!
//! The boundary is the same one Python draws on purpose: nothing here depends
//! on the config or on another file, because that is what makes an entry
//! reusable across builds. `src` and the AST tree do not cross — they are not
//! fields at all in Rust, so they cannot leak.
//!
//! Determinism: maps are `BTreeMap`, and the entry lists Python keeps as dicts
//! (`locales`, `branches`, `decorators`) are vectors sorted by their key
//! (`(line, name)` / `line`). `symbols` and `ref_sites` keep walk order — that
//! order is information (it is the order the extractor met them), not noise.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One inventory entry: `(name, kind, line, end)` in walk order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SymbolFact {
    pub name: String,
    /// `function` | `class` on the Python side; TS adds `type`.
    pub kind: String,
    pub line: u32,
    pub end: u32,
}

/// Names bound in one function's scope (its own plus inherited closures).
/// Sorted by `(line, name)` in the vector; `names` sorted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocaleScope {
    pub line: u32,
    pub name: String,
    pub names: Vec<String>,
}

/// One branch mark: line → `"cond#branch"`, file-relative. Sorted by line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BranchMark {
    pub line: u32,
    pub mark: String,
}

/// One reference site `(line, name, fuerza, lexico)` in walk order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RefSite {
    pub line: u32,
    pub name: String,
    /// Evidence weight: `1.0` lexical, `0.25` attribute (Python's
    /// `ATTRIBUTE_WEIGHT`).
    pub fuerza: f64,
    pub lexico: bool,
}

/// Decorator names for one def/class. Sorted by `(line, name)`; the inner
/// list keeps decorator order as written.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DecoratorEntry {
    pub line: u32,
    pub name: String,
    pub decorators: Vec<String>,
}

/// Everything derivable from ONE file's text — and nothing else.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileFacts {
    pub symbols: Vec<SymbolFact>,
    pub locales: Vec<LocaleScope>,
    /// alias → real name (aliased imports).
    pub alias: BTreeMap<String, String>,
    pub branches: Vec<BranchMark>,
    pub ref_sites: Vec<RefSite>,
    pub decorators: Vec<DecoratorEntry>,
}
