//! Python structural fingerprints: `skeleton` + `blocks` with the same
//! semantics as `extraction/core.py` (`_Anonymizer`, `_fingerprint`,
//! `_nested_bodies`).
//!
//! The oracle's skeleton of a symbol is
//! `ast.dump(_Anonymizer().visit(copy), annotate_fields=False)` over the
//! function body (docstring-like `Expr(Constant)` statements filtered).
//! The tree this module dumps is the CPython-shaped [`PyNode`] tree, whose
//! children are already `ast.iter_child_nodes` in order; every scalar the
//! anonymizer keeps (def/class names, import aliases, match names, …) is
//! carried on the [`Kind`], so the dump only has to lay fields out the way
//! `ast.dump(annotate_fields=False, show_empty=False)` does:
//!
//! - a skipped `None` (or a missing attribute) turns every *later* field
//!   keyword-style (`Slice(upper=…)`), never an earlier one;
//! - an empty list is buffered and shown only when a later non-empty field
//!   arrives while still positional (`MatchClass(C, [], […], …)`), else
//!   dropped (`arguments()`, a trailing `decorator_list`);
//! - anything else renders positionally while still positional.
//!
//! Blocks mirror `_COMPUESTOS`/`_nested_bodies` exactly: the same control
//! constructs, the same labels, the same LIFO walk (bodies pushed in field
//! order, handlers last so they pop first), pruning at nested
//! `def`/`class`, and never descending into non-compound nodes (a `match`
//! hides the `if` inside its cases, like the oracle).

use crate::py_ast::{Ctx, Kind, PyNode};

