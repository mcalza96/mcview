//! Rust extraction (T-RUST-04R): per-file facts from tree-sitter-rust,
//! behind the same `FileFacts` contract as Python and TypeScript. The kind
//! map is fixed by the ticket and lives here, as extractor data:
//!
//! * `function_item` / `function_signature_item` (free functions, `impl`
//!   methods, trait method declarations, `extern` signatures) → `function`,
//!   plain name, unqualified by the impl type;
//! * `macro_definition` (`macro_rules!` definitions, invocable by name) →
//!   `function` too (the public kind map is stable; the graph tells a
//!   `macro_rules!` from a `fn` by reading the declaration line, and only
//!   then does a macro invocation resolve solely to macros);
//! * `struct_item` / `enum_item` / `trait_item` / `type_item` (type alias
//!   and associated types) / `union_item` → `type`;
//! * `const_item` / `static_item` → `type` (the ticket's map, verbatim).
//!
//! `impl` blocks and `mod` items are not symbols, nor are struct fields
//! or enum variants. Reference sites are calls (free,
//! path-qualified and method calls — the field name), constructions of
//! named types (`struct_expression`, plus tuple-struct constructions,
//! which parse as calls), every binding a `use`/`pub use` introduces
//! (`use a::b::Y as Z` is a site for `Z`, `pub use` re-exports keep their
//! definition alive through the module-level site), qualified
//! `a::b::f(` calls inside macro bodies (e.g. the `super::real::cita`
//! inside `format!`, whose tokens the grammar does not parse as
//! expressions), every bare identifier the same macro bodies mention
//! (T-RUST-04Q2 T1: noisier than parsed code, so carried weak at 0.25 and
//! left to the 04P cascade — same-file resolves firm, the ambiguous rest
//! never becomes a firm edge), a macro invocation (`nombre!{...}`) is
//! itself a use of the defined macro (T-RUST-19AE (b)), the qualified
//! `a::b::f(` calls and the bare `f(` calls (T-RUST-19EG) in the invoked
//! `macro_rules!` body count as use at the invocation site (T-RUST-19AE
//! (a): a defined-never-invoked macro revives nothing), and every name
//! in expression position
//! (T-RUST-04Q2 T0: `for x in CONST`, `.unwrap_or(CONST)` — definitions,
//! bindings, type annotations, `use` paths, attributes and macro interiors
//! never are). Method calls through the trait the
//! receiver indicates (T-RUST-04Q2 T2: `self` in `impl Trait` / `trait`,
//! a generic- or `dyn Trait`-typed parameter) carry the trait-qualified
//! path, consumed like any path. Type annotations and `impl` headers are
//! not sites under this map. Branches mark the arms of every `if` with the
//! Python row's `<if line>#si|no` (see `if_branches` in `lib.rs`).
//! Attributes (`#[attr]`) on an item become that symbol's `decorators`
//! (last path segment, without `#![]`); only non-empty entries are emitted.
//! Symbols and sites inside a `#[cfg(test)]` scope additionally carry the
//! `test` decorator (T-RUST-04Q), so the bridge can treat test code as use
//! without the extractor knowing any config. `alias` collects only renames
//! with `as` (`use a::b::Y as Z` → `Z → "Y"`, last segment of the path).
//!
//! T-RUST-04S fingerprints (this file, never the bridge): every function
//! symbol carries its `skeleton` (the body's shape with names and literals
//! erased, `None` without a body) and its nested `blocks` (control bodies
//! and closure bodies with their label). Both share one shape language.
//!
//! T-RUST-04Q resolution (this file, never the bridge): every symbol
//! carries its qualified defining `module` (crate-rooted:
//! `relay_engine::lanzador::real` for
//! `crates/relay-engine/src/lanzador/real.rs`; the crate name is the
//! `crates/<dir>` with `-` read as `_`, like `rustc`, which is the
//! `[package] name` when the dir matches it) and every site carries the
//! resolved qualified `path` of what the written path names:
//! `super::` drops one caller module per level, `self::` is the caller
//! module itself (file stem and inline `mod`s included), `crate::` is
//! the crate root, a leading segment naming the own crate is the root
//! too, an imported head is substituted from the file's `use` map, a
//! head naming a declared child `mod` walks down, and anything else is
//! kept as written (external crate). Unresolvable per-file shapes
//! (bare unknown names, `super::` past the root) resolve to `""`, and
//! the consumer falls back to the bare name — never a panic, never
//! `None`. A grammar `ERROR` node somewhere in the file (T-RUST-04Q3:
//! the pinned grammar chokes on a local named `raw`, among others) no
//! longer discards the whole file: extraction proceeds over the
//! recovered tree and the `ERROR` subtree simply matches no arm —
//! discarding was turning one bad binding into a file with no facts at
//! all, absolute cross-crate calls included.

use crate::children_of;
use mcview_facts::{blank_strings_and_comments, BlockEntry, CfgCond, DeclField, DecoratorEntry, DeferredReceiver, FileFacts, FnReturn, ImplHeader, ImplMethod, is_macro_noise, LocaleScope, macro_bare_calls, MacroUse, MethodOwner, PatternReceiver, PY_IMPORT_STMT_ORIGIN, ReceiverStep, RefSite, SkeletonEntry, StringLit, SymbolFact, TypeAlias};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use tree_sitter::{Node, Point};

pub(crate) fn text<'a>(node: Node, src: &'a str) -> &'a str {
    node.utf8_text(src.as_bytes()).unwrap_or("")
}

pub(crate) fn line_of(node: Node) -> u32 {
    (node.start_position().row + 1) as u32
}

fn end_of(node: Node) -> u32 {
    (node.end_position().row + 1) as u32
}

/// Node kind → symbol kind (the ticket's map, kept here as data).
fn symbol_kind(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "function_item" | "function_signature_item" => "function",
        "macro_definition" => "function",
        "struct_item" | "enum_item" | "trait_item" | "type_item" | "union_item" => "type",
        "const_item" | "static_item" => "type",
        _ => return None,
    })
}

fn is_function_node(kind: &str) -> bool {
    matches!(kind, "function_item" | "function_signature_item")
}

/// T-RUST-19W: un ítem bien formado cuyo subárbol no contiene errores
/// (`!has_error`) sigue contando como uso aunque un `ERROR` grueso de
/// recuperación lo envuelva (la gramática fija a veces traga el archivo
/// entero bajo la raíz `ERROR`, como el `raw` de `markov.rs`): solo lo
/// roto alrededor sigue suprimido. Contenedores incluidos (`impl`/`mod`
/// intactos cobijan ítems intactos); `use`/atributos/token-trees nunca
/// resetean (sus sitios vienen de sus propios brazos).
fn is_intact_item(node: Node) -> bool {
    matches!(
        node.kind(),
        "function_item"
            | "function_signature_item"
            | "const_item"
            | "static_item"
            | "struct_item"
            | "enum_item"
            | "trait_item"
            | "type_item"
            | "union_item"
            | "impl_item"
            | "mod_item"
    ) && !node.has_error()
}

/// Last `::` segment of a path text.
fn last_segment(path: &str) -> String {
    path.rsplit("::").next().unwrap_or(path).trim().to_owned()
}

/// Inner text of a `string_literal` / `raw_string_literal` node: quotes
/// and prefixes stripped, escapes kept raw (T-RUST-17B: matching reads
/// the literal as written). `None` when the node is not a closed literal
/// (error recovery). Byte strings (`b".."`, `br".."`) strip the `b` first.
fn string_value(raw: &str) -> Option<String> {
    let mut s = raw;
    if let Some(rest) = s.strip_prefix('b') {
        s = rest;
    }
    if let Some(rest) = s.strip_prefix('r') {
        let hashes = rest.chars().take_while(|&c| c == '#').count();
        let mut body = rest[hashes..].strip_prefix('"')?;
        for _ in 0..hashes {
            body = body.strip_suffix('#')?;
        }
        body = body.strip_suffix('"')?;
        return Some(body.to_owned());
    }
    let body = s.strip_prefix('"')?.strip_suffix('"')?;
    Some(body.to_owned())
}

/// Bound identifiers of one pattern subtree. Type/variant heads
/// (`Some(x)`, `Point { .. }`, `Color::Red`), field names and path
/// patterns bind nothing; every other identifier (`x`, `mut x`,
/// `ref mut v`, shorthand fields, tuple/slice elements, `@` captures)
/// binds. A bare identifier pattern is counted as a binding — the
/// grammar cannot tell `n =>` from `None =>`, the same over-approximation
/// `names_of_pattern` makes on the TypeScript side.
fn pattern_names(node: Node, src: &str, out: &mut BTreeSet<String>) {
    // T-RUST-04Q4: en la gramática 0.23.2 el nodo `match_pattern` incluye
    // la guarda tras el `if` anónimo (`Some(et) if CLAVES.contains(&et)`):
    // recorrerla ligaba los identificadores de la guarda como si fueran
    // variables del patrón, y el grafo recortaba el sitio de la constante.
    // La guarda no liga nada: se corta en el `if`.
    if node.kind() == "match_pattern" {
        for c in children_of(node) {
            if !c.is_named() && c.kind() == "if" {
                break;
            }
            if c.is_named() {
                pattern_names(c, src, out);
            }
        }
        return;
    }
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

/// Names bound by one pattern, `pattern_names` plus the shorthand struct
/// fields (`Punto { x, .. }` binds `x`): `pattern_names` only recurses
/// into a `field_pattern`'s `pattern` child, and the shorthand form has
/// none —its `name` child is the binding itself.
fn pattern_bound_names(node: Node, src: &str) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    pattern_names(node, src, &mut out);
    for sub in crate::walk_nodes(node) {
        if sub.kind() == "shorthand_field_identifier" {
            let t = text(sub, src);
            if !t.is_empty() {
                out.insert(t.to_owned());
            }
        }
    }
    out
}

/// T-RUST-19EF: names bound by one closure's parameters. `|x|` leaves the
/// pattern loose under `closure_parameters`; `|x: T|` wraps it in a
/// `parameter` whose `pattern` field holds it. Both go through
/// `pattern_bound_names`, so tuples and struct patterns bind their
/// fields too.
fn closure_bound_names(clo: Node, src: &str) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    let Some(params) = clo
        .child_by_field_name("parameters")
        .or_else(|| children_of(clo).into_iter().find(|c| c.kind() == "closure_parameters"))
    else {
        return out;
    };
    for c in children_of(params) {
        if !c.is_named() {
            continue;
        }
        if c.kind() == "parameter" {
            if let Some(pat) = c.child_by_field_name("pattern") {
                out.extend(pattern_bound_names(pat, src));
            }
        } else {
            out.extend(pattern_bound_names(c, src));
        }
    }
    out
}

/// T-RUST-19EF: whether the bare `name` at `node` is a variable bound by
/// an enclosing closure —its parameter, or a `let` inside the closure
/// (keyed by the enclosing block node id, from the let's end byte to the
/// block's end)— instead of a use of the homonymous symbol. The climb
/// stops at a `function_item`: a nested function's names are its own, and
/// it never captures the closure's variables. Computed once per closure
/// and per let block (see the call site) and reused by every site.
fn closure_shadowed(
    node: Node,
    name: &str,
    parents: &HashMap<usize, Node>,
    closure_bound: &HashMap<usize, BTreeSet<String>>,
    let_bound: &HashMap<usize, BTreeMap<String, usize>>,
) -> bool {
    if closure_bound.is_empty() && let_bound.is_empty() {
        return false;
    }
    let pos = node.start_byte();
    let mut cur = node;
    while let Some(p) = parent_in(cur, parents) {
        match p.kind() {
            "function_item" => break,
            "closure_expression" => {
                if closure_bound
                    .get(&p.id())
                    .is_some_and(|s| s.contains(name))
                {
                    return true;
                }
            }
            _ => {}
        }
        if matches!(p.kind(), "block" | "closure_expression") {
            if let Some(by_name) = let_bound.get(&p.id()) {
                if by_name.get(name).is_some_and(|&lo| pos >= lo) {
                    return true;
                }
            }
        }
        cur = p;
    }
    false
}

/// T-RUST-19EU: nombres que liga una función con la posición desde la que
/// ligan (parámetros: desde su patrón; `let`: desde el fin de su
/// declaración, así el lado derecho de `let x = x()` todavía nombra al
/// símbolo; `for`/brazo de `match`: desde el cuerpo). Sin bajar a
/// funciones, clausuras ni módulos anidados, como `own_bound`.
fn bound_positions(fn_node: Node, src: &str) -> BTreeMap<String, usize> {
    fn registrar(out: &mut BTreeMap<String, usize>, pat: Node, desde: usize, src: &str) {
        let mut nombres = BTreeSet::new();
        pattern_names(pat, src, &mut nombres);
        for nombre in nombres {
            let entrada = out.entry(nombre).or_insert(desde);
            if desde < *entrada {
                *entrada = desde;
            }
        }
    }
    let mut out: BTreeMap<String, usize> = BTreeMap::new();
    if let Some(params) = fn_node.child_by_field_name("parameters") {
        for p in children_of(params) {
            match p.kind() {
                "self_parameter" => {
                    out.entry("self".to_owned())
                        .or_insert_with(|| p.end_byte());
                }
                "parameter" => {
                    if let Some(pat) = p.child_by_field_name("pattern") {
                        let desde = pat.end_byte();
                        registrar(&mut out, pat, desde, src);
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
            "let_declaration" | "let_condition" => {
                if let Some(pat) = n.child_by_field_name("pattern") {
                    let desde = n.end_byte();
                    registrar(&mut out, pat, desde, src);
                }
            }
            "for_expression" | "match_arm" => {
                if let Some(pat) = n.child_by_field_name("pattern") {
                    let desde = n
                        .child_by_field_name("body")
                        .map(|b| b.start_byte())
                        .unwrap_or_else(|| pat.end_byte());
                    registrar(&mut out, pat, desde, src);
                }
            }
            _ => {}
        }
        stack.extend(children_of(n));
    }
    out
}

/// T-RUST-19EU: si el nombre pelado `name` en `node` ya lo ligó la función
/// envolvente en ese punto (parámetro o `let` anterior). El grafo recorta
/// esos sitios por `locales`, pero un nombre pelado que resolvió a una
/// ruta calificada (mismo archivo o `use`) ya no se distinguía de una ruta
/// escrita: el extractor deja el sitio pelado (`path` vacío) y el recorte
/// del grafo lo descarta como siempre. Una ruta escrita (`a::f()`, dos o
/// más segmentos) no pasa por acá, y el lado derecho de un `let` tampoco
/// (`let x = x()` todavía llama al símbolo).
fn ligado_en_fn(
    node: Node,
    name: &str,
    parents: &HashMap<usize, Node>,
    fn_bound_pos: &HashMap<usize, BTreeMap<String, usize>>,
) -> bool {
    let pos = node.start_byte();
    enclosing_fn(node, parents)
        .and_then(|f| fn_bound_pos.get(&f.id()))
        .and_then(|b| b.get(name))
        .is_some_and(|&desde| pos >= desde)
}

/// The function a call names, without its turbofish: `x.m::<T>()` is as
/// much a method call on `x` as `x.m()`.
fn called_function(call: Node) -> Option<Node> {
    let mut func = call.child_by_field_name("function")?;
    while func.kind() == "generic_function" {
        func = func.child_by_field_name("function")?;
    }
    Some(func)
}

/// Whether a call's function is a bare identifier (through turbofish and
/// parentheses), as opposed to a path (`x::m()`) or a method (`y.x()`),
/// which keep counting even when a closure binds the name (19EF Do 4).
fn bare_callee(node: Node) -> bool {
    match node.kind() {
        "identifier" => true,
        "generic_function" => node
            .child_by_field_name("function")
            .is_some_and(bare_callee),
        "parenthesized_expression" => children_of(node)
            .into_iter()
            .find(|c| c.is_named())
            .is_some_and(bare_callee),
        _ => false,
    }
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

/// Segments of a path node, outermost first: `super::real::cita` →
/// `["super", "real", "cita"]`. `None` only for non-paths (generics live
/// on the parent `generic_function`, never here).
pub(crate) fn path_segments(node: Node, src: &str) -> Option<Vec<String>> {
    match node.kind() {
        "identifier" | "type_identifier" | "self" | "super" | "crate" => {
            Some(vec![text(node, src).to_owned()])
        }
        "scoped_identifier" | "scoped_type_identifier" => {
            let name = node.child_by_field_name("name")?;
            let mut segs = node
                .child_by_field_name("path")
                .and_then(|p| match p.kind() {
                    // T-RUST-19GF: `Gen::<u8>::nueva`: la ruta es el tipo
                    // genérico pelado (`Gen`), como ya despliega
                    // `trait_path_segments`; sin esto el segmento se
                    // perdía y quedaba solo `nueva`.
                    "generic_type" | "generic_type_with_turbofish" => p
                        .child_by_field_name("type")
                        .and_then(|t| path_segments(t, src)),
                    _ => path_segments(p, src),
                })
                .unwrap_or_default();
            segs.push(text(name, src).to_owned());
            Some(segs)
        }
        _ => None,
    }
}

/// The full written segments of a call's function: through turbofish
/// (`generic_function`) and parentheses, down to the path. `obj.f()` and
/// the rest name no static path (`None`): the caller keeps the bare field
/// name, exactly like `callee_name` does.
fn call_path_segments(node: Node, src: &str) -> Option<Vec<String>> {
    match node.kind() {
        "generic_function" => node
            .child_by_field_name("function")
            .and_then(|f| call_path_segments(f, src)),
        "parenthesized_expression" => children_of(node)
            .into_iter()
            .find(|c| c.is_named())
            .and_then(|c| call_path_segments(c, src)),
        "scoped_identifier" | "identifier" => path_segments(node, src),
        _ => None,
    }
}

/// The full written segments of a `struct_expression`'s type.
fn constructed_segments(node: Node, src: &str) -> Option<Vec<String>> {
    let name_node = node.child_by_field_name("name")?;
    match name_node.kind() {
        "type_identifier" => path_segments(name_node, src),
        "scoped_type_identifier" => path_segments(name_node, src),
        _ => None,
    }
}

/// Parent from the precomputed map (T-RUST-04Q2R): `Node::parent`'s binding
/// rescans sibling lists from the root on every call, so answering the
/// per-identifier questions below by climbing with it cost one root-to-node
/// scan per ancestor per identifier — quadratic in the enclosing block.
fn parent_in<'a>(node: Node<'a>, parents: &HashMap<usize, Node<'a>>) -> Option<Node<'a>> {
    parents.get(&node.id()).copied()
}

/// Whether `node` sits under a construct whose identifiers are never value
/// uses (T-RUST-04Q2 T0): `use` items (their sites come from `use_bindings`
/// alone — counting the path identifiers again would double them),
/// attributes (decorators, never references), macro token trees (T1 owns
/// them: the grammar leaves them opaque, so the text scanner below counts
/// each identifier once), and visibility modifiers (`pub(in a::b)` names a
/// module, never a symbol). Answered from the precomputed `non_use` set
/// (T-RUST-04Q2R): node ids with a strict ancestor of one of those kinds.
fn under_non_use(node: Node, non_use: &HashSet<usize>) -> bool {
    non_use.contains(&node.id())
}

/// Climb from an `identifier` through enclosing path nodes to the outermost
/// one (`a::b::C` judges once, at the top): inner segments are modules or
/// prefixes, never their own site.
fn outermost_path<'a>(mut node: Node<'a>, parents: &HashMap<usize, Node<'a>>) -> Node<'a> {
    while let Some(p) = parent_in(node, parents) {
        if matches!(p.kind(), "scoped_identifier" | "scoped_type_identifier") {
            node = p;
        } else {
            break;
        }
    }
    node
}

/// The field role of `child` under `parent`, for the roles that decide
/// whether an expression-position identifier is a use. `None` = unfielded
/// (call arguments, array elements, block statements, operands…): a use.
/// Only the excluding roles are named; everything else falls open.
fn role_field(parent: Node, child: Node) -> Option<&'static str> {
    let mut cursor = parent.walk();
    if !cursor.goto_first_child() {
        return None;
    }
    loop {
        if cursor.node() == child {
            return match cursor.field_name() {
                Some("name") => Some("name"),
                Some("function") => Some("function"),
                Some("macro") => Some("macro"),
                Some("pattern") => Some("pattern"),
                Some("parameters") => Some("parameters"),
                Some("type") => Some("type"),
                Some("return_type") => Some("return_type"),
                Some("trait") => Some("trait"),
                Some("alias") => Some("alias"),
                Some("path") => Some("path"),
                _ => None,
            };
        }
        if !cursor.goto_next_sibling() {
            return None;
        }
    }
}

/// Whether an expression-position identifier is a use of a symbol: every
/// role but the excluding ones (`name` definitions, call `function`s and
/// macro names — their sites come from the call/macro arms — `pattern`
/// bindings and closure `parameters`, `type`/`return_type` annotations,
/// impl `trait` headers, `use` aliases, and path prefixes). A bare
/// identifier yields no segments (the consumer falls back to the bare
/// name); a path yields its written segments for the usual resolution.
fn expr_use_site<'a>(
    node: Node<'a>,
    src: &str,
    parents: &HashMap<usize, Node<'a>>,
    non_use: &HashSet<usize>,
) -> Option<(String, Option<Vec<String>>)> {
    if under_non_use(node, non_use) {
        return None;
    }
    let top = outermost_path(node, parents);
    let parent = parent_in(top, parents)?;
    // T-RUST-19GF: un `generic_function` envolvente (`f::<T>`, `a::f::<T>`)
    // no cambia el rol: como valor cuenta igual que la ruta pelada, y
    // como función de una llamada sigue excluido (su sitio es el brazo
    // de llamada). El rol es el del envoltorio en su padre.
    let rol = if parent.kind() == "generic_function" {
        match parent_in(parent, parents) {
            Some(abuelo) => role_field(abuelo, parent),
            None => None,
        }
    } else {
        role_field(parent, top)
    };
    if matches!(
        rol,
        Some(
            "name" | "function"
                | "macro"
                | "pattern"
                | "parameters"
                | "type"
                | "return_type"
                | "trait"
                | "alias"
                | "path"
        )
    ) {
        return None;
    }
    if top == node {
        let name = text(node, src).to_owned();
        if name.is_empty() {
            return None;
        }
        Some((name, None))
    } else {
        let segs = path_segments(top, src)?;
        let name = segs.last().cloned().unwrap_or_default();
        if name.is_empty() {
            return None;
        }
        Some((name, Some(segs)))
    }
}

/// Ruta escrita de un trait en cabecera de `impl`/`dyn`/cotas, sin los
/// argumentos genéricos ni lifetimes (`Visit<'ast>` → `["Visit"]`,
/// `syn::visit::Visit<'ast>` → `["syn", "visit", "Visit"]`). `path_segments`
/// solo entiende rutas peladas; el `trait` de un `impl_item` suele ser un
/// `generic_type` y sin este despliegue el impl genérico no registra nada
/// (T-RUST-19M: el `Visit<'ast>` de ox-tools).
fn trait_path_segments(node: Node, src: &str) -> Option<Vec<String>> {
    match node.kind() {
        "generic_type" => node
            .child_by_field_name("type")
            .and_then(|t| trait_path_segments(t, src)),
        "scoped_type_identifier" => {
            let name = node.child_by_field_name("name")?;
            let mut segs = node
                .child_by_field_name("path")
                .and_then(|p| trait_path_segments(p, src))
                .unwrap_or_default();
            segs.push(text(name, src).to_owned());
            Some(segs)
        }
        _ => path_segments(node, src),
    }
}

/// Nearest enclosing `impl`/`trait` that names a trait (T-RUST-04Q2 T2): the
/// `impl Trait` header's trait, or the `trait Trait` itself. An inherent
/// `impl` (no trait) stops the climb with nothing — its methods indicate
/// no trait.
fn enclosing_trait<'a>(
    node: Node<'a>,
    src: &str,
    parents: &HashMap<usize, Node<'a>>,
) -> Option<Vec<String>> {
    let mut cur = node;
    while let Some(p) = parent_in(cur, parents) {
        match p.kind() {
            "trait_item" => {
                return p
                    .child_by_field_name("name")
                    .and_then(|t| path_segments(t, src));
            }
            "impl_item" => {
                return p
                    .child_by_field_name("trait")
                    .and_then(|t| trait_path_segments(t, src));
            }
            _ => {}
        }
        cur = p;
    }
    None
}

/// Nearest enclosing function item, if any (method calls inside closures
/// still see the function's parameters).
fn enclosing_fn<'a>(node: Node<'a>, parents: &HashMap<usize, Node<'a>>) -> Option<Node<'a>> {
    let mut cur = node;
    while let Some(p) = parent_in(cur, parents) {
        if p.kind() == "function_item" {
            return Some(p);
        }
        cur = p;
    }
    None
}

/// `generic parameter → bound trait segments` for one function (`H →
/// ["Harness"]` for `<H: Harness>`): the first trait bound that parses as
/// a path. Lifetimes and `?Sized`-style non-paths are skipped.
fn generic_bounds(fn_node: Node, src: &str) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    let Some(tp) = fn_node.child_by_field_name("type_parameters") else {
        return out;
    };
    for tpn in crate::walk_nodes(tp) {
        if tpn.kind() != "type_parameter" {
            continue;
        }
        let Some(nm) = tpn.child_by_field_name("name") else {
            continue;
        };
        let pname = text(nm, src).to_owned();
        if pname.is_empty() {
            continue;
        }
        for b in crate::walk_nodes(tpn) {
            if b.kind() != "trait_bounds" {
                continue;
            }
            for c in children_of(b) {
                if c.is_named() {
                    if let Some(segs) = path_segments(c, src) {
                        out.insert(pname.clone(), segs);
                        break;
                    }
                }
            }
            break;
        }
    }
    out
}

/// The trait a type node indicates (T-RUST-04Q2 T2, extended in
/// T-RUST-04Q3 (c)): a `dyn Trait` object or an `impl Trait` argument
/// (grammar `abstract_type`) names its trait directly; a generic
/// parameter type (`H`, `&mut H`, `Vec<H>`) names its first bound from
/// `bounds`. Concrete types indicate nothing per-file.
fn type_trait_of(
    ty: Node,
    src: &str,
    bounds: &BTreeMap<String, Vec<String>>,
) -> Option<Vec<String>> {
    for t in crate::walk_nodes(ty) {
        if t.kind() == "dynamic_type" {
            if let Some(tr) = t
                .child_by_field_name("trait")
                .and_then(|tr| path_segments(tr, src))
            {
                return Some(tr);
            }
        }
        if t.kind() == "abstract_type" {
            for c in children_of(t) {
                if c.is_named() {
                    if let Some(segs) = path_segments(c, src) {
                        return Some(segs);
                    }
                }
            }
        }
    }
    if !bounds.is_empty() {
        for t in crate::walk_nodes(ty) {
            if t.kind() == "type_identifier" {
                if let Some(segs) = bounds.get(text(t, src)) {
                    return Some(segs.clone());
                }
            }
        }
    }
    None
}
/// Whether a segment plausibly names a type (PascalCase head): enum and
/// struct qualifiers do, modules and functions do not.
fn starts_upper(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_ascii_uppercase())
}

/// `(qualifier name, qualifier segments)` for a written path whose
/// penultimate segment names a type (`Sesion::Marcada`, `a::Evento::X`):
/// the variant/associated item is no symbol, but its qualifier is.
fn qualifier_of(segs: &[String]) -> Option<(String, Vec<String>)> {
    if segs.len() >= 2 {
        let q = &segs[segs.len() - 2];
        if starts_upper(q) && q != "Self" {
            return Some((q.clone(), segs[..segs.len() - 1].to_vec()));
        }
    }
    None
}

/// Prelude type names that never name a same-file symbol unless the file
/// defines them itself: a bare `Option`/`Result` type use must not
/// weak-match a user type of the same name in a sibling file.
pub(crate) const PRELUDE_TYPES: &[&str] = &["String", "Vec", "Box", "Option", "Result"];

/// Whether a type-position identifier is a use of a named type
/// (T-RUST-04Q3 (a)): field types, parameter/return/let annotations,
/// alias right-hand sides, generic arguments and pattern type heads
/// are uses. Definitions (`name` role), trait positions (bounds,
/// `dyn`, `impl Trait`, an `impl` header's own type/trait fields),
/// generic-parameter usages, primitives (lowercase heads) and `Self`
/// are not — the 04Q2 lock (`u32`, trait headers/bounds never sites)
/// stands.
fn type_use_site<'a>(
    node: Node<'a>,
    src: &str,
    parents: &HashMap<usize, Node<'a>>,
    non_use: &HashSet<usize>,
    same_file: &BTreeSet<String>,
) -> Option<(String, Option<Vec<String>>)> {
    if under_non_use(node, non_use) {
        return None;
    }
    // Only the outermost scoped type path judges (`a::b::C` once).
    let mut top = node;
    loop {
        match parent_in(top, parents) {
            Some(p) if p.kind() == "scoped_type_identifier" => top = p,
            _ => break,
        }
    }
    if top != node {
        return None;
    }
    let mut generic_params: BTreeSet<String> = BTreeSet::new();
    let mut cur = top;
    while let Some(p) = parent_in(cur, parents) {
        // T-RUST-18F (b): `dyn Trait`, las cotas (`W: Trait`) y `impl
        // Trait` en posición de argumento nombran un uso del trait, no una
        // declaración: sin este retorno el trait solo aparecía en la
        // cabecera de sus `impl` (excluida abajo) y salía DEAD aunque el
        // código lo usara. Los parámetros (`<W>`) siguen cubiertos por el
        // recorte de rol `name` y por `generic_params`.
        if let Some(tp) = p.child_by_field_name("type_parameters") {
            for t in crate::walk_nodes(tp) {
                if t.kind() == "type_parameter" {
                    if let Some(nm) = t.child_by_field_name("name") {
                        generic_params.insert(text(nm, src).to_owned());
                    }
                }
            }
        }
        cur = p;
    }
    let parent = parent_in(top, parents)?;
    if parent.kind() == "impl_item" {
        return None;
    }
    // T-RUST-18F (b): el `trait` de `dynamic_type` (`&dyn Trait`) es el
    // uso del trait; el `trait` de `impl_item` (cabecera del impl) sigue
    // excluido por el retorno de arriba.
    // T-RUST-19GO (3): `impl Trait` en posición de argumento
    // (`abstract_type`, pelado o con ruta: `impl crate::red::Tunel`)
    // cuenta igual que el dinámico; la cabecera del impl no se toca.
    let es_dinamico = (parent.kind() == "dynamic_type"
        && role_field(parent, top) == Some("trait"))
        || parent.kind() == "abstract_type";
    if !es_dinamico
        && matches!(
            role_field(parent, top),
            Some("name" | "trait" | "path" | "alias")
        )
    {
        return None;
    }
    let segs = path_segments(top, src)?;
    let name = segs.last().cloned()?;
    if !starts_upper(&name) || name == "Self" || generic_params.contains(&name) {
        return None;
    }
    if segs.len() == 1 && PRELUDE_TYPES.contains(&name.as_str()) && !same_file.contains(&name) {
        return None;
    }
    Some((name, Some(segs)))
}

/// Same-file struct field facts for receiver resolution (T-RUST-04Q3
/// (c)): `(struct, field) -> indicated trait` of the field's declared
/// type, the declared type node itself (for chained fields), and the
/// set of struct names defined in this file.
struct StructFields<'a> {
    traits: BTreeMap<(String, String), Vec<String>>,
    types: BTreeMap<(String, String), Node<'a>>,
    names: BTreeSet<String>,
}

fn struct_fields<'a>(nodes: &[Node<'a>], src: &str) -> StructFields<'a> {
    let mut out = StructFields {
        traits: BTreeMap::new(),
        types: BTreeMap::new(),
        names: BTreeSet::new(),
    };
    for &n in nodes {
        if n.kind() != "struct_item" {
            continue;
        }
        let Some(name_node) = n.child_by_field_name("name") else {
            continue;
        };
        let sname = text(name_node, src).to_owned();
        out.names.insert(sname.clone());
        let bounds = generic_bounds(n, src);
        for d in crate::walk_nodes(n) {
            if d.kind() != "field_declaration" {
                continue;
            }
            let (Some(fname), Some(ty)) = (
                d.child_by_field_name("name"),
                d.child_by_field_name("type"),
            ) else {
                continue;
            };
            let fname = text(fname, src).to_owned();
            out.types.insert((sname.clone(), fname.clone()), ty);
            if let Some(tr) = type_trait_of(ty, src, &bounds) {
                out.traits.insert((sname.clone(), fname), tr);
            }
        }
    }
    out
}

