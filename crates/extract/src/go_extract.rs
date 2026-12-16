//! Go extraction (T-RUST-19AL): per-file facts from tree-sitter-go,
//! behind the same `FileFacts` contract as Python, TypeScript and Rust.
//! The kind map lives here, as extractor data:
//!
//! * `function_declaration` without a receiver and `method_declaration`
//!   (a `func` with a receiver list, pointer or value) → `function`,
//!   plain name, unqualified by the receiver type;
//! * `type_spec` and `type_alias` (`struct`, `interface` and alias
//!   declarations alike) → `type`;
//! * package-level `var_spec`/`const_spec` (inside a top-level
//!   `var`/`const` declaration, alone or in a group) → `type` (the
//!   Rust row's precedent: `const`/`static` items are `type` too).
//!
//! A `method_declaration` additionally leaves a `MethodOwner` row
//! (`line`/`name` locate the symbol, `owner` is the receiver's base
//! type with `*` and qualification stripped: `*Server` → `Server`).
//! Exported in Go means the name starts with an uppercase letter: every
//! exported top-level name travels in `named_exports` (the TypeScript
//! row's signal, reused so the homonym view counts exported Go functions
//! the same way).
//!
//! Imports are the file's static bindings by LOCAL name: the default
//! name is the path's last segment (`"fmt"` → `fmt`,
//! `"example.com/m"` → `m`). An explicit name overrides it
//! (`import f "fmt"` → local `f`); `.` and `_` keep their spelling as
//! the local key with the same marker as the imported name. Only a real
//! rename lands in `alias` (`f` → `"fmt"`), like the Rust row's `as`.
//!
//! Reference sites are calls: a bare `F(…)` is lexical (weight `1.0`,
//! like Python's), a `pkg.F(…)` / `x.M(…)` selector carries the field
//! name at attribute weight (`0.25`, `lexico` false) with the written
//! `operand.field` as its path. A bare identifier or selector passed as
//! a call argument (`http.HandleFunc("/", h)`, `sort.Slice(x, less)`)
//! is a function used as a value and counts as a use, with the same
//! weights (T-RUST-19AM). A grammar `ERROR` node never discards
//! the file: extraction proceeds over the recovered tree exactly like
//! the Rust row (T-RUST-04Q3), and an unparseable text yields empty
//! facts — never a panic, never `None` (the panic barrier in
//! `lib.rs` covers the rest).
//!
//! Every function symbol carries its `skeleton` (the body's top-level
//! statement shapes with names and literals erased, `None` without a
//! body), the same transport the TypeScript and Rust rows share
//! (T-RUST-04S); the consumer applies its own minimum-statements rule.
//! Branches mark `if`/`for` constructs `cond#i` in walk order, the Rust
//! row's shape.

use mcview_facts::{
    BranchMark, FileFacts, ImportBinding, LocaleScope, MethodOwner, RefSite, SkeletonEntry,
    SymbolFact,
};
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

/// Exported in Go: the name starts with an uppercase letter.
fn is_exported(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_uppercase())
}

/// The import path with its quotes stripped (`"fmt"` → `fmt`).
fn unquote(path: &str) -> String {
    let t = path.trim();
    let t = t.strip_prefix('"').unwrap_or(t);
    let t = t.strip_suffix('"').unwrap_or(t);
    let t = t.strip_prefix('`').unwrap_or(t);
    let t = t.strip_suffix('`').unwrap_or(t);
    t.to_owned()
}

/// The default local name of an import: the path's last segment.
fn default_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_owned()
}

/// The receiver's owner type: the first parameter's type with `*`,
/// qualification and generic arguments stripped (`*Server` → `Server`,
/// `pkg.T[X]` → `T`).
fn receiver_owner(recv: Node, src: &str) -> String {
    let param = (0..recv.child_count())
        .filter_map(|i| recv.child(i))
        .find(|c| c.kind() == "parameter_declaration");
    let Some(param) = param else {
        return String::new();
    };
    let Some(ty) = param.child_by_field_name("type") else {
        return String::new();
    };
    let mut t = text(ty, src).trim().to_owned();
    t = t.trim_start_matches('*').trim_start().to_owned();
    if let Some(idx) = t.find('[') {
        t.truncate(idx);
    }
    t.rsplit('.').next().unwrap_or("").trim().to_owned()
}

