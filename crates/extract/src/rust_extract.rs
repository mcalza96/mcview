//! Rust extraction (T-RUST-04R): per-file facts from tree-sitter-rust,
//! behind the same `FileFacts` contract as Python and TypeScript. The kind
//! map is fixed by the ticket and lives here, as extractor data:
//!
//! * `function_item` / `function_signature_item` (free functions, `impl`
//!   methods, trait method declarations, `extern` signatures) → `function`,
//!   plain name, unqualified by the impl type;
//! * `struct_item` / `enum_item` / `trait_item` / `type_item` (type alias
//!   and associated types) / `union_item` → `type`;
//! * `const_item` / `static_item` → `type` (the ticket's map, verbatim).
//!
//! `impl` blocks and `mod` items are not symbols, nor are struct fields,
//! enum variants or macro definitions. Reference sites are calls (free,
//! path-qualified — last segment — and method calls — the field name) and
//! constructions of named types (`struct_expression`, plus tuple-struct
//! constructions, which parse as calls); type annotations, `impl` headers
//! and plain value uses are not sites under this map. Macro invocations are
//! not sites either: macros are not symbols in this map, so their names
//! would reference nothing. Branches mark conditional constructs
//! (`if`/`while`, `else if` is its own nested `if`) `cond#i` in walk order.
//! Attributes (`#[attr]`) on an item become that symbol's `decorators`
//! (last path segment, without `#![]`); only non-empty entries are emitted.
//! `alias` collects only renames with `as` (`use a::b::Y as Z` →
//! `Z → "Y"`, last segment of the path). A file that does not parse yields
//! empty facts — never a panic, never `None` — like the Python row.

use mcview_facts::{BranchMark, DecoratorEntry, FileFacts, LocaleScope, RefSite, SymbolFact};
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::Node;

fn text<'a>(node: Node, src: &'a str) -> &'a str {
    node.utf8_text(src.as_bytes()).unwrap_or("")
}

fn children_of<'a>(node: Node<'a>) -> Vec<Node<'a>> {
    (0..node.child_count())
        .filter_map(|i| node.child(i))
        .collect()
}

/// Preorder walk, children left to right.
fn walk<'a>(root: Node<'a>) -> Vec<Node<'a>> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        out.push(n);
        stack.extend(children_of(n).into_iter().rev());
    }
    out
}

fn line_of(node: Node) -> u32 {
    (node.start_position().row + 1) as u32
}

fn end_of(node: Node) -> u32 {
    (node.end_position().row + 1) as u32
}

/// Node kind → symbol kind (the ticket's map, kept here as data).
fn symbol_kind(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "function_item" | "function_signature_item" => "function",
        "struct_item" | "enum_item" | "trait_item" | "type_item" | "union_item" => "type",
        "const_item" | "static_item" => "type",
        _ => return None,
    })
}

fn is_function_node(kind: &str) -> bool {
    matches!(kind, "function_item" | "function_signature_item")
}

/// Last `::` segment of a path text.
fn last_segment(path: &str) -> String {
    path.rsplit("::").next().unwrap_or(path).trim().to_owned()
}

/// Bound identifiers of one pattern subtree. Type/variant heads
/// (`Some(x)`, `Point { .. }`, `Color::Red`), field names and path
/// patterns bind nothing; every other identifier (`x`, `mut x`,
/// `ref mut v`, shorthand fields, tuple/slice elements, `@` captures)
/// binds. A bare identifier pattern is counted as a binding — the
/// grammar cannot tell `n =>` from `None =>`, the same over-approximation
/// `names_of_pattern` makes on the TypeScript side.
fn pattern_names(node: Node, src: &str, out: &mut BTreeSet<String>) {
    match node.kind() {
        "identifier" | "shorthand_field_identifier" => {
            let t = text(node, src);
            if !t.is_empty() {
                out.insert(t.to_owned());
            }
        }
        "field_pattern" => {
            if let Some(p) = node.child_by_field_name("pattern") {
                pattern_names(p, src, out);
            }
        }
        "tuple_struct_pattern" | "struct_pattern" => {
            let head = node.child_by_field_name("type");
            for c in children_of(node) {
                if c.is_named() && Some(c) != head {
                    pattern_names(c, src, out);
                }
            }
        }
        "scoped_identifier" | "scoped_type_identifier" | "type_identifier" | "field_identifier" => {
        }
        _ => {
            for c in children_of(node) {
                if c.is_named() {
                    pattern_names(c, src, out);
                }
            }
        }
    }
}