/// The same-file struct a type node names: first type segment (in walk
/// order) that a `struct_item` in this file defines.
fn struct_name_of_type(ty: Node, src: &str, names: &BTreeSet<String>) -> Option<String> {
    for t in crate::walk_nodes(ty) {
        if matches!(t.kind(), "type_identifier" | "scoped_type_identifier") {
            if let Some(segs) = path_segments(t, src) {
                if let Some(last) = segs.last() {
                    if names.contains(last) {
                        return Some(last.clone());
                    }
                }
            }
        }
    }
    None
}

/// The trait a base-outward field chain indicates, starting from a
/// struct defined in this file: the first field whose declared type
/// names a trait wins; a concrete struct field continues the walk.
fn field_chain_trait(
    start: Option<String>,
    fields_from_base: &[String],
    src: &str,
    fields: &StructFields,
) -> Option<Vec<String>> {
    let mut cur = start?;
    for f in fields_from_base {
        if let Some(tr) = fields.traits.get(&(cur.clone(), f.clone())) {
            return Some(tr.clone());
        }
        let ty = fields.types.get(&(cur, f.clone()))?;
        cur = struct_name_of_type(*ty, src, &fields.names)?;
    }
    None
}

/// The enclosing `impl`'s self type name, if any: the first type
/// identifier of the `type` field (`Integrar<'_>` is a `generic_type`
/// whose head names the struct).
fn enclosing_impl_type<'a>(
    node: Node<'a>,
    src: &str,
    parents: &HashMap<usize, Node<'a>>,
) -> Option<String> {
    let mut cur = node;
    while let Some(p) = parent_in(cur, parents) {
        if p.kind() == "impl_item" {
            let ty = p.child_by_field_name("type")?;
            for t in crate::walk_nodes(ty) {
                if t.kind() == "type_identifier" {
                    return Some(text(t, src).to_owned());
                }
            }
            return path_segments(ty, src).and_then(|s| s.last().cloned());
        }
        if matches!(p.kind(), "trait_item" | "mod_item" | "source_file") {
            return None;
        }
        cur = p;
    }
    None
}

/// T-RUST-19BD: los segmentos escritos del tipo del `impl` envolvente
/// (`Pila` en `impl Pila`, `crate::pila::Pila` si así se escribió), para
/// calificarlo por el `use` igual que en [`qualified_type_segs`].
fn enclosing_impl_segs<'a>(
    node: Node<'a>,
    src: &str,
    parents: &HashMap<usize, Node<'a>>,
) -> Option<Vec<String>> {
    let mut cur = node;
    while let Some(p) = parent_in(cur, parents) {
        if p.kind() == "impl_item" {
            let ty = p.child_by_field_name("type")?;
            let head = if ty.kind() == "generic_type" {
                ty.child_by_field_name("type")?
            } else {
                ty
            };
            return path_segments(head, src);
        }
        if matches!(p.kind(), "trait_item" | "mod_item" | "source_file") {
            return None;
        }
        cur = p;
    }
    None
}

/// Unwrap a method-call receiver to its base node plus the field names
/// between base and call, base-outward (`self.mundo.borrow().m()` →
/// (`self`, [`mundo`])). `borrow()`/`borrow_mut()` calls and
/// references/parentheses are transparent; anything else (a computed
/// receiver) names no static base.
fn unwrap_receiver<'a>(mut v: Node<'a>, src: &str) -> Option<(Node<'a>, Vec<String>)> {
    let mut fields: Vec<String> = Vec::new();
    loop {
        match v.kind() {
            "field_expression" => {
                let fname = v.child_by_field_name("field")?;
                fields.push(text(fname, src).to_owned());
                v = v.child_by_field_name("value")?;
            }
            "call_expression" => {
                let func = v.child_by_field_name("function")?;
                if func.kind() != "field_expression" {
                    return None;
                }
                let m = func.child_by_field_name("field")?;
                if !matches!(text(m, src), "borrow" | "borrow_mut") {
                    return None;
                }
                v = func.child_by_field_name("value")?;
            }
            "parenthesized_expression"
            | "reference_expression"
            | "unary_expression" => {
                v = transparent_base(v, src)?;
            }
            _ => break,
        }
    }
    fields.reverse();
    Some((v, fields))
}

/// Declared-type facts of `fn_node`'s own scope (T-RUST-04Q3 (c)):
/// `(name -> indicated trait, name -> declared type node)` for
/// parameters, `let` bindings with a trait-indicating annotation, and
/// `for` elements over a collection whose declared type mentions a
/// `dyn`/`impl`/generic-bound trait (`for regla in reglas.iter_mut()`
/// over `reglas: &mut [&mut dyn Regla]`). Nested items are not
/// descended into, mirroring `own_bound`.
fn local_bindings<'a>(
    fn_node: Node<'a>,
    src: &str,
) -> (BTreeMap<String, Vec<String>>, BTreeMap<String, Node<'a>>) {
    let bounds = generic_bounds(fn_node, src);
    let mut traits: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut types: BTreeMap<String, Node<'a>> = BTreeMap::new();
    if let Some(params) = fn_node.child_by_field_name("parameters") {
        for p in children_of(params) {
            if p.kind() != "parameter" {
                continue;
            }
            let (Some(pat), Some(ty)) = (
                p.child_by_field_name("pattern"),
                p.child_by_field_name("type"),
            ) else {
                continue;
            };
            if pat.kind() != "identifier" {
                continue;
            }
            let name = text(pat, src).to_owned();
            types.insert(name.clone(), ty);
            if let Some(tr) = type_trait_of(ty, src, &bounds) {
                traits.insert(name, tr);
            }
        }
    }
    let mut stack: Vec<Node<'a>> = children_of(fn_node);
    while let Some(n) = stack.pop() {
        match n.kind() {
            "function_item"
            | "function_signature_item"
            | "mod_item"
            | "impl_item"
            | "trait_item"
            | "struct_item"
            | "enum_item" => continue,
            "let_declaration" => {
                if let (Some(pat), Some(ty)) = (
                    n.child_by_field_name("pattern"),
                    n.child_by_field_name("type"),
                ) {
                    if pat.kind() == "identifier" {
                        let name = text(pat, src).to_owned();
                        types.entry(name.clone()).or_insert(ty);
                        if let Some(tr) = type_trait_of(ty, src, &bounds) {
                            traits.entry(name).or_insert(tr);
                        }
                    }
                }
            }
            "for_expression" => {
                if let (Some(pat), Some(val)) = (
                    n.child_by_field_name("pattern"),
                    n.child_by_field_name("value"),
                ) {
                    if pat.kind() == "identifier" {
                        if let Some(tr) = iterable_trait(val, src, &types, &bounds) {
                            traits
                                .entry(text(pat, src).to_owned())
                                .or_insert(tr);
                        }
                    }
                }
            }
            _ => {}
        }
        stack.extend(children_of(n));
    }
    (traits, types)
}

/// One function's locals: trait-indicating names and declared type nodes.
type LocalBindings<'a> = (
    BTreeMap<String, Vec<String>>,
    BTreeMap<String, Node<'a>>,
);

/// [`local_bindings`] memoized per function. It is a full walk of the
/// function body, and the site loop asks for it once per method call with an
/// identifier receiver: without the memo a function pays its own subtree
/// again for every call it contains (quadratic in the number of calls).
fn local_bindings_cached<'a, 'c>(
    cache: &'c mut HashMap<usize, LocalBindings<'a>>,
    fn_node: Node<'a>,
    src: &str,
) -> (&'c BTreeMap<String, Vec<String>>, &'c BTreeMap<String, Node<'a>>) {
    let entry = cache
        .entry(fn_node.id())
        .or_insert_with(|| local_bindings(fn_node, src));
    (&entry.0, &entry.1)
}

/// The trait a `for` iterable's elements indicate: unwrap `&`, parens
/// and `iter()`/`iter_mut()`/`into_iter()` calls to the base, read the
/// base's declared type (parameter, let-bound, or a same-file struct
/// field chain), and let `type_trait_of` find the `dyn`/bound trait
/// anywhere inside it (slice/vec of `dyn Trait` included).
fn iterable_trait<'a>(
    mut v: Node<'a>,
    src: &str,
    types: &BTreeMap<String, Node<'a>>,
    bounds: &BTreeMap<String, Vec<String>>,
) -> Option<Vec<String>> {
    loop {
        match v.kind() {
            "parenthesized_expression" | "reference_expression" => {
                v = children_of(v).into_iter().find(|c| c.is_named())?;
            }
            "call_expression" => {
                let func = v.child_by_field_name("function")?;
                if func.kind() != "field_expression" {
                    return None;
                }
                let m = func.child_by_field_name("field")?;
                if !matches!(
                    text(m, src),
                    "iter" | "iter_mut" | "into_iter" | "as_slice" | "as_mut_slice"
                ) {
                    return None;
                }
                v = func.child_by_field_name("value")?;
            }
            _ => break,
        }
    }
    let ty = declared_type_of(v, src, types)?;
    type_trait_of(ty, src, bounds)
}

/// The declared type node of a simple receiver base: a local or
/// parameter name. `None` when the base names nothing declared here
/// (a field chain over `self` carries no type node to read).
fn declared_type_of<'a>(
    v: Node<'a>,
    src: &str,
    types: &BTreeMap<String, Node<'a>>,
) -> Option<Node<'a>> {
    if v.kind() == "identifier" {
        return types.get(text(v, src)).copied();
    }
    None
}

/// The trait a method call's receiver indicates (T-RUST-04Q2 T2,
/// extended in T-RUST-04Q3 (c)): `self` (bare or through field chains:
/// `self.h.m()`, `self.mundo.borrow().m()`) inside `impl Trait` or
/// `trait Trait` indicates that trait, and through a same-file struct
/// field declared `RefCell<dyn Trait>`/`Box<dyn Trait>` indicates the
/// field's trait; a bare parameter/local/`for` element of generic-,
/// `dyn Trait`- or `impl Trait`-typed indicates its bound; a field
/// chain over a concrete same-file struct (`ctx.efectos.m()`)
/// indicates the field's trait. Anything else (concrete receivers,
/// temporaries, `None`) indicates nothing.
fn method_receiver_trait<'a>(
    call: Node<'a>,
    src: &str,
    parents: &HashMap<usize, Node<'a>>,
    fields: &StructFields<'a>,
    bindings: &mut HashMap<usize, LocalBindings<'a>>,
) -> Option<Vec<String>> {
    let func = called_function(call)?;
    if func.kind() != "field_expression" {
        return None;
    }
    let v0 = func.child_by_field_name("value")?;
    let (base, chain) = unwrap_receiver(v0, src)?;
    match base.kind() {
        "self" => {
            if chain.is_empty() {
                enclosing_trait(call, src, parents)
            } else {
                let start = enclosing_impl_type(call, src, parents);
                field_chain_trait(start, &chain, src, fields)
            }
        }
        "identifier" => {
            let name = text(base, src).to_owned();
            let fnode = enclosing_fn(call, parents)?;
            let (traits, types) = local_bindings_cached(bindings, fnode, src);
            if chain.is_empty() {
                return traits.get(&name).cloned();
            }
            if traits.contains_key(&name) {
                return None;
            }
            let ty = types.get(&name)?;
            let start = struct_name_of_type(*ty, src, &fields.names);
            field_chain_trait(start, &chain, src, fields)
        }
        _ => None,
    }
}

/// T-RUST-19CO: el tipo simple de una anotación o parámetro (`T`, `&T`,
/// `&mut T` — la referencia es transparente para un método por receptor)
/// como segmentos escritos de su ruta. `None` para genéricos (`Vec<T>`,
/// `Option<T>`), `dyn`/`impl Trait`, tuplas, primitivos y todo lo que no
/// sea una ruta de tipo: esos quedan sin tipar, como hoy.
fn simple_type_segs(ty: Node, src: &str) -> Option<Vec<String>> {
    match ty.kind() {
        "reference_type" => simple_type_segs(ty.child_by_field_name("type")?, src),
        "type_identifier" | "scoped_type_identifier" => path_segments(ty, src),
        _ => None,
    }
}

/// T-RUST-19CO: lo que una firma declara devolver, en las formas que el
/// ticket reconoce. `Wrapped` solo tipa al receptor si el `let` lleva `?`.
#[derive(Clone, PartialEq, Eq)]
enum ReturnKind {
    /// `-> T` / `-> Self`.
    Direct(String),
    /// `-> Result<T, _>` / `-> Option<T>`.
    Wrapped(String),
}

/// El tipo de retorno convenido por todas las firmas homónimas del archivo,
/// o `None` si alguna no lo dice o discrepan (conservador: no se adivina).
fn agreed_return(kinds: &[Option<ReturnKind>]) -> Option<ReturnKind> {
    let first = kinds.first()?.clone()?;
    if kinds.iter().all(|k| k.as_ref() == Some(&first)) {
        Some(first)
    } else {
        None
    }
}

/// T-RUST-19CO: el tipo que devuelve `fn_node` si su firma lo dice con una
/// forma simple — `T`, `Self`, `Result<T|Self, _>` u `Option<T|Self>` —.
/// Las demás (`&T`, genéricos, tuplas, primitivos, unit) no tipan nada.
fn return_kind(fn_node: Node, src: &str, self_ty: Option<&str>) -> Option<ReturnKind> {
    let ty = fn_node.child_by_field_name("return_type")?;
    let simple = |n: Node| -> Option<String> {
        let segs = path_segments(n, src)?;
        let name = segs.last()?.clone();
        if name == "Self" {
            return self_ty.map(str::to_owned);
        }
        (name != "_").then_some(name)
    };
    match ty.kind() {
        "type_identifier" | "scoped_type_identifier" => Some(ReturnKind::Direct(simple(ty)?)),
        "generic_type" => {
            let head = ty.child_by_field_name("type")?;
            let head_name = path_segments(head, src)?.last()?.clone();
            if !matches!(head_name.as_str(), "Result" | "Option") {
                return None;
            }
            let args = children_of(ty)
                .into_iter()
                .find(|c| c.kind() == "type_arguments")?;
            for a in children_of(args) {
                if !a.is_named() || a.kind() == "lifetime" {
                    continue;
                }
                return match a.kind() {
                    "type_identifier" | "scoped_type_identifier" => {
                        Some(ReturnKind::Wrapped(simple(a)?))
                    }
                    _ => None,
                };
            }
            None
        }
        _ => None,
    }
}

/// T-RUST-19BD: los segmentos escritos del tipo que una firma devuelve
/// y su nodo, espejo de [`return_kind`]: directo (`-> T`) o envuelto
/// (`-> Result<T, _>` / `-> Option<T>`, primer argumento de tipo).
fn return_type_segs<'a>(fn_node: Node<'a>, src: &str) -> Option<(Vec<String>, Node<'a>, bool)> {
    let ty = fn_node.child_by_field_name("return_type")?;
    match ty.kind() {
        "type_identifier" | "scoped_type_identifier" => {
            Some((path_segments(ty, src)?, ty, false))
        }
        "generic_type" => {
            let head = ty.child_by_field_name("type")?;
            let head_name = path_segments(head, src)?.last()?.clone();
            if !matches!(head_name.as_str(), "Result" | "Option") {
                return None;
            }
            let args = children_of(ty)
                .into_iter()
                .find(|c| c.kind() == "type_arguments")?;
            for a in children_of(args) {
                if !a.is_named() || a.kind() == "lifetime" {
                    continue;
                }
                return match a.kind() {
                    "type_identifier" | "scoped_type_identifier" => {
                        Some((path_segments(a, src)?, a, true))
                    }
                    _ => None,
                };
            }
            None
        }
        _ => None,
    }
}

/// T-RUST-19CO: si `name` es un tipo del proyecto. Lo es si este archivo lo
/// define, o si la ruta escrita por donde llega no viene de std/core/alloc.
/// Los tipos de la prelude nunca lo son aunque no haya `use`, y un nombre
/// suelto sin `use` ni definición no se afirma (conservador).
fn project_type(
    name: &str,
    written: Option<&[String]>,
    same_file: &BTreeSet<String>,
    use_map: &BTreeMap<String, Vec<String>>,
    own_crate: Option<&str>,
) -> bool {
    if same_file.contains(name) {
        return true;
    }
    if PRELUDE_TYPES.contains(&name) {
        return false;
    }
    let externo = |first: &str| matches!(first, "std" | "core" | "alloc");
    if let Some(first) = written.and_then(|s| s.first()) {
        if externo(first) {
            return false;
        }
        if matches!(first.as_str(), "crate" | "self" | "super")
            || Some(first.as_str()) == own_crate
        {
            return true;
        }
    }
    match use_map.get(name).and_then(|s| s.first()) {
        Some(first) => !externo(first),
        None => false,
    }
}

/// T-RUST-19CO: el nombre del tipo de una anotación simple, si es del
/// proyecto y no un parámetro genérico.
fn typed_name_of(
    ty: Node,
    src: &str,
    generics: &BTreeSet<String>,
    same_file: &BTreeSet<String>,
    use_map: &BTreeMap<String, Vec<String>>,
    own_crate: Option<&str>,
) -> Option<String> {
    let segs = simple_type_segs(ty, src)?;
    let name = segs.last()?.clone();
    if name == "Self" || name == "_" || generics.contains(&name) {
        return None;
    }
    if !project_type(&name, Some(&segs), same_file, use_map, own_crate) {
        return None;
    }
    Some(name)
}

/// T-RUST-19BD: como [`typed_name_of`], pero además la ruta calificada
/// del tipo en el contexto `caller` (por el `use` del archivo): sin ella
/// dos tipos homónimos en módulos distintos no se distinguen. Sin ruta
/// conocida viaja el nombre pelado y el grafo exige definición única.
#[allow(clippy::too_many_arguments)]
fn typed_name_and_path(
    ty: Node,
    src: &str,
    generics: &BTreeSet<String>,
    same_file: &BTreeSet<String>,
    use_map: &BTreeMap<String, Vec<String>>,
    own_crate: Option<&str>,
    caller: &[String],
    mod_decls: &BTreeSet<String>,
) -> Option<(String, String)> {
    let segs = simple_type_segs(ty, src)?;
    let name = segs.last()?.clone();
    if name == "Self" || name == "_" || generics.contains(&name) {
        return None;
    }
    if !project_type(&name, Some(&segs), same_file, use_map, own_crate) {
        return None;
    }
    let path = qualified_type_segs(&segs, caller, own_crate, use_map, mod_decls, same_file)
        .map(|p| p.join("::"))
        .unwrap_or_else(|| name.clone());
    Some((name, path))
}

/// T-RUST-19CO: el tipo de `let x = <valor>` cuando el valor lo dice: una
/// llamada `T::f(..)` a una firma del archivo cuyo retorno es `Self`/`T`
/// (`Result`/`Option` si el `let` llevó `?`), o una llamada `f(..)` a una
/// función libre del archivo con retorno declarado. Cualquier otra forma
/// (método por receptor, genérico, closure, `match`/`if`) no tipa.
#[allow(clippy::too_many_arguments)]
fn initializer_type(
    value: Node,
    src: &str,
    fn_node: Node,
    parents: &HashMap<usize, Node>,
    generics: &BTreeSet<String>,
    same_file: &BTreeSet<String>,
    use_map: &BTreeMap<String, Vec<String>>,
    own_crate: Option<&str>,
    free_returns: &BTreeMap<String, Vec<Option<ReturnKind>>>,
    method_returns: &BTreeMap<(String, String), Vec<Option<ReturnKind>>>,
    bound_here: &BTreeSet<String>,
) -> Option<(String, &'static str)> {
    let mut unwrapped = false;
    let mut v = value;
    loop {
        match v.kind() {
            "try_expression" => {
                unwrapped = true;
                v = v
                    .child_by_field_name("value")
                    .or_else(|| children_of(v).into_iter().find(|c| c.is_named()))?;
            }
            "parenthesized_expression" => {
                v = children_of(v).into_iter().find(|c| c.is_named())?;
            }
            _ => break,
        }
    }
    if v.kind() != "call_expression" {
        return None;
    }
    let mut func = v.child_by_field_name("function")?;
    while func.kind() == "generic_function" {
        func = func.child_by_field_name("function")?;
    }
    match func.kind() {
        "scoped_identifier" => {
            let segs = path_segments(func, src)?;
            if segs.len() < 2 {
                return None;
            }
            let fname = segs.last()?.clone();
            let mut tname = segs[segs.len() - 2].clone();
            if !starts_upper(&tname) {
                return None;
            }
            if tname == "Self" {
                tname = enclosing_impl_type(fn_node, src, parents)?;
            }
            if generics.contains(&tname) {
                return None;
            }
            if !project_type(
                &tname,
                Some(&segs[..segs.len() - 1]),
                same_file,
                use_map,
                own_crate,
            ) {
                return None;
            }
            match agreed_return(method_returns.get(&(tname.clone(), fname))?)? {
                ReturnKind::Direct(t) if t == tname => Some((tname, "constructor")),
                ReturnKind::Wrapped(t) if unwrapped && t == tname => Some((tname, "constructor")),
                _ => None,
            }
        }
        "identifier" => {
            let fname = text(func, src).to_owned();
            // Un local con el mismo nombre sombrea a la función libre
            // (`let fabrica = || …; fabrica()`): no se tipa, como hoy.
            if bound_here.contains(&fname) {
                return None;
            }
            match agreed_return(free_returns.get(&fname)?)? {
                ReturnKind::Direct(t) => (!generics.contains(&t)).then_some((t, "return")),
                ReturnKind::Wrapped(t) if unwrapped => {
                    (!generics.contains(&t)).then_some((t, "return"))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// T-RUST-19CO: el tipo del receptor de `x.m()` cuando `x` es un local o
/// parámetro con tipo conocido y no hay cadena de campos ni llamada de por
/// medio (`x.field.m()`, `x.borrow().m()` no se tipan). Referencias,
/// paréntesis y desreferencias son transparentes.
fn receiver_local_type(
    call: Node,
    src: &str,
    env: &BTreeMap<String, String>,
    env_origin: &BTreeMap<String, &'static str>,
) -> Option<(String, &'static str)> {
    let func = called_function(call)?;
    if func.kind() != "field_expression" {
        return None;
    }
    let v = transparent_base(func.child_by_field_name("value")?, src)?;
    if v.kind() != "identifier" {
        return None;
    }
    let name = text(v, src);
    let ty = env.get(name)?.clone();
    Some((ty, env_origin.get(name).copied().unwrap_or("annotation")))
}

/// The type of a receiver written as a value: the unit struct in
/// `backend::Memory.open()` or the enum in `Mode::Fast.label()`. A name in
/// capitals (`LIMIT.get()`) is a constant and says nothing about its type.
fn receiver_unit_value(call: Node, src: &str) -> Option<Vec<String>> {
    let func = called_function(call)?;
    if func.kind() != "field_expression" {
        return None;
    }
    let v = transparent_base(func.child_by_field_name("value")?, src)?;
    if !matches!(v.kind(), "identifier" | "scoped_identifier") {
        return None;
    }
    let segs = path_segments(v, src)?;
    let last = segs.last()?;
    if !starts_upper(last) || !last.chars().any(|c| c.is_ascii_lowercase()) {
        return None;
    }
    if matches!(segs[0].as_str(), "Self" | "std" | "core" | "alloc") {
        return None;
    }
    struct_type_segs(&segs)
}

/// T-RUST-19DK: la base de un receptor a través de paréntesis, referencias y
/// desreferencias (`(&self).m()`, `(*self).m()`). El `*` de tree-sitter-rust
/// es un `unary_expression`, no un `dereference_expression`: solo ese
/// operador es transparente (`-x`/`!x` no nombran un receptor).
fn transparent_base<'a>(mut v: Node<'a>, src: &str) -> Option<Node<'a>> {
    loop {
        match v.kind() {
            "parenthesized_expression" | "reference_expression" => {
                v = children_of(v).into_iter().find(|c| c.is_named())?;
            }
            "unary_expression" => {
                let ch = children_of(v);
                if !ch.iter().any(|c| !c.is_named() && text(*c, src) == "*") {
                    return None;
                }
                v = ch.into_iter().find(|c| c.is_named())?;
            }
            _ => return Some(v),
        }
    }
}

/// T-RUST-19DK: el tipo de `self` dentro de un `impl` (`T` en `impl T` y en
/// `impl Trait for T`), para que `self.m()` viaje como `T::m` igual que el
/// receptor tipado de 19CO y el grafo despache por dueño aunque el `impl` que
/// define `m` esté en otro archivo del crate. Referencias, paréntesis y
/// desreferencias son transparentes (`(&self).m()`, `(*self).m()`); una
/// cadena de campos (`self.x.m()`) no se tipa aquí: la resuelve
/// `method_receiver_trait`.
fn receiver_self_type(call: Node, src: &str, parents: &HashMap<usize, Node>) -> Option<String> {
    let func = called_function(call)?;
    if func.kind() != "field_expression" {
        return None;
    }
    let v = transparent_base(func.child_by_field_name("value")?, src)?;
    if v.kind() != "self" {
        return None;
    }
    enclosing_impl_type(call, src, parents)
}

/// T-RUST-19EB: declaración de un `struct` o de una variante de `enum`
/// de ESTE archivo: nombre, módulo definidor, variante (`None` en un
/// struct), campos nombrados y de tupla con su nodo de tipo, y los
/// parámetros genéricos propios. Es la misma materia que
/// [`struct_fields`], extendida a variantes y a la posición en tuplas.
struct TypeDecl<'a> {
    name: String,
    module: Vec<String>,
    variant: Option<String>,
    named: Vec<(String, Node<'a>)>,
    tuple: Vec<Node<'a>>,
    generics: BTreeSet<String>,
}

fn generic_param_names(item: Node, src: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if let Some(tp) = item.child_by_field_name("type_parameters") {
        for t in crate::walk_nodes(tp) {
            if t.kind() == "type_parameter" {
                if let Some(nm) = t.child_by_field_name("name") {
                    let n = text(nm, src);
                    if !n.is_empty() {
                        out.insert(n.to_owned());
                    }
                }
            }
        }
    }
    out
}

fn collect_type_decls<'a>(
    nodes: &[Node<'a>],
    src: &str,
    parents: &HashMap<usize, Node<'a>>,
    file_base: &[String],
) -> Vec<TypeDecl<'a>> {
    let mut out = Vec::new();
    for &n in nodes {
        if !matches!(n.kind(), "struct_item" | "enum_item") {
            continue;
        }
        let Some(name_node) = n.child_by_field_name("name") else {
            continue;
        };
        let tname = text(name_node, src).to_owned();
        if tname.is_empty() {
            continue;
        }
        let mut module = file_base.to_vec();
        module.extend(inline_mods(n, src, parents));
        let generics = generic_param_names(n, src);
        let fields_of = |body: Node<'a>| -> (Vec<(String, Node<'a>)>, Vec<Node<'a>>) {
            let mut named = Vec::new();
            let mut tuple = Vec::new();
            match body.kind() {
                "field_declaration_list" => {
                    for d in children_of(body) {
                        if d.kind() != "field_declaration" {
                            continue;
                        }
                        if let (Some(f), Some(ty)) = (
                            d.child_by_field_name("name"),
                            d.child_by_field_name("type"),
                        ) {
                            named.push((text(f, src).to_owned(), ty));
                        }
                    }
                }
                "ordered_field_declaration_list" => {
                    for c in children_of(body) {
                        if c.is_named() {
                            tuple.push(c);
                        }
                    }
                }
                _ => {}
            }
            (named, tuple)
        };
        if n.kind() == "struct_item" {
            if let Some(body) = n.child_by_field_name("body") {
                let (named, tuple) = fields_of(body);
                out.push(TypeDecl {
                    name: tname,
                    module,
                    variant: None,
                    named,
                    tuple,
                    generics,
                });
            }
        } else if let Some(body) = n.child_by_field_name("body") {
            for v in children_of(body) {
                if v.kind() != "enum_variant" {
                    continue;
                }
                let Some(vname) = v.child_by_field_name("name") else {
                    continue;
                };
                let (named, tuple) = match v.child_by_field_name("body") {
                    Some(b) => fields_of(b),
                    None => (Vec::new(), Vec::new()),
                };
                out.push(TypeDecl {
                    name: tname.clone(),
                    module: module.clone(),
                    variant: Some(text(vname, src).to_owned()),
                    named,
                    tuple,
                    generics: generics.clone(),
                });
            }
        }
    }
    out
}

/// T-RUST-19EB: lo que un patrón con tipo ya resuelto aporta a su
/// variable: el nombre del tipo declarado, o el receptor diferido para
/// el grafo cuando la declaración vive en otro archivo.
#[derive(Clone)]
enum BindTy {
    /// Tipo conocido y por dónde se supo (T-RUST-19BE): `annotation`,
    /// `constructor`, `return` o `field` — la misma etiqueta que el sitio
    /// de la llamada lleva en `RefSite::origin`.
    Typed(String, &'static str),
    Deferred(PatTemplate),
    /// T-RUST-19BD: la cadena diferida de un `let` cuyo inicializador
    /// nombra un tipo de otro archivo (constructor, retorno libre o de
    /// método, literal, campo): el grafo la recorre con tope de 8.
    Chain(Vec<ChainStep>),
}

/// T-RUST-19BD: un paso de la cadena diferida, espejo de
/// [`mcview_facts::ReceiverStep`] mientras el extractor aún junta las
/// ligaduras de la función.
#[derive(Clone)]
enum ChainStep {
    Root { name: String, path: String },
    Field { field: String, index: Option<u32> },
    MethodReturn { method: String, unwrapped: bool },
    AssocReturn { owner: String, owner_path: String, method: String, unwrapped: bool },
    FreeReturn { name: String, module: String, unwrapped: bool },
}

impl ChainStep {
    fn en_hecho(&self) -> ReceiverStep {
        match self {
            ChainStep::Root { name, path } => {
                ReceiverStep::Root { name: name.clone(), path: path.clone() }
            }
            ChainStep::Field { field, index } => {
                ReceiverStep::Field { field: field.clone(), index: *index }
            }
            ChainStep::MethodReturn { method, unwrapped } => ReceiverStep::MethodReturn {
                method: method.clone(),
                unwrapped: *unwrapped,
            },
            ChainStep::AssocReturn { owner, owner_path, method, unwrapped } => {
                ReceiverStep::AssocReturn {
                    owner: owner.clone(),
                    owner_path: owner_path.clone(),
                    method: method.clone(),
                    unwrapped: *unwrapped,
                }
            }
            ChainStep::FreeReturn { name, module, unwrapped } => ReceiverStep::FreeReturn {
                name: name.clone(),
                module: module.clone(),
                unwrapped: *unwrapped,
            },
        }
    }

