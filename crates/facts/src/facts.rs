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

/// One inventory entry: `(name, kind, line, end)` in walk order, plus the
/// qualified defining module (`T-RUST-04Q`): the crate-rooted path of the
/// module that defines the symbol (`relay_engine::lanzador::real` for
/// `crates/relay-engine/src/lanzador/real.rs`, `relay_avisos` for a
/// `src/lib.rs`, `util` for a crates-less `src/util.rs`). `""` when the
/// extractor did not know the file's place (unregistered entry points).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SymbolFact {
    pub name: String,
    /// `function` | `class` on the Python side; TS adds `type`.
    pub kind: String,
    pub line: u32,
    pub end: u32,
    #[serde(default)]
    pub module: String,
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

/// One reference site `(line, name, fuerza, lexico)` in walk order, plus
/// the resolved qualified path (`T-RUST-04Q`): what the written path names
/// once `super::`/`self::`/`crate::`, the file's `use` map and child
/// modules are resolved against the caller's own module
/// (`super::real::cita` in `lanzador::encolar_reglas` →
/// `relay_engine::lanzador::real::cita`). `""` when the written path names
/// nothing resolvable per-file (bare unknown, `Self::`, `super::` past the
/// root): the consumer falls back to the bare name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RefSite {
    pub line: u32,
    pub name: String,
    /// Evidence weight: `1.0` lexical, `0.25` attribute (Python's
    /// `ATTRIBUTE_WEIGHT`).
    pub fuerza: f64,
    pub lexico: bool,
    #[serde(default)]
    pub path: String,
}

/// Decorator names for one def/class. Sorted by `(line, name)`; the inner
/// list keeps decorator order as written.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DecoratorEntry {
    pub line: u32,
    pub name: String,
    pub decorators: Vec<String>,
}

/// One function symbol's skeleton: the shape of its body with names and
/// literals erased (`T-RUST-04S`), `None` when the symbol has no body (a
/// trait declaration, an `extern` signature). Sorted by `(line, name)` in
/// the vector; the consumer applies its own minimum-statements rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkeletonEntry {
    pub line: u32,
    pub name: String,
    pub skeleton: Option<String>,
}

/// One nested block inside a function. `line`/`name` key the enclosing
/// symbol (the decorators precedent); `start` is the block's own line
/// (the `Fragment` loc); `label` names the unit (`if`, `else`, `caso0`,
/// `for`, `while`, `loop`, `closure`). The skeleton shares the function
/// shape language. Sorted by walk order in the vector.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlockEntry {
    pub line: u32,
    pub name: String,
    pub label: String,
    pub start: u32,
    pub skeleton: String,
}

/// One string literal inside a function. `line`/`name` key the enclosing
/// function symbol (the T-RUST-04S precedent); `value` is the literal's
/// inner text, quotes and prefixes stripped, escapes kept raw
/// (T-RUST-17B: what `Command::new("kill")`-style raw markers match
/// against). Sorted by walk order in the vector.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StringLit {
    pub line: u32,
    pub name: String,
    pub value: String,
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
    /// Skeletons, one per function symbol in walk order (`None` without body).
    /// Skipped when empty so goldens without fingerprints round-trip
    /// byte-identical (the oracle emits no such keys).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skeletons: Vec<SkeletonEntry>,
    /// Nested-block fingerprints in walk order (likewise skipped when empty).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<BlockEntry>,
    /// Names this TypeScript file default-exports (`export default function F`,
    /// `export default F;`, `export { F as default }`), in walk order: the
    /// dynamic-`import()` edge targets them (`T-RUST-18M`). Empty on every
    /// other row; skipped when empty so goldens without it round-trip
    /// byte-identical.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub default_exports: Vec<String>,
    /// Names this TypeScript file exports BY NAME (`export function F`,
    /// `export const F = …`, `export { F }`, `export { F as G }`: the LOCAL
    /// name), in walk order (T-RUST-18T retorno M-474: the homonym view only
    /// counts exported, non-default functions, and the old row carried no
    /// named-export signal). Re-exports from another file (`export … from
    /// "…"` ) never land here. Empty on every other row; skipped when empty
    /// so goldens without it round-trip byte-identical.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named_exports: Vec<String>,
    /// String literals per function in walk order (likewise skipped when
    /// empty, so goldens without literals round-trip byte-identical).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub strings: Vec<StringLit>,
}