/// Names bound in one function's own scope: its parameters (`self`
/// included) plus every `let` / `for` / `let`-condition / match-arm
/// pattern in its body, without descending into nested functions or
/// closures (their bindings are their own scope).
fn own_bound(fn_node: Node, src: &str) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    if let Some(params) = fn_node.child_by_field_name("parameters") {
        for p in children_of(params) {
            match p.kind() {
                "self_parameter" => {
                    out.insert("self".to_owned());
                }
                "parameter" => {
                    if let Some(pat) = p.child_by_field_name("pattern") {
                        pattern_names(pat, src, &mut out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut stack: Vec<Node> = children_of(fn_node);
    while let Some(n) = stack.pop() {
        match n.kind() {
            "function_item"
            | "function_signature_item"
            | "closure_expression"
            | "mod_item"
            | "impl_item"
            | "trait_item" => continue,
            "let_declaration" | "let_condition" | "for_expression" | "match_arm" => {
                if let Some(pat) = n.child_by_field_name("pattern") {
                    pattern_names(pat, src, &mut out);
                }
            }
            _ => {}
        }
        stack.extend(children_of(n));
    }
    out
}

/// The bare name a call refers to: identifier callee as written,
/// `a::b::f` by its last segment, `obj.f()` by the field name, through
/// turbofish (`generic_function`) and parentheses. Anything else
/// (indexing, a returned closure, …) names nothing we can key on.
fn callee_name(node: Node, src: &str) -> Option<String> {
    match node.kind() {
        "identifier" | "type_identifier" => Some(text(node, src).to_owned()),
        "scoped_identifier" => node
            .child_by_field_name("name")
            .map(|n| text(n, src).to_owned()),
        "field_expression" => node
            .child_by_field_name("field")
            .map(|n| text(n, src).to_owned()),
        "generic_function" => node
            .child_by_field_name("function")
            .and_then(|f| callee_name(f, src)),
        "parenthesized_expression" => children_of(node)
            .into_iter()
            .find(|c| c.is_named())
            .and_then(|c| callee_name(c, src)),
        _ => None,
    }
}

/// The named type a `struct_expression` constructs, by its last segment.
fn constructed_type(node: Node, src: &str) -> Option<String> {
    let name_node = node.child_by_field_name("name")?;
    match name_node.kind() {
        "type_identifier" => Some(text(name_node, src).to_owned()),
        "scoped_type_identifier" => name_node
            .child_by_field_name("name")
            .map(|n| text(n, src).to_owned()),
        _ => None,
    }
}

/// Attribute names carried by the `attribute_item` siblings immediately
/// preceding `node` (comments between attribute and item don't break it).
fn preceding_attributes(node: Node, src: &str) -> Vec<String> {
    let Some(parent) = node.parent() else {
        return Vec::new();
    };
    let siblings = children_of(parent);
    let Some(idx) = siblings.iter().position(|&s| s == node) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for sib in siblings[..idx].iter().rev() {
        match sib.kind() {
            "attribute_item" => {
                if let Some(attr) = children_of(*sib)
                    .into_iter()
                    .find(|c| c.is_named() && c.kind() == "attribute")
                {
                    if let Some(head) = children_of(attr).into_iter().find(|c| c.is_named()) {
                        let name = last_segment(text(head, src));
                        if !name.is_empty() {
                            names.push(name);
                        }
                    }
                }
            }
            "comment" => continue,
            _ => break,
        }
    }
    names.reverse();
    names
}

/// Extract one Rust source text into [`FileFacts`]. A text that does not
/// parse yields empty facts (the Python row's behaviour), never a panic.
pub fn extract_rust(src: &str) -> Option<FileFacts> {
    let language: tree_sitter::Language = tree_sitter_rust::LANGUAGE.into();
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&language).is_err() {
        return Some(FileFacts::default());
    }
    let Some(tree) = parser.parse(src, None) else {
        return Some(FileFacts::default());
    };
    let root = tree.root_node();
    if root.has_error() {
        return Some(FileFacts::default());
    }
    let nodes = walk(root);

    // Inventory, walk order.
    let mut symbols: Vec<SymbolFact> = Vec::new();
    let mut function_nodes: Vec<Node> = Vec::new();
    let mut symbol_nodes: Vec<Node> = Vec::new();
    for &n in &nodes {
        let Some(kind) = symbol_kind(n.kind()) else {
            continue;
        };
        let Some(name_node) = n.child_by_field_name("name") else {
            continue;
        };
        let name = text(name_node, src).to_owned();
        if name.is_empty() {
            continue;
        }
        symbol_nodes.push(n);
        if is_function_node(n.kind()) {
            function_nodes.push(n);
        }
        symbols.push(SymbolFact {
            name,
            kind: kind.to_owned(),
            line: line_of(n),
            end: end_of(n),
        });
    }

    // Lexical scope: one entry per function symbol, even when the set is
    // empty (the ticket's fixture expects `nuevo → {}`), sorted by
    // `(line, name)` through the map.
    let mut locales_map: BTreeMap<(u32, String), BTreeSet<String>> = BTreeMap::new();
    for &n in &function_nodes {
        let name = n
            .child_by_field_name("name")
            .map(|m| text(m, src).to_owned())
            .unwrap_or_default();
        locales_map.insert((line_of(n), name), own_bound(n, src));
    }
    let locales: Vec<LocaleScope> = locales_map
        .into_iter()
        .map(|((line, name), names)| LocaleScope {
            line,
            name,
            names: names.into_iter().collect(),
        })
        .collect();

    // Aliases: only renames with `as`; `alias[Z] = last segment of path`.
    let mut alias: BTreeMap<String, String> = BTreeMap::new();
    for &n in &nodes {
        if n.kind() != "use_declaration" {
            continue;
        }
        for sub in walk(n) {
            if sub.kind() != "use_as_clause" {
                continue;
            }
            let (Some(as_node), Some(path_node)) = (
                sub.child_by_field_name("alias"),
                sub.child_by_field_name("path"),
            ) else {
                continue;
            };
            alias.insert(
                text(as_node, src).to_owned(),
                last_segment(text(path_node, src)),
            );
        }
    }

    // Branches: one `cond#i` per `if`/`while` in walk order, by line.
    let mut cond = 0usize;
    let mut branches_map: BTreeMap<u32, String> = BTreeMap::new();
    for &n in &nodes {
        if matches!(n.kind(), "if_expression" | "while_expression") {
            branches_map.insert(line_of(n), format!("cond#{cond}"));
            cond += 1;
        }
    }
    let branches: Vec<BranchMark> = branches_map
        .into_iter()
        .map(|(line, mark)| BranchMark { line, mark })
        .collect();

    // Reference sites: calls and named-type constructions, walk order.
    let mut ref_sites: Vec<RefSite> = Vec::new();
    for &n in &nodes {
        let name = match n.kind() {
            "call_expression" => n
                .child_by_field_name("function")
                .and_then(|f| callee_name(f, src)),
            "struct_expression" => constructed_type(n, src),
            _ => None,
        };
        if let Some(name) = name {
            if !name.is_empty() {
                ref_sites.push(RefSite {
                    line: line_of(n),
                    name,
                    fuerza: 1.0,
                    lexico: true,
                });
            }
        }
    }

    // Decorators from preceding attributes; only non-empty entries.
    let mut decorators: Vec<DecoratorEntry> = Vec::new();
    for (&n, sym) in symbol_nodes.iter().zip(symbols.iter()) {
        let attrs = preceding_attributes(n, src);
        if !attrs.is_empty() {
            decorators.push(DecoratorEntry {
                line: sym.line,
                name: sym.name.clone(),
                decorators: attrs,
            });
        }
    }
    decorators.sort_by(|a, b| (a.line, &a.name).cmp(&(b.line, &b.name)));

    Some(FileFacts {
        symbols,
        locales,
        alias,
        branches,
        ref_sites,
        decorators,
    })
}