    fn marcar_unwrapped(&mut self) -> bool {
        match self {
            ChainStep::MethodReturn { unwrapped, .. }
            | ChainStep::AssocReturn { unwrapped, .. }
            | ChainStep::FreeReturn { unwrapped, .. } => {
                *unwrapped = true;
                true
            }
            _ => false,
        }
    }
}

/// T-RUST-19BD: tope de profundidad de las cadenas diferidas.
const MAX_CHAIN: usize = 8;

/// T-RUST-19EB: el patrón diferido de un campo (sin la llamada: línea,
/// método y receptor los pone el sitio).
#[derive(Clone)]
struct PatTemplate {
    owner: String,
    owner_path: String,
    variant: String,
    field: String,
    index: Option<u32>,
}

/// T-RUST-19EB: una ligadura de la función con su rango visible en
/// bytes. `pos` es el byte de la ligadura; `[lo, hi]` el alcance donde
/// vale (el brazo, el bloque siguiente al `let`, el cuerpo del `while`).
struct ScopedBinding {
    name: String,
    pos: usize,
    lo: usize,
    hi: usize,
    ty: Option<BindTy>,
    /// T-RUST-19BD: la ruta calificada del tipo si el `Typed` la conoce
    /// (parámetro, `let` anotado o campo de patrón, por el `use`).
    ty_path: Option<String>,
}

/// T-RUST-19EB: los tipos de una función: el mapa histórico de 19CO
/// (`env`, una ligadura indudable por nombre) más las ligaduras con
/// alcance para los nombres que salen de un patrón de campo, donde la
/// sombra y el brazo mandan por posición y no por conteo global.
struct FnTypes {
    env: BTreeMap<String, String>,
    /// T-RUST-19BE: procedencia del tipo de `env`, misma clave
    /// (`annotation`/`constructor`/`return`).
    env_origin: BTreeMap<String, &'static str>,
    scoped: Vec<ScopedBinding>,
    pattern_names: BTreeSet<String>,
}

enum ScopedLookup {
    NotPattern,
    Untyped,
    Typed(String, &'static str),
    Deferred(PatTemplate),
    Chain,
}

/// La variable ligada directamente por un subpatrón (`x`, `mut x`,
/// `ref x`, `at @ _`, campo abreviado). Los subpatrones compuestos no
/// ligan aquí: sus nombres quedan sin tipo, como hoy.
fn binding_name(node: Node, src: &str) -> Option<(String, usize)> {
    match node.kind() {
        "identifier" | "shorthand_field_identifier" => {
            let t = text(node, src);
            (!t.is_empty()).then(|| (t.to_owned(), node.start_byte()))
        }
        "mut_pattern" | "ref_pattern" | "captured_pattern" => children_of(node)
            .into_iter()
            .filter(|c| c.is_named())
            .find_map(|c| binding_name(c, src)),
        _ => None,
    }
}

/// Ruta calificada de un tipo escrito en `segs` desde el módulo del
/// llamante: por `use`, por definición en este archivo, o por la
/// resolución de rutas de siempre. `None` si no resuelve a nada propio.
fn qualified_type_segs(
    segs: &[String],
    caller: &[String],
    own_crate: Option<&str>,
    use_map: &BTreeMap<String, Vec<String>>,
    mod_decls: &BTreeSet<String>,
    same_file: &BTreeSet<String>,
) -> Option<Vec<String>> {
    if segs.len() == 1 {
        if let Some(mapped) = use_map.get(&segs[0]) {
            return resolve_path(caller, own_crate, use_map, mod_decls, mapped);
        }
        if same_file.contains(&segs[0]) {
            let mut out = caller.to_vec();
            out.push(segs[0].clone());
            return Some(out);
        }
        return None;
    }
    if matches!(segs.first().map(String::as_str), Some("std" | "core" | "alloc")) {
        return None;
    }
    resolve_path(caller, own_crate, use_map, mod_decls, segs)
}

/// T-RUST-19EB: cómo resuelve la cabeza de un patrón de struct o de
/// variante: contra una declaración de este archivo, o diferida al
/// grafo con la ruta del tipo (`use`, módulo o nombre pelado). Lo
/// externo, lo genérico sin declarar y lo ambiguo no resuelven.
enum HeadKind {
    Decl(usize),
    Deferred(String),
}

struct HeadInfo {
    type_name: String,
    variant: Option<String>,
}

#[allow(clippy::too_many_arguments)]
fn resolve_pattern_head<'a>(
    segs_in: &[String],
    tuple: bool,
    pat: Node<'a>,
    src: &str,
    parents: &HashMap<usize, Node<'a>>,
    caller: &[String],
    decls: &[TypeDecl],
    same_file: &BTreeSet<String>,
    use_map: &BTreeMap<String, Vec<String>>,
    own_crate: Option<&str>,
    mod_decls: &BTreeSet<String>,
) -> Option<(HeadKind, HeadInfo)> {
    let mut segs = segs_in.to_vec();
    // `Self::Red` / `Self { .. }`: el tipo es el del `impl` envolvente.
    if segs.len() >= 2 && segs[segs.len() - 2] == "Self" {
        let impl_ty = enclosing_impl_type(pat, src, parents)?;
        let n = segs.len();
        segs[n - 2] = impl_ty;
    } else if segs.len() == 1 && segs[0] == "Self" {
        segs[0] = enclosing_impl_type(pat, src, parents)?;
    }
    // (tipo, segmentos del tipo, variante, desnudo)
    let classify = |s: &[String]| -> Option<(String, Vec<String>, Option<String>, bool)> {
        if s.len() >= 2 && (starts_upper(&s[s.len() - 2]) || s[s.len() - 2] == "Self") {
            Some((
                s[s.len() - 2].clone(),
                s[..s.len() - 1].to_vec(),
                Some(s[s.len() - 1].clone()),
                false,
            ))
        } else if tuple {
            Some((s.last()?.clone(), s.to_vec(), None, true))
        } else {
            Some((s.last()?.clone(), s.to_vec(), None, s.len() == 1))
        }
    };
    let (mut type_name, mut type_segs, mut variant, mut bare) = classify(&segs)?;
    // Una variante o un struct importado por su nombre pelado
    // (`use crate::tipos::Verdict::Red;`): la ruta del `use` clasifica.
    if bare {
        if let Some(mapped) = use_map.get(&type_name).cloned() {
            if let Some((tn, ts, var, _)) = classify(&mapped) {
                type_name = tn;
                type_segs = ts;
                variant = var;
                bare = false;
            }
        }
    }
    let matches_decl = |d: &TypeDecl| -> bool {
        if tuple {
            // T-RUST-19EB Do 2: solo variantes de tupla de un enum.
            if bare {
                d.variant.as_deref() == Some(type_name.as_str())
            } else {
                d.name == type_name && d.variant == variant
            }
        } else if bare {
            (d.name == type_name && d.variant.is_none())
                || d.variant.as_deref() == Some(type_name.as_str())
        } else if variant.is_some() {
            d.name == type_name && d.variant == variant
        } else {
            d.name == type_name && d.variant.is_none()
        }
    };
    let cand: Vec<usize> = decls
        .iter()
        .enumerate()
        .filter(|(_, d)| matches_decl(d))
        .map(|(i, _)| i)
        .collect();
    let qualified = qualified_type_segs(type_segs.as_slice(), caller, own_crate, use_map, mod_decls, same_file);
    if let Some(q) = &qualified {
        if let Some((qname, qmod)) = q.split_last() {
            let hit: Vec<usize> = cand
                .iter()
                .copied()
                .filter(|&i| decls[i].name == *qname && decls[i].module.as_slice() == qmod)
                .collect();
            if hit.len() == 1 {
                return Some((
                    HeadKind::Decl(hit[0]),
                    HeadInfo {
                        type_name,
                        variant,
                    },
                ));
            }
            if hit.len() > 1 {
                return None;
            }
        }
    }
    if qualified.is_none() && cand.len() == 1 {
        return Some((
            HeadKind::Decl(cand[0]),
            HeadInfo {
                type_name,
                variant,
            },
        ));
    }
    // Diferido: nunca para un enum externo ni un tipo de la prelude sin
    // `use` ni definición que lo traiga.
    if matches!(
        type_segs.first().map(String::as_str),
        Some("std" | "core" | "alloc")
    ) {
        return None;
    }
    if PRELUDE_TYPES.contains(&type_name.as_str())
        && !same_file.contains(&type_name)
        && !use_map.contains_key(&type_name)
    {
        return None;
    }
    let mut owner_path = qualified;
    if owner_path.is_none() && variant.is_some() {
        // `Verdict::Red` sin `use` que sustituya: la ruta escrita menos
        // la variante; el grafo exige declaración única por ese nombre.
        if let Some(mut f) = resolve_path(caller, own_crate, use_map, mod_decls, &segs) {
            if f.len() >= 2 {
                f.pop();
                owner_path = Some(f);
            }
        }
    }
    let owner_path = owner_path?;
    Some((
        HeadKind::Deferred(owner_path.join("::")),
        HeadInfo {
            type_name,
            variant,
        },
    ))
}

/// Una ligadura directa de un patrón de campo, con su tipo si se pudo.
struct PatBind {
    name: String,
    pos: usize,
    ty: Option<BindTy>,
    ty_path: Option<String>,
}

/// T-RUST-19EB: las variables ligadas directamente por los campos de un
/// `struct_pattern`/`tuple_struct_pattern` y el tipo declarado de cada
/// campo. Los subpatrones anidados y las alternativas (`|`) no tipan:
/// quedan para el recorrido de nombres de siempre, sin tipo.
#[allow(clippy::too_many_arguments)]
fn pattern_field_bindings<'a>(
    pat_in: Node<'a>,
    src: &str,
    parents: &HashMap<usize, Node<'a>>,
    file_base: &[String],
    decls: &[TypeDecl],
    same_file: &BTreeSet<String>,
    use_map: &BTreeMap<String, Vec<String>>,
    own_crate: Option<&str>,
    mod_decls: &BTreeSet<String>,
) -> Vec<PatBind> {
    let mut pat = pat_in;
    if pat.kind() == "match_pattern" {
        let mut found = None;
        for c in children_of(pat) {
            if !c.is_named() && c.kind() == "if" {
                break;
            }
            if c.is_named() {
                found = Some(c);
                break;
            }
        }
        let Some(f) = found else { return Vec::new() };
        pat = f;
    }
    if !matches!(pat.kind(), "struct_pattern" | "tuple_struct_pattern") {
        return Vec::new();
    }
    let tuple = pat.kind() == "tuple_struct_pattern";
    let Some(head) = pat.child_by_field_name("type") else {
        return Vec::new();
    };
    let Some(segs) = path_segments(head, src) else {
        return Vec::new();
    };
    let mut caller = file_base.to_vec();
    caller.extend(inline_mods(pat, src, parents));
    let Some((kind, info)) = resolve_pattern_head(
        &segs,
        tuple,
        pat,
        src,
        parents,
        &caller,
        decls,
        same_file,
        use_map,
        own_crate,
        mod_decls,
    ) else {
        return Vec::new();
    };
    let template = |owner_path: &str, variant: &str, field: &str, index: Option<u32>| BindTy::Deferred(PatTemplate {
        owner: info.type_name.clone(),
        owner_path: owner_path.to_owned(),
        variant: variant.to_owned(),
        field: field.to_owned(),
        index,
    });
    let mut out = Vec::new();
    if tuple {
        let mut pos = 0usize;
        for c in children_of(pat) {
            if c == head || matches!(c.kind(), "(" | ")" | ",") {
                continue;
            }
            let cur = pos;
            pos += 1;
            let Some((name, bpos)) = binding_name(c, src) else {
                continue;
            };
            let (ty, ty_path) = match &kind {
                HeadKind::Decl(i) => decls[*i]
                    .tuple
                    .get(cur)
                    .and_then(|ty| {
                        typed_name_and_path(
                            *ty,
                            src,
                            &decls[*i].generics,
                            same_file,
                            use_map,
                            own_crate,
                            &caller,
                            mod_decls,
                        )
                    })
                    .map(|(n, p)| (Some(BindTy::Typed(n, "field")), Some(p)))
                    .unwrap_or((None, None)),
                HeadKind::Deferred(p) => (
                    Some(template(
                        p,
                        info.variant.as_deref().unwrap_or(""),
                        "",
                        Some(cur as u32),
                    )),
                    None,
                ),
            };
            out.push(PatBind {
                name,
                pos: bpos,
                ty,
                ty_path,
            });
        }
    } else {
        for fp in children_of(pat) {
            if fp.kind() != "field_pattern" {
                continue;
            }
            let Some(name_node) = fp.child_by_field_name("name") else {
                continue;
            };
            let (field, bind) = if name_node.kind() == "shorthand_field_identifier" {
                (text(name_node, src).to_owned(), Some(name_node))
            } else {
                (
                    text(name_node, src).to_owned(),
                    fp.child_by_field_name("pattern"),
                )
            };
            let Some(bind) = bind else { continue };
            let Some((name, bpos)) = binding_name(bind, src) else {
                continue;
            };
            let (ty, ty_path) = match &kind {
                HeadKind::Decl(i) => decls[*i]
                    .named
                    .iter()
                    .find(|(fname, _)| *fname == field)
                    .and_then(|(_, ty)| {
                        typed_name_and_path(
                            *ty,
                            src,
                            &decls[*i].generics,
                            same_file,
                            use_map,
                            own_crate,
                            &caller,
                            mod_decls,
                        )
                    })
                    .map(|(n, p)| (Some(BindTy::Typed(n, "field")), Some(p)))
                    .unwrap_or((None, None)),
                HeadKind::Deferred(p) => (
                    Some(template(p, info.variant.as_deref().unwrap_or(""), &field, None)),
                    None,
                ),
            };
            out.push(PatBind {
                name,
                pos: bpos,
                ty,
                ty_path,
            });
        }
    }
    out
}

/// T-RUST-19EB: el receptor de `x.m()` contra las ligaduras con alcance
/// de la función. Solo manda para un nombre que sale de un patrón de
/// campo; el resto sigue con el mapa de 19CO.
fn scoped_receiver(call: Node, src: &str, ft: &FnTypes) -> (Option<String>, ScopedLookup) {
    let Some(func) = called_function(call) else {
        return (None, ScopedLookup::NotPattern);
    };
    if func.kind() != "field_expression" {
        return (None, ScopedLookup::NotPattern);
    }
    let Some(v) = func.child_by_field_name("value").and_then(|v| transparent_base(v, src)) else {
        return (None, ScopedLookup::NotPattern);
    };
    if v.kind() != "identifier" {
        return (None, ScopedLookup::NotPattern);
    }
    let name = text(v, src).to_owned();
    if !ft.pattern_names.contains(&name) {
        return (Some(name), ScopedLookup::NotPattern);
    }
    let at = call.start_byte();
    let best = best_binding(&ft.scoped, &name, at);
    let lookup = match best.and_then(|b| b.ty.clone()) {
        Some(BindTy::Typed(t, o)) => ScopedLookup::Typed(t, o),
        Some(BindTy::Deferred(t)) => ScopedLookup::Deferred(t),
        Some(BindTy::Chain(_)) => ScopedLookup::Chain,
        None => ScopedLookup::Untyped,
    };
    (Some(name), lookup)
}

/// T-RUST-19BD: la ligadura que manda para `name` en `at`: la de alcance
/// más ajustado y, a igual alcance, la última escrita (el sombreado de
/// 19EB, ahora también para las cadenas de `let` de este ticket).
fn best_binding<'x>(scoped: &'x [ScopedBinding], name: &str, at: usize) -> Option<&'x ScopedBinding> {
    scoped
        .iter()
        .filter(|b| b.name == name && b.pos < at && b.lo <= at && at <= b.hi)
        .min_by_key(|b| (b.hi - b.lo, std::cmp::Reverse(b.pos)))
}

/// T-RUST-19BD: el módulo del llamante para calificar tipos escritos en
/// `node`: la base del archivo más los `mod` en línea que lo envuelven.
fn caller_mods<'a>(
    node: Node<'a>,
    src: &str,
    parents: &HashMap<usize, Node<'a>>,
    file_base: &[String],
) -> Vec<String> {
    let mut caller = file_base.to_vec();
    caller.extend(inline_mods(node, src, parents));
    caller
}

/// T-RUST-19BD: los segmentos del TIPO de un literal de struct: en
/// `Verdict::Red { … }` el tipo es `Verdict` (el primer segmento con
/// forma de tipo); en `crate::pila::Pila { … }` es la ruta entera.
fn struct_type_segs(segs: &[String]) -> Option<Vec<String>> {
    let i = segs.iter().position(|s| starts_upper(s))?;
    if i + 1 < segs.len() && starts_upper(&segs[i + 1]) {
        Some(segs[..=i].to_vec())
    } else {
        Some(segs.to_vec())
    }
}

/// T-RUST-19BD: la cadena diferida del receptor completo de una llamada
/// `expr.m()`: campos (`c.pila`), métodos que devuelven otro tipo
/// (`p.otra()`) y literales, desde una raíz escrita (parámetro, `let`,
/// `self`) o desde la cadena diferida de un `let` previo. `None` ante
/// cualquier forma no reconocida o sobre el tope de 8.
#[allow(clippy::too_many_arguments)]
fn receiver_chain_steps<'a>(
    expr_in: Node<'a>,
    src: &str,
    parents: &HashMap<usize, Node<'a>>,
    scoped: &[ScopedBinding],
    file_base: &[String],
    same_file: &BTreeSet<String>,
    use_map: &BTreeMap<String, Vec<String>>,
    own_crate: Option<&str>,
    mod_decls: &BTreeSet<String>,
) -> Option<Vec<ChainStep>> {
    let expr = transparent_base(expr_in, src)?;
    match expr.kind() {
        "identifier" => {
            let name = text(expr, src).to_owned();
            if name == "self" {
                let segs = enclosing_impl_segs(expr, src, parents)?;
                let tname = segs.last()?.clone();
                let caller = caller_mods(expr, src, parents, file_base);
                let path =
                    qualified_type_segs(&segs, &caller, own_crate, use_map, mod_decls, same_file)
                        .map(|p| p.join("::"))
                        .unwrap_or_else(|| tname.clone());
                return Some(vec![ChainStep::Root { name: tname, path }]);
            }
            let b = best_binding(scoped, &name, expr.start_byte())?;
            match &b.ty {
                Some(BindTy::Chain(steps)) => Some(steps.clone()),
                Some(BindTy::Typed(t, _)) => Some(vec![ChainStep::Root {
                    name: t.clone(),
                    path: b.ty_path.clone().unwrap_or_else(|| t.clone()),
                }]),
                _ => None,
            }
        }
        "field_expression" => {
            let value = expr.child_by_field_name("value")?;
            let field = text(expr.child_by_field_name("field")?, src).to_owned();
            let mut steps = receiver_chain_steps(
                value, src, parents, scoped, file_base, same_file, use_map, own_crate, mod_decls,
            )?;
            steps.push(ChainStep::Field { field, index: None });
            (steps.len() <= MAX_CHAIN).then_some(steps)
        }
        "call_expression" => {
            let mut func = expr.child_by_field_name("function")?;
            while func.kind() == "generic_function" {
                func = func.child_by_field_name("function")?;
            }
            if func.kind() != "field_expression" {
                return None;
            }
            let recv = func.child_by_field_name("value")?;
            let method = text(func.child_by_field_name("field")?, src).to_owned();
            let mut steps = receiver_chain_steps(
                recv, src, parents, scoped, file_base, same_file, use_map, own_crate, mod_decls,
            )?;
            steps.push(ChainStep::MethodReturn { method, unwrapped: false });
            (steps.len() <= MAX_CHAIN).then_some(steps)
        }
        "try_expression" => {
            let inner = expr
                .child_by_field_name("value")
                .or_else(|| children_of(expr).into_iter().find(|c| c.is_named()))?;
            let mut steps = receiver_chain_steps(
                inner, src, parents, scoped, file_base, same_file, use_map, own_crate, mod_decls,
            )?;
            if steps.last_mut().is_some_and(|last| last.marcar_unwrapped()) {
                Some(steps)
            } else {
                None
            }
        }
        "struct_expression" => {
            let segs = constructed_segments(expr, src)?;
            let tsegs = struct_type_segs(&segs)?;
            let tname = tsegs.last()?.clone();
            if !project_type(&tname, Some(&tsegs), same_file, use_map, own_crate) {
                return None;
            }
            let caller = caller_mods(expr, src, parents, file_base);
            let path =
                qualified_type_segs(&tsegs, &caller, own_crate, use_map, mod_decls, same_file)
                    .map(|p| p.join("::"))
                    .unwrap_or_else(|| tname.clone());
            Some(vec![ChainStep::Root { name: tname, path }])
        }
        _ => None,
    }
}

/// T-RUST-19BD: la cadena diferida de `let x = <valor>` cuando el valor
/// lo dice solo a medias desde este archivo: `Pila::new()` o
/// `crear()` (el retorno vive en otro archivo), `p.otra()` (el método
/// también), un literal de struct o un campo de otro tipo. El tipo
/// externo (`Vec::new`) no se difiere: queda como hoy, sin arista.
#[allow(clippy::too_many_arguments)]
fn initializer_chain<'a>(
    value: Node<'a>,
    src: &str,
    fn_node: Node<'a>,
    parents: &HashMap<usize, Node<'a>>,
    generics: &BTreeSet<String>,
    same_file: &BTreeSet<String>,
    use_map: &BTreeMap<String, Vec<String>>,
    own_crate: Option<&str>,
    mod_decls: &BTreeSet<String>,
    file_base: &[String],
    bound_here: &BTreeSet<String>,
    scoped: &[ScopedBinding],
) -> Option<Vec<ChainStep>> {
    let caller = caller_mods(fn_node, src, parents, file_base);
    let mut unwrapped = false;
    let mut v = value;
    loop {
        match v.kind() {
            "try_expression" => {
                unwrapped = true;
                v = v
                    .child_by_field_name("value")
                    .or_else(|| children_of(v).into_iter().find(|c| c.is_named()))?;
            }
            "parenthesized_expression" => {
                v = children_of(v).into_iter().find(|c| c.is_named())?;
            }
            _ => break,
        }
    }
    let mut steps = match v.kind() {
        "call_expression" => {
            let mut func = v.child_by_field_name("function")?;
            while func.kind() == "generic_function" {
                func = func.child_by_field_name("function")?;
            }
            match func.kind() {
                "scoped_identifier" => {
                    let segs = path_segments(func, src)?;
                    if segs.len() < 2 {
                        return None;
                    }
                    let fname = segs.last()?.clone();
                    let mut owner_segs = segs[..segs.len() - 1].to_vec();
                    if owner_segs.last().map(String::as_str) == Some("Self") {
                        owner_segs = enclosing_impl_segs(func, src, parents)?;
                    }
                    let tname = owner_segs.last()?.clone();
                    if !starts_upper(&tname) || generics.contains(&tname) {
                        return None;
                    }
                    if !project_type(&tname, Some(&owner_segs), same_file, use_map, own_crate) {
                        return None;
                    }
                    let owner_path = qualified_type_segs(
                        &owner_segs,
                        &caller,
                        own_crate,
                        use_map,
                        mod_decls,
                        same_file,
                    )
                    .map(|p| p.join("::"))
                    .unwrap_or_else(|| tname.clone());
                    vec![ChainStep::AssocReturn {
                        owner: tname,
                        owner_path,
                        method: fname,
                        unwrapped,
                    }]
                }
                "identifier" => {
                    let fname = text(func, src).to_owned();
                    if bound_here.contains(&fname) || starts_upper(&fname) {
                        return None;
                    }
                    let module = qualified_type_segs(
                        std::slice::from_ref(&fname),
                        &caller,
                        own_crate,
                        use_map,
                        mod_decls,
                        same_file,
                    )
                    .map(|p| p[..p.len().saturating_sub(1)].join("::"))
                    .unwrap_or_default();
                    vec![ChainStep::FreeReturn { name: fname, module, unwrapped }]
                }
                "field_expression" => {
                    let recv = func.child_by_field_name("value")?;
                    let method = text(func.child_by_field_name("field")?, src).to_owned();
                    let mut s = receiver_chain_steps(
                        recv,
                        src,
                        parents,
                        scoped,
                        file_base,
                        same_file,
                        use_map,
                        own_crate,
                        mod_decls,
                    )?;
                    s.push(ChainStep::MethodReturn { method, unwrapped });
                    s
                }
                _ => return None,
            }
        }
        _ => {
            let mut s = receiver_chain_steps(
                value, src, parents, scoped, file_base, same_file, use_map, own_crate, mod_decls,
            )?;
            if unwrapped
                && !s.last_mut().is_some_and(|last| last.marcar_unwrapped())
            {
                return None;
            }
            s
        }
    };
    if steps.len() > MAX_CHAIN {
        return None;
    }
    // El `?` ya quedó marcado en el paso de retorno; un try sobre otra
    // forma no tipa (lo cubre el armado de la cadena).
    let _ = &mut steps;
    Some(steps)
}

/// T-RUST-19BD: la cadena diferida de un sitio `expr.m()` que ningún
/// camino de 19CO/19EB/19DK resolvió: un local ligado por un `let` con
/// cadena (el sombreado manda por posición) o un receptor compuesto
/// (campo, método o literal). Devuelve el nombre del local (`""` si el
/// receptor no es un nombre solo) y los pasos.
#[allow(clippy::too_many_arguments)]
fn deferred_for_call<'a>(
    call: Node<'a>,
    src: &str,
    ft: &FnTypes,
    parents: &HashMap<usize, Node<'a>>,
    file_base: &[String],
    same_file: &BTreeSet<String>,
    use_map: &BTreeMap<String, Vec<String>>,
    own_crate: Option<&str>,
    mod_decls: &BTreeSet<String>,
) -> Option<(String, Vec<ChainStep>)> {
    let func = called_function(call)?;
    if func.kind() != "field_expression" {
        return None;
    }
    let recv = func.child_by_field_name("value")?;
    let base = transparent_base(recv, src)?;
    if base.kind() == "identifier" {
        let name = text(base, src).to_owned();
        if name == "self" {
            return None;
        }
        let b = best_binding(&ft.scoped, &name, call.start_byte())?;
        return match &b.ty {
            Some(BindTy::Chain(steps)) => Some((name, steps.clone())),
            _ => None,
        };
    }
    let steps = receiver_chain_steps(
        recv, src, parents, &ft.scoped, file_base, same_file, use_map, own_crate, mod_decls,
    )?;
    Some((String::new(), steps))
}

