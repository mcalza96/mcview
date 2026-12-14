//! TypeScript extraction: the port of `extraction/ts.py`'s per-file half.
//!
//! `TSProject` folds references straight into the graph; the facts contract
//! (`mcview-facts::FileFacts`) needs the same walk exported per file, which is
//! exactly what `selfcheck/oracle_dump.py:_ts_ref_sites` and its TS facts
//! export already do on the Python side. This module mirrors those rules
//! rule by rule:
//!
//! * inventory from `_DECLARES` plus functional `variable_declarator`s
//!   (`const Panel = () => …`, `memo(…)` wraps), via `_is_functional`;
//! * lexical scope from `_map_reach_ts` / `_ts_bound` / `_reach_of`, with the
//!   same line-containment inheritance;
//! * reference sites for `identifier`, `type_identifier`,
//!   `nested_type_identifier`, `property_identifier` (weight
//!   `ATTRIBUTE_WEIGHT`, non-lexical), `shorthand_property_identifier` and
//!   JSX element names, in walk order.
//!
//! Two fields are empty by construction on this side, exactly as in the
//! oracle export: `alias` (the Python TS path never builds one; imports
//! surface as ordinary identifier sites) and `branches`/`decorators`
//! (`TSProject` computes neither). `skeleton` is not part of the
//! `FileFacts` contract at all, so it stays out of this crate.

use mcview_facts::{DecoratorEntry, FileFacts, LocaleScope, RefSite, SymbolFact};
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::Node;

/// Astro endpoint verbs (T-RUST-18B): a `src/pages/**/*.ts` file exporting
/// one of these is an HTTP endpoint — Astro calls it by name and location,
/// exactly like a page.
pub const ASTRO_VERBS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "ALL"];

/// Decorator name the extractor emits for an Astro endpoint verb. Declared
/// by `mcview --init` in `[roots] decorators`, so the graph roots it as
/// product through the existing decorator machinery (no new reason kind).
pub const ASTRO_ROUTE_DECORATOR: &str = "astro_route";

/// Whether `rel` can hold an Astro endpoint: anywhere under a `pages/`
/// directory (relative to the project root this is `pages/…`, relative to
/// the repo it is `src/pages/…`), with a TypeScript extension.
pub fn is_astro_endpoint_path(rel: &str) -> bool {
    let is_ts = rel.ends_with(".ts")
        || rel.ends_with(".tsx")
        || rel.ends_with(".mts")
        || rel.ends_with(".cts");
    is_ts && !rel.ends_with(".d.ts") && rel.split('/').any(|seg| seg == "pages")
}

/// `(line, name)` of every Astro verb exported straight from the file:
/// `export const GET …` / `export [async] function GET …` directly under
/// an `export_statement`. A verb-named helper nested inside something else
/// is not the endpoint, so only direct declarations count.
fn astro_exported_verbs(nodes: &[Node], src: &str) -> Vec<(u32, String)> {
    let mut out: Vec<(u32, String)> = Vec::new();
    for n in nodes {
        if n.kind() != "export_statement" {
            continue;
        }
        for child in children_of(*n) {
            if declares_kind(child.kind()).is_some() {
                if let Some(name) = declared_name(child, src) {
                    if ASTRO_VERBS.contains(&name.as_str()) {
                        out.push(((child.start_position().row + 1) as u32, name));
                    }
                }
            } else if child.kind() == "lexical_declaration" {
                for decl in children_of(child) {
                    if decl.kind() != "variable_declarator" || !is_functional(decl, src) {
                        continue;
                    }
                    if let Some(name) = declared_name(decl, src) {
                        if ASTRO_VERBS.contains(&name.as_str()) {
                            out.push(((decl.start_position().row + 1) as u32, name));
                        }
                    }
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// `ts.py:_DECLARES`: node kind → symbol kind.
fn declares_kind(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "function_declaration" | "generator_function_declaration" => "function",
        "class_declaration" | "abstract_class_declaration" => "class",
        "interface_declaration" | "type_alias_declaration" | "enum_declaration" => "type",
        _ => return None,
    })
}

/// `ts.py:_OTRO_ALCANCE`: nodes that open a scope of their own.
fn opens_other_scope(kind: &str) -> bool {
    matches!(
        kind,
        "function_declaration"
            | "generator_function_declaration"
            | "function_expression"
            | "generator_function"
            | "arrow_function"
            | "function"
            | "method_definition"
            | "class_declaration"
            | "abstract_class_declaration"
            | "class_body"
    )
}

/// `ts.py:_LIGAN`: where the name a node binds lives.
fn ligan_field(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "variable_declarator" => "name",
        "required_parameter" | "optional_parameter" => "pattern",
        "catch_clause" => "parameter",
        "for_in_statement" => "left",
        _ => return None,
    })
}

/// `ts.py:_WRAP_FUNCTION`: calls that wrap a function and return a function.
const WRAP_FUNCTION: &[&str] = &[
    "memo",
    "forwardRef",
    "lazy",
    "dynamic",
    "cache",
    "useCallback",
    "styled",
    "observer",
    "connect",
    "withRouter",
    "withStyles",
];

const ATTRIBUTE_WEIGHT: f64 = 0.25;

fn text<'a>(node: Node, src: &'a str) -> &'a str {
    node.utf8_text(src.as_bytes()).unwrap_or("")
}