/// Declared names of one `parameter_declaration` (possibly several:
/// `a, b int`): the named `identifier` children.
fn param_names(decl: Node, src: &str) -> Vec<(u32, String)> {
    (0..decl.child_count())
        .filter_map(|i| decl.child(i))
        .filter(|c| c.kind() == "identifier")
        .map(|c| (line_of(c), text(c, src).to_owned()))
        .collect()
}

/// Direct `identifier` children of a node (one `var a, b int`, one
/// `x, y := …` left-hand side).
fn direct_idents(node: Node, src: &str) -> Vec<(u32, String)> {
    (0..node.child_count())
        .filter_map(|i| node.child(i))
        .filter(|c| c.kind() == "identifier")
        .map(|c| (line_of(c), text(c, src).to_owned()))
        .collect()
}

/// Bound names inside one function/method body, in walk order:
/// parameters, named results, and declared names (`var` specs, `:=`
/// left-hand sides, `range` left-hand sides). Nested function literals
/// open their own scope and are skipped, like the other rows' scope
/// rules.
fn bound_names(func: Node, src: &str) -> BTreeSet<(u32, String)> {
    let mut out: BTreeSet<(u32, String)> = BTreeSet::new();
    let mut stack = vec![func];
    let mut first = true;
    while let Some(n) = stack.pop() {
        if !first && n.kind() == "func_literal" {
            continue;
        }
        first = false;
        match n.kind() {
            "parameter_list" => {
                for c in children_of(n) {
                    if c.kind() == "parameter_declaration" {
                        out.extend(param_names(c, src));
                    }
                }
            }
            "var_spec" | "const_spec" => {
                out.extend(direct_idents(n, src));
            }
            "short_var_declaration" => {
                if let Some(lhs) = children_of(n).into_iter().find(|c| c.is_named()) {
                    out.extend(direct_idents(lhs, src));
                }
            }
            "range_clause" => {
                if let Some(left) = n.child_by_field_name("left") {
                    for w in walk(left) {
                        if w.kind() == "identifier" {
                            out.insert((line_of(w), text(w, src).to_owned()));
                        }
                    }
                }
            }
            _ => {}
        }
        stack.extend(children_of(n));
    }
    out
}

/// Kind-only shape of a node down to a fixed depth — never text, so
/// identifiers, literals and types are erased and two functions with
/// the same shape share their skeleton. Same transport as the
/// TypeScript row.
fn go_shape(node: Node, depth: u8) -> String {
    if depth >= 3 || !node.is_named() {
        return node.kind().to_owned();
    }
    let kids: Vec<Node> = children_of(node)
        .into_iter()
        .filter(|c| c.is_named())
        .collect();
    if kids.is_empty() {
        node.kind().to_owned()
    } else {
        format!(
            "{}({})",
            node.kind(),
            kids.iter()
                .map(|c| go_shape(*c, depth + 1))
                .collect::<Vec<_>>()
                .join(",")
        )
    }
}

/// The `|`-joined shapes of a function body's top-level statements.
/// `None` without a body; `Some("")` for an empty body (falsy
/// downstream, like the other rows).
fn go_skeleton(func: Node) -> Option<String> {
    let body = func.child_by_field_name("body")?;
    Some(
        children_of(body)
            .into_iter()
            .filter(|c| c.is_named())
            .map(|s| go_shape(s, 0))
            .collect::<Vec<_>>()
            .join("|"),
    )
}

/// The file's package name (`package server` → `server`): the
/// `package_clause` straight under the `source_file`. Empty when the
/// text declares none (unparseable). It travels in every symbol's
/// `module` so the graph knows the package without rereading the
/// source (T-RUST-19AM: package = directory, same-package visibility).
fn package_of(root: Node, src: &str) -> String {
    children_of(root)
        .into_iter()
        .find(|c| c.kind() == "package_clause")
        .and_then(|clause| {
            children_of(clause)
                .into_iter()
                .find(|c| c.is_named())
                .map(|c| text(c, src).to_owned())
        })
        .unwrap_or_default()
}