/// A dump field: the runner below applies the `None`-skip and `[]`-buffer
/// rules of `ast.dump(annotate_fields=False, show_empty=False)`.
enum Value<'a> {
    /// Always rendered, positionally or keyword-style.
    Node(&'a PyNode),
    /// Skipped (later fields go keyword-style) when `None`.
    OptNode(Option<&'a PyNode>),
    /// Buffered when empty, rendered `[a, b]` otherwise.
    Nodes(&'a [PyNode]),
    /// A string scalar: rendered `repr`-quoted.
    Str(String),
    /// An optional string scalar: skipped (keyword-style after) when `None`.
    OptStr(Option<String>),
    /// A list of string scalars, rendered `[repr, …]`.
    StrList(Vec<String>),
    /// A raw scalar: an int (`0`, `1`, `-1`, `115`) or `None`/`True`/`False`.
    Raw(String),
    /// An operator leaf: `Add()`, `Load()`, …
    Leaf(&'static str),
    /// A list of operator leaves: `[Lt(), Eq()]`.
    LeafList(Vec<&'static str>),
    /// Always skipped (a `None` with a `None` default, e.g. type comments):
    /// later fields go keyword-style.
    Skip,
}

/// Python `repr` of a short identifier-ish string: single quotes unless the
/// value holds one, with the C escapes the corpus needs.
fn py_repr(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || (c as u32) == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    if out.contains('\'') && !out.contains('"') {
        format!("\"{out}\"")
    } else if out.contains('\'') {
        format!("'{}'", out.replace('\'', "\\'"))
    } else {
        format!("'{out}'")
    }
}

fn render_value(v: Value) -> String {
    match v {
        Value::Node(n) => dump_node(n),
        Value::OptNode(Some(n)) => dump_node(n),
        Value::OptNode(None) => unreachable!("skipped before render"),
        Value::Nodes(ns) => format!(
            "[{}]",
            ns.iter().map(dump_node).collect::<Vec<_>>().join(", ")
        ),
        Value::Str(s) => py_repr(&s),
        Value::OptStr(Some(s)) => py_repr(&s),
        Value::OptStr(None) => unreachable!("skipped before render"),
        Value::StrList(ss) => format!(
            "[{}]",
            ss.iter().map(|s| py_repr(s)).collect::<Vec<_>>().join(", ")
        ),
        Value::Raw(s) => s,
        Value::Leaf(op) => format!("{op}()"),
        Value::LeafList(ops) => format!(
            "[{}]",
            ops.iter()
                .map(|o| format!("{o}()"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Skip => unreachable!("skipped before render"),
    }
}

fn is_empty_list(v: &Value) -> bool {
    match v {
        Value::Nodes(ns) => ns.is_empty(),
        Value::StrList(ss) => ss.is_empty(),
        Value::LeafList(ops) => ops.is_empty(),
        _ => false,
    }
}

fn is_skipped(v: &Value) -> bool {
    matches!(
        v,
        Value::OptNode(None) | Value::OptStr(None) | Value::Skip
    )
}

fn render_fields(fields: Vec<(&'static str, Value)>) -> String {
    let mut args: Vec<String> = vec![];
    let mut buffered: Vec<String> = vec![];
    let mut keywords = false;
    for (name, v) in fields {
        if is_skipped(&v) {
            keywords = true;
            continue;
        }
        if is_empty_list(&v) {
            buffered.push("[]".to_owned());
            continue;
        }
        if !keywords {
            args.extend(buffered.drain(..));
        }
        let s = render_value(v);
        if keywords {
            args.push(format!("{name}={s}"));
        } else {
            args.push(s);
        }
    }
    args.join(", ")
}

fn ctx_leaf(ctx: &Ctx) -> Value<'static> {
    Value::Leaf(match ctx {
        Ctx::Load => "Load",
        Ctx::Store => "Store",
        Ctx::Del => "Del",
    })
}

/// `alias(name)` / `alias(name, asname)`, pre-rendered: imports dump from
/// the payload, not from children.
fn render_alias(name: &str, asname: &Option<String>) -> String {
    match asname {
        Some(a) => format!("alias({}, {})", py_repr(name), py_repr(a)),
        None => format!("alias({})", py_repr(name)),
    }
}

fn dump_import(aliases: &[(String, Option<String>)]) -> String {
    format!(
        "Import([{}])",
        aliases
            .iter()
            .map(|(n, a)| render_alias(n, a))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn dump_import_from(module: &Option<String>, aliases: &[(String, Option<String>)], level: u32) -> String {
    // Fields: module (skipped when None → keyword-style after), names, level.
    let mut args: Vec<String> = vec![];
    let mut keywords = module.is_none();
    if let Some(m) = module {
        args.push(py_repr(m));
    } else {
        keywords = true;
    }
    let names = format!(
        "[{}]",
        aliases
            .iter()
            .map(|(n, a)| render_alias(n, a))
            .collect::<Vec<_>>()
            .join(", ")
    );
    if keywords {
        args.push(format!("names={names}"));
        args.push(format!("level={level}"));
    } else {
        args.push(names);
        args.push(format!("{level}"));
    }
    format!("ImportFrom({})", args.join(", "))
}

/// `ast.dump` of one node with `annotate_fields=False`.
pub fn dump_node(n: &PyNode) -> String {
    let (cls, fields): (&str, Vec<(&'static str, Value)>) = match &n.kind {
        Kind::Module => (
            "Module",
            vec![
                ("body", Value::Nodes(&n.children)),
                ("type_ignores", Value::Nodes(&[])),
            ],
        ),
        Kind::Function {
            name,
            body,
            decorators,
            is_async,
            has_returns,
        } => {
            let cls = if *is_async {
                "AsyncFunctionDef"
            } else {
                "FunctionDef"
            };
            let dec_end = decorators.end;
            let (returns, tps) = if *has_returns {
                (Some(&n.children[dec_end]), &n.children[dec_end + 1..])
            } else {
                (None, &n.children[dec_end..])
            };
            (
                cls,
                vec![
                    ("name", Value::Str(name.clone())),
                    ("args", Value::Node(&n.children[0])),
                    ("body", Value::Nodes(&n.children[body.clone()])),
                    (
                        "decorator_list",
                        Value::Nodes(&n.children[decorators.clone()]),
                    ),
                    ("returns", Value::OptNode(returns)),
                    ("type_comment", Value::Skip),
                    ("type_params", Value::Nodes(tps)),
                ],
            )
        }
        Kind::Class {
            name,
            decorators,
            keywords,
            body,
        } => {
            let tps = &n.children[decorators.end..];
            (
                "ClassDef",
                vec![
                    ("name", Value::Str(name.clone())),
                    ("bases", Value::Nodes(&n.children[..keywords.start])),
                    ("keywords", Value::Nodes(&n.children[keywords.clone()])),
                    ("body", Value::Nodes(&n.children[body.clone()])),
                    (
                        "decorator_list",
                        Value::Nodes(&n.children[decorators.clone()]),
                    ),
                    ("type_params", Value::Nodes(tps)),
                ],
            )
        }
        Kind::Arguments {
            posonly,
            args,
            vararg,
            kwonly,
            kw_defaults,
            kwarg,
            defaults,
            ..
        } => (
            "arguments",
            vec![
                ("posonlyargs", Value::Nodes(&n.children[posonly.clone()])),
                ("args", Value::Nodes(&n.children[args.clone()])),
                ("vararg", Value::OptNode(vararg.map(|i| &n.children[i]))),
                ("kwonlyargs", Value::Nodes(&n.children[kwonly.clone()])),
                (
                    "kw_defaults",
                    Value::Nodes(&n.children[kw_defaults.clone()]),
                ),
                ("kwarg", Value::OptNode(kwarg.map(|i| &n.children[i]))),
                ("defaults", Value::Nodes(&n.children[defaults.clone()])),
            ],
        ),
        Kind::Arg { .. } => (
            "arg",
            vec![
                // `_Anonymizer` erases the argument name and drops the
                // annotation entirely.
                ("arg", Value::Str("_".to_owned())),
                ("annotation", Value::OptNode(None)),
                ("type_comment", Value::Skip),
            ],
        ),
        Kind::Name { ctx, .. } => (
            "Name",
            vec![
                // `_Anonymizer` erases the identifier, keeps the context.
                ("id", Value::Str("_".to_owned())),
                ("ctx", ctx_leaf(ctx)),
            ],
        ),
        Kind::Attribute { ctx, .. } => (
            "Attribute",
            vec![
                ("value", Value::Node(&n.children[0])),
                // `_Anonymizer` erases the attribute, keeps value and ctx.
                ("attr", Value::Str("_".to_owned())),
                ("ctx", ctx_leaf(ctx)),
            ],
        ),
        Kind::Constant { .. } => ("Constant", vec![("value", Value::Str("_".to_owned()))]),
        Kind::NoneLit => return "None".to_owned(),
        Kind::Import { aliases } => return dump_import(aliases),
        Kind::ImportFrom {
            aliases,
            module,
            level,
        } => return dump_import_from(module, aliases, *level),
        Kind::Alias => return "alias()".to_owned(),
        Kind::If { body, orelse } => (
            "If",
            vec![
                ("test", Value::Node(&n.children[0])),
                ("body", Value::Nodes(&n.children[body.clone()])),
                ("orelse", Value::Nodes(&n.children[orelse.clone()])),
            ],
        ),
        Kind::For { body, orelse, is_async } => (
            if *is_async { "AsyncFor" } else { "For" },
            vec![
                ("target", Value::Node(&n.children[0])),
                ("iter", Value::Node(&n.children[1])),
                ("body", Value::Nodes(&n.children[body.clone()])),
                ("orelse", Value::Nodes(&n.children[orelse.clone()])),
            ],
        ),
        Kind::While { body, orelse } => (
            "While",
            vec![
                ("test", Value::Node(&n.children[0])),
                ("body", Value::Nodes(&n.children[body.clone()])),
                ("orelse", Value::Nodes(&n.children[orelse.clone()])),
            ],
        ),
        Kind::With { body, is_async } => (
            if *is_async { "AsyncWith" } else { "With" },
            vec![
                ("items", Value::Nodes(&n.children[..body.start])),
                ("body", Value::Nodes(&n.children[body.clone()])),
            ],
        ),
        Kind::Try { body, handlers, orelse } | Kind::TryStar { body, handlers, orelse } => {
            let cls = if matches!(n.kind, Kind::TryStar { .. }) {
                "TryStar"
            } else {
                "Try"
            };
            (
                cls,
                vec![
                    ("body", Value::Nodes(&n.children[body.clone()])),
                    ("handlers", Value::Nodes(&n.children[handlers.clone()])),
                    ("orelse", Value::Nodes(&n.children[orelse.clone()])),
                    ("finalbody", Value::Nodes(&n.children[orelse.end..])),
                ],
            )
        }
        Kind::Match { cases } => (
            "Match",
            vec![
                ("subject", Value::Node(&n.children[0])),
                ("cases", Value::Nodes(&n.children[cases.clone()])),
            ],
        ),
        Kind::MatchCase { body } => {
            let (pattern, guard) = if body.start > 1 {
                (Some(&n.children[0]), Some(&n.children[1]))
            } else {
                (Some(&n.children[0]), None)
            };
            (
                "match_case",
                vec![
                    ("pattern", Value::OptNode(pattern)),
                    ("guard", Value::OptNode(guard)),
                    ("body", Value::Nodes(&n.children[body.clone()])),
                ],
            )
        }
        Kind::MatchAs { name } => (
            "MatchAs",
            vec![
                (
                    "pattern",
                    Value::OptNode(n.children.first()),
                ),
                ("name", Value::OptStr(name.clone())),
            ],
        ),
        Kind::MatchStar { name } => {
            ("MatchStar", vec![("name", Value::Str(name.clone()))])
        }
        Kind::MatchSingleton { value } => ("MatchSingleton", vec![("value", Value::Raw(value.to_string()))]),
        Kind::MatchMapping { keys, rest } => (
            "MatchMapping",
            vec![
                ("keys", Value::Nodes(&n.children[..*keys])),
                ("patterns", Value::Nodes(&n.children[*keys..])),
                ("rest", Value::OptStr(rest.clone())),
            ],
        ),
        Kind::MatchClass { npos, kwd_attrs } => (
            "MatchClass",
            vec![
                ("cls", Value::Node(&n.children[0])),
                ("patterns", Value::Nodes(&n.children[1..1 + npos])),
                ("kwd_attrs", Value::StrList(kwd_attrs.clone())),
                ("kwd_patterns", Value::Nodes(&n.children[1 + npos..])),
            ],
        ),
        Kind::ExceptHandler { name, body } => {
            let ty = if body.start > 0 {
                Some(&n.children[0])
            } else {
                None
            };
            (
                "ExceptHandler",
                vec![
                    ("type", Value::OptNode(ty)),
                    ("name", Value::OptStr(name.clone())),
                    ("body", Value::Nodes(&n.children[body.clone()])),
                ],
            )
        }
        Kind::Lambda => (
            "Lambda",
            vec![
                ("args", Value::Node(&n.children[0])),
                ("body", Value::Node(&n.children[1])),
            ],
        ),
        Kind::ListComp => (
            "ListComp",
            vec![
                ("elt", Value::Node(&n.children[0])),
                ("generators", Value::Nodes(&n.children[1..])),
            ],
        ),
        Kind::SetComp => (
            "SetComp",
            vec![
                ("elt", Value::Node(&n.children[0])),
                ("generators", Value::Nodes(&n.children[1..])),
            ],
        ),
        Kind::DictComp => (
            "DictComp",
            vec![
                ("key", Value::Node(&n.children[0])),
                ("value", Value::Node(&n.children[1])),
                ("generators", Value::Nodes(&n.children[2..])),
            ],
        ),
        Kind::GeneratorExp => (
            "GeneratorExp",
            vec![
                ("elt", Value::Node(&n.children[0])),
                ("generators", Value::Nodes(&n.children[1..])),
            ],
        ),
        Kind::Comprehension { is_async } => (
            "comprehension",
            vec![
                ("target", Value::Node(&n.children[0])),
                ("iter", Value::Node(&n.children[1])),
                ("ifs", Value::Nodes(&n.children[2..])),
                (
                    "is_async",
                    Value::Raw(if *is_async { "1".to_owned() } else { "0".to_owned() }),
                ),
            ],
        ),
        Kind::Global { names } => ("Global", vec![("names", Value::StrList(names.clone()))]),
        Kind::Nonlocal { names } => (
            "Nonlocal",
            vec![("names", Value::StrList(names.clone()))],
        ),
        Kind::Call => {
            let mut kw_start = n.children.len();
            for (i, c) in n.children.iter().enumerate() {
                if matches!(c.kind, Kind::Keyword { .. }) {
                    kw_start = i;
                    break;
                }
            }
            (
                "Call",
                vec![
                    ("func", Value::Node(&n.children[0])),
                    ("args", Value::Nodes(&n.children[1..kw_start])),
                    ("keywords", Value::Nodes(&n.children[kw_start..])),
                ],
            )
        }
        Kind::Keyword { starstar } => (
            "keyword",
            vec![
                (
                    "arg",
                    if *starstar {
                        Value::OptStr(None)
                    } else {
                        Value::Str("_".to_owned())
                    },
                ),
                ("value", Value::Node(&n.children[0])),
            ],
        ),
        Kind::Dict { keys } => (
            "Dict",
            vec![
                ("keys", Value::Nodes(&n.children[..*keys])),
                ("values", Value::Nodes(&n.children[*keys..])),
            ],
        ),
        Kind::Starred { ctx } => (
            "Starred",
            vec![
                ("value", Value::Node(&n.children[0])),
                ("ctx", ctx_leaf(ctx)),
            ],
        ),
        Kind::Tuple { ctx } => (
            "Tuple",
            vec![
                ("elts", Value::Nodes(&n.children)),
                ("ctx", ctx_leaf(ctx)),
            ],
        ),
        Kind::List { ctx } => (
            "List",
            vec![
                ("elts", Value::Nodes(&n.children)),
                ("ctx", ctx_leaf(ctx)),
            ],
        ),
        Kind::Subscript { ctx } => (
            "Subscript",
            vec![
                ("value", Value::Node(&n.children[0])),
                ("slice", Value::Node(&n.children[1])),
                ("ctx", ctx_leaf(ctx)),
            ],
        ),
        Kind::BinOp { op } => (
            "BinOp",
            vec![
                ("left", Value::Node(&n.children[0])),
                ("op", Value::Leaf(op)),
                ("right", Value::Node(&n.children[1])),
            ],
        ),
        Kind::UnaryOp { op } => (
            "UnaryOp",
            vec![
                ("op", Value::Leaf(op)),
                ("operand", Value::Node(&n.children[0])),
            ],
        ),
        Kind::BoolOp { op } => (
            "BoolOp",
            vec![
                ("op", Value::Leaf(op)),
                ("values", Value::Nodes(&n.children)),
            ],
        ),
        Kind::AugAssign { op } => (
            "AugAssign",
            vec![
                ("target", Value::Node(&n.children[0])),
                ("op", Value::Leaf(op)),
                ("value", Value::Node(&n.children[1])),
            ],
        ),
        Kind::Compare { ops } => (
            "Compare",
            vec![
                ("left", Value::Node(&n.children[0])),
                ("ops", Value::LeafList(ops.clone())),
                ("comparators", Value::Nodes(&n.children[1..])),
            ],
        ),
        Kind::FormattedValue { conversion } => (
            "FormattedValue",
            vec![
                ("value", Value::Node(&n.children[0])),
                ("conversion", Value::Raw(conversion.to_string())),
                (
                    "format_spec",
                    Value::OptNode(n.children.get(1)),
                ),
            ],
        ),
        Kind::AnnAssign { simple } => (
            "AnnAssign",
            vec![
                ("target", Value::Node(&n.children[0])),
                ("annotation", Value::Node(&n.children[1])),
                ("value", Value::OptNode(n.children.get(2))),
                (
                    "simple",
                    Value::Raw(if *simple { "1".to_owned() } else { "0".to_owned() }),
                ),
            ],
        ),
        Kind::TypeVar { name } => (
            "TypeVar",
            vec![
                ("name", Value::Str(name.clone())),
                ("bound", Value::OptNode(n.children.first())),
            ],
        ),
        Kind::TypeVarTuple { name } => {
            ("TypeVarTuple", vec![("name", Value::Str(name.clone()))])
        }
        Kind::ParamSpec { name } => {
            ("ParamSpec", vec![("name", Value::Str(name.clone()))])
        }
        Kind::Generic { op } => return dump_generic(*op, n),
    };
    format!("{cls}({})", render_fields(fields))
}

/// Layouts for the collapsed [`Kind::Generic`] nodes, keyed by the CPython
/// class name the translator recorded in `op`.
fn dump_generic(op: &str, n: &PyNode) -> String {
    let fields: Vec<(&'static str, Value)> = match op {
        "Expr" => vec![("value", Value::Node(&n.children[0]))],
        "Return" => vec![("value", Value::OptNode(n.children.first()))],
        "Delete" => vec![("targets", Value::Nodes(&n.children))],
        "Raise" => vec![
            ("exc", Value::OptNode(n.children.first())),
            ("cause", Value::OptNode(n.children.get(1))),
        ],
        "Assert" => vec![
            ("test", Value::Node(&n.children[0])),
            ("msg", Value::OptNode(n.children.get(1))),
        ],
        "Assign" => vec![
            ("targets", Value::Nodes(&n.children[..n.children.len() - 1])),
            ("value", Value::Node(&n.children[n.children.len() - 1])),
            ("type_comment", Value::Skip),
        ],
        "Pass" | "Break" | "Continue" => vec![],
        "Await" => vec![("value", Value::Node(&n.children[0]))],
        "Yield" => vec![("value", Value::OptNode(n.children.first()))],
        "YieldFrom" => vec![("value", Value::Node(&n.children[0]))],
        "NamedExpr" => vec![
            ("target", Value::Node(&n.children[0])),
            ("value", Value::Node(&n.children[1])),
        ],
        "IfExp" => vec![
            ("test", Value::Node(&n.children[0])),
            ("body", Value::Node(&n.children[1])),
            ("orelse", Value::Node(&n.children[2])),
        ],
        "JoinedStr" => vec![("values", Value::Nodes(&n.children))],
        "Set" => vec![("elts", Value::Nodes(&n.children))],
        "Slice" => {
            let at = |i: usize| match n.children.get(i) {
                Some(c) if matches!(c.kind, Kind::NoneLit) => None,
                Some(c) => Some(c),
                None => None,
            };
            vec![
                ("lower", Value::OptNode(at(0))),
                ("upper", Value::OptNode(at(1))),
                ("step", Value::OptNode(at(2))),
            ]
        }
        "withitem" => vec![
            ("context_expr", Value::Node(&n.children[0])),
            ("optional_vars", Value::OptNode(n.children.get(1))),
        ],
        "MatchValue" => vec![("value", Value::Node(&n.children[0]))],
        "MatchOr" => vec![("patterns", Value::Nodes(&n.children))],
        "MatchSequence" => vec![("patterns", Value::Nodes(&n.children))],
        "TypeAlias" => {
            let last = n.children.len() - 1;
            vec![
                ("name", Value::Node(&n.children[0])),
                ("type_params", Value::Nodes(&n.children[1..last])),
                ("value", Value::Node(&n.children[last])),
            ]
        }
        // Unreachable shapes (kept total): dump children positionally so a
        // parity run shows the oracle's string instead of matching it.
        _ => {
            return format!(
                "{op}({})",
                n.children
                    .iter()
                    .map(dump_node)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    };
    format!("{op}({})", render_fields(fields))
}

/// Whether a statement is filtered from a fingerprinted body: `_fingerprint`
/// drops every `Expr(Constant)` — docstrings *and* bare `...`/numbers.
fn is_bare_constant(stmt: &PyNode) -> bool {
    matches!(&stmt.kind, Kind::Generic { op } if *op == "Expr")
        && stmt.children.len() == 1
        && matches!(stmt.children[0].kind, Kind::Constant { .. })
}

/// One body (function or block) → the anonymized shape. `None` when
/// nothing survives the `Expr(Constant)` filter: the oracle's
/// `_fingerprint(body, 1)` returns `None` there, and the consumers test
/// truthiness (`if skel:`), so a `"Module([])"` string would be a false
/// fingerprint.
pub fn fingerprint(body: &[PyNode]) -> Option<String> {
    let mut kept: Vec<String> = Vec::new();
    for s in body.iter().filter(|s| !is_bare_constant(s)) {
        kept.push(dump_node(s));
    }
    if kept.is_empty() {
        return None;
    }
    Some(format!("Module([{}])", kept.join(", ")))
}

/// The skeleton of one function body: `fingerprint` over its statements.
pub fn skeleton_of(body: &[PyNode]) -> Option<String> {
    fingerprint(body)
}

pub struct BlockHit {
    pub start: u32,
    pub label: &'static str,
    pub skeleton: String,
}

fn push_block<'a>(
    out: &mut Vec<(u32, &'static str, String)>,
    stack: &mut Vec<&'a PyNode>,
    node: &'a PyNode,
    label: &'static str,
    body: &'a [PyNode],
) {
    if body.is_empty() {
        return;
    }
    // `_nested_bodies`/`blocks()` keep only truthy fingerprints: an
    // all-constant body emits nothing.
    if let Some(skeleton) = fingerprint(body) {
        out.push((node.line.unwrap_or(0), label, skeleton));
    }
    stack.extend(body.iter());
}

/// `_nested_bodies`: the control bodies an author could extract, in oracle
/// order. `stack` starts as the function body (popped from the end);
/// compound bodies are pushed in field order and handlers last (they pop
/// first); nested `def`/`class` prune; anything else — including `match` —
/// is never descended into.
pub fn blocks_of(root_body: &[PyNode]) -> Vec<(u32, &'static str, String)> {
    let mut out: Vec<(u32, &'static str, String)> = vec![];
    let mut stack: Vec<&PyNode> = root_body.iter().collect();
    while let Some(node) = stack.pop() {
        match &node.kind {
            Kind::Function { .. } | Kind::Class { .. } => continue,
            Kind::If { body, orelse } => {
                let (b, o) = (body.clone(), orelse.clone());
                push_block(&mut out, &mut stack, node, "if", &node.children[b]);
                push_block(&mut out, &mut stack, node, "else", &node.children[o]);
            }
            Kind::For { body, orelse, .. } => {
                let (b, o) = (body.clone(), orelse.clone());
                push_block(&mut out, &mut stack, node, "for", &node.children[b]);
                push_block(&mut out, &mut stack, node, "for-else", &node.children[o]);
            }
            Kind::While { body, orelse } => {
                let (b, o) = (body.clone(), orelse.clone());
                push_block(&mut out, &mut stack, node, "while", &node.children[b]);
                push_block(&mut out, &mut stack, node, "while-else", &node.children[o]);
            }
            Kind::With { body, .. } => {
                let b = body.clone();
                push_block(&mut out, &mut stack, node, "with", &node.children[b]);
            }
            Kind::Try { body, handlers, orelse } | Kind::TryStar { body, handlers, orelse } => {
                let (b, h, o) = (body.clone(), handlers.clone(), orelse.clone());
                let tail = o.end;
                push_block(&mut out, &mut stack, node, "try", &node.children[b]);
                push_block(&mut out, &mut stack, node, "try-else", &node.children[o]);
                push_block(
                    &mut out,
                    &mut stack,
                    node,
                    "finally",
                    &node.children[tail..],
                );
                stack.extend(node.children[h].iter());
            }
            Kind::ExceptHandler { body, .. } => {
                let b = body.clone();
                push_block(&mut out, &mut stack, node, "except", &node.children[b]);
            }
            _ => continue,
        }
    }
    out
}