/// T-RUST-19CO: tipo de cada local/parámetro de una función, solo cuando es
/// indudable: una única ligadura del nombre con tipo conocido (anotación,
/// parámetro `x: T`/`&T`/`&mut T`, o constructor/llamada libre cuyo retorno
/// declara el archivo) y ninguna reasignación, sombra ni ligadura de patrón
/// que lo pise. Lo que no se sabe queda fuera, igual que hoy.
#[allow(clippy::too_many_arguments)]
fn local_type_env<'a>(
    fn_node: Node<'a>,
    src: &str,
    same_file: &BTreeSet<String>,
    use_map: &BTreeMap<String, Vec<String>>,
    own_crate: Option<&str>,
    free_returns: &BTreeMap<String, Vec<Option<ReturnKind>>>,
    method_returns: &BTreeMap<(String, String), Vec<Option<ReturnKind>>>,
    parents: &HashMap<usize, Node<'a>>,
    // Nombres que la función liga en cualquier punto (parámetros, lets,
    // patrones): un local así sombrea a la función libre homónima. El
    // llamante ya lo recorrió una vez por función y lo reusa.
    bound_here: &BTreeSet<String>,
    decls: &[TypeDecl<'a>],
    file_base: &[String],
    mod_decls: &BTreeSet<String>,
) -> FnTypes {
    let generics: BTreeSet<String> = generic_bounds(fn_node, src).into_keys().collect();
    // T-RUST-19BD: el módulo de la función, para calificar los tipos que
    // escriben sus parámetros y `let` (el `use` decide entre homónimos).
    let caller_fn = caller_mods(fn_node, src, parents, file_base);
    // Cada nombre ligado deja un evento en orden de walk: `Some(tipo)` si esa
    // ligadura lo sabe, `None` si no (o si es una reasignación/sombra). Solo
    // sobrevive el nombre con UN evento y de tipo conocido.
    let mut events: BTreeMap<String, Vec<Option<(String, &'static str)>>> = BTreeMap::new();
    let bind = |events: &mut BTreeMap<String, Vec<Option<(String, &'static str)>>>,
                name: String,
                ty: Option<(String, &'static str)>| {
        if !name.is_empty() {
            events.entry(name).or_default().push(ty);
        }
    };
    let bind_pattern =
        |events: &mut BTreeMap<String, Vec<Option<(String, &'static str)>>>, pat: Node| {
        let mut names = BTreeSet::new();
        pattern_names(pat, src, &mut names);
        for name in names {
            bind(events, name, None);
        }
    };
    // T-RUST-19EB: las mismas ligaduras con alcance visible, para los
    // nombres que salen de un patrón de campo (el mapa de arriba sigue
    // descartando todo nombre con más de un evento, patrón incluido).
    let mut scoped: Vec<ScopedBinding> = Vec::new();
    let mut pattern_names_set: BTreeSet<String> = BTreeSet::new();
    let block_end = |node: Node| -> usize {
        let mut cur = node;
        while let Some(p) = parent_in(cur, parents) {
            if p.kind() == "block" {
                return p.end_byte();
            }
            cur = p;
        }
        fn_node.end_byte()
    };
    let push_scoped = |scoped: &mut Vec<ScopedBinding>,
                       pattern_names_set: &mut BTreeSet<String>,
                       pat: Node,
                       lo: usize,
                       hi: usize,
                       extract: bool,
                       src: &str,
                       parents: &HashMap<usize, Node<'a>>,
                       file_base: &[String],
                       decls: &[TypeDecl<'a>],
                       same_file: &BTreeSet<String>,
                       use_map: &BTreeMap<String, Vec<String>>,
                       own_crate: Option<&str>,
                       mod_decls: &BTreeSet<String>| {
        let binds = if extract {
            pattern_field_bindings(
                pat, src, parents, file_base, decls, same_file, use_map, own_crate, mod_decls,
            )
        } else {
            Vec::new()
        };
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for b in &binds {
            seen.insert(b.name.clone());
            if b.ty.is_some() {
                pattern_names_set.insert(b.name.clone());
            }
            scoped.push(ScopedBinding {
                name: b.name.clone(),
                pos: b.pos,
                lo,
                hi,
                ty: b.ty.clone(),
                ty_path: b.ty_path.clone(),
            });
        }
        let mut names = BTreeSet::new();
        pattern_names(pat, src, &mut names);
        for name in names {
            if !seen.contains(&name) {
                scoped.push(ScopedBinding {
                    name,
                    pos: pat.start_byte(),
                    lo,
                    hi,
                    ty: None,
                    ty_path: None,
                });
            }
        }
    };
    let params = fn_node.child_by_field_name("parameters");
    if let Some(params) = params {
        for p in children_of(params) {
            if p.kind() != "parameter" {
                continue;
            }
            let (Some(pat), Some(ty)) = (
                p.child_by_field_name("pattern"),
                p.child_by_field_name("type"),
            ) else {
                continue;
            };
            if pat.kind() == "identifier" {
                let t = typed_name_and_path(
                    ty,
                    src,
                    &generics,
                    same_file,
                    use_map,
                    own_crate,
                    &caller_fn,
                    mod_decls,
                );
                let nm = text(pat, src).to_owned();
                scoped.push(ScopedBinding {
                    name: nm.clone(),
                    pos: pat.start_byte(),
                    lo: fn_node.start_byte(),
                    hi: fn_node.end_byte(),
                    ty: t.as_ref().map(|(n, _)| BindTy::Typed(n.clone(), "annotation")),
                    ty_path: t.as_ref().map(|(_, p)| p.clone()),
                });
                bind(&mut events, nm, t.map(|(n, _)| (n, "annotation")));
            } else {
                push_scoped(
                    &mut scoped,
                    &mut pattern_names_set,
                    pat,
                    fn_node.start_byte(),
                    fn_node.end_byte(),
                    false,
                    src,
                    parents,
                    file_base,
                    decls,
                    same_file,
                    use_map,
                    own_crate,
                    mod_decls,
                );
                bind_pattern(&mut events, pat);
            }
        }
    }
    // En el orden en que se escribe: la cadena de un `let` sale de las
    // ligaduras anteriores, y al revés tomaba el tipo ya sombreado
    // (`let p = otra(); let x = p.m();` con un parámetro `p`).
    let mut stack: Vec<Node> = children_of(fn_node).into_iter().rev().collect();
    while let Some(n) = stack.pop() {
        match n.kind() {
            "function_item" | "function_signature_item" => continue,
            "parameter" => {
                // Un parámetro de closure liga su propio nombre: la variable
                // del cuerpo deja de ser la de afuera (Do 3: closures no se tipan).
                if parent_in(n, parents).map(|p| p.kind()) == Some("closure_parameters") {
                    if let Some(pat) = n.child_by_field_name("pattern") {
                        let mut clo = n;
                        while let Some(p) = parent_in(clo, parents) {
                            if p.kind() == "closure_expression" {
                                clo = p;
                                break;
                            }
                            clo = p;
                        }
                        push_scoped(
                            &mut scoped,
                            &mut pattern_names_set,
                            pat,
                            clo.start_byte(),
                            clo.end_byte(),
                            false,
                            src,
                            parents,
                            file_base,
                            decls,
                            same_file,
                            use_map,
                            own_crate,
                            mod_decls,
                        );
                        bind_pattern(&mut events, pat);
                    }
                }
            }
            // `|x| …` sin tipo: la gramática deja el patrón suelto, sin
            // `parameter`, y también liga su nombre dentro de la clausura.
            "closure_parameters" => {
                let clo = parent_in(n, parents).unwrap_or(n);
                for pat in children_of(n) {
                    if !pat.is_named() || pat.kind() == "parameter" {
                        continue;
                    }
                    push_scoped(
                        &mut scoped,
                        &mut pattern_names_set,
                        pat,
                        clo.start_byte(),
                        clo.end_byte(),
                        false,
                        src,
                        parents,
                        file_base,
                        decls,
                        same_file,
                        use_map,
                        own_crate,
                        mod_decls,
                    );
                    bind_pattern(&mut events, pat);
                }
            }
            "let_declaration" => {
                let Some(pat) = n.child_by_field_name("pattern") else {
                    continue;
                };
                if pat.kind() != "identifier" {
                    // Incluye el `let … else`: la variable vale desde el
                    // fin del `let` hasta el fin del bloque envolvente.
                    push_scoped(
                        &mut scoped,
                        &mut pattern_names_set,
                        pat,
                        n.end_byte(),
                        block_end(n),
                        true,
                        src,
                        parents,
                        file_base,
                        decls,
                        same_file,
                        use_map,
                        own_crate,
                        mod_decls,
                    );
                    bind_pattern(&mut events, pat);
                    // El valor también se recorre: puede traer un `match`.
                    stack.extend(children_of(n).into_iter().rev());
                    continue;
                }
                // T-RUST-19BD: primero lo que el archivo ya sabe (19CO);
                // si el inicializador nombra un tipo de otro archivo, la
                // ligadura viaja diferida y el grafo la completa. El
                // evento del mapa histórico sigue `None` en ese caso: el
                // sombreado múltiple no gana el mapa, gana la posición.
                let (bind_ty, ty_path, event_ty): (
                    Option<BindTy>,
                    Option<String>,
                    Option<(String, &'static str)>,
                ) = if let Some(ty) = n.child_by_field_name("type") {
                        match typed_name_and_path(
                            ty,
                            src,
                            &generics,
                            same_file,
                            use_map,
                            own_crate,
                            &caller_fn,
                            mod_decls,
                        ) {
                            Some((tn, tp)) => (
                                Some(BindTy::Typed(tn.clone(), "annotation")),
                                Some(tp),
                                Some((tn, "annotation")),
                            ),
                            None => (None, None, None),
                        }
                    } else if let Some(v) = n.child_by_field_name("value") {
                        match initializer_type(
                            v, src, fn_node, parents, &generics, same_file, use_map, own_crate,
                            free_returns, method_returns, &bound_here,
                        ) {
                            Some((t, o)) => {
                                let tp = qualified_type_segs(
                                    std::slice::from_ref(&t),
                                    &caller_fn,
                                    own_crate,
                                    use_map,
                                    mod_decls,
                                    same_file,
                                )
                                .map(|p| p.join("::"))
                                .unwrap_or_else(|| t.clone());
                                (
                                    Some(BindTy::Typed(t.clone(), o)),
                                    Some(tp),
                                    Some((t, o)),
                                )
                            }
                            None => match initializer_chain(
                                v,
                                src,
                                fn_node,
                                parents,
                                &generics,
                                same_file,
                                use_map,
                                own_crate,
                                mod_decls,
                                file_base,
                                &bound_here,
                                &scoped,
                            ) {
                                Some(steps) => (Some(BindTy::Chain(steps)), None, None),
                                None => (None, None, None),
                            },
                        }
                    } else {
                        (None, None, None)
                    };
                let nm = text(pat, src).to_owned();
                scoped.push(ScopedBinding {
                    name: nm.clone(),
                    pos: pat.start_byte(),
                    lo: n.end_byte(),
                    hi: block_end(n),
                    ty: bind_ty,
                    ty_path,
                });
                bind(&mut events, nm, event_ty);
            }
            "let_condition" => {
                if let Some(pat) = n.child_by_field_name("pattern") {
                    // `if let` vale en la consecuencia; `while let`, en el cuerpo.
                    let scope = parent_in(n, parents).and_then(|p| {
                        p.child_by_field_name("consequence")
                            .or_else(|| p.child_by_field_name("body"))
                    });
                    let (lo, hi) = scope
                        .map(|s| (s.start_byte(), s.end_byte()))
                        .unwrap_or((n.start_byte(), fn_node.end_byte()));
                    push_scoped(
                        &mut scoped,
                        &mut pattern_names_set,
                        pat,
                        lo,
                        hi,
                        true,
                        src,
                        parents,
                        file_base,
                        decls,
                        same_file,
                        use_map,
                        own_crate,
                        mod_decls,
                    );
                    bind_pattern(&mut events, pat);
                }
            }
            "for_expression" => {
                if let Some(pat) = n.child_by_field_name("pattern") {
                    let (lo, hi) = n
                        .child_by_field_name("body")
                        .map(|s| (s.start_byte(), s.end_byte()))
                        .unwrap_or((n.start_byte(), fn_node.end_byte()));
                    push_scoped(
                        &mut scoped,
                        &mut pattern_names_set,
                        pat,
                        lo,
                        hi,
                        false,
                        src,
                        parents,
                        file_base,
                        decls,
                        same_file,
                        use_map,
                        own_crate,
                        mod_decls,
                    );
                    bind_pattern(&mut events, pat);
                }
            }
            "match_arm" => {
                if let Some(pat) = n.child_by_field_name("pattern") {
                    push_scoped(
                        &mut scoped,
                        &mut pattern_names_set,
                        pat,
                        n.start_byte(),
                        n.end_byte(),
                        true,
                        src,
                        parents,
                        file_base,
                        decls,
                        same_file,
                        use_map,
                        own_crate,
                        mod_decls,
                    );
                    bind_pattern(&mut events, pat);
                }
            }
            "assignment_expression" | "compound_assignment_expr" => {
                if let Some(left) = n.child_by_field_name("left") {
                    if left.kind() == "identifier" {
                        scoped.push(ScopedBinding {
                            name: text(left, src).to_owned(),
                            pos: left.start_byte(),
                            lo: n.start_byte(),
                            hi: block_end(n),
                            ty: None,
                            ty_path: None,
                        });
                        bind(&mut events, text(left, src).to_owned(), None);
                    }
                }
            }
            _ => {}
        }
        stack.extend(children_of(n).into_iter().rev());
    }
    let mut env = BTreeMap::new();
    let mut env_origin = BTreeMap::new();
    for (name, evs) in &events {
        if let [Some((t, o))] = evs.as_slice() {
            env.insert(name.clone(), t.clone());
            env_origin.insert(name.clone(), *o);
        }
    }
    FnTypes {
        env,
        env_origin,
        scoped,
        pattern_names: pattern_names_set,
    }
}

/// Whether the bytes just before `i` end in `::` (whitespace skipped):
/// the right half of a path, owned by the qualified scanner. A single `:`
/// never excludes on this side — `"clave": valor` in `json!` IS a use.
fn prev_is_path_sep(bytes: &[u8], i: usize) -> bool {
    let mut k = i;
    let mut colons = 0;
    while k > 0 && colons < 2 {
        k -= 1;
        if bytes[k].is_ascii_whitespace() {
            continue;
        }
        if bytes[k] == b':' {
            colons += 1;
            continue;
        }
        break;
    }
    colons == 2
}

fn next_sig(bytes: &[u8], mut i: usize) -> Option<u8> {
    while i < bytes.len() {
        if !bytes[i].is_ascii_whitespace() {
            return Some(bytes[i]);
        }
        i += 1;
    }
    None
}

/// Identificadores interpolados en los literales de un árbol de tokens de
/// macro (T-RUST-04Q4): `format!("{ETIQUETA}..")` usa la constante
/// `ETIQUETA` aunque viva dentro del string, que el barrido de macros
/// normalmente borra. Devuelve `(byte offset, name)` de cada captura
/// `{ident}` / `{ident:spec}` / `{ident.campo}` / `{ident[i]}`; las llaves
/// escapadas (`{{`, `}}`) no cuentan y el texto plano tampoco: sin llaves
/// no hay interpolación. El llamante decide si el nombre resuelve (mismo
/// archivo o `use`); aquí solo se reconoce la forma.
fn format_interpolations(token_text: &str) -> Vec<(usize, String)> {
    let bytes = token_text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'"' {
            i += 1;
            continue;
        }
        // ¿String cruda? hashes entre la `r`/`br` y la comilla de apertura.
        let mut hashes = 0;
        let mut j = i;
        while j > 0 && bytes[j - 1] == b'#' {
            hashes += 1;
            j -= 1;
        }
        let raw = hashes > 0 && j > 0 && bytes[j - 1] == b'r';
        let start = i + 1;
        let mut end = bytes.len();
        let mut k = start;
        while k < bytes.len() {
            if raw {
                if bytes[k] == b'"'
                    && bytes[k + 1..].starts_with(&vec![b'#'; hashes])
                {
                    end = k;
                    break;
                }
                k += 1;
            } else if bytes[k] == b'\\' {
                k += 2;
            } else if bytes[k] == b'"' {
                end = k;
                break;
            } else {
                k += 1;
            }
        }
        // Dentro del literal: capturas `{ident}`.
        let mut p = start;
        while p + 1 < end {
            if bytes[p] == b'{' && bytes[p + 1] == b'{' {
                p += 2;
                continue;
            }
            if bytes[p] == b'{'
                && (bytes[p + 1].is_ascii_alphabetic() || bytes[p + 1] == b'_')
            {
                let mut q = p + 1;
                while q < end && (bytes[q].is_ascii_alphanumeric() || bytes[q] == b'_') {
                    q += 1;
                }
                if q < end && matches!(bytes[q], b'}' | b':' | b'.' | b'[') {
                    out.push((p + 1, token_text[p + 1..q].to_owned()));
                }
                p = q;
                continue;
            }
            p += 1;
        }
        i = (end + 1 + if raw { hashes } else { 0 }).min(bytes.len());
    }
    out
}

/// Bare identifiers in one macro invocation's token tree: `(byte offset,
/// name)`, in source order (T-RUST-04Q2 T1 candidates, the 04P rule behind
/// them: what is ambiguous stays weak, never a firm edge). Skips what the
/// qualified scanner owns (identifiers touching `::`), macro names
/// (`foo!`), string prefixes (`b"`, `r"`), lifetimes (`'a`), raw-identifier
/// marks (`r#x`), metavariables (`$x`), and keywords: everything else is a
/// candidate the bridge weighs through its usual cascade. String and
/// comment contents never reach the scanner (the blanking above keeps
/// offsets while erasing them).
fn macro_bare_idents(token_text: &str) -> Vec<(usize, String)> {
    let clean = blank_strings_and_comments(token_text);
    let bytes = clean.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let is_start = bytes[i].is_ascii_alphabetic() || bytes[i] == b'_';
        let prev_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        if !is_start || !prev_ok {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
            j += 1;
        }
        let word = &clean[i..j];
        let prev_imm = if i == 0 { b'\0' } else { bytes[i - 1] };
        let next_imm = if j >= bytes.len() { b'\0' } else { bytes[j] };
        // `x.name` without a call is a field, never the function of that name.
        let campo = prev_imm == b'.'
            && (i < 2 || bytes[i - 2] != b'.')
            && next_sig(bytes, j) != Some(b'(');
        if !campo
            && !is_macro_noise(word)
            && !prev_is_path_sep(bytes, i)
            && next_sig(bytes, j) != Some(b':')
            && next_imm != b'!'
            && prev_imm != b'\''
            && prev_imm != b'$'
            && prev_imm != b'#'
            && next_imm != b'#'
            && next_imm != b'"'
        {
            out.push((i, word.to_owned()));
        }
        i = j.max(i + 1);
    }
    out
}

/// Whether `dir` is one of the directories where Cargo looks for the code
/// of a package.
fn is_target_dir(dir: &str) -> bool {
    matches!(dir, "src" | "tests" | "benches" | "examples")
}

/// The package directory of a root-relative `rel`, at any depth: what comes
/// before its first `src/`, `tests/`, `benches/` or `examples/`
/// (`crates/<dir>`, `<dir>`, `sub/crates/<dir>`). A package under `crates/`
/// may be named like one of those (`crates/tests/src/lib.rs`), and so may a
/// top-level one that has a `src/` of its own. `None` for the package at
/// the root (`src/lib.rs`), which has no directory to be named after.
///
/// This is the only place that says which crate a file belongs to: the
/// extractor names modules with it and the graph resolves paths with it.
pub fn package_dir_of_rel(rel: &str) -> Option<&str> {
    let mut start = 0;
    let mut previous: Option<&str> = None;
    for part in rel.split('/') {
        let end = start + part.len();
        if end == rel.len() {
            return None; // The file itself.
        }
        let next = rel[end + 1..].split_once('/').map(|(dir, _)| dir);
        let holds_code = next.is_some_and(is_target_dir);
        if holds_code && previous == Some("crates") {
            return Some(&rel[..end]);
        }
        if is_target_dir(part) {
            let is_package = previous.is_none() && part != "src" && next == Some("src");
            return is_package.then(|| &rel[..end]);
        }
        if holds_code {
            return Some(&rel[..end]);
        }
        previous = Some(part);
        start = end + 1;
    }
    None
}

/// The name of the package directory of `rel` (`crates/<dir>/…` → `<dir>`).
fn crate_dir_of_rel(rel: &str) -> Option<&str> {
    package_dir_of_rel(rel).and_then(|dir| dir.rsplit('/').next())
}

/// `rel` as seen from its own package: `src/…`, `tests/…`.
pub fn rel_in_package(rel: &str) -> &str {
    match package_dir_of_rel(rel) {
        Some(dir) => &rel[dir.len() + 1..],
        None => rel,
    }
}

/// The file's own module segments, without the crate: `src/lib.rs` and
/// `src/main.rs` are the crate root (`[]`), `src/foo.rs` is `[foo]`,
/// `src/foo/bar.rs` is `[foo, bar]`, `src/foo/mod.rs` is `[foo]`,
/// `tests/<x>.rs` is `[tests, <x>]` (integration tests compile as their
/// own crates; the extra level keeps them off the lib's modules), and
/// `src/bin/<x>.rs` is a bin root (`[]`). Anything else is `[]`.
fn file_mods(rel: &str) -> Vec<String> {
    let rest = rel_in_package(rel);
    let (top, tail) = match rest.split_once('/') {
        Some((t, p)) => (t, p),
        None => (rest, ""),
    };
    if !is_target_dir(top) {
        return Vec::new();
    }
    let mut out: Vec<String> = tail
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_owned())
        .collect();
    match out.pop() {
        Some(f) if f == "lib.rs" || f == "main.rs" || f == "mod.rs" => {}
        Some(f) => out.push(f.strip_suffix(".rs").unwrap_or(&f).to_owned()),
        None => {}
    }
    if top == "src" {
        if out.first().is_some_and(|s| s == "bin") {
            return Vec::new();
        }
        out
    } else {
        let mut rooted = vec![top.to_owned()];
        rooted.extend(out);
        rooted
    }
}

/// Child modules this file declares (`mod foo;` and `mod foo { … }`,
/// any visibility): a leading path segment naming one walks down from
/// the caller module.
fn declared_child_mods(nodes: &[Node], src: &str) -> BTreeSet<String> {
    nodes
        .iter()
        .filter(|n| n.kind() == "mod_item")
        .filter_map(|n| n.child_by_field_name("name"))
        .map(|n| text(n, src).to_owned())
        .collect()
}

/// The `use` argument: the tree node after `use` (and the visibility).
fn use_argument(node: Node) -> Option<Node> {
    if let Some(arg) = node.child_by_field_name("argument") {
        return Some(arg);
    }
    children_of(node).into_iter().find(|c| {
        c.is_named() && !matches!(c.kind(), "visibility_modifier" | "use" | "attribute_item")
    })
}

/// T-RUST-19GU: un `use` dentro de una función, candidato a llevar la
/// marca de sentencia de import (la misma de 19GT en Python): índice
/// de su sitio en `ref_sites`, nombre que liga, ruta resuelta escrita,
/// línea del `use`, rango del bloque que lo contiene y rango de la
/// función envolvente más interna que lo contiene.
struct UsoLocalRegistrado {
    sitio: usize,
    nombre: String,
    ruta: String,
    linea: u32,
    ambito_linea: u32,
    ambito_fin: u32,
    ambito_id: usize,
    fn_linea: u32,
    fn_fin: u32,
    fn_nombre: String,
    fn_id: usize,
}

/// T-RUST-19GU: `(función envolvente, bloque del `use`)` si el `use`
/// vive en el cuerpo de una función sin pasar por un `mod` (a nivel
/// de archivo o de `mod` no se anota, como hoy), no es `pub use` y
/// no lleva `#[cfg]` (esas dudas quedan firmes como hoy).
fn uso_local_candidato<'a>(
    node: Node<'a>,
    src: &str,
    parents: &HashMap<usize, Node<'a>>,
) -> Option<(Node<'a>, Node<'a>)> {
    if children_of(node)
        .iter()
        .any(|c| c.kind() == "visibility_modifier")
    {
        return None;
    }
    if preceding_attr_items(node).iter().any(|a| {
        let t = text(*a, src);
        t.contains("cfg(") || t.contains("cfg_attr")
    }) {
        return None;
    }
    let mut ambito: Option<Node> = None;
    let mut cur = node;
    while let Some(p) = parent_in(cur, parents) {
        match p.kind() {
            "block" if ambito.is_none() => ambito = Some(p),
            "mod_item" | "source_file" => return None,
            "function_item" => return ambito.map(|a| (p, a)),
            _ => {}
        }
        cur = p;
    }
    None
}

/// T-RUST-19GU: si `node` está en posición de trait (cota genérica
/// `<T: Marca>` o cabecera `impl Marca for …` dentro de una
/// función): el nombre se lee ahí; la cabecera del `impl` no deja
/// sitio propio en la pasada de lecturas.
fn es_posicion_trait(node: Node, parents: &HashMap<usize, Node>) -> bool {
    let mut cur = node;
    while let Some(p) = parent_in(cur, parents) {
        match p.kind() {
            "trait_bounds" => return true,
            "impl_item" if role_field(p, cur) == Some("trait") => return true,
            "source_file" => return false,
            _ => {}
        }
        cur = p;
    }
    false
}

/// T-RUST-19GU: si `node` desciende del bloque `ambito_id` sin cruzar
/// a la función `fn_id` (las firmas de la propia función quedan
/// fuera; las anidadas dentro del bloque quedan dentro).
fn dentro_de_ambito(
    node: Node,
    ambito_id: usize,
    fn_id: usize,
    parents: &HashMap<usize, Node>,
) -> bool {
    let mut cur = node;
    while let Some(p) = parent_in(cur, parents) {
        if p.id() == ambito_id {
            return true;
        }
        if p.id() == fn_id {
            return false;
        }
        cur = p;
    }
    false
}

/// `(bound name, written segments)` pairs one `use` brings in, `as`-aware
/// and group-aware (`use a::{b::{c, d}, e};` binds `c`, `d`, `e`). Globs
/// (`*`) bind nothing listable and are skipped — the bridge stays
/// fail-open for them through its own glob flag.
fn use_bindings(arg: Node, prefix: &[String], src: &str, out: &mut Vec<(String, Vec<String>)>) {
    match arg.kind() {
        // `use a::b::{self, C};` binds the module `b` itself.
        "self" => {
            if let Some(last) = prefix.last() {
                out.push((last.clone(), prefix.to_vec()));
            }
        }
        "identifier" => {
            let t = text(arg, src).to_owned();
            if !t.is_empty() {
                let mut full = prefix.to_vec();
                full.push(t.clone());
                out.push((t, full));
            }
        }
        "scoped_identifier" | "scoped_type_identifier" => {
            if let Some(segs) = path_segments(arg, src) {
                if let Some(last) = segs.last().cloned() {
                    let mut full = prefix.to_vec();
                    full.extend(segs);
                    out.push((last, full));
                }
            }
        }
        "use_as_clause" => {
            if let (Some(p), Some(a)) = (
                arg.child_by_field_name("path"),
                arg.child_by_field_name("alias"),
            ) {
                if let Some(segs) = path_segments(p, src) {
                    let mut full = prefix.to_vec();
                    full.extend(segs);
                    // `{self as m}` names the prefix, not a child `self`.
                    if full.len() > 1 && full.last().is_some_and(|s| s == "self") {
                        full.pop();
                    }
                    out.push((text(a, src).to_owned(), full));
                }
            }
        }
        "scoped_use_list" => {
            let mut pre = prefix.to_vec();
            let mut list: Option<Node> = None;
            for c in children_of(arg) {
                if !c.is_named() {
                    continue;
                }
                if c.kind() == "use_list" {
                    list = Some(c);
                } else if let Some(segs) = path_segments(c, src) {
                    pre.extend(segs);
                }
            }
            if let Some(l) = list {
                for e in children_of(l) {
                    if e.is_named() && e.kind() != "use_wildcard" {
                        use_bindings(e, &pre, src, out);
                    }
                }
            }
        }
        "use_list" => {
            for e in children_of(arg) {
                if e.is_named() && e.kind() != "use_wildcard" {
                    use_bindings(e, prefix, src, out);
                }
            }
        }
        _ => {}
    }
}

/// Resolve written `segs` against the caller's module: `super::` drops one
/// caller level per level (repeatable), `self::` is the caller module
/// itself, `crate::` is the crate root, a head naming the own crate is
/// the root too, an imported head is substituted from the file's `use`
/// map, a head naming a declared child `mod` walks down, anything else
/// is kept as written (external crate). `None` = not resolvable
/// per-file (bare unknown names, `Self::`, `super::` past the root):
/// the consumer falls back to the bare name.
pub(crate) fn resolve_path(
    caller: &[String],
    own_crate: Option<&str>,
    use_map: &BTreeMap<String, Vec<String>>,
    mod_decls: &BTreeSet<String>,
    segs: &[String],
) -> Option<Vec<String>> {
    resolve_inner(caller, own_crate, use_map, mod_decls, segs, 8)
}

fn resolve_inner(
    caller: &[String],
    own_crate: Option<&str>,
    use_map: &BTreeMap<String, Vec<String>>,
    mod_decls: &BTreeSet<String>,
    segs: &[String],
    fuel: u8,
) -> Option<Vec<String>> {
    if segs.is_empty() || fuel == 0 {
        return None;
    }
    let mut supers = 0;
    while supers < segs.len() && segs[supers] == "super" {
        supers += 1;
    }
    if supers > 0 {
        if supers > caller.len() {
            return None;
        }
        let mut out = caller[..caller.len() - supers].to_vec();
        out.extend_from_slice(&segs[supers..]);
        return if out.is_empty() { None } else { Some(out) };
    }
    let head = &segs[0];
    if head == "self" {
        let mut out = caller.to_vec();
        out.extend_from_slice(&segs[1..]);
        return if out.is_empty() { None } else { Some(out) };
    }
    if head == "crate" {
        let mut out = own_crate.map(|c| vec![c.to_owned()]).unwrap_or_default();
        out.extend_from_slice(&segs[1..]);
        return if out.is_empty() { None } else { Some(out) };
    }
    if head == "Self" {
        return None;
    }
    if Some(head.as_str()) == own_crate {
        let mut out = vec![head.clone()];
        out.extend_from_slice(&segs[1..]);
        return Some(out);
    }
    if let Some(mapped) = use_map.get(head) {
        let mut sub = resolve_inner(caller, own_crate, use_map, mod_decls, mapped, fuel - 1)?;
        sub.extend_from_slice(&segs[1..]);
        return Some(sub);
    }
    if mod_decls.contains(head) {
        if segs.len() == 1 {
            // A bare name is never a child-module walk: same-file and
            // `use` bindings decide above, everything else falls back to
            // the bare name so a unit struct is not misread as a module.
            return None;
        }
        let mut out = caller.to_vec();
        out.extend_from_slice(segs);
        return Some(out);
    }
    if segs.len() == 1 {
        // Bare unknown names resolve to nothing per-file (an external
        // crate import like `use foo;`, a shadowed local): the consumer
        // falls back to the bare name.
        return None;
    }
    Some(segs.to_vec())
}

/// Inline `mod` ancestry of `node`, outermost first (`mod pruebas { … }`
/// contributes `pruebas`). Only modules with a body can enclose a node.
fn inline_mods<'a>(
    node: Node<'a>,
    src: &str,
    parents: &HashMap<usize, Node<'a>>,
) -> Vec<String> {
    let mut rev = Vec::new();
    let mut cur = node;
    while let Some(p) = parent_in(cur, parents) {
        cur = p;
        if cur.kind() == "mod_item" {
            if let Some(n) = cur.child_by_field_name("name") {
                rev.push(text(n, src).to_owned());
            }
        }
    }
    rev.reverse();
    rev
}

/// The attribute items among the siblings immediately preceding `node`
/// (comments between attribute and item don't break it): the shared walk
/// behind `preceding_attributes` and the `cfg(test)` check.
fn preceding_attr_items(node: Node) -> Vec<Node> {
    let mut items = Vec::new();
    let mut cur = node;
    while let Some(sib) = cur.prev_sibling() {
        match sib.kind() {
            "attribute_item" => items.push(sib),
            "line_comment" | "block_comment" => {}
            _ => break,
        }
        cur = sib;
    }
    items.reverse();
    items
}

/// Whether `attr` is a `cfg` whose predicate asks for `test`: the token, at
/// any depth, not under a `not(…)`. `#[cfg(not(test))]` is product code and
/// `#[cfg(feature = "test")]` names a feature.
fn is_cfg_test_attr(attr: Node, src: &str) -> bool {
    let mut inner = None;
    for c in children_of(attr) {
        if c.kind() == "attribute" {
            inner = Some(c);
            break;
        }
    }
    let Some(inner) = inner else {
        return false;
    };
    let mut head_ok = false;
    let mut asks_test = false;
    for c in children_of(inner) {
        if !c.is_named() {
            continue;
        }
        if c.kind() == "identifier" && text(c, src) == "cfg" {
            head_ok = true;
        } else if c.kind() == "token_tree" {
            asks_test = predicate_asks_test(c, src, false);
        }
    }
    head_ok && asks_test
}

