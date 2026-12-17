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
/// ticket itself declares), or — only for a marker with no path of its
/// own — the bare-name fallback. A call on a receiver (`x.kill()`,
/// `opts.open(p)`) travels as `.kill` (the wiring's non-lexical form):
/// it names no static path, so a path marker never matches it, while a
/// pathless marker still matches by its last segment.
fn call_matches(calls: &[String], path: &str) -> bool {
    let last = path.rsplit("::").next().unwrap_or(path);
    let suffixed = format!("::{path}");
    let qualified = path.contains("::");
    calls.iter().any(|c| {
        c == path
            || c.ends_with(suffixed.as_str())
            || (!qualified && c.strip_prefix('.').unwrap_or(c) == last)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, calls: &[&str]) -> PrimitiveEntry {
        PrimitiveEntry {
            file: "src/x.rs".to_owned(),
            line: 1,
            name: name.to_owned(),
            qualified: format!("m::{name}"),
            calls: calls.iter().map(|c| (*c).to_owned()).collect(),
            literals: Vec::new(),
        }
    }

    fn decl(raw: &[&str]) -> BTreeMap<String, PrimitiveDecl> {
        BTreeMap::from([(
            "p".to_owned(),
            PrimitiveDecl {
                canonical: String::new(),
                raw: raw.iter().map(|r| (*r).to_owned()).collect(),
            },
        )])
    }

    fn marks(entries: &[PrimitiveEntry], raw: &[&str]) -> Vec<String> {
        analyze(entries, &decl(raw))
            .deviations
            .into_iter()
            .map(|d| d.name)
            .collect()
    }

    #[test]
    fn marcador_con_ruta_no_nombra_un_metodo() {
        // `.kill` es la forma no léxica del cableado (T-RUST-19BS): un
        // nombre libre sin ruta tampoco nombra la ruta, porque el archivo
        // no declaró que lo importara.
        let e = [entry("metodo", &[".kill"]), entry("libre", &["kill"])];
        assert_eq!(marks(&e, &["libc::kill"]), Vec::<String>::new());
    }

    #[test]
    fn marcador_con_ruta_nombra_la_ruta_y_su_sufijo() {
        let e = [
            entry("a", &["libc::kill"]),
            entry("b", &["nix::libc::kill"]),
            entry("c", &["File::open"]),
        ];
        assert_eq!(marks(&e, &["libc::kill"]), vec!["a", "b"]);
    }

    #[test]
    fn marcador_sin_ruta_sigue_nombrando_el_ultimo_segmento() {
        // Python no resuelve rutas: un marcador pelado se apoya en el
        // nombre del sitio, libre o de atributo, igual que antes
        // (candado g).
        let e = [
            entry("atributo", &[".kill"]),
            entry("libre", &["kill"]),
            entry("otro", &["open"]),
        ];
        assert_eq!(marks(&e, &["kill"]), vec!["atributo", "libre"]);
    }

    #[test]
    fn literal_con_ruta_sigue_exigiendo_ambos() {
        let mut shell = entry("shell", &["std::process::Command::new"]);
        shell.literals = vec!["kill".to_owned()];
        let mut git = entry("git", &["std::process::Command::new"]);
        git.literals = vec!["git".to_owned()];
        assert_eq!(
            marks(&[shell, git], &["Command::new(\"kill\")"]),
            vec!["shell"]
        );
    }
}
