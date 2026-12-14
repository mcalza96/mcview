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

use mcview_facts::{FileFacts, LocaleScope, RefSite, SymbolFact};
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::Node;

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

/// T-RUST-18M: `import("<literal>")` call? Returns the literal when the call
/// has exactly one argument and it is a plain relative string literal.
/// Anything else — an identifier, a template, concatenation, a bare or
/// absolute specifier — is not a resolvable module use: no site, fail closed
/// (a non-literal `import()` revives nothing).
fn dynamic_import_literal(node: Node, src: &str) -> Option<String> {
    if node.kind() != "call_expression" {
        return None;
    }
    let f = node.child_by_field_name("function")?;
    if f.kind() != "import" {
        return None;
    }
    let args = node.child_by_field_name("arguments")?;
    let mut paseo = args.walk();
    let mut named = args.named_children(&mut paseo);
    let unico = match (named.next(), named.next()) {
        (Some(solo), None) => solo,
        _ => return None,
    };
    if unico.kind() != "string" {
        return None;
    }
    let t = text(unico, src);
    let lit = t
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| t.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))?;
    if lit.starts_with("./") || lit.starts_with("../") {
        Some(lit.to_owned())
    } else {
        None
    }
}

/// T-RUST-18M: the name this `export_statement` default-exports, if any.
/// Covered forms: `export default function F` / `class C` / `interface I`
/// (the anonymous `default` token plus a named declaration); `export default
/// F;` (the token plus an identifier value); `export { F as default };` (no
/// token, the alias spells `default`). Anonymous defaults (`export default
/// () => …`), plain exports and re-exports from another file (`export … from
/// "…"`: the name lives elsewhere) yield nothing.
fn default_exported_name(node: Node, src: &str) -> Option<String> {
    if node.kind() != "export_statement" {
        return None;
    }
    // `export … from "…"` re-exports another file's names, never this one's.
    if node.child_by_field_name("source").is_some() {
        return None;
    }
    let mut without_token: Option<String> = None;
    for k in children_of(node) {
        if !k.is_named() {
            if k.kind() == "default" {
                if let Some(d) = node.child_by_field_name("declaration") {
                    return d
                        .child_by_field_name("name")
                        .map(|n| text(n, src).to_owned())
                        .filter(|s| !s.is_empty());
                }
                if let Some(v) = node.child_by_field_name("value") {
                    if v.kind() == "identifier" {
                        let t = text(v, src).to_owned();
                        return Some(t).filter(|s| !s.is_empty());
                    }
                    return None;
                }
                return None;
            }
            continue;
        }
        if k.kind() == "export_clause" {
            for h in children_of(k) {
                if h.kind() == "export_specifier"
                    && h.child_by_field_name("alias")
                        .is_some_and(|a| text(a, src) == "default")
                    && without_token.is_none()
                {
                    without_token = h
                        .child_by_field_name("name")
                        .map(|n| text(n, src).to_owned())
                        .filter(|s| !s.is_empty());
                }
            }
        }
    }
    without_token
}

/// T-RUST-18M: the object pattern receiving this `import()` call's result, if
/// it is the simple one (`const { A } = await import("./x")` → the pattern).
/// Only one transparent wrapper is unwrapped (`await`); anything else — no
/// declarator, a non-pattern name, a nested pattern — is not the simple
/// pattern and yields nothing.
fn import_result_pattern(call: Node) -> Option<Node> {
    let via_await = call
        .parent()
        .filter(|p| p.kind() == "await_expression")
        .unwrap_or(call);
    let decl = via_await.parent()?;
    if decl.kind() != "variable_declarator" {
        return None;
    }
    let value = decl.child_by_field_name("value")?;
    if value != via_await {
        return None;
    }
    let name = decl.child_by_field_name("name")?;
    (name.kind() == "object_pattern").then_some(name)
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
    // T-RUST-18M: what this file default-exports, in walk order.
    let mut default_exports: Vec<String> = Vec::new();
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
            // T-RUST-18M: `import("<relativa>")` counts as a use of the module
            // and of its default export. The literal travels in `path` (the
            // only row that fills it besides Rust); the graph resolves it
            // against the caller. The name stays empty: no bare name is read
            // here, so the generic by-name pass finds nothing for this site.
            "call_expression" => {
                if let Some(lit) = dynamic_import_literal(n, src) {
                    ref_sites.push(RefSite {
                        line: (n.start_position().row + 1) as u32,
                        name: String::new(),
                        fuerza: 1.0,
                        lexico: true,
                        path: lit,
                    });
                    // …and the simply-destructured names count as uses of the
                    // module's named exports. Non-lexical: the names ARE bound
                    // in the caller's scope, and a lexical site would die to
                    // the scope trim (imports bind through, like statics).
                    if let Some(pat) = import_result_pattern(n) {
                        for h in children_of(pat) {
                            if h.kind() == "shorthand_property_identifier_pattern" {
                                ref_sites.push(RefSite {
                                    line: (h.start_position().row + 1) as u32,
                                    name: text(h, src).to_owned(),
                                    fuerza: 1.0,
                                    lexico: false,
                                    path: String::new(),
                                });
                            }
                        }
                    }
                }
            }
            "export_statement" => {
                if let Some(nm) = default_exported_name(n, src) {
                    default_exports.push(nm);
                }
            }
            _ => {}
        }
    }

    Some(FileFacts {
        symbols,
        locales,
        alias: BTreeMap::new(),
        branches: Vec::new(),
        ref_sites,
        decorators: Vec::new(),
        skeletons: Vec::new(),
        blocks: Vec::new(),
        default_exports,
    })
}