fn declared_name(node: Node, src: &str) -> Option<String> {
    node.child_by_field_name("name")
        .map(|n| text(n, src).to_owned())
}

fn children_of<'a>(node: Node<'a>) -> Vec<Node<'a>> {
    (0..node.child_count())
        .filter_map(|i| node.child(i))
        .collect()
}

/// `ts.py:_walk`: preorder, children left to right.
fn walk<'a>(root: Node<'a>) -> Vec<Node<'a>> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        out.push(n);
        stack.extend(children_of(n).into_iter().rev());
    }
    out
}

/// `ts.py:_is_functional`.
fn is_functional(node: Node, src: &str) -> bool {
    let Some(v) = node.child_by_field_name("value") else {
        return false;
    };
    match v.kind() {
        "arrow_function" | "function_expression" | "function" => true,
        "call_expression" => {
            let Some(f) = v.child_by_field_name("function") else {
                return false;
            };
            let last = text(f, src).rsplit('.').next().unwrap_or("");
            if !WRAP_FUNCTION.contains(&last) {
                return false;
            }
            let Some(args) = v.child_by_field_name("arguments") else {
                return false;
            };
            children_of(args).iter().any(|h| {
                matches!(
                    h.kind(),
                    "arrow_function" | "function_expression" | "function" | "identifier"
                )
            })
        }
        _ => false,
    }
}

/// `ts.py:_reach_of`.
fn reach_of<'a>(node: Node<'a>) -> Node<'a> {
    if node.kind() == "variable_declarator" {
        if let Some(v) = node.child_by_field_name("value") {
            if opens_other_scope(v.kind()) {
                return v;
            }
        }
    }
    node
}

/// `ts.py:_names_of_pattern`.
fn names_of_pattern(node: Node, src: &str) -> BTreeSet<String> {
    walk(node)
        .into_iter()
        .filter(|x| {
            matches!(
                x.kind(),
                "identifier" | "shorthand_property_identifier_pattern"
            )
        })
        .map(|x| text(x, src).to_owned())
        .collect()
}

/// `ts.py:_ts_bound`.
fn ts_bound(root: Node, src: &str) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    let mut stack: Vec<Node> = children_of(root);
    while let Some(n) = stack.pop() {
        if opens_other_scope(n.kind()) {
            continue;
        }
        if n.kind() == "variable_declarator" && is_functional(n, src) {
            stack.extend(children_of(n));
            continue;
        }
        if let Some(field) = ligan_field(n.kind()) {
            if let Some(target) = n.child_by_field_name(field) {
                out.extend(names_of_pattern(target, src));
            }
        }
        stack.extend(children_of(n));
    }
    out
}

/// Extract one TypeScript/TSX source text into [`FileFacts`].
///
/// The TSX grammar parses every extension, mirroring
/// `ts.py:_Parser.create`, on purpose.
pub fn extract_typescript(src: &str) -> Option<FileFacts> {
    extract_with_rel(src, None)
}

/// Path-aware TypeScript entry (T-RUST-18B): `extract_typescript` plus the
/// Astro endpoint decorators when `rel` is one. Path-agnostic callers
/// (`extract_typescript`, `extract_for_language`) are unchanged.
pub fn extract_typescript_for_path(rel: &str, src: &str) -> Option<FileFacts> {
    extract_with_rel(src, Some(rel))
}

