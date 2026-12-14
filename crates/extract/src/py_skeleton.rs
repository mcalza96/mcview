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
    /// Rendered, positionally or keyword-style, when present; skipped
    /// (later fields go keyword-style) when `None`.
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

/// Checked child access (T-RUST-19L): the `Kind` payloads promise counts
/// the node may not keep, so the skeleton never indexes blindly. `None`
/// degrades to a skipped field instead of panicking; on a well-formed
/// tree this is identical to direct indexing.
fn child(n: &PyNode, i: usize) -> Option<&PyNode> {
    n.children.get(i)
}

/// Checked child range (T-RUST-19L): clamps to what the node really
/// holds; the missing tail renders empty instead of panicking.
pub(crate) fn slice(n: &PyNode, start: usize, end: usize) -> &[PyNode] {
    let len = n.children.len();
    let s = start.min(len);
    let e = end.clamp(s, len);
    &n.children[s..e]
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
                (
                    child(n, dec_end),
                    slice(n, dec_end.saturating_add(1), n.children.len()),
                )
            } else {
                (None, slice(n, dec_end, n.children.len()))
            };
            (
                cls,
                vec![
                    ("name", Value::Str(name.clone())),
                    ("args", Value::OptNode(child(n, 0))),
                    ("body", Value::Nodes(slice(n, body.start, body.end))),
                    (
                        "decorator_list",
                        Value::Nodes(slice(n, decorators.start, decorators.end)),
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
            let tps = slice(n, decorators.end, n.children.len());
            (
                "ClassDef",
                vec![
                    ("name", Value::Str(name.clone())),
                    ("bases", Value::Nodes(slice(n, 0, keywords.start))),
                    ("keywords", Value::Nodes(slice(n, keywords.start, keywords.end))),
                    ("body", Value::Nodes(slice(n, body.start, body.end))),
                    (
                        "decorator_list",
                        Value::Nodes(slice(n, decorators.start, decorators.end)),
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
                ("posonlyargs", Value::Nodes(slice(n, posonly.start, posonly.end))),
                ("args", Value::Nodes(slice(n, args.start, args.end))),
                ("vararg", Value::OptNode(vararg.and_then(|i| child(n, i)))),
                ("kwonlyargs", Value::Nodes(slice(n, kwonly.start, kwonly.end))),
                (
                    "kw_defaults",
                    Value::Nodes(slice(n, kw_defaults.start, kw_defaults.end)),
                ),
                ("kwarg", Value::OptNode(kwarg.and_then(|i| child(n, i)))),
                ("defaults", Value::Nodes(slice(n, defaults.start, defaults.end))),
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
                ("value", Value::OptNode(child(n, 0))),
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
                ("test", Value::OptNode(child(n, 0))),
                ("body", Value::Nodes(slice(n, body.start, body.end))),
                ("orelse", Value::Nodes(slice(n, orelse.start, orelse.end))),
            ],
        ),
        Kind::For { body, orelse, is_async } => (
            if *is_async { "AsyncFor" } else { "For" },
            vec![
                ("target", Value::OptNode(child(n, 0))),
                ("iter", Value::OptNode(child(n, 1))),
                ("body", Value::Nodes(slice(n, body.start, body.end))),
                ("orelse", Value::Nodes(slice(n, orelse.start, orelse.end))),
            ],
        ),
        Kind::While { body, orelse } => (
            "While",
            vec![
                ("test", Value::OptNode(child(n, 0))),
                ("body", Value::Nodes(slice(n, body.start, body.end))),
                ("orelse", Value::Nodes(slice(n, orelse.start, orelse.end))),
            ],
        ),
        Kind::With { body, is_async } => (
            if *is_async { "AsyncWith" } else { "With" },
            vec![
                ("items", Value::Nodes(slice(n, 0, body.start))),
                ("body", Value::Nodes(slice(n, body.start, body.end))),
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
                    ("body", Value::Nodes(slice(n, body.start, body.end))),
                    ("handlers", Value::Nodes(slice(n, handlers.start, handlers.end))),
                    ("orelse", Value::Nodes(slice(n, orelse.start, orelse.end))),
                    (
                        "finalbody",
                        Value::Nodes(slice(n, orelse.end, n.children.len())),
                    ),
                ],
            )
        }
        Kind::Match { cases } => (
            "Match",
            vec![
                ("subject", Value::OptNode(child(n, 0))),
                ("cases", Value::Nodes(slice(n, cases.start, cases.end))),
            ],
        ),
        Kind::MatchCase { body } => {
            let (pattern, guard) = if body.start > 1 {
                (child(n, 0), child(n, 1))
            } else {
                (child(n, 0), None)
            };
            (
                "match_case",
                vec![
                    ("pattern", Value::OptNode(pattern)),
                    ("guard", Value::OptNode(guard)),
                    ("body", Value::Nodes(slice(n, body.start, body.end))),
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
                ("keys", Value::Nodes(slice(n, 0, *keys))),
                ("patterns", Value::Nodes(slice(n, *keys, n.children.len()))),
                ("rest", Value::OptStr(rest.clone())),
            ],
        ),
        // T-RUST-19L: `npos` comes from the translator and the node may
        // hold fewer children; clamp both slices so a short node degrades
        // (registers what it holds) instead of panicking.
        Kind::MatchClass { npos, kwd_attrs } => (
            "MatchClass",
            vec![
                ("cls", Value::OptNode(child(n, 0))),
                (
                    "patterns",
                    Value::Nodes(slice(n, 1, 1usize.saturating_add(*npos))),
                ),
                ("kwd_attrs", Value::StrList(kwd_attrs.clone())),
                (
                    "kwd_patterns",
                    Value::Nodes(slice(
                        n,
                        1usize.saturating_add(*npos),
                        n.children.len(),
                    )),
                ),
            ],
        ),
        Kind::ExceptHandler { name, body } => {
            let ty = if body.start > 0 {
                child(n, 0)
            } else {
                None
            };
            (
                "ExceptHandler",
                vec![
                    ("type", Value::OptNode(ty)),
                    ("name", Value::OptStr(name.clone())),
                    ("body", Value::Nodes(slice(n, body.start, body.end))),
                ],
            )
        }
        Kind::Lambda => (
            "Lambda",
            vec![
                ("args", Value::OptNode(child(n, 0))),
                ("body", Value::OptNode(child(n, 1))),
            ],
        ),
        Kind::ListComp => (
            "ListComp",
            vec![
                ("elt", Value::OptNode(child(n, 0))),
                (
                    "generators",
                    Value::Nodes(slice(n, 1, n.children.len())),
                ),
            ],
        ),
        Kind::SetComp => (
            "SetComp",
            vec![
                ("elt", Value::OptNode(child(n, 0))),
                (
                    "generators",
                    Value::Nodes(slice(n, 1, n.children.len())),
                ),
            ],
        ),
        Kind::DictComp => (
            "DictComp",
            vec![
                ("key", Value::OptNode(child(n, 0))),
                ("value", Value::OptNode(child(n, 1))),
                (
                    "generators",
                    Value::Nodes(slice(n, 2, n.children.len())),
                ),
            ],
        ),
        Kind::GeneratorExp => (
            "GeneratorExp",
            vec![
                ("elt", Value::OptNode(child(n, 0))),
                (
                    "generators",
                    Value::Nodes(slice(n, 1, n.children.len())),
                ),
            ],
        ),
        Kind::Comprehension { is_async } => (
            "comprehension",
            vec![
                ("target", Value::OptNode(child(n, 0))),
                ("iter", Value::OptNode(child(n, 1))),
                ("ifs", Value::Nodes(slice(n, 2, n.children.len()))),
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
                    ("func", Value::OptNode(child(n, 0))),
                    ("args", Value::Nodes(slice(n, 1, kw_start))),
                    (
                        "keywords",
                        Value::Nodes(slice(n, kw_start, n.children.len())),
                    ),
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
                ("value", Value::OptNode(child(n, 0))),
            ],
        ),
        Kind::Dict { keys } => (
            "Dict",
            vec![
                ("keys", Value::Nodes(slice(n, 0, *keys))),
                (
                    "values",
                    Value::Nodes(slice(n, *keys, n.children.len())),
                ),
            ],
        ),
        Kind::Starred { ctx } => (
            "Starred",
            vec![
                ("value", Value::OptNode(child(n, 0))),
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
                ("value", Value::OptNode(child(n, 0))),
                ("slice", Value::OptNode(child(n, 1))),
                ("ctx", ctx_leaf(ctx)),
            ],
        ),
        Kind::BinOp { op } => (
            "BinOp",
            vec![
                ("left", Value::OptNode(child(n, 0))),
                ("op", Value::Leaf(op)),
                ("right", Value::OptNode(child(n, 1))),
            ],
        ),
        Kind::UnaryOp { op } => (
            "UnaryOp",
            vec![
                ("op", Value::Leaf(op)),
                ("operand", Value::OptNode(child(n, 0))),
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
                ("target", Value::OptNode(child(n, 0))),
                ("op", Value::Leaf(op)),
                ("value", Value::OptNode(child(n, 1))),
            ],
        ),
        Kind::Compare { ops } => (
            "Compare",
            vec![
                ("left", Value::OptNode(child(n, 0))),
                ("ops", Value::LeafList(ops.clone())),
                (
                    "comparators",
                    Value::Nodes(slice(n, 1, n.children.len())),
                ),
            ],
        ),
        Kind::FormattedValue { conversion } => (
            "FormattedValue",
            vec![
                ("value", Value::OptNode(child(n, 0))),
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
                ("target", Value::OptNode(child(n, 0))),
                ("annotation", Value::OptNode(child(n, 1))),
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
        "Expr" => vec![("value", Value::OptNode(child(n, 0)))],
        "Return" => vec![("value", Value::OptNode(n.children.first()))],
        "Delete" => vec![("targets", Value::Nodes(&n.children))],
        "Raise" => vec![
            ("exc", Value::OptNode(n.children.first())),
            ("cause", Value::OptNode(n.children.get(1))),
        ],
        "Assert" => vec![
            ("test", Value::OptNode(child(n, 0))),
            ("msg", Value::OptNode(n.children.get(1))),
        ],
        "Assign" => {
            let last = n.children.len().checked_sub(1);
            vec![
                (
                    "targets",
                    Value::Nodes(slice(n, 0, last.unwrap_or(0))),
                ),
                (
                    "value",
                    Value::OptNode(last.and_then(|l| child(n, l))),
                ),
                ("type_comment", Value::Skip),
            ]
        }
        "Pass" | "Break" | "Continue" => vec![],
        "Await" => vec![("value", Value::OptNode(child(n, 0)))],
        "Yield" => vec![("value", Value::OptNode(n.children.first()))],
        "YieldFrom" => vec![("value", Value::OptNode(child(n, 0)))],
        "NamedExpr" => vec![
            ("target", Value::OptNode(child(n, 0))),
            ("value", Value::OptNode(child(n, 1))),
        ],
        "IfExp" => vec![
            ("test", Value::OptNode(child(n, 0))),
            ("body", Value::OptNode(child(n, 1))),
            ("orelse", Value::OptNode(child(n, 2))),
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
            ("context_expr", Value::OptNode(child(n, 0))),
            ("optional_vars", Value::OptNode(n.children.get(1))),
        ],
        "MatchValue" => vec![("value", Value::OptNode(child(n, 0)))],
        "MatchOr" => vec![("patterns", Value::Nodes(&n.children))],
        "MatchSequence" => vec![("patterns", Value::Nodes(&n.children))],
        "TypeAlias" => {
            let last = n.children.len().checked_sub(1);
            let tps: &[PyNode] = match last {
                Some(l) => slice(n, 1, l),
                None => &[],
            };
            vec![
                ("name", Value::OptNode(child(n, 0))),
                ("type_params", Value::Nodes(tps)),
                ("value", Value::OptNode(last.and_then(|l| child(n, l)))),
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
        && matches!(stmt.children.first(), Some(c) if matches!(c.kind, Kind::Constant { .. }))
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
                push_block(&mut out, &mut stack, node, "if", slice(node, b.start, b.end));
                push_block(&mut out, &mut stack, node, "else", slice(node, o.start, o.end));
            }
            Kind::For { body, orelse, .. } => {
                let (b, o) = (body.clone(), orelse.clone());
                push_block(&mut out, &mut stack, node, "for", slice(node, b.start, b.end));
                push_block(&mut out, &mut stack, node, "for-else", slice(node, o.start, o.end));
            }
            Kind::While { body, orelse } => {
                let (b, o) = (body.clone(), orelse.clone());
                push_block(&mut out, &mut stack, node, "while", slice(node, b.start, b.end));
                push_block(&mut out, &mut stack, node, "while-else", slice(node, o.start, o.end));
            }
            Kind::With { body, .. } => {
                let b = body.clone();
                push_block(&mut out, &mut stack, node, "with", slice(node, b.start, b.end));
            }
            Kind::Try { body, handlers, orelse } | Kind::TryStar { body, handlers, orelse } => {
                let (b, h, o) = (body.clone(), handlers.clone(), orelse.clone());
                let tail = o.end;
                let len = node.children.len();
                push_block(&mut out, &mut stack, node, "try", slice(node, b.start, b.end));
                push_block(&mut out, &mut stack, node, "try-else", slice(node, o.start, o.end));
                push_block(
                    &mut out,
                    &mut stack,
                    node,
                    "finally",
                    slice(node, tail, len),
                );
                stack.extend(slice(node, h.start, h.end).iter());
            }
            Kind::ExceptHandler { body, .. } => {
                let b = body.clone();
                push_block(&mut out, &mut stack, node, "except", slice(node, b.start, b.end));
            }
            _ => continue,
        }
    }
    out
}