fn predicate_asks_test(tree: Node, src: &str, negated: bool) -> bool {
    let mut head = "";
    for c in children_of(tree) {
        match c.kind() {
            "identifier" => {
                head = text(c, src);
                if head == "test" && !negated {
                    return true;
                }
            }
            "token_tree" if predicate_asks_test(c, src, negated != (head == "not")) => {
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Whether `node` itself carries `#[cfg(test)]` on its preceding attrs.
fn has_cfg_test(node: Node, src: &str) -> bool {
    preceding_attr_items(node)
        .iter()
        .any(|a| is_cfg_test_attr(*a, src))
}

/// The raw inner text of a `cfg(…)` attribute (`unix` in
/// `#[cfg(unix)]`, `target_os = "linux"` with quotes kept): the head
/// must be `cfg`, so `#[cfg_attr(…)]` never matches. `None` for any
/// other attribute. Data only (T-RUST-19AH): the platform rule lives
/// in `views::homonyms`, never on names of repos or folders.
fn cfg_inner_text(attr: Node, src: &str) -> Option<String> {
    let mut inner = None;
    for c in children_of(attr) {
        if c.kind() == "attribute" {
            inner = Some(c);
            break;
        }
    }
    let inner = inner?;
    let mut head_ok = false;
    let mut pred = None;
    for c in children_of(inner) {
        if !c.is_named() {
            continue;
        }
        if c.kind() == "identifier" && text(c, src) == "cfg" {
            head_ok = true;
        } else if c.kind() == "token_tree" {
            pred = Some(text(c, src).to_owned());
        }
    }
    if !head_ok {
        return None;
    }
    let pred = pred?;
    let t = pred.trim();
    let t = t.strip_prefix('(').unwrap_or(t);
    let t = t.strip_suffix(')').unwrap_or(t);
    let t = t.trim().to_owned();
    if t.is_empty() {
        return None;
    }
    Some(t)
}

/// The `cfg(…)` predicates conditioning `node` (T-RUST-19AH): its own
/// preceding attributes plus the ones on every enclosing `impl`/`mod`
/// (`#[cfg(unix)] mod imp { … }` conditions the functions inside).
/// Sorted and deduplicated; empty when unconditional.
fn fn_cfg_conds<'a>(
    node: Node<'a>,
    src: &str,
    parents: &HashMap<usize, Node<'a>>,
) -> Vec<String> {
    let mut out: Vec<String> = preceding_attr_items(node)
        .iter()
        .filter_map(|a| cfg_inner_text(*a, src))
        .collect();
    let mut cur = node;
    while let Some(p) = parent_in(cur, parents) {
        if matches!(p.kind(), "impl_item" | "mod_item") {
            out.extend(
                preceding_attr_items(p)
                    .iter()
                    .filter_map(|a| cfg_inner_text(*a, src)),
            );
        }
        cur = p;
    }
    out.sort();
    out.dedup();
    out
}

/// Qualified `a::b::f(` calls inside one macro invocation's token tree:
/// `(byte offset in the token text, name, segments)`, in source order.
/// Only `::`-qualified shapes (turbofish allowed): a bare `f(` inside a
/// macro is format-string noise more often than a call, and the caller
/// keeps the name fallback for everything the grammar parses.
fn macro_call_sites(token_text: &str) -> Vec<(usize, String, Vec<String>)> {
    macro_path_sites(token_text)
        .into_iter()
        .filter(|s| s.is_call)
        .map(|s| (s.off, s.name, s.segs))
        .collect()
}

/// A `::`-qualified path written inside a macro invocation.
struct MacroPath {
    /// Byte offset in the token text.
    off: usize,
    /// Its last segment.
    name: String,
    segs: Vec<String>,
    /// `a::b::f(`; otherwise it names a value (`a::LIMIT`, `a::TABLE[0]`).
    is_call: bool,
}

/// Every `::`-qualified path inside one macro invocation's token tree, in
/// source order: calls and values.
fn macro_path_sites(token_text: &str) -> Vec<MacroPath> {
    let clean = blank_strings_and_comments(token_text);
    let bytes = clean.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        // An identifier start outside any path context.
        if !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_')
            || (i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
        {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
            j += 1;
        }
        let mut segs = vec![clean[i..j].to_owned()];
        let mut k = j;
        loop {
            let mut t = k;
            while t < bytes.len() && bytes[t].is_ascii_whitespace() {
                t += 1;
            }
            if t + 1 < bytes.len() && bytes[t] == b':' && bytes[t + 1] == b':' {
                t += 2;
                while t < bytes.len() && bytes[t].is_ascii_whitespace() {
                    t += 1;
                }
                // Turbofish between `::` and `(`: `foo::<T>(`.
                if t < bytes.len() && bytes[t] == b'<' {
                    let mut depth = 0usize;
                    let mut u = t;
                    while u < bytes.len() {
                        if bytes[u] == b'<' {
                            depth += 1;
                        } else if bytes[u] == b'>' {
                            depth -= 1;
                            if depth == 0 {
                                u += 1;
                                break;
                            }
                        } else if bytes[u] == b'(' || bytes[u] == b';' {
                            break;
                        }
                        u += 1;
                    }
                    if depth != 0 {
                        break;
                    }
                    t = u;
                    while t < bytes.len() && bytes[t].is_ascii_whitespace() {
                        t += 1;
                    }
                }
                if t < bytes.len() && (bytes[t].is_ascii_alphabetic() || bytes[t] == b'_') {
                    let mut u = t;
                    while u < bytes.len() && (bytes[u].is_ascii_alphanumeric() || bytes[u] == b'_')
                    {
                        u += 1;
                    }
                    segs.push(clean[t..u].to_owned());
                    k = u;
                    continue;
                }
            }
            break;
        }
        if segs.len() > 1 {
            let mut t = k;
            while t < bytes.len() && bytes[t].is_ascii_whitespace() {
                t += 1;
            }
            // Optional turbofish after the last segment: `foo::bar::<T>(`.
            if t < bytes.len() && bytes[t] == b':' {
                let mut u = t;
                if u + 1 < bytes.len() && bytes[u + 1] == b':' {
                    u += 2;
                    while u < bytes.len() && bytes[u].is_ascii_whitespace() {
                        u += 1;
                    }
                    if u < bytes.len() && bytes[u] == b'<' {
                        let mut depth = 0usize;
                        let mut v = u;
                        while v < bytes.len() {
                            if bytes[v] == b'<' {
                                depth += 1;
                            } else if bytes[v] == b'>' {
                                depth -= 1;
                                if depth == 0 {
                                    v += 1;
                                    break;
                                }
                            } else if bytes[v] == b'(' || bytes[v] == b';' {
                                break;
                            }
                            v += 1;
                        }
                        if depth == 0 {
                            t = v;
                            while t < bytes.len() && bytes[t].is_ascii_whitespace() {
                                t += 1;
                            }
                        }
                    }
                }
            }
            let is_call = t < bytes.len() && bytes[t] == b'(';
            if let Some(name) = segs.last().cloned() {
                out.push(MacroPath { off: i, name, segs, is_call });
            }
            i = if is_call { t + 1 } else { k };
            continue;
        }
        i = j.max(i + 1);
    }
    out
}

/// Claves de `#[serde(...)]` cuyo string nombra una función o un módulo
/// (T-RUST-18G): `default = "f"`, `skip_serializing_if = "Tipo::f"`,
/// `serialize_with`, `deserialize_with`, `with` (módulo) y `getter`. Un
/// `default` pelado (`#[serde(default)]`) no nombra nada y no emite.
const SERDE_REF_KEYS: &[&str] = &[
    "default",
    "skip_serializing_if",
    "serialize_with",
    "deserialize_with",
    "with",
    "getter",
];

/// Whether `s` can be a written Rust path segment (`self`/`super`/`crate`
/// included: `resolve_site` already knows them).
fn is_serde_path_segment(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Skip whitespace and comments from `j` onward in `b`.
fn serde_gap(b: &[u8], mut j: usize) -> usize {
    let n = b.len();
    loop {
        while j < n && b[j].is_ascii_whitespace() {
            j += 1;
        }
        if j + 1 < n && b[j] == b'/' && b[j + 1] == b'/' {
            while j < n && b[j] != b'\n' {
                j += 1;
            }
            continue;
        }
        if j + 1 < n && b[j] == b'/' && b[j + 1] == b'*' {
            j += 2;
            while j + 1 < n && !(b[j] == b'*' && b[j + 1] == b'/') {
                j += 1;
            }
            j = (j + 2).min(n);
            continue;
        }
        break;
    }
    j
}

/// Escáner compartido serde/clap (T-RUST-18G, T-RUST-19M): `(name, segments)`
/// nombrados en los strings de `claves` dentro del texto de un token tree
/// de atributo, en orden de fuente. Solo valen formas `clave = "ruta"`:
/// un `default` pelado, un valor sin string y todo lo que vive dentro de
/// otro string, literal de char o comentario nunca emite (candado 2 del
/// 18G: un string cualquiera con el mismo nombre fuera de un atributo no
/// revive; el 19M hereda el mismo veto para clap).
fn attr_string_refs(token_text: &str, claves: &[&str]) -> Vec<(String, Vec<String>)> {
    let b = token_text.as_bytes();
    let n = b.len();
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    let mut i = 0usize;
    while i < n {
        let c = b[i];
        // Strings, char literals/lifetimes and comments never hold a key.
        if c == b'"' {
            i += 1;
            while i < n && b[i] != b'"' && b[i] != b'\n' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i = (i + 1).min(n);
            continue;
        }
        if c == b'\'' {
            i += 1;
            if i < n && b[i] == b'\\' {
                i += 2;
            }
            while i < n && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            if i < n && b[i] == b'\'' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && i + 1 < n && (b[i + 1] == b'/' || b[i + 1] == b'*') {
            i = serde_gap(b, i);
            continue;
        }
        if !(c.is_ascii_alphabetic() || c == b'_')
            || (i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_'))
        {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < n && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
            j += 1;
        }
        let word = &token_text[i..j];
        i = j;
        if !claves.contains(&word) {
            continue;
        }
        // `clave`, luego `=`, luego `"ruta"`.
        let mut k = serde_gap(b, j);
        if k >= n || b[k] != b'=' {
            continue;
        }
        k = serde_gap(b, k + 1);
        if k >= n || b[k] != b'"' {
            continue;
        }
        let mut m = k + 1;
        while m < n && b[m] != b'"' && b[m] != b'\n' {
            m += if b[m] == b'\\' { 2 } else { 1 };
        }
        if m >= n || b[m] != b'"' {
            continue;
        }
        let segs: Vec<String> = token_text[k + 1..m]
            .split("::")
            .map(str::to_owned)
            .collect();
        i = m + 1;
        if segs.is_empty() || !segs.iter().all(|s| is_serde_path_segment(s)) {
            continue;
        }
        if let Some(name) = segs.last().cloned() {
            out.push((name, segs));
        }
    }
    out
}

/// Claves de clap cuyo string nombra una función (T-RUST-19M): solo
/// `value_parser = "ruta"` (`#[arg(value_parser = "valida")]`).
const CLAP_REF_KEYS: &[&str] = &["value_parser"];

/// `(name, segments)` que un `attribute_item` de serde o de clap nombra en
/// pares `clave = "ruta"`: `None` cuando la cabeza (que puede venir
/// calificada: `last_segment` la normaliza) es otra o no trae token tree.
fn string_attr_sites(node: Node, src: &str) -> Option<Vec<(String, Vec<String>)>> {
    let attr = children_of(node)
        .into_iter()
        .find(|c| c.is_named() && c.kind() == "attribute")?;
    let head = children_of(attr).into_iter().find(|c| c.is_named())?;
    let claves = match last_segment(text(head, src)).as_str() {
        "serde" => SERDE_REF_KEYS,
        "arg" | "command" | "Parser" | "Args" | "Subcommand" | "ValueEnum" | "clap" => {
            CLAP_REF_KEYS
        }
        _ => return None,
    };
    let token = children_of(attr)
        .into_iter()
        .find(|c| c.is_named() && c.kind() == "token_tree")?;
    Some(attr_string_refs(text(token, src), claves))
}

/// Paths en posición de valor dentro de un token tree de atributo
/// (T-RUST-19AD): `(name, segments)` de cada `clave = ruta` donde `ruta`
/// es un path Rust pelado (no string), a cualquier profundidad. Regla
/// general del lenguaje —cualquier atributo, cualquier clave— que deja
/// vivos `#[arg(value_parser = parse_x)]`, `#[arg(add =
/// Completer::new(Tipo::metodo))]` y `#[command(help_heading =
/// Self::HEADING)]` sin listas por framework.
///
/// Solo la forma `clave = path` emite. Quedan fuera a propósito los
/// flags pelados (`short`, `derive(..)`, `allow(..)`, `cfg(test)`,
/// `#[serde(default)]`: sin `=` no hay valor que citar), los strings
/// (`doc`, `feature`, `rename`: los cubren las listas serde/clap y aquí
/// el borrado los vuelve espacios) y los literales (`true`, números, `_`:
/// nunca nombran un símbolo).
/// Tras el path de cabeza se camina dentro de sus grupos (`(...)`,
/// `[...]`, `{...}`) y su turbofish: el interior aporta todo path pelado
/// que no sea clave (`=`), campo (`:`), acceso (`.`), macro (`!`),
/// lifetime (`'a`) ni `r#`/meta (`#`, `$`).
fn attr_value_paths(token_text: &str) -> Vec<(String, Vec<String>)> {
    let clean = blank_strings_and_comments(token_text);
    let bytes = clean.as_bytes();
    let mut out = Vec::new();
    scan_attr_expr(bytes, &clean, 0, bytes.len(), true, &mut out);
    out
}

fn attr_is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn attr_is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn attr_gap(bytes: &[u8], mut i: usize, end: usize) -> usize {
    while i < end && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// `=` simple en `i`: ni `==`, `=>`, `!=`, `<=`, `>=` ni compuestas.
/// Solo ese separa `clave = valor`.
fn attr_is_plain_eq(bytes: &[u8], i: usize) -> bool {
    if bytes[i] != b'=' {
        return false;
    }
    let prev = if i == 0 { b'\0' } else { bytes[i - 1] };
    if matches!(
        prev,
        b'=' | b'!' | b'<' | b'>' | b'+' | b'-' | b'*' | b'/' | b'&' | b'|' | b'^' | b'%'
    ) {
        return false;
    }
    let next = if i + 1 >= bytes.len() {
        b'\0'
    } else {
        bytes[i + 1]
    };
    next != b'=' && next != b'>'
}

/// Un path de una sola pieza nunca es uso cuando es literal o hueco.
fn attr_path_is_noise(segs: &[String]) -> bool {
    segs.len() == 1 && matches!(segs[0].as_str(), "_" | "true" | "false")
}

/// Un path parseado en un atributo: segmentos, fin del path y spans de
/// turbofish para el barrido anidado.
type AttrPath = (Vec<String>, usize, Vec<(usize, usize)>);

/// `seg (:: seg)*` desde `i` (tolera `::` inicial, espacios y turbofish
/// `::<..>` entre segmentos): `AttrPath`. `None` si no abre un path
/// (literal, cierre, operador…).
fn parse_attr_path(bytes: &[u8], clean: &str, i: usize, end: usize) -> Option<AttrPath> {
    let mut k = attr_gap(bytes, i, end);
    if k + 1 < end && bytes[k] == b':' && bytes[k + 1] == b':' {
        k = attr_gap(bytes, k + 2, end);
    }
    if k >= end || !attr_is_ident_start(bytes[k]) {
        return None;
    }
    let mut segs: Vec<String> = Vec::new();
    let mut fishes: Vec<(usize, usize)> = Vec::new();
    loop {
        if k >= end || !attr_is_ident_start(bytes[k]) {
            break;
        }
        let mut j = k;
        while j < end && attr_is_ident_char(bytes[j]) {
            j += 1;
        }
        segs.push(clean[k..j].to_owned());
        k = attr_gap(bytes, j, end);
        if k + 1 < end && bytes[k] == b':' && bytes[k + 1] == b':' {
            let mut t = attr_gap(bytes, k + 2, end);
            if t < end && bytes[t] == b'<' {
                let mut depth = 0usize;
                let mut u = t;
                while u < end {
                    if bytes[u] == b'<' {
                        depth += 1;
                    } else if bytes[u] == b'>' {
                        depth -= 1;
                        if depth == 0 {
                            u += 1;
                            break;
                        }
                    } else if matches!(bytes[u], b'(' | b';') {
                        break;
                    }
                    u += 1;
                }
                if depth != 0 {
                    break;
                }
                fishes.push((t + 1, u - 1));
                t = attr_gap(bytes, u, end);
            }
            if t < end && attr_is_ident_start(bytes[t]) {
                k = t;
                continue;
            }
        }
        break;
    }
    if segs.is_empty() {
        return None;
    }
    Some((segs, k, fishes))
}

/// Cierre del grupo que abre en `i` (`(`/`[`/`{`): índice tras el cierre
/// o `None` si no cierra o se cruza.
fn attr_group_end(bytes: &[u8], i: usize, end: usize) -> Option<usize> {
    let mut stack: Vec<u8> = vec![bytes[i]];
    let mut k = i + 1;
    while k < end {
        match bytes[k] {
            b'(' | b'[' | b'{' => stack.push(bytes[k]),
            b')' | b']' | b'}' => {
                let o = stack.pop()?;
                if !matches!(
                    (o, bytes[k]),
                    (b'(', b')') | (b'[', b']') | (b'{', b'}')
                ) {
                    return None;
                }
                if stack.is_empty() {
                    return Some(k + 1);
                }
            }
            _ => {}
        }
        k += 1;
    }
    None
}

/// Emite `(last, segs)` y camina lo pegado al path: turbofish y grupos
/// (`(...)`/`[...]`/`{...}`) en modo interior. Tras `!` (`m!(..)`) el
/// nombre no se emite pero el interior sí se camina. Devuelve dónde
/// seguir el barrido exterior.
fn emit_attr_path(
    bytes: &[u8],
    clean: &str,
    segs: Vec<String>,
    after: usize,
    fishes: Vec<(usize, usize)>,
    end: usize,
    out: &mut Vec<(String, Vec<String>)>,
) -> usize {
    let mut k = attr_gap(bytes, after, end);
    let macro_call = k < end && bytes[k] == b'!';
    if macro_call {
        k = attr_gap(bytes, k + 1, end);
    }
    if !macro_call
        && !attr_path_is_noise(&segs)
        && segs.iter().all(|s| is_serde_path_segment(s))
    {
        if let Some(name) = segs.last().cloned() {
            out.push((name, segs));
        }
    }
    for (fs, fe) in fishes {
        scan_attr_expr(bytes, clean, fs, fe.min(end), false, out);
    }
    while k < end && matches!(bytes[k], b'(' | b'[' | b'{') {
        let Some(gend) = attr_group_end(bytes, k, end) else {
            break;
        };
        scan_attr_expr(bytes, clean, k + 1, gend - 1, false, out);
        k = attr_gap(bytes, gend, end);
    }
    k
}

/// Barrido de una expresión de atributo sobre texto ya sin strings ni
/// comentarios. Con `top` solo `clave = path` emite (el nivel exterior:
/// flags pelados como `short` o `derive(..)` no citan); sin `top`
/// (interior de un valor) todo path pelado es argumento real salvo
/// claves, campos, accesos, macros, lifetimes y `r#`/metas.
fn scan_attr_expr(
    bytes: &[u8],
    clean: &str,
    start: usize,
    end: usize,
    top: bool,
    out: &mut Vec<(String, Vec<String>)>,
) {
    let mut i = start;
    while i < end {
        let b = bytes[i];
        // `clave = valor`: el `=` manda aunque la clave no sea ident.
        if b == b'=' && attr_is_plain_eq(bytes, i) {
            if let Some((segs, after, fishes)) = parse_attr_path(bytes, clean, i + 1, end) {
                i = emit_attr_path(bytes, clean, segs, after, fishes, end, out);
                continue;
            }
            i += 1;
            continue;
        }
        if !attr_is_ident_start(b) || (i > 0 && attr_is_ident_char(bytes[i - 1])) {
            i += 1;
            continue;
        }
        let Some((segs, after, fishes)) = parse_attr_path(bytes, clean, i, end) else {
            i += 1;
            continue;
        };
        let t = attr_gap(bytes, after, end);
        // Clave (`k = v`): la procesa el brazo del `=`; salta solo la clave.
        if t < end && bytes[t] == b'=' && attr_is_plain_eq(bytes, t) {
            i = after;
            continue;
        }
        // Lifetime (`'a`), metavariable (`$x`), `r#x`: nunca emiten.
        let prev = if i == 0 { b'\0' } else { bytes[i - 1] };
        if matches!(prev, b'\'' | b'$' | b'#') {
            i = after;
            continue;
        }
        // `r#`, macro (`m!`), campo/etiqueta (`f:`) y acceso (`.f`): el
        // nombre a la izquierda no se emite. El interior de `m!(..)` sí
        // se camina; el resto se salta.
        if t < end && bytes[t] == b'#' {
            i = after;
            continue;
        }
        if t < end && bytes[t] == b'!' {
            // Macro `m!(..)`: el nombre no se emite pero el interior sí
            // cuenta (mismo trato que en `emit_attr_path`).
            for (fs, fe) in fishes {
                scan_attr_expr(bytes, clean, fs, fe.min(end), false, out);
            }
            let mut k = attr_gap(bytes, t + 1, end);
            while k < end && matches!(bytes[k], b'(' | b'[' | b'{') {
                let Some(gend) = attr_group_end(bytes, k, end) else {
                    break;
                };
                scan_attr_expr(bytes, clean, k + 1, gend - 1, false, out);
                k = attr_gap(bytes, gend, end);
            }
            i = k;
            continue;
        }
        if t < end && bytes[t] == b':' && (t + 1 >= end || bytes[t + 1] != b':') {
            i = after;
            continue;
        }
        if prev == b'.' {
            i = after;
            continue;
        }
        if top {
            i = after;
            continue;
        }
        if segs.iter().all(|s| is_serde_path_segment(s)) && !attr_path_is_noise(&segs) {
            i = emit_attr_path(bytes, clean, segs, after, fishes, end, out);
            continue;
        }
        i = after;
    }
}

/// Whether `node` lives in test scope: itself or any enclosing inline
/// `mod` carries `#[cfg(test)]`, or the file opens with `#![cfg(test)]`.
fn in_test_scope(node: Node, src: &str, tree: &tree_sitter::Tree) -> bool {
    if has_cfg_test(node, src) {
        return true;
    }
    let mut cur = node;
    while let Some(p) = cur.parent() {
        cur = p;
        if cur.kind() == "mod_item" && has_cfg_test(cur, src) {
            return true;
        }
        if cur.kind() == "source_file" {
            break;
        }
    }
    // Whole-file `#![cfg(test)]`: an inner attribute before the first item.
    let root = tree.root_node();
    let mut cursor = root.walk();
    for c in root.children(&mut cursor) {
        if !c.is_named() {
            continue;
        }
        match c.kind() {
            "inner_attribute_item" if is_cfg_test_attr(c, src) => return true,
            "inner_attribute_item" | "line_comment" | "block_comment" => {}
            _ => break,
        }
    }
    false
}

/// Attribute names carried by the `attribute_item` siblings immediately
/// preceding `node` (comments between attribute and item don't break it).
fn preceding_attributes(node: Node, src: &str) -> Vec<String> {
    let mut names = Vec::new();
    for sib in preceding_attr_items(node) {
        if let Some(attr) = children_of(sib)
            .into_iter()
            .find(|c| c.is_named() && c.kind() == "attribute")
        {
            if let Some(head) = children_of(attr).into_iter().find(|c| c.is_named()) {
                let name = last_segment(text(head, src));
                // T-RUST-19EG: la forma `#[unsafe(no_mangle)]` lleva el
                // nombre real dentro del paréntesis y `unsafe` de cabeza;
                // sin desenvolverla, lo que el enlazador entra por esa
                // vía queda invisible para quien siembra raíces.
                let name = if name == "unsafe" {
                    children_of(attr)
                        .into_iter()
                        .find(|c| c.is_named() && c.kind() == "token_tree")
                        .and_then(|tree| {
                            crate::walk_nodes(tree).into_iter().find_map(|d| {
                                (d.kind() == "identifier")
                                    .then(|| last_segment(text(d, src)))
                                    .filter(|n| !n.is_empty())
                            })
                        })
                        .unwrap_or(name)
                } else {
                    name
                };
                if !name.is_empty() {
                    names.push(name);
                }
            }
        }
    }
    names
}

/// Named children that carry shape: comments never do (like Python's AST,
/// which does not see them at all — two functions differing only in a
/// comment share their skeleton).
fn code_children(node: Node) -> Vec<Node> {
    children_of(node)
        .into_iter()
        .filter(|c| {
            c.is_named() && !matches!(c.kind(), "line_comment" | "block_comment")
        })
        .collect()
}

/// `ts.py:_shape`: nested node types down to a fixed depth. Only kinds —
/// never text — so identifiers, literals and types are erased and two
/// functions with the same shape produce the same string. Without the cap
/// two long different functions share a prefix and the hash stops
/// discriminating.
fn shape(node: Node, depth: u8) -> String {
    if depth >= 3 {
        return node.kind().to_owned();
    }
    let kids = code_children(node);
    if kids.is_empty() {
        node.kind().to_owned()
    } else {
        format!(
            "{}({})",
            node.kind(),
            kids.iter().map(|c| shape(*c, depth + 1)).collect::<Vec<_>>().join(",")
        )
    }
}

/// Statements of a body-like node: the named children of a `block`, or the
/// single node itself when the body is one expression (`|x| x + 1`).
fn unit_statements(body: Node) -> Vec<Node> {
    if body.kind() == "block" {
        code_children(body)
    } else {
        vec![body]
    }
}

/// The skeleton of one function symbol: `|`-joined shapes of its body's
/// top-level statements (`ts.py:skeleton`). `None` without a body (a trait
/// declaration, an `extern` signature); `Some("")` for an empty body
/// (falsy downstream, like the TS join of no pieces).
fn fn_skeleton(fn_node: Node) -> Option<String> {
    let body = fn_node.child_by_field_name("body")?;
    if body.kind() != "block" {
        return None;
    }
    Some(
        unit_statements(body)
            .iter()
            .map(|s| shape(*s, 0))
            .collect::<Vec<_>>()
            .join("|"),
    )
}

/// Nested-block fingerprints of one function: `(block line, label,
/// skeleton)`, walk order. Control bodies (`if`/`else`, `match` arms,
/// `for`, `while`, `loop`) and closure bodies — the units an author could
/// extract. It descends through everything — Rust nests control inside
/// expressions (`let y = if c {..} else {..}`) — and prunes only at nested
/// function items: each `fn` is its own symbol and its blocks come on its
/// own turn (the `_nested_bodies` rule). `else if` yields the nested `if`
/// as the `else` body and the walk descends into it for its own units.
fn fn_blocks(fn_node: Node) -> Vec<(u32, String, String)> {
    fn push(out: &mut Vec<(u32, String, String)>, node: Node, label: &str, stmts: &[Node]) {
        let skeleton = stmts.iter().map(|s| shape(*s, 0)).collect::<Vec<_>>().join("|");
        out.push((line_of(node), label.to_owned(), skeleton));
    }
    let mut out = Vec::new();
    let Some(body) = fn_node.child_by_field_name("body") else {
        return out;
    };
    let mut stack: Vec<Node> = unit_statements(body);
    while let Some(n) = stack.pop() {
        match n.kind() {
            "function_item" | "function_signature_item" => continue,
            "if_expression" => {
                if let Some(c) = n.child_by_field_name("consequence") {
                    let stmts = unit_statements(c);
                    push(&mut out, n, "if", &stmts);
                    stack.extend(stmts);
                }
                if let Some(alt) = n.child_by_field_name("alternative") {
                    // `else_clause` wrapping a block or the nested `if`.
                    if let Some(inner) = code_children(alt).into_iter().next() {
                        let stmts = unit_statements(inner);
                        push(&mut out, n, "else", &stmts);
                        stack.extend(stmts);
                    }
                }
                // The condition may hide a closure with its own control.
                if let Some(cond) = n.child_by_field_name("condition") {
                    stack.extend(code_children(cond));
                }
            }
            "match_expression" => {
                let walked_body = n.child_by_field_name("body");
                if let Some(mb) = walked_body {
                    let arms: Vec<Node> = code_children(mb)
                        .into_iter()
                        .filter(|c| c.kind() == "match_arm")
                        .collect();
                    for (k, arm) in arms.iter().enumerate() {
                        if let Some(v) = arm.child_by_field_name("value") {
                            let stmts = unit_statements(v);
                            push(&mut out, n, &format!("caso{k}"), &stmts);
                            stack.extend(stmts);
                        }
                    }
                }
                // The scrutinee may hide control (`match foo(if c {..})`):
                // keep walking everything but the arms already covered.
                stack.extend(
                    code_children(n)
                        .into_iter()
                        .filter(|c| Some(*c) != walked_body),
                );
            }
            "for_expression" => {
                if let Some(b) = n.child_by_field_name("body") {
                    let stmts = unit_statements(b);
                    push(&mut out, n, "for", &stmts);
                    stack.extend(stmts);
                }
                stack.extend(
                    code_children(n)
                        .into_iter()
                        .filter(|c| Some(*c) != n.child_by_field_name("body")),
                );
            }
            "while_expression" => {
                if let Some(b) = n.child_by_field_name("body") {
                    let stmts = unit_statements(b);
                    push(&mut out, n, "while", &stmts);
                    stack.extend(stmts);
                }
                stack.extend(
                    code_children(n)
                        .into_iter()
                        .filter(|c| Some(*c) != n.child_by_field_name("body")),
                );
            }
            "loop_expression" => {
                if let Some(b) = n.child_by_field_name("body") {
                    let stmts = unit_statements(b);
                    push(&mut out, n, "loop", &stmts);
                    stack.extend(stmts);
                }
            }
            "closure_expression" => {
                if let Some(b) = n.child_by_field_name("body") {
                    let stmts = unit_statements(b);
                    push(&mut out, n, "closure", &stmts);
                    stack.extend(stmts);
                }
            }
            _ => {
                stack.extend(code_children(n));
            }
        }
    }
    out
}

/// Parse `src` as Rust: `None` when the grammar cannot be loaded or the
/// text yields no tree.
pub(crate) fn rust_tree(src: &str) -> Option<tree_sitter::Tree> {
    let language: tree_sitter::Language = tree_sitter_rust::LANGUAGE.into();
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&language).is_err() {
        return None;
    }
    parser.parse(src, None)
}

/// Extract one Rust source text into [`FileFacts`], resolving module
/// paths against the root-relative `rel` (`crates/mi-caja/src/ayuda.rs` →
/// crate `mi_caja`, file module `[ayuda]`). A text the grammar only
/// partly parses still yields the facts of its intact items
/// (T-RUST-04Q3), never a panic.
pub fn extract_rust_for_path(rel: &str, src: &str) -> Option<FileFacts> {
    let Some(tree) = rust_tree(src) else {
        return Some(FileFacts::default());
    };
    let root = tree.root_node();
    // T-RUST-04Q3 (d): no early return on `has_error`. The recovered
    // tree still carries every intact item; only the `ERROR` subtree
    // is garbage, and no arm below matches it.
    // Single preorder pass (T-RUST-04Q2R): `nodes` (parents before
    // children, exactly as `walk` produced), the parent map, and the
    // non-use ancestry flag. Answering those questions with
    // `Node::parent` rescanned sibling lists from the root per call,
    // which made per-identifier extraction quadratic in the enclosing
    // block's size. `non_use` holds node ids with a strict ancestor in
    // `use_declaration | attribute_item | token_tree | visibility_modifier`
    // — plus `ERROR`, so a grammar-error subtree of a partly-parsed
    // file (T-RUST-04Q3 (d)) contributes no sites while the intact
    // items around it still do. T-RUST-19W: la recuperación a veces es
    // gruesa (raíz `ERROR` por el `raw` de `markov.rs`) y el `ERROR`
    // solo suprime lo roto: un ítem intacto (`is_intact_item`)
    // resetea la marca para su subárbol.
    let mut nodes: Vec<Node> = Vec::new();
    let mut parents: HashMap<usize, Node> = HashMap::new();
    let mut non_use: HashSet<usize> = HashSet::new();
    {
        let mut stack: Vec<(Node, bool)> = vec![(root, false)];
        while let Some((n, under)) = stack.pop() {
            nodes.push(n);
            if under {
                non_use.insert(n.id());
            }
            let child_under = under
                || matches!(
                    n.kind(),
                    "use_declaration"
                        | "attribute_item"
                        | "token_tree"
                        | "visibility_modifier"
                        | "ERROR"
                );
            // T-RUST-19W: el reseteo vive aquí (no arriba): el `ERROR`
            // marca, el ítem intacto desmarca; `use`/atributos nunca
            // desmarcan (el brazo de arriba ya los marca primero).
            let child_under = if child_under && is_intact_item(n) {
                false
            } else {
                child_under
            };
            for c in children_of(n).into_iter().rev() {
                parents.insert(c.id(), n);
                stack.push((c, child_under));
            }
        }
    }

    // Crate + file module for this path (T-RUST-04Q).
    let own_crate: Option<String> =
        crate_dir_of_rel(rel).map(|d| d.replace('-', "_"));
    let mut file_base: Vec<String> = own_crate.clone().into_iter().collect();
    file_base.extend(file_mods(rel));
    let mod_decls = declared_child_mods(&nodes, src);

    // The file's `use` map: bound name → written segments (`as`-aware,
    // group-aware). The `alias` contract below stays exactly what it was.
    let mut use_map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for &n in &nodes {
        if n.kind() != "use_declaration" {
            continue;
        }
        if let Some(arg) = use_argument(n) {
            let mut bindings = Vec::new();
            use_bindings(arg, &[], src, &mut bindings);
            for (bound, written) in bindings {
                if !bound.is_empty() && !written.is_empty() {
                    use_map.insert(bound, written);
                }
            }
        }
    }

    // T-RUST-19AE (a/b): `macro_rules!` definitions by name, each with
    // its rules' expansion texts (`right:`). The qualified calls in an
    // expansion only become sites when the macro is invoked (below), so a
    // defined-never-invoked macro revives nothing. Matching is by plain
    // macro name (the language has no qualified `macro_rules!` definition
    // paths); a path-shaped invocation (`m::nombre!`) matches on its last
    // segment.
    let mut macro_bodies: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for &n in &nodes {
        if n.kind() != "macro_definition" {
            continue;
        }
        let Some(name_node) = n.child_by_field_name("name") else {
            continue;
        };
        let name = text(name_node, src).to_owned();
        if name.is_empty() {
            continue;
        }
        for sub in crate::walk_nodes(n) {
            if sub.kind() != "macro_rule" {
                continue;
            }
            if let Some(right) = sub.child_by_field_name("right") {
                let body = text(right, src).to_owned();
                if !body.is_empty() {
                    macro_bodies.entry(name.clone()).or_default().push(body);
                }
            }
        }
    }

    // Inventory, walk order, with the qualified defining module and the
    // test scope of each symbol.
    let mut symbols: Vec<SymbolFact> = Vec::new();
    let mut function_nodes: Vec<Node> = Vec::new();
    let mut symbol_nodes: Vec<Node> = Vec::new();
    let mut symbol_mods: Vec<Vec<String>> = Vec::new();
    let mut symbol_test: Vec<bool> = Vec::new();
    let mut same_file: BTreeSet<String> = BTreeSet::new();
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
        same_file.insert(name.clone());
        symbol_nodes.push(n);
        if is_function_node(n.kind()) {
            function_nodes.push(n);
        }
        let mut mods = file_base.clone();
        mods.extend(inline_mods(n, src, &parents));
        symbol_mods.push(mods);
        symbol_test.push(in_test_scope(n, src, &tree));
        symbols.push(SymbolFact {
            name,
            kind: kind.to_owned(),
            line: line_of(n),
            end: end_of(n),
            module: String::new(), // filled below from `symbol_mods`
        });
    }
    for (sym, mods) in symbols.iter_mut().zip(symbol_mods.iter()) {
        sym.module = mods.join("::");
    }

    // `own_bound` es un recorrido completo del cuerpo: se hace una vez por
    // función y sirve a los ámbitos léxicos y al tipo de cada local.
    let fn_bound: HashMap<usize, BTreeSet<String>> = function_nodes
        .iter()
        .map(|&n| (n.id(), own_bound(n, src)))
        .collect();
    // T-RUST-19EU: las mismas ligaduras con su posición, para no pelar el
    // lado derecho de un `let x = x()` (ver `bound_positions`).
    let fn_bound_pos: HashMap<usize, BTreeMap<String, usize>> = function_nodes
        .iter()
        .map(|&n| (n.id(), bound_positions(n, src)))
        .collect();

    // T-RUST-19M: métodos dentro de `impl Trait for Tipo`, en orden de
    // walk. T-RUST-19AE (d): también los tipos y consts asociados
    // (`type Item`, `const N`) del mismo `impl`: el grafo los mantiene
    // vivos mientras el impl lo esté, y sin este registro ni siquiera
    // sabría que pertenecen a un impl. `enclosing_trait` da el trait del
    // `impl` (o del `trait`); el inherente (sin trait) no emite. Las
    // declaraciones del propio `trait` caen aquí igual que antes (arista
    // del trait a sí mismo, inofensiva).
    let mut impl_methods: Vec<ImplMethod> = Vec::new();
    for ((&n, sym), _test) in symbol_nodes
        .iter()
        .zip(symbols.iter())
        .zip(symbol_test.iter())
    {
        if let Some(segs) = enclosing_trait(n, src, &parents) {
            if segs.is_empty() {
                continue;
            }
            if let Some(trait_name) = segs.last().cloned() {
                if trait_name.is_empty() {
                    continue;
                }
                impl_methods.push(ImplMethod {
                    line: sym.line,
                    name: sym.name.clone(),
                    trait_name,
                    trait_path: segs.join("::"),
                });
            }
        }
    }

    // T-RUST-19AH: tipo dueño y condiciones `cfg` por función, en
    // orden de walk. El dueño es el `type` del `impl` que la contiene
    // (`Lexer` en `impl Lexer { … }`, también en `impl Trait for T`);
    // las libres no dejan registro. Las condiciones cubren atributos
    // propios y de `impl`/`mod` envolventes. Solo filas no vacías.
    let mut method_owners: Vec<MethodOwner> = Vec::new();
    let mut cfg_conds: Vec<CfgCond> = Vec::new();
    for ((&n, sym), _test) in symbol_nodes
        .iter()
        .zip(symbols.iter())
        .zip(symbol_test.iter())
    {
        if !is_function_node(n.kind()) {
            continue;
        }
        if let Some(owner) = enclosing_impl_type(n, src, &parents) {
            if !owner.is_empty() {
                method_owners.push(MethodOwner {
                    line: sym.line,
                    name: sym.name.clone(),
                    owner,
                });
            }
        }
        for cfg in fn_cfg_conds(n, src, &parents) {
            cfg_conds.push(CfgCond {
                line: sym.line,
                name: sym.name.clone(),
                cfg,
            });
        }
    }
    method_owners.sort_by(|a, b| (a.line, &a.name).cmp(&(b.line, &b.name)));
    cfg_conds.sort_by(|a, b| (a.line, &a.name, &a.cfg).cmp(&(b.line, &b.name, &b.cfg)));

    // Lexical scope: one entry per function symbol, even when the set is
    // empty (the ticket's fixture expects `nuevo → {}`), sorted by
    // `(line, name)` through the map.
    let mut locales_map: BTreeMap<(u32, String), BTreeSet<String>> = BTreeMap::new();
    for &n in &function_nodes {
        let name = n
            .child_by_field_name("name")
            .map(|m| text(m, src).to_owned())
            .unwrap_or_default();
        locales_map.insert((line_of(n), name), fn_bound[&n.id()].clone());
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
        for sub in crate::walk_nodes(n) {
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

    let branches = crate::if_branches(&nodes, "if_expression");

    // One site's resolved qualified path: the caller module is the file
    // base plus the inline `mod`s enclosing the site; a bare name binds
    // to the same file first, then to the `use` map, else `""`.
    let resolve_site = |node: Node, segs: Option<Vec<String>>| -> String {
        let Some(segs) = segs else {
            return String::new();
        };
        let mut caller = file_base.clone();
        caller.extend(inline_mods(node, src, &parents));
        // `Self::ASOC` names the associated item the same file defines
        // (T-RUST-04Q3 (b)): an associated const used as a method
        // receiver resolves to its bare same-file path.
        if segs.len() == 2 && segs[0] == "Self" && same_file.contains(&segs[1]) {
            caller.push(segs[1].clone());
            return caller.join("::");
        }
        if segs.len() == 1 {
            if same_file.contains(&segs[0]) {
                caller.push(segs[0].clone());
                return caller.join("::");
            }
            if let Some(mapped) = use_map.get(&segs[0]) {
                let mapped = mapped.clone();
                return resolve_path(&caller, own_crate.as_deref(), &use_map, &mod_decls, &mapped)
                    .map(|p| p.join("::"))
                    .unwrap_or_default();
            }
            return String::new();
        }
        resolve_path(&caller, own_crate.as_deref(), &use_map, &mod_decls, &segs)
            .map(|p| p.join("::"))
            .unwrap_or_default()
    };

    // T-RUST-19EP retorno: alias de tipo de nivel de módulo y el tipo
    // de su lado derecho ya desenvuelto (`Bolsa<i32>` → `Bolsa`, `&Bolsa`
    // → `Bolsa`), con su ruta resuelta en el contexto del definidor.
    // Los asociados de un `impl`/`trait` no viajan: no son el tipo de
    // ningún receptor.
    let mut type_aliases: Vec<TypeAlias> = Vec::new();
    for ((&n, sym), _test) in symbol_nodes
        .iter()
        .zip(symbols.iter())
        .zip(symbol_test.iter())
    {
        if n.kind() != "type_item" {
            continue;
        }
        let Some(mut rhs) = n.child_by_field_name("type") else {
            continue;
        };
        let mut asociado = false;
        let mut cur = n;
        while let Some(p) = parent_in(cur, &parents) {
            if matches!(p.kind(), "impl_item" | "trait_item") {
                asociado = true;
                break;
            }
            if matches!(p.kind(), "source_file" | "mod_item") {
                break;
            }
            cur = p;
        }
        if asociado {
            continue;
        }
        loop {
            match rhs.kind() {
                "generic_type" | "reference_type" => {
                    let Some(siguiente) = rhs.child_by_field_name("type") else {
                        break;
                    };
                    rhs = siguiente;
                }
                "parenthesized_type" => {
                    let Some(siguiente) =
                        children_of(rhs).into_iter().find(|c| c.is_named())
                    else {
                        break;
                    };
                    rhs = siguiente;
                }
                _ => break,
            }
        }
        let Some(segs) = path_segments(rhs, src) else {
            continue;
        };
        let Some(target_name) = segs.last().cloned() else {
            continue;
        };
        if target_name.is_empty() || target_name == "_" || target_name == "Self" {
            continue;
        }
        let target_path = resolve_site(rhs, Some(segs));
        type_aliases.push(TypeAlias {
            line: sym.line,
            name: sym.name.clone(),
            module: sym.module.clone(),
            target_name: target_name.clone(),
            target_path: if target_path.is_empty() {
                target_name
            } else {
                target_path
            },
        });
    }

    // Same-file struct fields, for trait-indicated receivers through
    // `self.f.m()` / `ctx.f.m()` chains (T-RUST-04Q3 (c)).
    let sfields = struct_fields(&nodes, src);

    // T-RUST-19EB: declaraciones de structs/variantes de este archivo y
    // su exportación para el grafo. Solo viajan los campos cuyo tipo
    // simple es del proyecto y no genérico (el mismo criterio de
    // `typed_name_of`); el tipo «de tupla» de un struct no viaja (Do 2
    // solo cubre variantes de tupla de un enum).
    let type_decls = collect_type_decls(&nodes, src, &parents, &file_base);
    // T-RUST-19BE rework: constructores de tupla de este archivo
    // (`Tipo(x)`, `Enum::Variante(x)`): en Rust no son llamadas, así
    // que su sitio no se marca `is_call`. Viajan el nombre pelado de
    // la variante y la ruta `Tipo::Variante` del enum definidor.
    let tuple_constructores: HashSet<String> = type_decls
        .iter()
        .filter(|d| !d.tuple.is_empty())
        .flat_map(|d| match &d.variant {
            None => vec![d.name.clone()],
            Some(var) => vec![var.clone(), format!("{}::{}", d.name, var)],
        })
        .collect();
    let mut decl_fields: Vec<DeclField> = Vec::new();
    for d in &type_decls {
        let variant = d.variant.clone().unwrap_or_default();
        let exporta = |ty: Node, decl_fields: &mut Vec<DeclField>, field: String, index: Option<u32>| {
            if let Some(tname) =
                typed_name_of(ty, src, &d.generics, &same_file, &use_map, own_crate.as_deref())
            {
                let type_path = simple_type_segs(ty, src)
                    .and_then(|s| {
                        let p = resolve_site(ty, Some(s));
                        (!p.is_empty()).then_some(p)
                    })
                    .unwrap_or_else(|| tname.clone());
                decl_fields.push(DeclField {
                    owner: d.name.clone(),
                    module: d.module.join("::"),
                    variant: variant.clone(),
                    field,
                    index,
                    type_name: tname,
                    type_path,
                });
            }
        };
        for (fname, ty) in &d.named {
            exporta(*ty, &mut decl_fields, fname.clone(), None);
        }
        if d.variant.is_some() {
            for (i, ty) in d.tuple.iter().enumerate() {
                exporta(*ty, &mut decl_fields, String::new(), Some(i as u32));
            }
        }
    }

    // T-RUST-19CO: retornos declarados por las firmas del archivo (libres y
    // con dueño) y el tipo de cada local/parámetro por función. Una sola
    // pasada por función; el bucle de sitios solo consulta.
    let mut free_returns: BTreeMap<String, Vec<Option<ReturnKind>>> = BTreeMap::new();
    let mut method_returns: BTreeMap<(String, String), Vec<Option<ReturnKind>>> =
        BTreeMap::new();
    for &n in &function_nodes {
        let Some(nm) = n.child_by_field_name("name") else {
            continue;
        };
        let fname = text(nm, src).to_owned();
        let owner = enclosing_impl_type(n, src, &parents);
        let rk = return_kind(n, src, owner.as_deref());
        match owner {
            Some(o) => method_returns.entry((o, fname)).or_default().push(rk),
            None => free_returns.entry(fname).or_default().push(rk),
        }
    }
    // T-RUST-19BD: el retorno declarado que este archivo exporta para
    // que el grafo complete las cadenas diferidas de otros archivos.
    // Solo tipos simples del proyecto (el mismo criterio de 19CO) y
    // nunca desde una declaración de trait: allí `Self` no es el tipo
    // del impl y el método no tiene dueño concreto.
    let mut fn_returns: Vec<FnReturn> = Vec::new();
    for &n in &function_nodes {
        let Some(nm) = n.child_by_field_name("name") else {
            continue;
        };
        let fname = text(nm, src).to_owned();
        let owner_segs = enclosing_impl_segs(n, src, &parents);
        let owner = owner_segs.as_ref().and_then(|s| s.last().cloned());
        let Some(rk) = return_kind(n, src, owner.as_deref()) else {
            continue;
        };
        // ¿Dentro de un `trait_item`? Entonces no hay impl que la posea.
        {
            let mut cur = n;
            let mut en_trait = false;
            while let Some(p) = parent_in(cur, &parents) {
                if p.kind() == "trait_item" {
                    en_trait = true;
                    break;
                }
                if p.kind() == "impl_item" {
                    break;
                }
                cur = p;
            }
            if en_trait {
                continue;
            }
        }
        let Some((segs, ret_node, wrapped)) = return_type_segs(n, src) else {
            continue;
        };
        let wrapped = wrapped || matches!(rk, ReturnKind::Wrapped(_));
        let generics_fn = generic_bounds(n, src);
        let caller = caller_mods(n, src, &parents, &file_base);
        let es_self = segs.last().map(String::as_str) == Some("Self");
        let (type_name, type_path) = if es_self {
            let (Some(oname), Some(osegs)) = (owner.clone(), owner_segs.clone()) else {
                continue;
            };
            if !project_type(&oname, Some(&osegs), &same_file, &use_map, own_crate.as_deref()) {
                continue;
            }
            let p = resolve_site(n, Some(osegs.clone()));
            let p = if !p.is_empty() {
                p
            } else {
                qualified_type_segs(
                    &osegs,
                    &caller,
                    own_crate.as_deref(),
                    &use_map,
                    &mod_decls,
                    &same_file,
                )
                .map(|q| q.join("::"))
                .unwrap_or_else(|| oname.clone())
            };
            (oname, p)
        } else {
            let Some(tname) = segs.last().cloned() else {
                continue;
            };
            if tname == "_" || generics_fn.contains_key(&tname) {
                continue;
            }
            if !project_type(
                &tname,
                Some(&segs),
                &same_file,
                &use_map,
                own_crate.as_deref(),
            ) {
                continue;
            }
            let p = resolve_site(ret_node, Some(segs.clone()));
            let p = if !p.is_empty() {
                p
            } else {
                qualified_type_segs(
                    &segs,
                    &caller,
                    own_crate.as_deref(),
                    &use_map,
                    &mod_decls,
                    &same_file,
                )
                .map(|q| q.join("::"))
                .unwrap_or_else(|| tname.clone())
            };
            (tname, p)
        };
        let owner_path = match &owner_segs {
            Some(osegs) => {
                let p = resolve_site(n, Some(osegs.clone()));
                if !p.is_empty() {
                    p
                } else {
                    qualified_type_segs(
                        osegs,
                        &caller,
                        own_crate.as_deref(),
                        &use_map,
                        &mod_decls,
                        &same_file,
                    )
                    .map(|q| q.join("::"))
                    .unwrap_or_else(|| owner.clone().unwrap_or_default())
                }
            }
            None => String::new(),
        };
        fn_returns.push(FnReturn {
            line: line_of(n),
            name: fname,
            owner: owner.unwrap_or_default(),
            owner_path,
            type_name,
            type_path,
            wrapped,
        });
    }
    let mut fn_types: HashMap<usize, FnTypes> = HashMap::new();
    for &n in &function_nodes {
        let env = local_type_env(
            n,
            src,
            &same_file,
            &use_map,
            own_crate.as_deref(),
            &free_returns,
            &method_returns,
            &parents,
            &fn_bound[&n.id()],
            &type_decls,
            &file_base,
            &mod_decls,
        );
        fn_types.insert(n.id(), env);
    }

    // T-RUST-19EF: lo ligado por cada clausura, calculado una vez aquí y
    // reusado por cada sitio de abajo. Los parámetros de cada clausura y,
    // por bloque, los `let` que viven dentro de una clausura (desde el
    // fin del `let` hasta el fin de su bloque). El grafo recorta los
    // locales por función (`locales`): meter ahí estos nombres taparía
    // usos reales fuera de la clausura, así que se resuelve aquí, donde
    // se ve la clausura. Los `let` de la función no entran: ya los
    // recorta `locales` como hoy.
    let mut closure_bound: HashMap<usize, BTreeSet<String>> = HashMap::new();
    for &n in &nodes {
        if n.kind() == "closure_expression" {
            let bound = closure_bound_names(n, src);
            if !bound.is_empty() {
                closure_bound.insert(n.id(), bound);
            }
        }
    }
    let mut closure_let_bound: HashMap<usize, BTreeMap<String, usize>> = HashMap::new();
    for &n in &nodes {
        if n.kind() != "let_declaration" {
            continue;
        }
        // Solo los `let` dentro de una clausura, sin cruzar una fn.
        let mut cur = n;
        let mut scope: Option<Node> = None;
        let mut in_closure = false;
        while let Some(p) = parent_in(cur, &parents) {
            match p.kind() {
                "function_item" => break,
                "closure_expression" => {
                    in_closure = true;
                    if scope.is_none() {
                        scope = Some(p);
                    }
                    break;
                }
                "block" => {
                    if scope.is_none() {
                        scope = Some(p);
                    }
                }
                _ => {}
            }
            cur = p;
        }
        if !in_closure {
            continue;
        }
        let Some(scope) = scope else { continue };
        let Some(pat) = n.child_by_field_name("pattern") else {
            continue;
        };
        let names = pattern_bound_names(pat, src);
        let lo = n.end_byte();
        let by_name = closure_let_bound.entry(scope.id()).or_default();
        for name in names {
            let entry = by_name.entry(name).or_insert(lo);
            if lo < *entry {
                *entry = lo;
            }
        }
    }

    // Reference sites: calls and named-type constructions (with their
    // resolved paths), every `use` binding, and qualified calls inside
    // macro bodies — all in walk order.
    let mut ref_sites: Vec<RefSite> = Vec::new();
    // T-RUST-19GO rework: cabeceras `impl Trait for Tipo` en su propio
    // campo; nunca son `ref_sites` (declaran el impl, no usan el trait).
    let mut impl_headers: Vec<ImplHeader> = Vec::new();
    // T-RUST-19AE retorno (M-722): invocations of macros defined in
    // ANOTHER file of the crate, in walk order (same-file invocations
    // travel as firm `ref_sites` above and are never recorded here).
    let mut usos_macro: Vec<MacroUse> = Vec::new();
    // T-RUST-19EB: métodos sobre variables de patrón cuyo campo se
    // declara en otro archivo; el grafo los resuelve contra
    // `decl_fields` de todo el crate.
    let mut pattern_receivers: Vec<PatternReceiver> = Vec::new();
    // T-RUST-19BD: métodos cuyo receptor se deriva de un tipo declarado
    // en otro archivo; el grafo completa la cadena contra los retornos
    // y campos declarados de todo el crate.
    let mut deferred_receivers: Vec<DeferredReceiver> = Vec::new();
    // `local_bindings` por función, calculado en el primer sitio que lo pide
    // y reusado por el resto de los sitios de esa misma función.
    let mut local_bindings_memo: HashMap<usize, LocalBindings> = HashMap::new();
    // T-RUST-19GU: sitios de `use` (todos, para no contarlos como
    // lecturas) y los candidatos dentro de una función, que al cerrar
    // el recorrido llevan la marca de sentencia de import con las
    // lecturas que este extractor halló, como 19GT en Python.
    let mut sitios_use: BTreeSet<usize> = BTreeSet::new();
    let mut usos_locales: Vec<UsoLocalRegistrado> = Vec::new();
    for &n in &nodes {
        match n.kind() {
            "call_expression" => {
                let func = n.child_by_field_name("function");
                let name = func.and_then(|f| callee_name(f, src));
                let mut segs = func.and_then(|f| call_path_segments(f, src));
                let written_path = segs.is_some();
                // T-RUST-19EU: nombre pelado tal como se escribió (un
                // segmento); la síntesis por receptor de abajo pisa `segs`
                // solo cuando no había ruta escrita.
                let pelado = segs.as_ref().is_some_and(|s| s.len() == 1);
                if let Some(name) = name {
                    // T-RUST-19EF: llamar por el nombre pelado a la variable
                    // que la clausura liga (`|x| x()`) no es uso del símbolo
                    // homónimo. Una ruta (`x::m()`) o un método (`y.x()`)
                    // sí siguen contando (Do 4): solo se salta el pelado.
                    let callee_es_variable = func.is_some_and(bare_callee)
                        && closure_shadowed(
                            n,
                            &name,
                            &parents,
                            &closure_bound,
                            &closure_let_bound,
                        );
                    if !name.is_empty()
                        && !callee_es_variable
                        && !under_non_use(n, &non_use)
                    {
                        // T-RUST-04Q2 T2: a method call through the trait
                        // the receiver indicates (`self` in `impl Trait` /
                        // `trait`, a generic- or `dyn Trait`-typed
                        // parameter) carries the trait-qualified path. The
                        // bridge consumes it like any path: a re-export
                        // hop (`relay_harness::Harness` for the
                        // `trait_harness` definition) keeps the old weak
                        // fallback, never a wrong firm edge.
                        // T-RUST-19CO: `x.m()` con `x` local/parámetro de
                        // tipo conocido se registra como la ruta `T::m`,
                        // que el grafo despacha por dueño (19BF) y módulo
                        // (19CI). El tipo viene de una anotación, de un
                        // parámetro o de un constructor del archivo. El
                        // sitio sigue siendo una llamada por receptor
                        // (`lexico=false`, 04Q4): un local homónimo del
                        // método no lo sombrea.
                        // T-RUST-19DK: `self.m()` dentro de `impl T` o
                        // `impl Trait for T` viaja como `T::m` (el dueño sale
                        // del `impl` que contiene la llamada, no del trait):
                        // el grafo lo despacha aunque el `impl` que define
                        // `m` esté en otro archivo del crate.
                        // T-RUST-19BE: procedencia del receptor si el
                        // extractor sintetiza la ruta desde él; viaja en
                        // el sitio para que el grafo no la reconstruya.
                        let mut origin = String::new();
                        if segs.is_none() {
                            if let Some(t) = receiver_self_type(n, src, &parents) {
                                segs = Some(vec![t, name.clone()]);
                                origin = "self".to_owned();
                            }
                        }
                        // T-RUST-19EB: una variable salida de un patrón de
                        // campo vale solo en su brazo y se sombrea por
                        // alcance; si su declaración vive en otro archivo
                        // el sitio deja el receptor diferido para el grafo.
                        if segs.is_none() {
                            if let Some(fnode) = enclosing_fn(n, &parents) {
                                if let Some(ft) = fn_types.get(&fnode.id()) {
                                    let (recv, lookup) = scoped_receiver(n, src, ft);
                                    match lookup {
                                        ScopedLookup::Typed(t, o) => {
                                            segs = Some(vec![t, name.clone()]);
                                            origin = o.to_owned();
                                        }
                                        ScopedLookup::Deferred(tpl) => {
                                            if let Some(receiver) = recv {
                                                pattern_receivers.push(PatternReceiver {
                                                    line: line_of(n),
                                                    method: name.clone(),
                                                    receiver,
                                                    owner: tpl.owner,
                                                    owner_path: tpl.owner_path,
                                                    variant: tpl.variant,
                                                    field: tpl.field,
                                                    index: tpl.index,
                                                });
                                            }
                                        }
                                        ScopedLookup::Chain => {}
                                        ScopedLookup::NotPattern | ScopedLookup::Untyped => {}
                                    }
                                }
                            }
                        }
                        if segs.is_none() {
                            if let Some(fnode) = enclosing_fn(n, &parents) {
                                if let Some(ft) = fn_types.get(&fnode.id()) {
                                    if let Some((t, o)) =
                                        receiver_local_type(n, src, &ft.env, &ft.env_origin)
                                    {
                                        segs = Some(vec![t, name.clone()]);
                                        origin = o.to_owned();
                                    }
                                }
                            }
                        }
                        if segs.is_none() {
                            if let Some(mut full) = receiver_unit_value(n, src) {
                                let tipo = full.last().cloned().unwrap_or_default();
                                if full.len() > 1
                                    || project_type(
                                        &tipo,
                                        None,
                                        &same_file,
                                        &use_map,
                                        own_crate.as_deref(),
                                    )
                                {
                                    full.push(name.clone());
                                    segs = Some(full);
                                    origin = "constructor".to_owned();
                                }
                            }
                        }
                        if segs.is_none() {
                            if let Some(tr) = method_receiver_trait(
                                n,
                                src,
                                &parents,
                                &sfields,
                                &mut local_bindings_memo,
                            ) {
                                let mut full = tr;
                                full.push(name.clone());
                                segs = Some(full);
                                origin = "trait".to_owned();
                            }
                        }
                        // T-RUST-19BD: lo que queda es un tipo declarado
                        // en otro archivo —un `let` con constructor o
                        // retorno importado, un campo de otro archivo, un
                        // método que devuelve otro tipo—: el sitio viaja
                        // sin ruta y con la cadena diferida para el grafo.
                        if segs.is_none() {
                            if let Some(fnode) = enclosing_fn(n, &parents) {
                                if let Some(ft) = fn_types.get(&fnode.id()) {
                                    if let Some((receiver, steps)) = deferred_for_call(
                                        n,
                                        src,
                                        ft,
                                        &parents,
                                        &file_base,
                                        &same_file,
                                        &use_map,
                                        own_crate.as_deref(),
                                        &mod_decls,
                                    ) {
                                        deferred_receivers.push(DeferredReceiver {
                                            line: line_of(n),
                                            method: name.clone(),
                                            receiver,
                                            steps: steps.iter().map(|s| s.en_hecho()).collect(),
                                            exact_construction: false,
                                        });
                                    }
                                }
                            }
                        }
                        // T-RUST-04Q3 (a): an associated call
                        // (`Sesion::de(...)`) also uses its type qualifier.
                        // Only for a written path: a trait-augmented path
                        // already names the trait in the main site, and
                        // the 04Q2 lock keeps trait headers/bounds — and
                        // their dispatch shadows — out of the sites.
                        let qualifier = if written_path {
                            segs.as_ref().and_then(|s| qualifier_of(s))
                        } else {
                            None
                        };
                        let mut path = resolve_site(n, segs);
                        // T-RUST-19EU: el pelado que liga la función es la
                        // variable, no el símbolo homónimo al que su ruta
                        // resolvió (mismo archivo/`use`): viaja pelado y el
                        // recorte por locales del grafo lo descarta.
                        if pelado && ligado_en_fn(n, &name, &parents, &fn_bound_pos) {
                            path = String::new();
                        }
                        // T-RUST-04Q4: una llamada por receptor (`obj.m()`)
                        // no es una lectura léxica de un local —como el
                        // atributo en la fila Python, `lexico=false`—: un
                        // local homónimo del llamante (`let registrar =
                        // r.registrar()`) no sombrea el método. Las demás
                        // formas (identificador pelado, ruta escrita)
                        // siguen léxicas.
                        let lexico =
                            called_function(n).is_none_or(|f| f.kind() != "field_expression");
                        // T-RUST-19BE rework: un constructor de tupla
                        // (`Some(x)`, `Tipo(x)`, `Enum::Variante(x)`) no
                        // es una llamada en Rust. Se reconoce el de este
                        // archivo y el de `Option`/`Result`; el de otro
                        // archivo lo suprime el grafo por el kind del
                        // destino. La arista se emite igual.
                        let es_ctor_tupla = match func.map(|f| f.kind()) {
                            Some("identifier") => {
                                tuple_constructores.contains(name.as_str())
                                    || matches!(name.as_str(), "Some" | "Ok" | "Err")
                            }
                            Some("scoped_expression") => {
                                let texto = func.map(|f| text(f, src)).unwrap_or_default();
                                let partes: Vec<&str> = texto.split("::").collect();
                                let ultimos_dos = (partes.len() >= 2).then(|| {
                                    format!("{}::{}", partes[partes.len() - 2], partes[partes.len() - 1])
                                });
                                tuple_constructores.contains(name.as_str())
                                    || ultimos_dos.as_deref().is_some_and(|p| {
                                        tuple_constructores.contains(p)
                                            || matches!(
                                                p,
                                                "Option::Some" | "Result::Ok" | "Result::Err"
                                            )
                                    })
                            }
                            _ => false,
                        };
                        ref_sites.push(RefSite {
                            is_call: !es_ctor_tupla,
                            line: line_of(n),
                            name,
                            fuerza: 1.0,
                            lexico,
                            path,
                            origin,
                        });
                        if let Some((qname, qsegs)) = qualifier {
                            let qpath = resolve_site(n, Some(qsegs));
                            ref_sites.push(RefSite {
                                is_call: false,
                                line: line_of(n),
                                name: qname,
                                fuerza: 1.0,
                                lexico: true,
                                path: qpath,
                                origin: String::new(),
                            });
                        }
                    }
                }
            }
            "struct_expression" => {
                let name = constructed_type(n, src);
                let segs = constructed_segments(n, src);
                if let Some(name) = name {
                    if !name.is_empty() && !under_non_use(n, &non_use) {
                        // T-RUST-04Q3 (a): `Sesion::Marcada { .. }` also
                        // uses the enum qualifier `Sesion`.
                        let qualifier = segs.as_ref().and_then(|s| qualifier_of(s));
                        let path = resolve_site(n, segs);
                        ref_sites.push(RefSite {
                            is_call: false,
                            line: line_of(n),
                            name,
                            fuerza: 1.0,
                            lexico: true,
                            path,
                            origin: String::new(),
                        });
                        if let Some((qname, qsegs)) = qualifier {
                            let qpath = resolve_site(n, Some(qsegs));
                            ref_sites.push(RefSite {
                                is_call: false,
                                line: line_of(n),
                                name: qname,
                                fuerza: 1.0,
                                lexico: true,
                                path: qpath,
                                origin: String::new(),
                            });
                        }
                    }
                }
            }
            "use_declaration" => {
                if let Some(arg) = use_argument(n) {
                    let mut bindings = Vec::new();
                    use_bindings(arg, &[], src, &mut bindings);
                    for (bound, written) in bindings {
                        if bound.is_empty() {
                            continue;
                        }
                        let path = resolve_site(n, Some(written));
                        let sitio = ref_sites.len();
                        ref_sites.push(RefSite {
                            is_call: false,
                            line: line_of(n),
                            name: bound.clone(),
                            fuerza: 1.0,
                            lexico: true,
                            path: path.clone(),
                            origin: String::new(),
                        });
                        sitios_use.insert(sitio);
                        // T-RUST-19GU: la marca se pone al cerrar el
                        // recorrido, cuando ya están todas las lecturas.
                        if let Some((fn_node, ambito)) =
                            uso_local_candidato(n, src, &parents)
                        {
                            usos_locales.push(UsoLocalRegistrado {
                                sitio,
                                nombre: bound,
                                ruta: path,
                                linea: line_of(n),
                                ambito_linea: line_of(ambito),
                                ambito_fin: end_of(ambito),
                                ambito_id: ambito.id(),
                                fn_linea: line_of(fn_node),
                                fn_fin: end_of(fn_node),
                                fn_nombre: fn_node
                                    .child_by_field_name("name")
                                    .map(|m| text(m, src).to_owned())
                                    .unwrap_or_default(),
                                fn_id: fn_node.id(),
                            });
                        }
                    }
                }
            }
            "macro_invocation" => {
                // T-RUST-19AE retorno (M-722): an invocation of a macro
                // the SAME file does not define is recorded for
                // crate-wide resolution (the graph resolves the bare name
                // like any other site: same file, `use`/glob, or weak
                // evidence — enough to live). Delimiter-agnostic: `!()`,
                // `!{}` and `![]` all parse as `macro_invocation`, and a
                // path-shaped callee (`m::nombre!`) matches on its last
                // segment, like the same-file arm below. Undefined names
                // (`format!`, `vec!`) only ever land here, never in
                // `ref_sites` (the `rust_q2` lock pins that): with no
                // `macro_rules! nombre` in the crate the graph links them
                // to nothing.
                if !under_non_use(n, &non_use) {
                    if let Some(macro_node) = n.child_by_field_name("macro") {
                        if let Some(segs) = path_segments(macro_node, src) {
                            if let Some(name) = segs.last().cloned() {
                                if !name.is_empty() && !macro_bodies.contains_key(&name) {
                                    usos_macro.push(MacroUse {
                                        line: line_of(n),
                                        name,
                                    });
                                }
                            }
                        }
                    }
                }
                // T-RUST-19AE (b): the invoked macro's own name is a use of
                // its definition (same-file resolves firm, the rest falls
                // back to the bare name in the graph like any other site).
                // Only when the macro is defined in this file: undefined
                // names (`format!`, `json_bloque!`) stay noise, never a
                // site (the `rust_q2` lock pins that). The `identifier`
                // arm never emits it (role `macro`), and macro interiors
                // already had their own scanners — without this a
                // defined-and-invoked macro linked to nothing.
                if !under_non_use(n, &non_use) {
                    if let Some(macro_node) = n.child_by_field_name("macro") {
                        if let Some(segs) = path_segments(macro_node, src) {
                            if let Some(name) = segs.last().cloned() {
                                if !name.is_empty() && macro_bodies.contains_key(&name) {
                                    let path = resolve_site(n, Some(segs.clone()));
                                    ref_sites.push(RefSite {
                                        is_call: true,
                                        line: line_of(n),
                                        name: name.clone(),
                                        fuerza: 1.0,
                                        lexico: true,
                                        path,
                                        origin: String::new(),
                                    });
                                    // T-RUST-19AE (a): the invoked macro's
                                    // body paths count as use at the
                                    // invocation site, resolved like any
                                    // written path there (plus the type
                                    // qualifier, as in the call arm).
                                    if let Some(bodies) = macro_bodies.get(&name) {
                                        let bodies = bodies.clone();
                                        for body in &bodies {
                                            for (_, bname, bsegs) in macro_call_sites(body) {
                                                let qualifier = qualifier_of(&bsegs);
                                                let path = resolve_site(n, Some(bsegs));
                                                ref_sites.push(RefSite {
                                                    is_call: true,
                                                    line: line_of(n),
                                                    name: bname,
                                                    fuerza: 1.0,
                                                    lexico: true,
                                                    path,
                                                    origin: String::new(),
                                                });
                                                if let Some((qname, qsegs)) = qualifier {
                                                    let qpath = resolve_site(n, Some(qsegs));
                                                    ref_sites.push(RefSite {
                                                        is_call: false,
                                                        line: line_of(n),
                                                        name: qname,
                                                        fuerza: 1.0,
                                                        lexico: true,
                                                        path: qpath,
                                                        origin: String::new(),
                                                    });
                                                }
                                            }
                                            // T-RUST-19EG: las llamadas
                                            // peladas del cuerpo invocado
                                            // (`f()` sin ruta) cuentan en
                                            // el sitio de invocación como
                                            // cualquier nombre pelado ahí:
                                            // el escáner calificado de
                                            // arriba no las veía y una
                                            // función llamada solo desde
                                            // el cuerpo moría en falso.
                                            for bname in macro_bare_calls(body) {
                                                let path =
                                                    resolve_site(n, Some(vec![bname.clone()]));
                                                ref_sites.push(RefSite {
                                                    is_call: true,
                                                    line: line_of(n),
                                                    name: bname,
                                                    fuerza: 1.0,
                                                    lexico: true,
                                                    path,
                                                    origin: String::new(),
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let token = children_of(n)
                    .into_iter()
                    .find(|c| c.is_named() && c.kind() == "token_tree");
                if let Some(token) = token {
                    let token_text = text(token, src);
                    // Newline prefix counts (T-RUST-04Q2R): rescanning
                    // `token_text[..off]` per site made macro sites
                    // quadratic in the token tree; one pass serves both
                    // scanners below (`nl_prefix[i]` = newlines before
                    // byte `i`).
                    let mut nl_prefix: Vec<u32> = Vec::with_capacity(token_text.len() + 1);
                    let mut nl = 0u32;
                    nl_prefix.push(0);
                    for b in token_text.bytes() {
                        if b == b'\n' {
                            nl += 1;
                        }
                        nl_prefix.push(nl);
                    }
                    for MacroPath { off, name, segs, is_call } in macro_path_sites(token_text) {
                        let line = (token.start_position().row + 1) as u32
                            + nl_prefix[off.min(token_text.len())];
                        // Macro interiors resolve only when the qualified
                        // path lands somewhere: no bare-name fallback in
                        // format-string noise.
                        let mut caller = file_base.clone();
                        caller.extend(inline_mods(n, src, &parents));
                        if let Some(p) =
                            resolve_path(&caller, own_crate.as_deref(), &use_map, &mod_decls, &segs)
                        {
                            if p.len() > 1 || same_file.contains(&name) {
                                ref_sites.push(RefSite {
                                    is_call,
                                    line,
                                    name,
                                    fuerza: 1.0,
                                    lexico: true,
                                    path: p.join("::"),
                                    origin: String::new(),
                                });
                            }
                        }
                    }
                    // T-RUST-04Q2 T1: the bare identifiers in the same
                    // token tree are use candidates too (`error_turno`
                    // inside `json!`), weighed by the 04P rule through
                    // the usual cascade — same-file resolves firm, the
                    // ambiguous rest stays weak — and carried at
                    // `ATTRIBUTE_WEIGHT` (0.25), the weak-channel value:
                    // macro text is noisier than parsed expressions.
                    for (off, name) in macro_bare_idents(token_text) {
                        let line = (token.start_position().row + 1) as u32
                            + nl_prefix[off.min(token_text.len())];
                        let path = resolve_site(n, Some(vec![name.clone()]));
                        ref_sites.push(RefSite {
                            is_call: false,
                            line,
                            name,
                            fuerza: 0.25,
                            lexico: true,
                            path,
                            origin: String::new(),
                        });
                    }
                    // T-RUST-04Q4: las capturas `{ident}` dentro de un
                    // literal de formato son usos (de la constante del
                    // mismo archivo o de un nombre traído por `use`): sitio
                    // débil del canal de macros, solo si resuelve — el
                    // texto de un string sin llaves nunca es sitio.
                    for (off, name) in format_interpolations(&token_text) {
                        let path = resolve_site(n, Some(vec![name.clone()]));
                        if path.is_empty() {
                            continue;
                        }
                        let line = (token.start_position().row + 1) as u32
                            + nl_prefix[off.min(token_text.len())];
                        ref_sites.push(RefSite {
                            is_call: false,
                            line,
                            name,
                            fuerza: 0.25,
                            lexico: true,
                            path,
                            origin: String::new(),
                        });
                    }
                }
            }
            "attribute_item" => {
                // T-RUST-18G: `#[serde(default = "f", ...)]` nombra una
                // función (o `with` un módulo) en un string: la gramática
                // no deja sitio ahí (el subárbol es `non_use`), así que el
                // extractor lo emite con la ruta `Tipo::f` resuelta como
                // cualquier ruta escrita. Solo atributos `serde`: otro
                // string con el mismo nombre nunca revive (candado 2).
                // T-RUST-19M: `#[arg(value_parser = "f")]` de clap nombra
                // igual una función; misma forma y mismo veto.
                if !under_non_use(n, &non_use) {
                    if let Some(refs) = string_attr_sites(n, src) {
                        for (name, segs) in refs {
                            let path = resolve_site(n, Some(segs));
                            ref_sites.push(RefSite {
                                is_call: false,
                                line: line_of(n),
                                name,
                                fuerza: 1.0,
                                lexico: true,
                                path,
                                origin: String::new(),
                            });
                        }
                    }
                    // T-RUST-19AD: paths pelados en posición de valor
                    // (`clave = ruta`, a cualquier profundidad) en
                    // cualquier atributo: `value_parser = parse_x`,
                    // `add = Completer::new(Tipo::metodo)`,
                    // `help_heading = Self::HEADING`. Misma resolución
                    // que una ruta escrita, con su calificador cuando la
                    // penúltima nombra un tipo (igual que los brazos de
                    // llamada y de tipo).
                    if let Some(token) = children_of(n)
                        .into_iter()
                        .find(|c| c.is_named() && c.kind() == "attribute")
                        .and_then(|a| {
                            children_of(a)
                                .into_iter()
                                .find(|c| c.is_named() && c.kind() == "token_tree")
                        })
                    {
                        for (name, segs) in attr_value_paths(text(token, src)) {
                            let qualifier = qualifier_of(&segs);
                            let path = resolve_site(n, Some(segs));
                            ref_sites.push(RefSite {
                                is_call: false,
                                line: line_of(n),
                                name,
                                fuerza: 1.0,
                                lexico: true,
                                path,
                                origin: String::new(),
                            });
                            if let Some((qname, qsegs)) = qualifier {
                                let qpath = resolve_site(n, Some(qsegs));
                                ref_sites.push(RefSite {
                                    is_call: false,
                                    line: line_of(n),
                                    name: qname,
                                    fuerza: 1.0,
                                    lexico: true,
                                    path: qpath,
                                    origin: String::new(),
                                });
                            }
                        }
                    }
                }
            }
            "impl_item" => {
                // T-RUST-19GO (2) rework: la cabecera `impl Trait for Tipo`
                // viaja en su propio campo (`impl_headers`), nunca como
                // `ref_site`: el grafo la recoge para `--orient` — no es
                // un uso general (no mueve viveza ni aristas) y vale
                // también con el impl vacío, que `impl_methods` no ve.
                if let Some(trait_node) = n.child_by_field_name("trait") {
                    if let Some(segs) = trait_path_segments(trait_node, src) {
                        if let Some(name) =
                            segs.last().cloned().filter(|s| !s.is_empty())
                        {
                            let tipo = n
                                .child_by_field_name("type")
                                .and_then(|ty| {
                                    trait_path_segments(ty, src)
                                        .and_then(|s| s.last().cloned())
                                        .filter(|s| !s.is_empty())
                                        .or_else(|| {
                                            crate::walk_nodes(ty)
                                                .into_iter()
                                                .find_map(|t| {
                                                    (t.kind() == "type_identifier")
                                                        .then(|| text(t, src).to_owned())
                                                })
                                                // Primitivo (`impl Trait for u32`).
                                                .or_else(|| {
                                                    let t = text(ty, src).trim();
                                                    (!t.is_empty()
                                                        && t.len() <= 40
                                                        && !t.chars().any(char::is_whitespace))
                                                    .then(|| t.to_owned())
                                                })
                                        })
                                })
                                .unwrap_or_default();
                            let path = resolve_site(n, Some(segs));
                            impl_headers.push(ImplHeader {
                                line: line_of(n),
                                trait_name: name,
                                trait_path: path,
                                for_type: tipo,
                            });
                        }
                    }
                }
            }
            "type_identifier" | "scoped_type_identifier" => {
                // T-RUST-04Q3 (a): a type in type position (`-> Sesion`,
                // `sabor: Sabor`, generic arguments, pattern heads) is a
                // use of the named type; a qualified type also uses its
                // penultimate type qualifier.
                if let Some((name, segs)) = type_use_site(n, src, &parents, &non_use, &same_file) {
                    let qualifier = segs.as_ref().and_then(|s| qualifier_of(s));
                    let path = resolve_site(n, segs);
                    ref_sites.push(RefSite {
                        is_call: false,
                        line: line_of(n),
                        name,
                        fuerza: 1.0,
                        lexico: true,
                        path,
                        origin: String::new(),
                    });
                    if let Some((qname, qsegs)) = qualifier {
                        let qpath = resolve_site(n, Some(qsegs));
                        ref_sites.push(RefSite {
                            is_call: false,
                            line: line_of(n),
                            name: qname,
                            fuerza: 1.0,
                            lexico: true,
                            path: qpath,
                            origin: String::new(),
                        });
                    }
                }
            }
            // `'name`, as a lifetime or as a loop label, is not a use of the
            // function `name`.
            "identifier"
                if parent_in(n, &parents)
                    .is_some_and(|p| matches!(p.kind(), "lifetime" | "label")) => {}
            "identifier" => {
                // T-RUST-04Q2 T0: a name in expression position (`for x
                // in CONST`, `.unwrap_or(CONST)`) is a use of the
                // same-file/crate symbol. The bridge drops locals
                // through `locales`, exactly like the Python row. A bare
                // name resolves like any single-segment path (same file
                // first, then the `use` map), never to `""` outright.
                // T-RUST-04Q3 (a): an enum variant path in expression or
                // pattern position (`Sesion::Marcada`, a match arm
                // `Sesion::Marcada => ..`) also uses its type qualifier;
                // pattern bindings themselves stay excluded. One site
                // per outermost path, judged at its name segment (or at
                // the bare identifier itself): inner segments (`Self`
                // in `Self::CLAVES_R`) must not re-emit the same site.
                let top = outermost_path(n, &parents);
                let is_head = top == n
                    || (parent_in(n, &parents) == Some(top)
                        && role_field(top, n) == Some("name"));
                // T-RUST-19GO (3): la ruta puede ir dentro de un patrón
                // tupla/struct (`Modo::Doh(..)`), no solo ser el patrón
                // entero: se sube solo por nodos de patrón hasta el rol
                // `pattern`. La guarda de un brazo (`if cond`) no es
                // patrón, y no se recorre el resto de la función.
                let mut in_pattern = false;
                let mut cur = top;
                while let Some(p) = parent_in(cur, &parents) {
                    if role_field(p, cur) == Some("pattern") {
                        in_pattern = true;
                        break;
                    }
                    if !p.kind().ends_with("_pattern")
                        || p.child_by_field_name("condition") == Some(cur)
                    {
                        break;
                    }
                    cur = p;
                }
                if is_head {
                    if let Some((name, segs)) = expr_use_site(n, src, &parents, &non_use) {
                        // T-RUST-19EF: un identificador pelado (`x`, `x.campo`,
                        // `x.m()` como receptor, `f(x)`) cuyo nombre liga la
                        // clausura envolvente —parámetro o `let` interior— es
                        // la variable, no un uso del símbolo homónimo; eso
                        // incluye el propio identificador que liga (`|x|`).
                        // Una ruta escrita (`x::m`, `Tipo::x`, más de un
                        // segmento) sigue contando aunque la clausura ligue
                        // el primer segmento (Do 4).
                        let pelado = match &segs {
                            None => true,
                            Some(s) => s.len() <= 1,
                        };
                        let variable_ligada = pelado
                            && closure_shadowed(
                                n,
                                &name,
                                &parents,
                                &closure_bound,
                                &closure_let_bound,
                            );
                        if !variable_ligada {
                            let segs = segs.or_else(|| Some(vec![name.clone()]));
                            let qualifier = segs.as_ref().and_then(|s| qualifier_of(s));
                            let mut path = resolve_site(n, segs);
                            // T-RUST-19EU: igual que la llamada pelada: si
                            // la función liga el nombre, la lectura es la
                            // variable y viaja sin ruta para que el recorte
                            // por locales la descarte.
                            if pelado && ligado_en_fn(n, &name, &parents, &fn_bound_pos) {
                                path = String::new();
                            }
                            ref_sites.push(RefSite {
                                is_call: false,
                                line: line_of(n),
                                name,
                                fuerza: 1.0,
                                lexico: true,
                                path,
                                origin: String::new(),
                            });
                            if let Some((qname, qsegs)) = qualifier {
                                let qpath = resolve_site(n, Some(qsegs));
                                ref_sites.push(RefSite {
                                    is_call: false,
                                    line: line_of(n),
                                    name: qname,
                                    fuerza: 1.0,
                                    lexico: true,
                                    path: qpath,
                                    origin: String::new(),
                                });
                            }
                        }
                    } else if in_pattern && !under_non_use(n, &non_use) {
                        if let Some(segs) = path_segments(top, src) {
                            if let Some((qname, qsegs)) = qualifier_of(&segs) {
                                let qpath = resolve_site(n, Some(qsegs));
                                ref_sites.push(RefSite {
                                    is_call: false,
                                    line: line_of(n),
                                    name: qname,
                                    fuerza: 1.0,
                                    lexico: true,
                                    path: qpath,
                                    origin: String::new(),
                                });
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // T-RUST-19GU: marca de sentencia de import para cada `use`
    // dentro de una función, con las lecturas del nombre que liga.
    // Lectura: otro sitio ya calculado con el mismo nombre y la
    // misma ruta resuelta, léxico, dentro del bloque del `use` (las
    // llamadas por método y los nombres sombreados ya quedaron
    // fuera o sin ruta en esa pasada), más suplementos que esa
    // pasada no deja como sitio: un nombre en posición de trait
    // (cota genérica o cabecera de `impl`), el nombre de una macro
    // invocada y los nombres sueltos dentro del cuerpo de una
    // invocación (segmentos de ruta sin llamada). Propia si el
    // dueño por línea es la propia función;
    // anidada si es un símbolo interior (otra función, un tipo
    // local). Sin lectura, la marca pelada. Un nombre en mayúscula
    // sin lectura pero con llamadas por método en el bloque es un
    // trait usado por sus métodos sin nombrarlo: dudoso, lleva su
    // propia sentencia como lectura propia y queda firme como hoy.
    if !usos_locales.is_empty() {
        let lineas_metodo: Vec<u32> = nodes
            .iter()
            .filter(|n| {
                n.kind() == "call_expression"
                    && n.child_by_field_name("function")
                        .is_some_and(|f| f.kind() == "field_expression")
            })
            .map(|n| line_of(*n))
            .collect();
        let mut suplementos: Vec<(String, u32, Node)> = Vec::new();
        for &n in &nodes {
            if under_non_use(n, &non_use) {
                continue;
            }
            match n.kind() {
                "type_identifier" | "scoped_type_identifier"
                    if es_posicion_trait(n, &parents) =>
                {
                    if let Some(last) =
                        path_segments(n, src).and_then(|s| s.last().cloned())
                    {
                        suplementos.push((last, line_of(n), n));
                    }
                }
                // La invocación misma lee el nombre de la macro
                // traída (`hashmap!(…)` tras `use …::hashmap;`):
                // sin macro definida en este archivo no hay sitio
                // de lectura en `ref_sites`, solo el canal de macros.
                // Y un nombre dentro del cuerpo de la invocación
                // que los escáneres de siempre no ven (un segmento
                // de ruta sin llamada, `Mode::Insert` dentro de
                // `hashmap!{…}`) también se lee ahí: queda firme,
                // como hoy, con la línea del token.
                "macro_invocation" => {
                    if let Some(last) = n
                        .child_by_field_name("macro")
                        .and_then(|m| path_segments(m, src))
                        .and_then(|s| s.last().cloned())
                    {
                        suplementos.push((last, line_of(n), n));
                    }
                    if let Some(token) = children_of(n)
                        .into_iter()
                        .find(|c| c.is_named() && c.kind() == "token_tree")
                    {
                        let token_text = text(token, src);
                        let clean = blank_strings_and_comments(token_text);
                        let bytes = clean.as_bytes();
                        let mut nl_prefix: Vec<u32> =
                            Vec::with_capacity(token_text.len() + 1);
                        let mut nl = 0u32;
                        nl_prefix.push(0);
                        for b in token_text.bytes() {
                            if b == b'\n' {
                                nl += 1;
                            }
                            nl_prefix.push(nl);
                        }
                        let base = (token.start_position().row + 1) as u32;
                        let mut i = 0usize;
                        while i < bytes.len() {
                            if !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
                                i += 1;
                                continue;
                            }
                            let mut j = i;
                            while j < bytes.len()
                                && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_')
                            {
                                j += 1;
                            }
                            let prev = if i == 0 { b'\0' } else { bytes[i - 1] };
                            let word = &clean[i..j];
                            if prev != b'.'
                                && prev != b'\''
                                && prev != b'$'
                                && !is_macro_noise(word)
                            {
                                let linea = base
                                    + nl_prefix[i.min(token_text.len())];
                                suplementos
                                    .push((word.to_owned(), linea, n));
                            }
                            i = j.max(i + 1);
                        }
                    }
                }
                _ => {}
            }
        }
        // Toma de `usos_locales` por índice: marcar un sitio no mueve
        // los demás índices de `ref_sites`.
        for ci in 0..usos_locales.len() {
            let cand = &usos_locales[ci];
            let mut propia: u32 = 0;
            let mut anidadas: BTreeSet<u32> = BTreeSet::new();
            let registrar = |linea: u32,
                                 propia: &mut u32,
                                 anidadas: &mut BTreeSet<u32>| {
                let dueno = symbols
                    .iter()
                    .filter(|s| s.line <= linea && linea <= s.end)
                    .min_by_key(|s| {
                        (
                            s.end.saturating_sub(s.line),
                            std::cmp::Reverse(s.line),
                        )
                    });
                match dueno {
                    Some(s) if s.line == cand.fn_linea && s.name == cand.fn_nombre => {
                        if *propia == 0 || linea < *propia {
                            *propia = linea;
                        }
                    }
                    Some(s)
                        if s.line >= cand.fn_linea && s.end <= cand.fn_fin =>
                    {
                        anidadas.insert(linea);
                    }
                    _ => {}
                }
            };
            for (i, s) in ref_sites.iter().enumerate() {
                if sitios_use.contains(&i)
                    || s.name != cand.nombre
                    || !s.lexico
                    || s.path != cand.ruta
                    || s.line < cand.ambito_linea
                    || s.line > cand.ambito_fin
                {
                    continue;
                }
                registrar(s.line, &mut propia, &mut anidadas);
            }
            for (nombre, linea_lectura, nodo) in &suplementos {
                if *nombre != cand.nombre {
                    continue;
                }
                if !dentro_de_ambito(*nodo, cand.ambito_id, cand.fn_id, &parents) {
                    continue;
                }
                registrar(*linea_lectura, &mut propia, &mut anidadas);
            }
            // Dudosos que quedan firmes como hoy: el trait traído
            // anónimo (`as _`, nunca nombrable) y el trait en
            // mayúscula usado por sus métodos sin nombrarlo.
            if propia == 0
                && anidadas.is_empty()
                && (cand.nombre == "_"
                    || (starts_upper(&cand.nombre)
                        && lineas_metodo.iter().any(|l| {
                            *l >= cand.ambito_linea && *l <= cand.ambito_fin
                        })))
            {
                propia = cand.linea;
            }
            let origin = if propia > 0 {
                format!("{PY_IMPORT_STMT_ORIGIN}+{propia}")
            } else if !anidadas.is_empty() {
                let lista: Vec<String> =
                    anidadas.iter().map(|l| l.to_string()).collect();
                format!("{PY_IMPORT_STMT_ORIGIN}~{}", lista.join(","))
            } else {
                PY_IMPORT_STMT_ORIGIN.to_owned()
            };
            ref_sites[cand.sitio].origin = origin;
        }
    }

    // Decorators from preceding attributes; only non-empty entries. Test
    // scope (`#[test]` or `#[cfg(test)]`, own or enclosing) additionally
    // marks the symbol, so the bridge can treat it as use.
    let mut decorators: Vec<DecoratorEntry> = Vec::new();
    for ((&n, sym), test) in symbol_nodes.iter().zip(symbols.iter()).zip(symbol_test.iter()) {
        let mut attrs = preceding_attributes(n, src);
        if *test && !attrs.iter().any(|a| a == "test") {
            attrs.push("test".to_owned());
        }
        if !attrs.is_empty() {
            decorators.push(DecoratorEntry {
                line: sym.line,
                name: sym.name.clone(),
                decorators: attrs,
            });
        }
    }
    decorators.sort_by(|a, b| (a.line, &a.name).cmp(&(b.line, &b.name)));

    // T-RUST-04S: one skeleton per function symbol (walk order, `None`
    // without a body) and the nested-block fingerprints (walk order). The
    // bridge only transports them; the minimum-statements rule is the
    // consumer's, like `duplicates` over Python/TS.
    let mut skeletons: Vec<SkeletonEntry> = Vec::new();
    for &n in &function_nodes {
        let name = n
            .child_by_field_name("name")
            .map(|m| text(m, src).to_owned())
            .unwrap_or_default();
        skeletons.push(SkeletonEntry {
            line: line_of(n),
            name,
            skeleton: fn_skeleton(n),
        });
    }
    let mut blocks: Vec<BlockEntry> = Vec::new();
    for &n in &function_nodes {
        let name = n
            .child_by_field_name("name")
            .map(|m| text(m, src).to_owned())
            .unwrap_or_default();
        let line = line_of(n);
        for (start, label, skeleton) in fn_blocks(n) {
            blocks.push(BlockEntry {
                line,
                name: name.clone(),
                label,
                start,
                skeleton,
            });
        }
    }

    // String literals per enclosing function (T-RUST-17B): walk order,
    // quotes/prefixes stripped, escapes kept raw. Macro token trees,
    // attributes and `use` items contribute nothing (`non_use`, same as
    // the site arms above); literals outside any function (const
    // initializers) have no behaviour to match and are skipped.
    let mut strings: Vec<StringLit> = Vec::new();
    for &n in &nodes {
        if n.kind() != "string_literal" && n.kind() != "raw_string_literal" {
            continue;
        }
        if under_non_use(n, &non_use) {
            continue;
        }
        let Some(value) = string_value(text(n, src)) else {
            continue;
        };
        let mut cur = n;
        let mut enclosing: Option<Node> = None;
        while let Some(p) = parent_in(cur, &parents) {
            if p.kind() == "function_item" {
                enclosing = Some(p);
                break;
            }
            cur = p;
        }
        let Some(f) = enclosing else {
            continue;
        };
        let name = f
            .child_by_field_name("name")
            .map(|m| text(m, src).to_owned())
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        strings.push(StringLit {
            line: line_of(f),
            name,
            value,
        });
    }

    let types = crate::rust_receptores::tipos_rust(
        root,
        src,
        crate::rust_receptores::Vista {
            base: &file_base,
            own_crate: own_crate.as_deref(),
            use_map: &use_map,
            mod_decls: &mod_decls,
            same_file: &same_file,
            con_glob: nodes.iter().any(|n| n.kind() == "use_wildcard"),
        },
    );
    Some(FileFacts {
        symbols,
        locales,
        alias,
        branches,
        ref_sites,
        decorators,
        skeletons,
        blocks,
        // T-RUST-18M: solo la fila TypeScript registra default-exports.
        default_exports: Vec::new(),
        // T-RUST-18T retorno: solo TS registra named-exports (los hechos de
        // Python/Rust no llevan señal de export nombrado).
        named_exports: Vec::new(),
        // T-RUST-19FF: solo la fila TypeScript registra alias de export.
        export_aliases: BTreeMap::new(),
        strings,
        // T-RUST-19C: solo la fila TypeScript distingue módulos, enlaces
        // de import y ambientes.
        is_module: false,
        imports: BTreeMap::new(),
        ambient: Vec::new(),
        reexports: Vec::new(),
        ns_imports: BTreeMap::new(),
        impl_methods,
        impl_headers,
        // T-RUST-19AH: dueño del `impl` y condiciones `cfg` por función.
        method_owners,
        cfg_conds,
        // T-RUST-19AE retorno M-722: usos de macro de otro archivo.
        macro_uses: usos_macro,
        // T-RUST-19H: solo la fila TypeScript registra esperas, Suspense
        // y directiva.
        waits: Vec::new(),
        suspense: Vec::new(),
        directive: String::new(),
        // T-RUST-19EB: campos declarados y receptores de patrón diferidos.
        decl_fields,
        pattern_receivers,
        // T-RUST-19BD: receptores diferidos y retornos declarados.
        deferred_receivers,
        fn_returns,
        type_aliases,
        const_tables: Vec::new(),
        const_uses: Vec::new(),
        predeclared_refs: Vec::new(),
        mutated_consts: Vec::new(),
        const_use_collisions: Vec::new(),
        py_imports: Vec::new(),
        file_imports: Vec::new(),
        types,
    })
}

/// Extract one Rust source text into [`FileFacts`] without a path: the
/// crate is unknown and every module is file-relative. A text the
/// grammar only partly parses still yields its intact facts, never a
/// panic.
pub fn extract_rust(src: &str) -> Option<FileFacts> {
    extract_rust_for_path("", src)
}

/// T-RUST-19DJ: a sibling arm the diff left untouched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UntouchedArm {
    /// 1-based line of the arm inside the `after` text.
    pub line: u32,
    /// The arm's pattern (`match`, guard included) or condition (`if`).
    pub arm: String,
}

/// Lines of `after` the diff rewrote, plus where it only removed lines.
struct LineDiff {
    /// 1-based line of `after` → column range (bytes) the rewrite changed
    /// on it. Columns and not just lines: two arms of `if c { a } else { b }`
    /// share one line, and only the range says which one moved.
    changed: BTreeMap<u32, std::ops::Range<usize>>,
    /// 0-based rows of `after` where `before` lost a line: the removal's
    /// insertion point, so a deletion inside an arm still marks it.
    removed_at: BTreeSet<usize>,
}

impl LineDiff {
    /// Whether the node spanning `start..=end` holds a change.
    fn touches(&self, start: Point, end: Point) -> bool {
        // A pure deletion leaves no line to mark: its insertion point is
        // the row after the deleted text, inside the arm it sat in.
        if (start.row + 1..=end.row).any(|r| self.removed_at.contains(&r)) {
            return true;
        }
        for (&line, span) in self
            .changed
            .range(((start.row + 1) as u32)..=((end.row + 1) as u32))
        {
            let row = line as usize - 1;
            let hit = if row > start.row && row < end.row {
                true
            } else if row == start.row && row == end.row {
                span.start < end.column && span.end > start.column
            } else if row == start.row {
                span.end > start.column
            } else {
                span.start < end.column
            };
            if hit {
                return true;
            }
        }
        false
    }
}

/// Line diff of `before` → `after` by LCS, with the common prefix and
/// suffix kept out of the table: a function body usually changes in a few
/// lines, not everywhere. Above 4M cells the middle is marked changed
/// wholesale rather than paid for with a huge table.
fn changed_lines(before: &str, after: &str) -> LineDiff {
    const LINE_DIFF_CELLS: usize = 4_000_000;
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();
    let mut pre = 0;
    while pre < a.len() && pre < b.len() && a[pre] == b[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < a.len() - pre && suf < b.len() - pre && a[a.len() - 1 - suf] == b[b.len() - 1 - suf] {
        suf += 1;
    }
    let (am, bm) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    let (n, m) = (am.len(), bm.len());
    let mut diff = LineDiff {
        changed: BTreeMap::new(),
        removed_at: BTreeSet::new(),
    };
    if n == 0 || n.saturating_mul(m) > LINE_DIFF_CELLS {
        diff.changed
            .extend((0..m).map(|j| ((pre + j + 1) as u32, 0..bm[j].len())));
        return diff;
    }
    if m == 0 {
        // Everything left was deleted: no new line to mark, but the
        // insertion point is what marks the arm the deletion sat in.
        diff.removed_at.insert(pre);
        return diff;
    }
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in 1..=n {
        for j in 1..=m {
            dp[i][j] = if am[i - 1] == bm[j - 1] {
                dp[i - 1][j - 1] + 1
            } else {
                dp[i - 1][j].max(dp[i][j - 1])
            };
        }
    }
    // Backtrack to a script of matches (0), deletions (1) and insertions
    // (2); read it forward so each hunk is a run between two matches.
    let mut ops: Vec<(u8, usize)> = Vec::new();
    let (mut i, mut j) = (n, m);
    while i > 0 && j > 0 {
        if am[i - 1] == bm[j - 1] {
            ops.push((0, 0));
            i -= 1;
            j -= 1;
        } else if dp[i - 1][j] >= dp[i][j - 1] {
            ops.push((1, i - 1));
            i -= 1;
        } else {
            ops.push((2, j - 1));
            j -= 1;
        }
    }
    while i > 0 {
        ops.push((1, i - 1));
        i -= 1;
    }
    while j > 0 {
        ops.push((2, j - 1));
        j -= 1;
    }
    ops.reverse();
    let mut hunk: Vec<(u8, usize)> = Vec::new();
    let mut hunk_start = 0usize;
    let mut row = 0usize;
    for (kind, x) in ops {
        if kind == 0 {
            if !hunk.is_empty() {
                diff_hunk(&mut diff, &hunk, hunk_start, pre, am, bm);
                hunk.clear();
            }
            row += 1;
        } else {
            if hunk.is_empty() {
                hunk_start = row;
            }
            if kind == 2 {
                row += 1;
            }
            hunk.push((kind, x));
        }
    }
    if !hunk.is_empty() {
        diff_hunk(&mut diff, &hunk, hunk_start, pre, am, bm);
    }
    diff
}

/// One hunk of the diff script: consecutive deletions and insertions. The
/// k-th deletion paired with the k-th insertion is a rewritten line, and
/// its changed columns are what the two lines do not share; an inserted
/// line with no pair is changed whole. Deletions past the insertions leave
/// no line to mark, so their insertion point marks the arm they sat in.
fn diff_hunk(
    diff: &mut LineDiff,
    hunk: &[(u8, usize)],
    start: usize,
    pre: usize,
    am: &[&str],
    bm: &[&str],
) {
    let dels: Vec<usize> = hunk.iter().filter(|(k, _)| *k == 1).map(|(_, x)| *x).collect();
    let ins: Vec<usize> = hunk.iter().filter(|(k, _)| *k == 2).map(|(_, x)| *x).collect();
    for (k, &j) in ins.iter().enumerate() {
        let span = match dels.get(k) {
            Some(&i) => changed_span(am[i], bm[j]),
            None => 0..bm[j].len(),
        };
        diff.changed.insert((pre + j + 1) as u32, span);
    }
    if dels.len() > ins.len() {
        diff.removed_at.insert(pre + start);
    }
}

/// Byte range of `new` a rewrite of `old` into `new` changed: between the
/// common prefix and the common suffix, counted in chars so a multibyte
/// character is never split.
fn changed_span(old: &str, new: &str) -> std::ops::Range<usize> {
    let o: Vec<char> = old.chars().collect();
    let n: Vec<char> = new.chars().collect();
    let mut p = 0;
    while p < o.len() && p < n.len() && o[p] == n[p] {
        p += 1;
    }
    let mut s = 0;
    while s < o.len() - p && s < n.len() - p && o[o.len() - 1 - s] == n[n.len() - 1 - s] {
        s += 1;
    }
    let start = n[..p].iter().map(|c| c.len_utf8()).sum();
    let end = n[..n.len() - s].iter().map(|c| c.len_utf8()).sum();
    start..end
}

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// T-RUST-19DJ: the sibling arms of a `match` or `if/else` that the diff
/// between `before` and `after` did not touch, when another arm of the
/// same construct did change. Lines are 1-based inside `after`. An arm
/// counts as touched when the diff rewrites any of its lines (or deletes
/// a line inside it); a construct with no touched arm, or with every arm
/// touched, reports nothing. Empty for a change outside every arm.
pub fn untouched_arms(before: &str, after: &str) -> Vec<UntouchedArm> {
    let Some(tree) = rust_tree(after) else {
        return Vec::new();
    };
    let diff = changed_lines(before, after);
    let mut out = Vec::new();
    for n in crate::walk_nodes(tree.root_node()) {
        match n.kind() {
            "match_expression" => {
                let Some(body) = n.child_by_field_name("body") else { continue };
                let arms: Vec<Node> = children_of(body)
                    .into_iter()
                    .filter(|c| c.kind() == "match_arm")
                    .collect();
                if arms.len() < 2 {
                    continue;
                }
                let hit: Vec<bool> = arms
                    .iter()
                    .map(|a| diff.touches(a.start_position(), a.end_position()))
                    .collect();
                if !hit.iter().any(|h| *h) || hit.iter().all(|h| *h) {
                    continue;
                }
                for (arm, touched) in arms.iter().zip(hit) {
                    if touched {
                        continue;
                    }
                    // `match_pattern` trae la guarda: `x if cond`.
                    let label = arm
                        .child_by_field_name("pattern")
                        .map(|p| norm(text(p, after)))
                        .unwrap_or_default();
                    out.push(UntouchedArm {
                        line: line_of(*arm),
                        arm: label,
                    });
                }
            }
            "if_expression" => {
                // `else if` is not a construct of its own: the chain is
                // one `if` and all its branches are siblings.
                if n.parent().is_some_and(|p| p.kind() == "else_clause") {
                    continue;
                }
                let mut branches: Vec<(String, Node)> = Vec::new();
                let mut last_else = None;
                let mut cur = n;
                while let Some(c) = cur.child_by_field_name("consequence") {
                    let label = cur
                        .child_by_field_name("condition")
                        .map(|cond| norm(text(cond, after)))
                        .unwrap_or_default();
                    branches.push((label, c));
                    let Some(alt) = cur.child_by_field_name("alternative") else { break };
                    match code_children(alt).into_iter().next() {
                        Some(inner) if inner.kind() == "if_expression" => cur = inner,
                        Some(_) => {
                            last_else = Some(alt);
                            break;
                        }
                        None => break,
                    }
                }
                let hits: Vec<bool> = branches
                    .iter()
                    .map(|(_, c)| diff.touches(c.start_position(), c.end_position()))
                    .collect();
                let else_hit = last_else.map(|a| diff.touches(a.start_position(), a.end_position()));
                let all: Vec<bool> = hits.iter().copied().chain(else_hit).collect();
                if !all.iter().any(|h| *h) || all.iter().all(|h| *h) {
                    continue;
                }
                for ((label, c), hit) in branches.iter().zip(hits) {
                    if !hit {
                        out.push(UntouchedArm {
                            line: line_of(*c),
                            arm: label.clone(),
                        });
                    }
                }
                if let (Some(a), Some(false)) = (last_else, else_hit) {
                    out.push(UntouchedArm {
                        line: line_of(a),
                        arm: "else".to_owned(),
                    });
                }
            }
            _ => {}
        }
    }
    out
}

// ------------------------------------------------------------- invocaciones

/// Un enlace `let`/`const`/`static` de un nombre a una expresión, con su
/// ámbito y su posición: vale el último antes del uso.
struct Enlace<'a> {
    scope: Option<Node<'a>>,
    name: String,
    at: usize,
    value: Node<'a>,
}

/// Ámbito de una expresión Rust: la función o closure que la contiene;
/// `None` en el módulo (ahí viven los `const`/`static`).
fn scope_de(n: Node<'_>) -> Option<Node<'_>> {
    let mut cur = n.parent();
    while let Some(x) = cur {
        if matches!(x.kind(), "function_item" | "closure_expression") {
            return Some(x);
        }
        cur = x.parent();
    }
    None
}

fn enlaces<'a>(root: Node<'a>, src: &str) -> Vec<Enlace<'a>> {
    let mut out = Vec::new();
    for n in crate::walk_nodes(root) {
        let (nombre, valor) = match n.kind() {
            "let_declaration" => {
                let (Some(p), Some(v)) = (
                    n.child_by_field_name("pattern"),
                    n.child_by_field_name("value"),
                ) else {
                    continue;
                };
                // `let mut c`: el patrón ya es el identificador; un patrón
                // compuesto (`let (a, b)`) no liga un nombre solo.
                if p.kind() != "identifier" {
                    continue;
                }
                (p, v)
            }
            "const_item" | "static_item" => {
                let (Some(p), Some(v)) = (
                    n.child_by_field_name("name"),
                    n.child_by_field_name("value"),
                ) else {
                    continue;
                };
                (p, v)
            }
            _ => continue,
        };
        out.push(Enlace {
            scope: scope_de(n),
            name: text(nombre, src).to_owned(),
            at: n.start_byte(),
            value: valor,
        });
    }
    out
}

/// El último enlace de `name` antes de `at` en el mismo ámbito (o en el
/// módulo, donde viven los `const`).
fn enlace_antes<'n, 'e>(
    enlaces: &'e [Enlace<'n>],
    name: &str,
    at: usize,
    scope: Option<Node<'n>>,
) -> Option<&'e Enlace<'n>> {
    enlaces
        .iter()
        .filter(|e| e.name == name && e.at < at && (e.scope == scope || e.scope.is_none()))
        .max_by_key(|e| (e.scope == scope, e.at))
}

/// Prefijo literal de un arreglo y si trae alguna opción (`-…`): un arreglo
/// de argumentos de comando casi siempre la trae, una tabla de subcomandos
/// no. Los comentarios no son elementos.
fn arreglo_literal(n: Node, src: &str) -> (Vec<String>, bool) {
    let mut palabras = Vec::new();
    let mut flag = false;
    let mut cortado = false;
    for c in crate::invocaciones::named_children(n) {
        if c.is_extra() {
            continue;
        }
        let Some(w) = literal_rust(c, src) else {
            cortado = true;
            continue;
        };
        if w.starts_with('-') {
            flag = true;
            cortado = true;
        } else if !cortado {
            palabras.push(w);
        }
    }
    (palabras, flag)
}

/// Las palabras de un arreglo, siguiendo `&[...]`, `vec![...]` y variables
/// ligadas a un arreglo, y si trae alguna opción.
fn palabras_arreglo<'n>(
    n: Node<'n>,
    src: &str,
    enlaces: &[Enlace<'n>],
    at: usize,
    vistos: &mut BTreeSet<usize>,
) -> Option<(Vec<String>, bool)> {
    match n.kind() {
        "array_expression" => Some(arreglo_literal(n, src)),
        "macro_invocation" => {
            // `vec![...]`: el arreglo construido por la macro.
            let m = n.child_by_field_name("macro")?;
            if text(m, src) != "vec" {
                return None;
            }
            let tt = crate::invocaciones::named_children(n)
                .into_iter()
                .find(|c| c.kind() == "token_tree")?;
            Some(arreglo_literal(tt, src))
        }
        "reference_expression" | "parenthesized_expression" => {
            let inner = n
                .child_by_field_name("value")
                .or_else(|| n.named_child(0))?;
            palabras_arreglo(inner, src, enlaces, at, vistos)
        }
        "identifier" => {
            let e = enlace_antes(enlaces, text(n, src), at, scope_de(n))?;
            if !vistos.insert(e.at) {
                return None;
            }
            palabras_arreglo(e.value, src, enlaces, e.at, vistos)
        }
        _ => None,
    }
}

/// Un `Command` evaluado: el binario, si es literal, y las palabras que su
/// cadena de métodos agrega.
#[derive(Default)]
struct Comando {
    binario: Option<String>,
    palabras: Vec<String>,
}

/// Una llamada `c.arg(…)`/`c.args(…)` sobre una variable, con su ámbito y su
/// posición: un `Command` armado por partes.
struct Mutacion<'a> {
    scope: Option<Node<'a>>,
    name: String,
    at: usize,
    call: Node<'a>,
}

/// Las mutaciones `var.arg(…)`/`var.args(…)` del archivo, en orden.
fn mutaciones<'a>(root: Node<'a>, src: &str) -> Vec<Mutacion<'a>> {
    let mut out = Vec::new();
    for n in crate::walk_nodes(root) {
        if n.kind() != "call_expression" {
            continue;
        }
        let Some(func) = n.child_by_field_name("function") else {
            continue;
        };
        if func.kind() != "field_expression" {
            continue;
        }
        let Some(val) = func.child_by_field_name("value") else {
            continue;
        };
        if val.kind() != "identifier" {
            continue;
        }
        let campo = func
            .child_by_field_name("field")
            .map(|f| text(f, src))
            .unwrap_or("");
        if !matches!(campo, "arg" | "args") {
            continue;
        }
        out.push(Mutacion {
            scope: scope_de(n),
            name: text(val, src).to_owned(),
            at: val.start_byte(),
            call: n,
        });
    }
    out
}

/// Suma a `c` lo que una mutación previa de la misma variable agregó.
fn suma_mutacion<'n>(
    c: &mut Comando,
    call: Node<'n>,
    src: &str,
    enlaces: &[Enlace<'n>],
    vistos: &mut BTreeSet<usize>,
) {
    let Some(func) = call.child_by_field_name("function") else {
        return;
    };
    let campo = func
        .child_by_field_name("field")
        .map(|f| text(f, src))
        .unwrap_or("");
    match campo {
        "arg" => {
            if let Some(w) = primer_argumento(call).and_then(|a| literal_rust(a, src)) {
                if !w.starts_with('-') {
                    c.palabras.push(w);
                }
            }
        }
        "args" => {
            if let Some(a) = primer_argumento(call) {
                if let Some((ws, _)) = palabras_arreglo(a, src, enlaces, call.start_byte(), vistos) {
                    c.palabras.extend(ws);
                }
            }
        }
        _ => {}
    }
}

fn es_command_new(func: Node, src: &str) -> bool {
    if func.kind() != "scoped_identifier" {
        return false;
    }
    let Some(name) = func.child_by_field_name("name") else {
        return false;
    };
    text(name, src) == "new"
        && func
            .child_by_field_name("path")
            .is_some_and(|p| last_segment(text(p, src)) == "Command")
}

/// Evalúa una expresión como comando: `Command::new(…)` más toda su cadena de
/// métodos. Los métodos que no son `arg`/`args` (`env`, `current_dir`,
/// `status`, …) conservan lo acumulado en vez de cortar la cadena.
fn comando<'n>(
    n: Node<'n>,
    src: &str,
    enlaces: &[Enlace<'n>],
    muts: &[Mutacion<'n>],
    vistos: &mut BTreeSet<usize>,
) -> Option<Comando> {
    match n.kind() {
        "call_expression" => {
            let func = n.child_by_field_name("function")?;
            if func.kind() == "field_expression" {
                let mut c = comando(func.child_by_field_name("value")?, src, enlaces, muts, vistos)?;
                let field = func
                    .child_by_field_name("field")
                    .map(|f| text(f, src))
                    .unwrap_or("");
                match field {
                    "arg" => {
                        let Some(w) = primer_argumento(n).and_then(|a| literal_rust(a, src))
                        else {
                            return Some(c);
                        };
                        if w.starts_with('-') {
                            return Some(c);
                        }
                        c.palabras.push(w);
                    }
                    "args" => {
                        if let Some(a) = primer_argumento(n) {
                            if let Some((ws, _)) =
                                palabras_arreglo(a, src, enlaces, n.start_byte(), vistos)
                            {
                                c.palabras.extend(ws);
                            }
                        }
                    }
                    _ => {}
                }
                Some(c)
            } else if es_command_new(func, src) {
                Some(Comando {
                    binario: primer_argumento(n).and_then(|a| literal_rust(a, src)),
                    palabras: Vec::new(),
                })
            } else {
                None
            }
        }
        "identifier" => {
            let name = text(n, src);
            let e = enlace_antes(enlaces, name, n.start_byte(), scope_de(n))?;
            if !vistos.insert(e.at) {
                return None;
            }
            let mut c = comando(e.value, src, enlaces, muts, vistos)?;
            // El `Command` se arma por partes: `c.arg("config"); c.arg("limpiar");`
            // ya sumó lo anterior cuando se evalúa cada sentencia. Solo las
            // mutaciones de este mismo enlace, antes de reasignar la variable.
            let fin = enlaces
                .iter()
                .filter(|x| x.name == e.name && x.at > e.at && x.scope == e.scope)
                .map(|x| x.at)
                .min()
                .unwrap_or(usize::MAX);
            for m in muts.iter().filter(|m| {
                m.name == name
                    && m.scope == e.scope
                    && m.at > e.at
                    && m.at < fin
                    && m.at < n.start_byte()
            }) {
                suma_mutacion(&mut c, m.call, src, enlaces, vistos);
            }
            Some(c)
        }
        "parenthesized_expression" => comando(n.named_child(0)?, src, enlaces, muts, vistos),
        _ => None,
    }
}

/// ¿`n` es el valor de un método de una cadena? Solo se procesa el extremo
/// exterior de cada cadena: evaluarla desde ahí ya la recorre entera.
fn es_eslabon(n: Node) -> bool {
    let Some(fe) = n.parent() else {
        return false;
    };
    if fe.kind() != "field_expression" || fe.child_by_field_name("value") != Some(n) {
        return false;
    }
    fe.parent()
        .is_some_and(|c| c.kind() == "call_expression" && c.child_by_field_name("function") == Some(fe))
}

/// La raíz de una cadena de métodos: `c` en `c.env(…).arg(…)`.
fn raiz_de_cadena(mut n: Node) -> Option<Node> {
    loop {
        match n.kind() {
            "identifier" => return Some(n),
            "parenthesized_expression" => n = n.named_child(0)?,
            "call_expression" => n = n.child_by_field_name("function")?,
            "field_expression" => n = n.child_by_field_name("value")?,
            _ => return None,
        }
    }
}

/// Palabras que una cadena de métodos sobre una variable agrega por encima de
/// ella, en el orden del comando: `c.env(…).arg("x")` → `["x"]`.
fn palabras_de_cadena<'n>(
    n: Node<'n>,
    src: &str,
    enlaces: &[Enlace<'n>],
    vistos: &mut BTreeSet<usize>,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = n;
    loop {
        match cur.kind() {
            "parenthesized_expression" => {
                let Some(inner) = cur.named_child(0) else {
                    break;
                };
                cur = inner;
            }
            "call_expression" => {
                let Some(func) = cur.child_by_field_name("function") else {
                    break;
                };
                if func.kind() != "field_expression" {
                    break;
                }
                let campo = func
                    .child_by_field_name("field")
                    .map(|f| text(f, src))
                    .unwrap_or("");
                match campo {
                    "arg" => {
                        if let Some(w) = primer_argumento(cur).and_then(|a| literal_rust(a, src)) {
                            if !w.starts_with('-') {
                                out.push(w);
                            }
                        }
                    }
                    "args" => {
                        if let Some(a) = primer_argumento(cur) {
                            if let Some((ws, _)) =
                                palabras_arreglo(a, src, enlaces, cur.start_byte(), vistos)
                            {
                                out.extend(ws);
                            }
                        }
                    }
                    _ => {}
                }
                let Some(value) = func.child_by_field_name("value") else {
                    break;
                };
                cur = value;
            }
            _ => break,
        }
    }
    out.reverse();
    out
}

/// Un `Command` ligado a una variable es una sola invocación: las palabras de
/// su inicializador y de todas sus sentencias, con la línea del primer
/// `arg`/`args` que agrega palabras (o la del inicializador). Devuelve también
/// los nodos que el recorrido general ya no debe contar por separado.
fn por_partes<'n>(
    root: Node<'n>,
    src: &str,
    enlaces: &[Enlace<'n>],
    muts: &[Mutacion<'n>],
    tree: &tree_sitter::Tree,
) -> (Vec<crate::invocaciones::Lanzamiento>, BTreeSet<usize>) {
    use crate::invocaciones::Lanzamiento;
    let mut out = Vec::new();
    let mut saltar = BTreeSet::new();
    let llamadas: Vec<Node> = crate::walk_nodes(root)
        .into_iter()
        .filter(|n| n.kind() == "call_expression" && !es_eslabon(*n))
        .collect();
    for e in enlaces {
        let fin = enlaces
            .iter()
            .filter(|x| x.name == e.name && x.at > e.at && x.scope == e.scope)
            .map(|x| x.at)
            .min()
            .unwrap_or(usize::MAX);
        let propias: Vec<&Mutacion> = muts
            .iter()
            .filter(|m| m.name == e.name && m.scope == e.scope && m.at > e.at && m.at < fin)
            .collect();
        if propias.is_empty() {
            continue;
        }
        let Some(mut c) = comando(e.value, src, enlaces, &[], &mut BTreeSet::new()) else {
            continue;
        };
        // Sentencias sueltas y cadenas sobre la variable suman por posición
        // en el archivo (T-RUST-19EA): `c.env(…).arg("config")` antes de
        // `c.arg("limpiar")` da `config limpiar`, no al revés. Cada evento es
        // (posición, orden de hallazgo, palabras, línea, es_cadena).
        let mut eventos: Vec<(usize, usize, Vec<String>, u32, bool)> = Vec::new();
        for m in &propias {
            let mut tmp = Comando {
                binario: None,
                palabras: Vec::new(),
            };
            suma_mutacion(&mut tmp, m.call, src, enlaces, &mut BTreeSet::new());
            eventos.push((m.at, eventos.len(), tmp.palabras, line_of(m.call), false));
        }
        for n in &llamadas {
            let Some(raiz) = raiz_de_cadena(*n) else {
                continue;
            };
            if raiz.kind() != "identifier"
                || text(raiz, src) != e.name
                || scope_de(*n) != e.scope
                || enlace_antes(enlaces, &e.name, raiz.start_byte(), e.scope).map(|x| x.at)
                    != Some(e.at)
            {
                continue;
            }
            saltar.insert(n.start_byte());
            let directa = n
                .child_by_field_name("function")
                .and_then(|f| f.child_by_field_name("value"))
                .is_some_and(|v| v.kind() == "identifier");
            if directa {
                continue;
            }
            eventos.push((
                n.start_byte(),
                eventos.len(),
                palabras_de_cadena(*n, src, enlaces, &mut BTreeSet::new()),
                line_of(*n),
                true,
            ));
        }
        eventos.sort_by_key(|(at, orden, ..)| (*at, *orden));
        let mut linea = None;
        for (_, _, palabras, linea_evento, es_cadena) in eventos {
            for w in palabras {
                // Una cadena no repite una palabra ya sumada; una sentencia
                // suelta suma siempre, como hasta ahora.
                if es_cadena && c.palabras.contains(&w) {
                    continue;
                }
                if linea.is_none() {
                    linea = Some(linea_evento);
                }
                c.palabras.push(w);
            }
        }
        if c.palabras.is_empty() {
            continue;
        }
        saltar.insert(e.value.start_byte());
        out.push(Lanzamiento {
            line: linea.unwrap_or_else(|| line_of(e.value)),
            binario: c.binario,
            palabras: c.palabras,
            test: en_test_rust(e.value, src, tree),
        });
    }
    (out, saltar)
}

/// ¿El identificador llega como argumento de una llamada, sin pasar por otra
/// cosa? `aux(&exe, &args)` sí; `args[0]`, `tabla[args]` o `x == args` no.
fn es_argumento(mut n: Node) -> bool {
    while let Some(p) = n.parent() {
        match p.kind() {
            "arguments" => return true,
            "reference_expression" | "parenthesized_expression" => n = p,
            _ => return false,
        }
    }
    false
}

/// Palabras que sobreviven como argumento de una llamada, no como tabla ni
/// comparación: `let args = ["motor", "run", …]; aux(&exe, &args);` es un
/// lanzamiento movido a un auxiliar, no una pérdida. Solo da holgura a HEAD:
/// el llamador las usa para descartar avisos, nunca para crearlos.
fn indirectas<'n>(
    root: Node<'n>,
    src: &str,
    enlaces: &[Enlace<'n>],
    tree: &tree_sitter::Tree,
) -> Vec<crate::invocaciones::Lanzamiento> {
    let mut out = Vec::new();
    let all = crate::walk_nodes(root);
    // Posiciones donde cada nombre llega como argumento de una llamada, en
    // orden: cada enlace pregunta por la primera después de él.
    let mut usos: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for &n in &all {
        if n.kind() == "identifier" && es_argumento(n) {
            usos.entry(text(n, src).to_owned())
                .or_default()
                .push(n.start_byte());
        }
    }
    for e in enlaces {
        let mut vistos = BTreeSet::new();
        let Some((palabras, flag)) = palabras_arreglo(e.value, src, enlaces, e.at, &mut vistos)
        else {
            continue;
        };
        // Sin una opción no parece un arreglo de argumentos: una tabla de
        // subcomandos o de configuración no da holgura.
        if palabras.is_empty() || !flag {
            continue;
        }
        let fin = enlaces
            .iter()
            .filter(|x| x.name == e.name && x.at > e.at && x.scope == e.scope)
            .map(|x| x.at)
            .min()
            .unwrap_or(usize::MAX);
        let usado = usos.get(&e.name).is_some_and(|v| {
            let i = v.partition_point(|p| *p <= e.at);
            v.get(i).is_some_and(|p| *p < fin)
        });
        if usado {
            out.push(crate::invocaciones::Lanzamiento {
                line: line_of(e.value),
                binario: None,
                palabras,
                test: en_test_rust(e.value, src, tree),
            });
        }
    }
    out
}

/// T-RUST-19CV: invocaciones `Command::new(…)` con su cadena de métodos
/// (`.arg(…)`/`.args(…)`, también a través de una variable) y literales de
/// cadena del archivo, leídos del AST.
pub fn invocaciones(src: &str) -> crate::invocaciones::Lanzamientos {
    use crate::invocaciones::{Lanzamiento, Lanzamientos, Literal};
    let mut out = Lanzamientos::default();
    let mut parser = tree_sitter::Parser::new();
    if parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .is_err()
    {
        return out;
    }
    let Some(tree) = parser.parse(src, None) else {
        return out;
    };
    let root = tree.root_node();
    let all = crate::walk_nodes(root);
    let enlaces = enlaces(root, src);
    let muts = mutaciones(root, src);
    let (partes, saltar) = por_partes(root, src, &enlaces, &muts, &tree);
    // Tramos de las invocaciones: un literal dentro de una no es un literal
    // aparte (`--diff` pregunta por literales que no sean otra invocación).
    let mut tramos: Vec<(usize, usize)> = Vec::new();
    for &n in &all {
        if n.kind() != "call_expression" || es_eslabon(n) {
            continue;
        }
        if saltar.contains(&n.start_byte()) {
            tramos.push((n.start_position().row, n.end_position().row));
            continue;
        }
        let mut vistos = BTreeSet::new();
        let Some(c) = comando(n, src, &enlaces, &muts, &mut vistos) else {
            continue;
        };
        if c.palabras.is_empty() {
            continue;
        }
        tramos.push((n.start_position().row, n.end_position().row));
        out.invocaciones.push(Lanzamiento {
            line: line_of(n),
            binario: c.binario,
            palabras: c.palabras,
            test: en_test_rust(n, src, &tree),
        });
    }
    out.invocaciones.extend(partes);
    out.indirectas = indirectas(root, src, &enlaces, &tree);
    for &n in &all {
        if n.kind() != "string_literal" && n.kind() != "raw_string_literal" {
            continue;
        }
        if en_atributo_o_macro(n) {
            continue;
        }
        if tramos
            .iter()
            .any(|(a, b)| n.start_position().row >= *a && n.end_position().row <= *b)
        {
            continue;
        }
        let Some(value) = string_value(text(n, src)) else {
            continue;
        };
        out.literales.push(Literal {
            line: line_of(n),
            value,
            test: en_test_rust(n, src, &tree),
        });
    }
    out.invocaciones
        .sort_by(|a, b| (a.line, &a.palabras).cmp(&(b.line, &b.palabras)));
    out.indirectas
        .sort_by(|a, b| (a.line, &a.palabras).cmp(&(b.line, &b.palabras)));
    out.literales
        .sort_by(|a, b| (a.line, &a.value).cmp(&(b.line, &b.value)));
    out
}

/// El primer argumento de una llamada.
fn primer_argumento(call: Node) -> Option<Node> {
    call.child_by_field_name("arguments")?.named_child(0)
}

/// Valor del literal de cadena en `n`, o `None` si no lo es.
fn literal_rust(n: Node, src: &str) -> Option<String> {
    match n.kind() {
        "string_literal" | "raw_string_literal" => string_value(text(n, src)),
        _ => None,
    }
}

/// ¿El literal vive en un atributo (`#[doc = "..."]`) o en el token tree de
/// una macro? No es código propio: no cuenta como literal.
fn en_atributo_o_macro(mut n: Node) -> bool {
    while let Some(p) = n.parent() {
        if p.kind() == "attribute_item" {
            return true;
        }
        if p.kind() == "token_tree" && p.parent().is_some_and(|g| g.kind() == "macro_invocation") {
            return true;
        }
        n = p;
    }
    false
}

/// Test scope de una invocación: el archivo/módulo (`in_test_scope`), o
/// `#[test]`/`#[cfg(test)]` en cualquier ítem que la contenga.
fn en_test_rust(n: Node, src: &str, tree: &tree_sitter::Tree) -> bool {
    if in_test_scope(n, src, tree) {
        return true;
    }
    let mut cur = n;
    while let Some(p) = cur.parent() {
        if matches!(p.kind(), "function_item" | "mod_item" | "impl_item")
            && (has_cfg_test(p, src) || preceding_attributes(p, src).iter().any(|a| a == "test"))
        {
            return true;
        }
        cur = p;
    }
    false
}

#[cfg(test)]
mod invocaciones_tests {
    use super::invocaciones;

    #[test]
    fn command_new_con_cadena_de_args() {
        let l = invocaciones(
            "fn f() {\n    Command::new(\"relay\").arg(\"config\").arg(\"env-cache\").args([\"--json\", &d]);\n}\n",
        );
        assert_eq!(l.invocaciones.len(), 1, "{l:?}");
        let i = &l.invocaciones[0];
        assert_eq!(i.binario.as_deref(), Some("relay"));
        assert_eq!(i.palabras, ["config", "env-cache"]);
        assert_eq!(i.line, 2);
        assert!(!i.test);
        assert!(!l.literales.iter().any(|x| x.value == "env-cache"), "{l:?}");
    }

    #[test]
    fn binario_en_variable() {
        let l = invocaciones("fn f(bin: &str) {\n    Command::new(bin).arg(\"limpiar\");\n}\n");
        assert_eq!(l.invocaciones.len(), 1, "{l:?}");
        assert_eq!(l.invocaciones[0].binario, None);
        assert_eq!(l.invocaciones[0].palabras, ["limpiar"]);
    }

    #[test]
    fn sin_palabras_no_hay_invocacion() {
        let l = invocaciones("fn f() {\n    Command::new(\"relay\");\n    Command::new(\"relay\").arg(\"--json\");\n}\n");
        assert!(l.invocaciones.is_empty(), "{l:?}");
    }

    #[test]
    fn otro_command_no_cuenta_si_no_es_command_new() {
        let l = invocaciones("fn f() {\n    Command::from(\"relay\").arg(\"config\");\n}\n");
        assert!(l.invocaciones.is_empty(), "{l:?}");
    }

    #[test]
    fn literales_fuera_de_invocaciones_y_de_atributos() {
        let l = invocaciones(
            "#[doc = \"env-cache\"]\nfn f() {\n    let x = \"env-cache\";\n    println!(\"env-cache\");\n    Command::new(\"relay\").arg(\"env-cache\");\n}\n",
        );
        let vals: Vec<&str> = l.literales.iter().map(|x| x.value.as_str()).collect();
        assert_eq!(vals, ["env-cache"], "{l:?}");
    }

    #[test]
    fn test_por_cfg_test_o_test() {
        let under_cfg = invocaciones("#[cfg(test)]\nmod t {\n    fn f() { Command::new(\"relay\").arg(\"x\"); }\n}\n");
        assert!(under_cfg.invocaciones[0].test, "{under_cfg:?}");
        let under_test = invocaciones("#[test]\nfn t() { Command::new(\"relay\").arg(\"x\"); }\n");
        assert!(under_test.invocaciones[0].test, "{under_test:?}");
    }

    #[test]
    fn metodos_que_no_son_arg_no_cortan_la_cadena() {
        for src in [
            "fn f() { Command::new(b).env(\"A\", \"1\").args([\"config\", \"limpiar\"]).status(); }\n",
            "fn f() { Command::new(b).current_dir(\"/\").args([\"config\", \"limpiar\"]).status(); }\n",
        ] {
            let l = invocaciones(src);
            assert_eq!(l.invocaciones.len(), 1, "{src}: {l:?}");
            assert_eq!(l.invocaciones[0].palabras, ["config", "limpiar"], "{src}: {l:?}");
        }
    }

    #[test]
    fn args_con_referencia_y_comentarios() {
        let l = invocaciones(
            "fn f() { Command::new(b).args(&[\"config\", // c\n \"limpiar\"]); }\n",
        );
        assert_eq!(l.invocaciones.len(), 1, "{l:?}");
        assert_eq!(l.invocaciones[0].palabras, ["config", "limpiar"], "{l:?}");
    }

    #[test]
    fn command_en_variable_sigue_sumando_palabras() {
        let l = invocaciones(
            "fn f() {\n    let mut c = Command::new(b);\n    c.args([\"config\", \"limpiar\"]);\n}\n",
        );
        assert!(
            l.invocaciones
                .iter()
                .any(|i| i.palabras == ["config", "limpiar"]),
            "{l:?}"
        );
    }

    #[test]
    fn el_arreglo_pasado_a_un_auxiliar_deja_holgura() {
        // El caso real: los argumentos se mueven a un arreglo y se pasan a
        // una función auxiliar que hace el `Command::new(...).args(...)`.
        let l = invocaciones(
            "fn f() {\n    let args = [\"motor\", \"run\", \"--casa\", casa];\n    reemplazar(&exe, &args);\n}\n",
        );
        assert!(
            l.indirectas.iter().any(|i| i.palabras == ["motor", "run"]),
            "{l:?}"
        );
    }

    #[test]
    fn una_tabla_o_un_match_no_deja_holgura() {
        // El CLI que recibe el subcomando también nombra las palabras: eso no
        // es un lanzamiento y no debe callar el aviso.
        for src in [
            "fn f(x: &[&str]) { match x { [\"config\", \"limpiar\"] => {}, _ => {} }; }\n",
            "fn f() { let tabla = [\"config\", \"limpiar\"]; if tabla == args { return; } }\n",
            "fn f() { let tabla = [\"config\", \"limpiar\"]; registra(&tabla); }\n",
            "const SUBS: &[&str] = &[\"config\", \"limpiar\"];\n",
        ] {
            let l = invocaciones(src);
            assert!(l.indirectas.is_empty(), "{src}: {l:?}");
        }
    }

    #[test]
    fn el_command_armado_por_partes_suma_todas_las_palabras() {
        let l = invocaciones(
            "fn f(b: &str) {\n    let mut c = Command::new(b);\n    c.arg(\"config\");\n    c.arg(\"limpiar\");\n    c.status();\n}\n",
        );
        assert_eq!(l.invocaciones.len(), 1, "{l:?}");
        assert_eq!(l.invocaciones[0].palabras, ["config", "limpiar"], "{l:?}");
    }

    #[test]
    fn el_command_por_partes_con_if_y_dos_enlaces() {
        let l = invocaciones(
            "fn f(b: &str, x: bool) {\n    let mut c = Command::new(b);\n    c.arg(\"config\");\n    if x {\n        c.arg(\"limpiar\");\n    }\n    c.status();\n    let mut c = Command::new(b);\n    c.arg(\"otro\");\n}\n",
        );
        let mut palabras: Vec<Vec<String>> =
            l.invocaciones.iter().map(|i| i.palabras.clone()).collect();
        palabras.sort();
        assert_eq!(palabras, [vec!["config", "limpiar"], vec!["otro"]], "{l:?}");
    }

    #[test]
    fn el_command_por_partes_suma_por_posicion_en_el_archivo() {
        // T-RUST-19EA: una cadena sobre la variable suma donde aparece, no
        // después de todas las sentencias sueltas.
        let l = invocaciones(
            "fn f(b: &str) {\n    let mut c = Command::new(b);\n    c.env(\"A\", \"1\").arg(\"config\");\n    c.arg(\"limpiar\");\n}\n",
        );
        assert_eq!(l.invocaciones.len(), 1, "{l:?}");
        assert_eq!(l.invocaciones[0].palabras, ["config", "limpiar"], "{l:?}");

        // Quitar de verdad `limpiar` deja solo `config`.
        let l = invocaciones(
            "fn f(b: &str) {\n    let mut c = Command::new(b);\n    c.env(\"A\", \"1\").arg(\"config\");\n    c.arg(\"otro\");\n}\n",
        );
        assert_eq!(l.invocaciones.len(), 1, "{l:?}");
        assert_eq!(l.invocaciones[0].palabras, ["config", "otro"], "{l:?}");
    }

    #[test]
    fn args_con_vec_es_un_arreglo() {
        let l = invocaciones(
            "fn f(b: &str) {\n    Command::new(b).args(vec![\"config\", \"limpiar\"]);\n}\n",
        );
        assert_eq!(l.invocaciones.len(), 1, "{l:?}");
        assert_eq!(l.invocaciones[0].palabras, ["config", "limpiar"], "{l:?}");
    }
}
