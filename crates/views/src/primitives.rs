//! Desvíos de primitiva — conceptual duplication, stage 1 (T-RUST-17B).
//!
//! A `[primitives.<nombre>]` declaration names one canonical
//! implementation (`modulo::funcion`) plus the raw markers its
//! reimplementations use. A marker is a call path
//! (`nix::sys::signal::kill`), a call path with its required string
//! literal (`Command::new("kill")`), or a lone quoted literal (`"kill"`).
//! This module only computes: entries carry each function's qualified
//! name, called paths and string literals; [`analyze`] lists the
//! functions using a raw marker outside the canonical. Twin rules
//! (stage 2 of D-19) do NOT live here.
//!
//! Determinism: every map crossed is a `BTreeMap` and the answer is
//! sorted, so two runs over the same inputs are bit-identical.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One declared primitive: canonical + raw markers, as
/// `[primitives.<nombre>]` declares them (converted from the facts
/// config by the index, which owns the only wiring).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PrimitiveDecl {
    #[serde(default)]
    pub canonical: String,
    #[serde(default)]
    pub raw: Vec<String>,
}

/// One function's match inputs: its qualified name (`modulo::funcion`),
/// the paths it calls (resolved; a pathless site travels as its bare
/// name so the consumer's bare-name fallback keeps working) and the
/// string literals in its body.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PrimitiveEntry {
    pub file: String,
    pub line: u32,
    pub name: String,
    pub qualified: String,
    pub calls: Vec<String>,
    pub literals: Vec<String>,
}

/// One reimplementation: the function, the primitive it reimplements,
/// the marker it tripped and the canonical it should have called.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PrimitiveDeviation {
    pub primitive: String,
    pub file: String,
    pub line: u32,
    pub name: String,
    pub marker: String,
    pub canonical: String,
}

impl PrimitiveDeviation {
    /// `"file:line"` — the `loc` property.
    pub fn loc(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }
}

/// The answer: declared primitives plus one row per
/// (primitive, function, marker) hit, sorted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PrimitivesReport {
    pub declared: Vec<String>,
    pub deviations: Vec<PrimitiveDeviation>,
}

/// A parsed raw marker.
#[derive(Clone, Debug, PartialEq)]
enum Marker {
    /// `nix::sys::signal::kill`: the function calls that path.
    Call { path: String },
    /// `Command::new("kill")`: the function calls that path AND holds
    /// the literal.
    CallWithLiteral { path: String, lit: String },
    /// `"kill"`: the function holds the literal.
    Literal { lit: String },
}

/// Parse one `raw` marker. Anything that is not one of the three shapes
/// matches nothing (never an error: a typo must not flag the world).
fn parse_marker(raw: &str) -> Option<Marker> {
    let m = raw.trim();
    if m.is_empty() {
        return None;
    }
    if m.len() >= 2 && m.starts_with('"') && m.ends_with('"') {
        return Some(Marker::Literal {
            lit: m[1..m.len() - 1].to_owned(),
        });
    }
    if let Some(paren) = m.find('(') {
        let path = m[..paren].trim().to_owned();
        let rest = m[paren..].trim();
        if !path.is_empty() && rest.starts_with('(') && rest.ends_with(')') {
            let inner = rest[1..rest.len() - 1].trim();
            if inner.len() >= 2 && inner.starts_with('"') && inner.ends_with('"') {
                return Some(Marker::CallWithLiteral {
                    path,
                    lit: inner[1..inner.len() - 1].to_owned(),
                });
            }
        }
        return None;
    }
    Some(Marker::Call {
        path: m.to_owned(),
    })
}

/// Whether `calls` names `path`: equality, a `::`-suffixed short marker
/// (`Command::new` against `std::process::Command::new`, the shape the
/// ticket itself declares), or the bare-name fallback (a pathless site
/// travels as its bare name, the bridge's rule).
fn call_matches(calls: &[String], path: &str) -> bool {
    let last = path.rsplit("::").next().unwrap_or(path);
    let suffixed = format!("::{path}");
    calls.iter().any(|c| {
        c == path || c.ends_with(suffixed.as_str()) || (c == last && !c.contains("::"))
    })
}

/// `analyze` over per-function entries and the declared primitives:
/// every function using a raw marker outside the canonical is one row.
/// The canonical itself (qualified or bare name) never lists.
pub fn analyze(
    entries: &[PrimitiveEntry],
    decls: &BTreeMap<String, PrimitiveDecl>,
) -> PrimitivesReport {
    let mut declared: Vec<String> = decls.keys().cloned().collect();
    declared.sort();
    let mut deviations = Vec::new();
    for (pname, decl) in decls {
        if decl.canonical.is_empty() && decl.raw.is_empty() {
            continue;
        }
        let markers: Vec<(String, Marker)> = decl
            .raw
            .iter()
            .filter_map(|r| parse_marker(r).map(|m| (r.clone(), m)))
            .collect();
        for e in entries {
            if !decl.canonical.is_empty()
                && (e.qualified == decl.canonical || e.name == decl.canonical)
            {
                continue;
            }
            for (raw, m) in &markers {
                let hit = match m {
                    Marker::Call { path } => call_matches(&e.calls, path),
                    Marker::Literal { lit } => e.literals.iter().any(|l| l == lit),
                    Marker::CallWithLiteral { path, lit } => {
                        call_matches(&e.calls, path) && e.literals.iter().any(|l| l == lit)
                    }
                };
                if hit {
                    deviations.push(PrimitiveDeviation {
                        primitive: pname.clone(),
                        file: e.file.clone(),
                        line: e.line,
                        name: e.name.clone(),
                        marker: raw.clone(),
                        canonical: decl.canonical.clone(),
                    });
                }
            }
        }
    }
    deviations.sort();
    PrimitivesReport {
        declared,
        deviations,
    }
}