/// Extract one Go source text into [`FileFacts`]. A text the grammar
/// does not parse yields empty facts, never a panic.
pub fn extract_go(src: &str) -> Option<FileFacts> {
    let language: tree_sitter::Language = tree_sitter_go::LANGUAGE.into();
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&language).is_err() {
        return Some(FileFacts::default());
    }
    let Some(tree) = parser.parse(src, None) else {
        return Some(FileFacts::default());
    };
    let root = tree.root_node();
    let nodes = walk(root);
    let package = package_of(root, src);

    // Symbols: functions, methods (+owner), types, package-level
    // vars/consts. A `var_spec` is a symbol only at the top level
    // (parent `var`/`const` declaration straight under the file):
    // locals travel in `locales` instead.
    let mut symbols: Vec<SymbolFact> = Vec::new();
    let mut method_owners: Vec<MethodOwner> = Vec::new();
    let mut named_exports: Vec<String> = Vec::new();
    let mut bodies: BTreeMap<(u32, String), Node> = BTreeMap::new();
    for &n in &nodes {
        match n.kind() {
            "function_declaration" => {
                let Some(name_node) = n.child_by_field_name("name") else {
                    continue;
                };
                let name = text(name_node, src).to_owned();
                symbols.push(SymbolFact {
                    name: name.clone(),
                    kind: "function".to_owned(),
                    line: line_of(n),
                    end: end_of(n),
                    module: package.clone(),
                });
                bodies.insert((line_of(n), name.clone()), n);
                if is_exported(&name) && !named_exports.contains(&name) {
                    named_exports.push(name);
                }
            }
            "method_declaration" => {
                let Some(name_node) = n.child_by_field_name("name") else {
                    continue;
                };
                let name = text(name_node, src).to_owned();
                let owner = n
                    .child_by_field_name("receiver")
                    .map(|r| receiver_owner(r, src))
                    .unwrap_or_default();
                symbols.push(SymbolFact {
                    name: name.clone(),
                    kind: "function".to_owned(),
                    line: line_of(n),
                    end: end_of(n),
                    module: package.clone(),
                });
                if !owner.is_empty() {
                    method_owners.push(MethodOwner {
                        line: line_of(n),
                        name: name.clone(),
                        owner,
                    });
                }
                bodies.insert((line_of(n), name.clone()), n);
                if is_exported(&name) && !named_exports.contains(&name) {
                    named_exports.push(name);
                }
            }
            "type_spec" | "type_alias" => {
                let Some(name_node) = n.child_by_field_name("name") else {
                    continue;
                };
                let name = text(name_node, src).to_owned();
                symbols.push(SymbolFact {
                    name: name.clone(),
                    kind: "type".to_owned(),
                    line: line_of(name_node),
                    end: end_of(name_node),
                    module: package.clone(),
                });
                if is_exported(&name) && !named_exports.contains(&name) {
                    named_exports.push(name);
                }
            }
            "var_spec" | "const_spec" => {
                // Nivel de paquete: el padre es `var`/`const` directo o
                // a través de `var_spec_list` (`var ( … )` en grupo).
                let mut top = false;
                let mut up = n.parent();
                if up.is_some_and(|p| p.kind() == "var_spec_list") {
                    up = up.and_then(|p| p.parent());
                }
                if up.is_some_and(|p| {
                    matches!(p.kind(), "var_declaration" | "const_declaration")
                        && p.parent().is_some_and(|g| g.kind() == "source_file")
                }) {
                    top = true;
                }
                if !top {
                    continue;
                }
                for (line, name) in direct_idents(n, src) {
                    symbols.push(SymbolFact {
                        name: name.clone(),
                        kind: "type".to_owned(),
                        line,
                        end: line,
                        module: package.clone(),
                    });
                    if is_exported(&name) && !named_exports.contains(&name) {
                        named_exports.push(name);
                    }
                }
            }
            _ => {}
        }
    }
    // Tightest-first (stable), like the other rows.
    symbols.sort_by_key(|s| s.end - s.line);

    // Locales: bound names per function/method, by `(line, name)`.
    let mut locales: Vec<LocaleScope> = Vec::new();
    for s in symbols.iter().filter(|s| s.kind == "function") {
        if let Some(&node) = bodies.get(&(s.line, s.name.clone())) {
            let names: BTreeSet<String> = bound_names(node, src)
                .into_iter()
                .map(|(_, name)| name)
                .collect();
            locales.push(LocaleScope {
                line: s.line,
                name: s.name.clone(),
                names: names.into_iter().collect(),
            });
        }
    }
    locales.sort_by(|a, b| (a.line, &a.name).cmp(&(b.line, &b.name)));

    // Imports: static bindings by local name; renames in `alias`.
    let mut alias: BTreeMap<String, String> = BTreeMap::new();
    let mut imports: BTreeMap<String, ImportBinding> = BTreeMap::new();
    for &n in &nodes {
        if n.kind() != "import_spec" {
            continue;
        }
        let Some(path_node) = n.child_by_field_name("path") else {
            continue;
        };
        let path = unquote(text(path_node, src));
        if path.is_empty() {
            continue;
        }
        let default = default_name(&path);
        let local = match n.child_by_field_name("name") {
            None => default.clone(),
            Some(name_node) => match name_node.kind() {
                "package_identifier" => text(name_node, src).to_owned(),
                "dot" => ".".to_owned(),
                "blank_identifier" => "_".to_owned(),
                _ => text(name_node, src).to_owned(),
            },
        };
        if local.is_empty() {
            continue;
        }
        if local != default && local != "." && local != "_" {
            alias.insert(local.clone(), default.clone());
        }
        let imported = if local == "." || local == "_" {
            local.clone()
        } else {
            default
        };
        imports.insert(
            local,
            ImportBinding {
                imported,
                spec: path,
            },
        );
    }

    // Reference sites: calls in walk order.
    let mut ref_sites: Vec<RefSite> = Vec::new();
    for &n in &nodes {
        if n.kind() != "call_expression" {
            continue;
        }
        let Some(fun) = n.child_by_field_name("function") else {
            continue;
        };
        match fun.kind() {
            "identifier" => {
                ref_sites.push(RefSite {
                    line: line_of(fun),
                    name: text(fun, src).to_owned(),
                    fuerza: 1.0,
                    lexico: true,
                    path: String::new(),
                });
            }
            "selector_expression" => {
                let (Some(operand), Some(field)) = (
                    fun.child_by_field_name("operand"),
                    fun.child_by_field_name("field"),
                ) else {
                    continue;
                };
                ref_sites.push(RefSite {
                    line: line_of(fun),
                    name: text(field, src).to_owned(),
                    fuerza: 0.25,
                    lexico: false,
                    path: format!("{}.{}", text(operand, src), text(field, src)),
                });
            }
            _ => {}
        }
        // Functions used as values count as uses (T-RUST-19AM):
        // `http.HandleFunc("/", h)` or `sort.Slice(x, less)` keep `h`
        // and `less` alive. Bare identifiers travel lexical (locals
        // still shadow them downstream); selectors travel with their
        // written path, like calls.
        if let Some(args) = n.child_by_field_name("arguments") {
            for arg in children_of(args).into_iter().filter(|c| c.is_named()) {
                match arg.kind() {
                    "identifier" => {
                        ref_sites.push(RefSite {
                            line: line_of(arg),
                            name: text(arg, src).to_owned(),
                            fuerza: 1.0,
                            lexico: true,
                            path: String::new(),
                        });
                    }
                    "selector_expression" => {
                        let (Some(operand), Some(field)) = (
                            arg.child_by_field_name("operand"),
                            arg.child_by_field_name("field"),
                        ) else {
                            continue;
                        };
                        ref_sites.push(RefSite {
                            line: line_of(arg),
                            name: text(field, src).to_owned(),
                            fuerza: 0.25,
                            lexico: false,
                            path: format!("{}.{}", text(operand, src), text(field, src)),
                        });
                    }
                    _ => {}
                }
            }
        }
    }

    // Branches: one `cond#i` per `if`/`for` in walk order, by line.
    let mut cond = 0usize;
    let mut branches_map: BTreeMap<u32, String> = BTreeMap::new();
    for &n in &nodes {
        if matches!(n.kind(), "if_statement" | "for_statement") {
            branches_map.insert(line_of(n), format!("cond#{cond}"));
            cond += 1;
        }
    }
    let branches: Vec<BranchMark> = branches_map
        .into_iter()
        .map(|(line, mark)| BranchMark { line, mark })
        .collect();

    // Skeletons, one per function symbol in walk order.
    let skeletons: Vec<SkeletonEntry> = symbols
        .iter()
        .filter(|s| s.kind == "function")
        .map(|s| {
            let skeleton = bodies
                .get(&(s.line, s.name.clone()))
                .and_then(|n| go_skeleton(*n));
            SkeletonEntry {
                line: s.line,
                name: s.name.clone(),
                skeleton,
            }
        })
        .collect();

    Some(FileFacts {
        symbols,
        locales,
        alias,
        branches,
        ref_sites,
        decorators: Vec::new(),
        skeletons,
        blocks: Vec::new(),
        default_exports: Vec::new(),
        named_exports,
        strings: Vec::new(),
        is_module: false,
        imports,
        ambient: Vec::new(),
        reexports: Vec::new(),
        impl_methods: Vec::new(),
        method_owners,
        cfg_conds: Vec::new(),
        macro_uses: Vec::new(),
        waits: Vec::new(),
        suspense: Vec::new(),
        directive: String::new(),
    })
}