fn extract_with_rel(src: &str, rel: Option<&str>) -> Option<FileFacts> {
    let language: tree_sitter::Language = tree_sitter_typescript::LANGUAGE_TSX.into();
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&language).ok()?;
    let tree = parser.parse(src, None)?;
    let root = tree.root_node();
    let nodes = walk(root);

    // Inventory, walk order first (`ts.py:_build` step 1).
    let mut symbols_walk: Vec<SymbolFact> = Vec::new();
    let mut por_nodo: BTreeMap<(u32, String), Node> = BTreeMap::new();
    for &n in &nodes {
        let kind = if let Some(k) = declares_kind(n.kind()) {
            k
        } else if n.kind() == "variable_declarator" && is_functional(n, src) {
            "function"
        } else {
            continue;
        };
        let Some(name) = declared_name(n, src).filter(|s| !s.is_empty()) else {
            continue;
        };
        let line = (n.start_position().row + 1) as u32;
        let end = (n.end_position().row + 1) as u32;
        por_nodo.insert((line, name.clone()), n);
        symbols_walk.push(SymbolFact {
            name,
            kind: kind.to_owned(),
            line,
            end,
            // T-RUST-04Q: only the Rust row resolves modules.
            module: String::new(),
        });
    }
    // `TSProject` sorts each file's symbols tightest-first (stable) before
    // anything consumes them; the golden export comes from that list, so the
    // facts keep that order rather than raw walk order.
    let mut symbols = symbols_walk;
    symbols.sort_by_key(|s| s.end - s.line);

    // Lexical scope (`_map_reach_ts`): own bound names first, then the
    // line-containment inheritance from enclosing symbols.
    let own: Vec<BTreeSet<String>> = symbols
        .iter()
        .map(|s| match por_nodo.get(&(s.line, s.name.clone())) {
            Some(n) => ts_bound(reach_of(*n), src),
            None => BTreeSet::new(),
        })
        .collect();
    let mut locales: Vec<LocaleScope> = Vec::new();
    for (i, s) in symbols.iter().enumerate() {
        let mut inherited = own[i].clone();
        for (j, other) in symbols.iter().enumerate() {
            if i != j && other.line < s.line && s.end <= other.end {
                inherited.extend(own[j].iter().cloned());
            }
        }
        if !inherited.is_empty() {
            locales.push(LocaleScope {
                line: s.line,
                name: s.name.clone(),
                names: inherited.into_iter().collect(),
            });
        }
    }
    locales.sort_by(|a, b| (a.line, &a.name).cmp(&(b.line, &b.name)));

    // Reference sites (`oracle_dump._ts_ref_sites`, mirroring `_analyze_ts`).
    let mut ref_sites: Vec<RefSite> = Vec::new();
    let add = |node: Node, fuerza: f64, lexico: bool, sites: &mut Vec<RefSite>| {
        sites.push(RefSite {
            line: (node.start_position().row + 1) as u32,
            name: text(node, src).to_owned(),
            fuerza,
            lexico,
            // T-RUST-04Q: only the Rust row resolves paths.
            path: String::new(),
        });
    };
    for &n in &nodes {
        match n.kind() {
            "identifier" => {
                let own_declaration = n
                    .parent()
                    .is_some_and(|p| declares_kind(p.kind()).is_some());
                if !own_declaration {
                    add(n, 1.0, true, &mut ref_sites);
                }
            }
            "type_identifier" | "nested_type_identifier" => {
                let in_declaration = n
                    .parent()
                    .is_some_and(|p| declares_kind(p.kind()).is_some());
                if !in_declaration {
                    add(n, 1.0, true, &mut ref_sites);
                }
            }
            "property_identifier" => add(n, ATTRIBUTE_WEIGHT, false, &mut ref_sites),
            "shorthand_property_identifier" => add(n, 1.0, true, &mut ref_sites),
            "jsx_opening_element" | "jsx_self_closing_element" => {
                if let Some(nm) = n.child_by_field_name("name") {
                    add(nm, 1.0, true, &mut ref_sites);
                }
            }
            _ => {}
        }
    }

    let decorators: Vec<DecoratorEntry> = match rel {
        Some(rel) if is_astro_endpoint_path(rel) => astro_exported_verbs(&nodes, src)
            .into_iter()
            .map(|(line, name)| DecoratorEntry {
                line,
                name,
                decorators: vec![ASTRO_ROUTE_DECORATOR.to_owned()],
            })
            .collect(),
        _ => Vec::new(),
    };

    Some(FileFacts {
        symbols,
        locales,
        alias: BTreeMap::new(),
        branches: Vec::new(),
        ref_sites,
        decorators,
        skeletons: Vec::new(),
        blocks: Vec::new(),
    })
}
