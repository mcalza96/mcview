//! A Python-`ast`-shaped tree built from the tree-sitter parse tree.
//!
//! `extraction/core.py` computes facts by walking CPython's `ast` tree:
//! breadth-first for `symbols`/`ref_sites`/`alias`, depth-first over
//! `iter_child_nodes` for `locales` and branch marks. The *shape* of that
//! tree (field order, which nodes exist at all — no parentheses node, no
//! `block` node, `Dict` keys before values, `BoolOp` flattened, …) is part of
//! the observable semantics: it decides BFS emission order and which lines a
//! branch mark lands on. So this module translates tree-sitter's tree into a
//! tree with CPython's shape: `children` of every node are exactly what
//! `ast.iter_child_nodes` would yield, in the same order, with the same
//! `lineno`/`end_lineno` where CPython sets them (and `None` where it does
//! not: `arguments`, `comprehension`, `match_case`, `withitem`, `Module`).
//! The fact algorithms in [`crate::python_extract`] are then a literal
//! transcription of `_extract`/`_own_bound`/`_bound_only_inside` over it.

use std::ops::Range;
use tree_sitter::Node;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ctx {
    Load,
    Store,
    Del,
}

#[derive(Clone, Debug)]
pub enum Kind {
    Module,
    Function {
        name: String,
        body: Range<usize>,
        decorators: Range<usize>,
        /// `async def` (an `async` child): `AsyncFunctionDef` in the dump.
        is_async: bool,
        /// A `return_type` child exists: the trailing child before any
        /// type parameters is the returns annotation.
        has_returns: bool,
    },
    Class {
        name: String,
        decorators: Range<usize>,
        /// Child ranges of the `keywords` and `body` fields: bases are
        /// `0..keywords.start`, type parameters trail the decorators.
        keywords: Range<usize>,
        body: Range<usize>,
    },
    Arguments {
        /// Every parameter name (posonly+args+vararg+kwonly+kwarg): the union
        /// `_own_bound` and `_bound_only_inside` both read.
        params: Vec<String>,
        /// Child indices of the *regular* defaults (not kw-only defaults):
        /// `_own_bound` pushes exactly `args.defaults` for a lambda.
        regular_defaults: Vec<usize>,
        /// Child ranges per `ast.arguments` field, in dump order:
        /// posonlyargs, args, [vararg], kwonlyargs, kw_defaults,
        /// [kwarg], defaults.
        posonly: Range<usize>,
        args: Range<usize>,
        vararg: Option<usize>,
        kwonly: Range<usize>,
        kw_defaults: Range<usize>,
        kwarg: Option<usize>,
        defaults: Range<usize>,
    },
    Arg {
        name: String,
    },
    Name {
        id: String,
        ctx: Ctx,
    },
    Attribute {
        attr: String,
        ctx: Ctx,
    },
    /// An anonymized literal: the dump is always `Constant('_')`.
    /// `is_str` marks a real string (docstring filter + bytes check).
    Constant {
        is_str: bool,
    },
    /// A missing slot (`ast.dump` renders `None`): `**` keys in a `Dict`,
    /// absent bounds of a `Slice`.
    NoneLit,
    Import {
        aliases: Vec<(String, Option<String>)>,
    },
    ImportFrom {
        aliases: Vec<(String, Option<String>)>,
        module: Option<String>,
        level: u32,
    },
    Alias,
    If {
        body: Range<usize>,
        orelse: Range<usize>,
    },
    For {
        body: Range<usize>,
        orelse: Range<usize>,
        /// `async for`: `AsyncFor` in the dump.
        is_async: bool,
    },
    While {
        body: Range<usize>,
        orelse: Range<usize>,
    },
    With {
        body: Range<usize>,
        /// `async with`: `AsyncWith` in the dump.
        is_async: bool,
    },
    Try {
        body: Range<usize>,
        handlers: Range<usize>,
        orelse: Range<usize>,
    },
    /// `except*`: CPython's `TryStar` is not an `ast.Try`, so `_extract`'s
    /// branch pass never marks its lines. Kept distinct on purpose.
    TryStar {
        body: Range<usize>,
        handlers: Range<usize>,
        orelse: Range<usize>,
    },
    Match {
        cases: Range<usize>,
    },
    MatchCase {
        body: Range<usize>,
    },
    /// `MatchAs(pattern?, name?)`: a bare capture (`case y`) carries only
    /// the name, `_` carries neither.
    MatchAs {
        name: Option<String>,
    },
    /// `MatchStar(name)`: `case *rest`.
    MatchStar {
        name: String,
    },
    /// `MatchSingleton(None|True|False)`: the value renders raw, not quoted.
    MatchSingleton {
        value: &'static str,
    },
    /// `MatchMapping(keys, patterns, rest?)`: `keys` is the key count.
    MatchMapping {
        keys: usize,
        rest: Option<String>,
    },
    /// `MatchClass(cls, patterns, kwd_attrs, kwd_patterns)`: `npos` is the
    /// positional-pattern count, `kwd_attrs` the keyword names (strings).
    MatchClass {
        npos: usize,
        kwd_attrs: Vec<String>,
    },
    ExceptHandler {
        name: Option<String>,
        body: Range<usize>,
    },
    Lambda,
    ListComp,
    SetComp,
    DictComp,
    GeneratorExp,
    Comprehension {
        /// `async for` inside a comprehension: `is_async=1` in the dump.
        is_async: bool,
    },
    Global {
        names: Vec<String>,
    },
    Nonlocal {
        names: Vec<String>,
    },
    Call,
    Keyword {
        /// `**kwargs`: `keyword(value=...)` (no `arg`) in the dump.
        starstar: bool,
    },
    Dict {
        /// Key count: children are keys first, then values.
        keys: usize,
    },
    Starred {
        ctx: Ctx,
    },
    Tuple {
        ctx: Ctx,
    },
    List {
        ctx: Ctx,
    },
    Subscript {
        ctx: Ctx,
    },
    BinOp {
        op: &'static str,
    },
    UnaryOp {
        op: &'static str,
    },
    BoolOp {
        op: &'static str,
    },
    AugAssign {
        op: &'static str,
    },
    /// `Compare(left, [ops], comparators)`.
    Compare {
        ops: Vec<&'static str>,
    },
    /// `FormattedValue(value, conversion, format_spec?)`: `conversion` is
    /// -1 without `!s`/`!r`/`!a`.
    FormattedValue {
        conversion: i32,
    },
    /// `AnnAssign(target, annotation, value?, simple)`: `simple` is 1 for a
    /// bare-Name target, 0 for attribute/subscript targets.
    AnnAssign {
        simple: bool,
    },
    /// `TypeVar(name, bound?)`.
    TypeVar {
        name: String,
    },
    /// `TypeVarTuple(name)`.
    TypeVarTuple {
        name: String,
    },
    /// `ParamSpec(name)`.
    ParamSpec {
        name: String,
    },
    /// Any other CPython node (Return, Assign, Call, BinOp companions,
    /// Expr, Pass, …): the fact algorithms only traverse these, so the
    /// CPython class name (`op`) is enough — the dump layer maps each `op`
    /// to its field layout.
    Generic {
        op: &'static str,
    },
}

#[derive(Clone, Debug)]
pub struct PyNode {
    pub kind: Kind,
    pub line: Option<u32>,
    pub end: Option<u32>,
    pub children: Vec<PyNode>,
}

fn pynode(kind: Kind, line: Option<u32>, end: Option<u32>, children: Vec<PyNode>) -> PyNode {
    PyNode {
        kind,
        line,
        end,
        children,
    }
}

/// tree-sitter operator text → the CPython operator class the dump names.
fn bin_op(text: &str) -> &'static str {
    match text {
        "+" => "Add",
        "-" => "Sub",
        "*" => "Mult",
        "@" => "MatMult",
        "/" => "Div",
        "//" => "FloorDiv",
        "%" => "Mod",
        "**" => "Pow",
        "<<" => "LShift",
        ">>" => "RShift",
        "&" => "BitAnd",
        "|" => "BitOr",
        "^" => "BitXor",
        _ => "Add",
    }
}

/// `+=`/`-=`/… → the CPython operator class.
fn aug_op(text: &str) -> &'static str {
    match text {
        "+=" => "Add",
        "-=" => "Sub",
        "*=" => "Mult",
        "@=" => "MatMult",
        "/=" => "Div",
        "//=" => "FloorDiv",
        "%=" => "Mod",
        "**=" => "Pow",
        ">>=" => "RShift",
        "<<=" => "LShift",
        "&=" => "BitAnd",
        "|=" => "BitOr",
        "^=" => "BitXor",
        _ => "Add",
    }
}

/// Unary `-`/`+`/`~`/`not` → the CPython operator class.
fn unary_op(text: &str) -> &'static str {
    match text {
        "-" => "USub",
        "+" => "UAdd",
        "~" => "Invert",
        _ => "Not",
    }
}

/// `<`/`==`/`is not`/`not in`/… → the CPython comparison class.
fn cmp_op(text: &str) -> &'static str {
    match text {
        "<" => "Lt",
        "<=" => "LtE",
        ">" => "Gt",
        ">=" => "GtE",
        "==" => "Eq",
        "!=" => "NotEq",
        "<>" => "NotEq",
        "in" => "In",
        "not in" => "NotIn",
        "is" => "Is",
        "is not" => "IsNot",
        _ => "Eq",
    }
}

pub struct Translator<'a> {
    src: &'a str,
}

impl<'a> Translator<'a> {
    pub fn new(src: &'a str) -> Self {
        Translator { src }
    }

    fn text(&self, node: Node) -> String {
        node.utf8_text(self.src.as_bytes()).unwrap_or("").to_owned()
    }

    fn line(&self, node: Node) -> u32 {
        node.start_position().row as u32 + 1
    }

    fn end(&self, node: Node) -> u32 {
        node.end_position().row as u32 + 1
    }

    /// Named children except comments (CPython's ast has no comment nodes).
    fn named<'t>(&self, node: Node<'t>) -> Vec<Node<'t>> {
        let mut cur = node.walk();
        node.children(&mut cur)
            .filter(|c| c.is_named() && c.kind() != "comment")
            .collect()
    }

    fn all_children<'t>(&self, node: Node<'t>) -> Vec<Node<'t>> {
        let mut cur = node.walk();
        node.children(&mut cur).collect()
    }

    /// Named children carrying `field`.
    fn field_nodes<'t>(&self, node: Node<'t>, field: &str) -> Vec<Node<'t>> {
        let mut cur = node.walk();
        let kids: Vec<Node> = node.children(&mut cur).collect();
        kids.iter()
            .enumerate()
            .filter(|(i, c)| {
                c.is_named()
                    && c.kind() != "comment"
                    && node.field_name_for_child(*i as u32) == Some(field)
            })
            .map(|(_, c)| *c)
            .collect()
    }

    fn field_node<'t>(&self, node: Node<'t>, field: &str) -> Option<Node<'t>> {
        self.field_nodes(node, field).into_iter().next()
    }

    /// First child (named or not) carrying `field` — operator tokens such as
    /// `and`/`or` are anonymous in tree-sitter but still field-labelled.
    fn field_any<'t>(&self, node: Node<'t>, field: &str) -> Option<Node<'t>> {
        let mut cur = node.walk();
        let kids: Vec<Node> = node.children(&mut cur).collect();
        kids.iter()
            .enumerate()
            .find(|(i, _)| node.field_name_for_child(*i as u32) == Some(field))
            .map(|(_, c)| *c)
    }

    fn constant(&self, node: Node, is_str: bool) -> PyNode {
        pynode(
            Kind::Constant { is_str },
            Some(self.line(node)),
            Some(self.end(node)),
            vec![],
        )
    }

    fn none_lit(&self, node: Node) -> PyNode {
        pynode(
            Kind::NoneLit,
            Some(self.line(node)),
            Some(self.end(node)),
            vec![],
        )
    }

    /// An anonymized literal in a `match` pattern: `None`/`True`/`False`
    /// are `MatchSingleton`, every other literal is `MatchValue(Constant)`.
    fn match_literal(&self, node: Node) -> PyNode {
        let l = Some(self.line(node));
        let e = Some(self.end(node));
        match node.kind() {
            "none" => pynode(Kind::MatchSingleton { value: "None" }, l, e, vec![]),
            "true" => pynode(Kind::MatchSingleton { value: "True" }, l, e, vec![]),
            "false" => pynode(Kind::MatchSingleton { value: "False" }, l, e, vec![]),
            _ => {
                let c = self.constant(node, node.kind() == "string");
                pynode(
                    Kind::Generic { op: "MatchValue" },
                    l,
                    e,
                    vec![c],
                )
            }
        }
    }

    pub fn translate_module(&self, node: Node) -> PyNode {
        let children = self
            .named(node)
            .iter()
            .map(|c| self.translate_stmt(*c))
            .collect();
        pynode(Kind::Module, None, None, children)
    }

    // ---------------------------------------------------------------- suite

    fn suite(&self, node: Node) -> Vec<PyNode> {
        self.named(node)
            .iter()
            .map(|c| self.translate_stmt(*c))
            .collect()
    }

    // ------------------------------------------------------------ statements

    pub fn translate_stmt(&self, node: Node) -> PyNode {
        match node.kind() {
            "function_definition" => self.translate_function(node, vec![]),
            "class_definition" => self.translate_class(node, vec![]),
            "decorated_definition" => {
                let decorators: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .filter(|c| c.kind() == "decorator")
                    .map(|d| {
                        let expr = self.named(*d)[0];
                        self.translate_expr(expr)
                    })
                    .collect();
                let def = self.field_node(node, "definition").unwrap_or(node);
                match def.kind() {
                    "class_definition" => self.translate_class(def, decorators),
                    _ => self.translate_function(def, decorators),
                }
            }
            "if_statement" => {
                let alts = self.field_nodes(node, "alternative");
                self.translate_if(node, &alts, self.end(node))
            }
            "for_statement" => {
                let target =
                    self.translate_pattern(self.field_node(node, "left").unwrap(), Ctx::Store);
                let iter = self.translate_iter(node);
                let mut children = vec![target, iter];
                let body = self.suite(self.field_node(node, "body").unwrap());
                let body_range = 2..2 + body.len();
                children.extend(body);
                let orelse = if let Some(else_node) = self.field_node(node, "alternative") {
                    self.suite(self.field_node(else_node, "body").unwrap())
                } else {
                    vec![]
                };
                let orelse_range = body_range.end..body_range.end + orelse.len();
                children.extend(orelse);
                let is_async = self
                    .all_children(node)
                    .iter()
                    .any(|c| c.kind() == "async");
                pynode(
                    Kind::For {
                        body: body_range,
                        orelse: orelse_range,
                        is_async,
                    },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "while_statement" => {
                let mut children =
                    vec![self.translate_expr(self.field_node(node, "condition").unwrap())];
                let body = self.suite(self.field_node(node, "body").unwrap());
                let body_range = 1..1 + body.len();
                children.extend(body);
                let orelse = if let Some(else_node) = self.field_node(node, "alternative") {
                    self.suite(self.field_node(else_node, "body").unwrap())
                } else {
                    vec![]
                };
                let orelse_range = body_range.end..body_range.end + orelse.len();
                children.extend(orelse);
                pynode(
                    Kind::While {
                        body: body_range,
                        orelse: orelse_range,
                    },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "with_statement" => {
                let mut children = vec![];
                let clause = self
                    .named(node)
                    .into_iter()
                    .find(|c| c.kind() == "with_clause");
                if let Some(clause) = clause {
                    for item in self
                        .named(clause)
                        .iter()
                        .filter(|c| c.kind() == "with_item")
                    {
                        children.push(self.translate_with_item(*item));
                    }
                }
                let body = self.suite(self.field_node(node, "body").unwrap());
                let body_range = children.len()..children.len() + body.len();
                children.extend(body);
                let is_async = self
                    .all_children(node)
                    .iter()
                    .any(|c| c.kind() == "async");
                pynode(
                    Kind::With { body: body_range, is_async },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "try_statement" => self.translate_try(node),
            "match_statement" => self.translate_match(node),
            "import_statement" => self.translate_import(node, false),
            "import_from_statement" => self.translate_import(node, true),
            "future_import_statement" => self.translate_import(node, true),
            "global_statement" => pynode(
                Kind::Global {
                    names: self.named(node).iter().map(|c| self.text(*c)).collect(),
                },
                Some(self.line(node)),
                Some(self.end(node)),
                vec![],
            ),
            "nonlocal_statement" => pynode(
                Kind::Nonlocal {
                    names: self.named(node).iter().map(|c| self.text(*c)).collect(),
                },
                Some(self.line(node)),
                Some(self.end(node)),
                vec![],
            ),
            "return_statement" => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_exprs(*c))
                    .collect();
                pynode(
                    Kind::Generic { op: "Return" },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "delete_statement" => {
                let mut children = vec![];
                for c in self.named(node) {
                    if c.kind() == "expression_list" {
                        for e in self.named(c) {
                            children.push(self.translate_pattern(e, Ctx::Del));
                        }
                    } else {
                        children.push(self.translate_pattern(c, Ctx::Del));
                    }
                }
                pynode(
                    Kind::Generic { op: "Delete" },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "raise_statement" | "assert_statement" => {
                let op = if node.kind() == "raise_statement" {
                    "Raise"
                } else {
                    "Assert"
                };
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_exprs(*c))
                    .collect();
                pynode(
                    Kind::Generic { op },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "expression_statement" => self.translate_expr_statement(node),
            "type_alias_statement" => {
                // CPython 3.12 `type X = T`: TypeAlias(name=Name(Store), type_params, value).
                let mut children = vec![];
                if let Some(left) = self.field_node(node, "left") {
                    let name_node = if left.kind() == "type" {
                        self.named(left).into_iter().next().unwrap_or(left)
                    } else {
                        left
                    };
                    children.push(pynode(
                        Kind::Name {
                            id: self.text(name_node),
                            ctx: Ctx::Store,
                        },
                        Some(self.line(name_node)),
                        Some(self.end(name_node)),
                        vec![],
                    ));
                }
                let tps = self.translate_type_params(node);
                children.extend(tps);
                if let Some(right) = self.field_node(node, "right") {
                    children.push(self.translate_type(right));
                }
                pynode(
                    Kind::Generic { op: "TypeAlias" },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            _ => {
                // pass/break/continue and anything unhandled: leaf or generic
                // traversal over expression children.
                let op: &'static str = match node.kind() {
                    "pass_statement" => "Pass",
                    "break_statement" => "Break",
                    "continue_statement" => "Continue",
                    _ => "Generic",
                };
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_expr(*c))
                    .collect();
                pynode(
                    Kind::Generic { op },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
        }
    }

    fn translate_with_item(&self, node: Node) -> PyNode {
        let value = self.field_node(node, "value").unwrap_or(node);
        let (context, vars) = if value.kind() == "as_pattern" {
            let named = self.named(value);
            let ctx_node = named[0];
            let alias_node = self.field_node(value, "alias");
            let vars = alias_node.map(|a| self.translate_as_target(a));
            (self.translate_expr(ctx_node), vars)
        } else {
            (self.translate_expr(value), None)
        };
        let mut children = vec![context];
        if let Some(v) = vars {
            children.push(v);
        }
        // CPython `withitem` has no lineno.
        pynode(Kind::Generic { op: "withitem" }, None, None, children)
    }

    /// The target after `as` in a with-item: an `as_pattern_target` wrapping
    /// an identifier, a tuple node or a pattern.
    fn translate_as_target(&self, node: Node) -> PyNode {
        let inner = self.named(node);
        if inner.len() == 1 {
            self.translate_pattern(inner[0], Ctx::Store)
        } else {
            let children: Vec<PyNode> = inner
                .iter()
                .map(|c| self.translate_pattern(*c, Ctx::Store))
                .collect();
            let (l, e) = (Some(self.line(node)), Some(self.end(node)));
            pynode(Kind::Tuple { ctx: Ctx::Store }, l, e, children)
        }
    }

    fn translate_if(&self, node: Node, alts: &[Node], root_end: u32) -> PyNode {
        let test = self.translate_expr(self.field_node(node, "condition").unwrap());
        let body = self.suite(self.field_node(node, "consequence").unwrap());
        let mut orelse: Vec<PyNode> = vec![];
        if !alts.is_empty() {
            if alts[0].kind() == "elif_clause" {
                orelse.push(self.translate_if(alts[0], &alts[1..], root_end));
            } else if alts[0].kind() == "else_clause" {
                orelse = self.suite(self.field_node(alts[0], "body").unwrap());
            }
        }
        let body_range = 1..1 + body.len();
        let orelse_start = 1 + body.len();
        let mut children = vec![test];
        children.extend(body);
        let orelse_range = orelse_start..orelse_start + orelse.len();
        children.extend(orelse);
        pynode(
            Kind::If {
                body: body_range,
                orelse: orelse_range,
            },
            Some(self.line(node)),
            Some(root_end),
            children,
        )
    }

    fn translate_try(&self, node: Node) -> PyNode {
        let body = self.suite(self.field_node(node, "body").unwrap());
        let mut handlers: Vec<PyNode> = vec![];
        let mut star = false;
        let mut orelse: Vec<PyNode> = vec![];
        let mut finalbody: Vec<PyNode> = vec![];
        for c in self.named(node) {
            match c.kind() {
                "except_clause" => {
                    if self.all_children(c).iter().any(|k| k.kind() == "*") {
                        star = true;
                    }
                    handlers.push(self.translate_handler(c));
                }
                "else_clause" => {
                    orelse = self.suite(self.field_node(c, "body").unwrap());
                }
                "finally_clause" => {
                    finalbody = self.suite(self.named(c).into_iter().next().unwrap_or(c));
                }
                _ => {}
            }
        }
        let body_range = 0..body.len();
        let handlers_range = body.len()..body.len() + handlers.len();
        let orelse_start = handlers_range.end;
        let orelse_range = orelse_start..orelse_start + orelse.len();
        let mut children = body;
        children.extend(handlers);
        children.extend(orelse);
        children.extend(finalbody);
        let kind = if star {
            Kind::TryStar {
                body: body_range,
                handlers: handlers_range,
                orelse: orelse_range,
            }
        } else {
            Kind::Try {
                body: body_range,
                handlers: handlers_range,
                orelse: orelse_range,
            }
        };
        pynode(kind, Some(self.line(node)), Some(self.end(node)), children)
    }

    fn translate_handler(&self, node: Node) -> PyNode {
        let values = self.field_nodes(node, "value");
        let mut name: Option<String> = None;
        let mut type_node: Option<PyNode> = None;
        if values.len() == 1 {
            let v = values[0];
            if v.kind() == "as_pattern" {
                let inner = self.named(v);
                type_node = Some(self.translate_expr(inner[0]));
                if let Some(alias) = self.field_node(v, "alias") {
                    let ids = self.named(alias);
                    if let Some(id) = ids.first() {
                        name = Some(self.text(*id));
                    }
                }
            } else {
                type_node = Some(self.translate_expr(v));
            }
        } else if !values.is_empty() {
            let children: Vec<PyNode> = values.iter().map(|v| self.translate_expr(*v)).collect();
            let (l, e) = (
                Some(self.line(values[0])),
                Some(self.end(*values.last().unwrap())),
            );
            type_node = Some(pynode(Kind::Tuple { ctx: Ctx::Load }, l, e, children));
        }
        let body_stmts = self
            .named(node)
            .into_iter()
            .filter(|c| c.kind() == "block")
            .map(|b| self.suite(b))
            .next()
            .unwrap_or_default();
        let body_start = if type_node.is_some() { 1 } else { 0 };
        let mut children: Vec<PyNode> = vec![];
        if let Some(t) = type_node {
            children.push(t);
        }
        let body_range = body_start..body_start + body_stmts.len();
        children.extend(body_stmts);
        pynode(
            Kind::ExceptHandler {
                name,
                body: body_range,
            },
            Some(self.line(node)),
            Some(self.end(node)),
            children,
        )
    }

    fn translate_match(&self, node: Node) -> PyNode {
        let subjects = self.field_nodes(node, "subject");
        let subject = if subjects.len() == 1 {
            self.translate_expr(subjects[0])
        } else {
            let children: Vec<PyNode> = subjects.iter().map(|s| self.translate_expr(*s)).collect();
            let (l, e) = (
                subjects.first().map(|s| self.line(*s)),
                subjects.last().map(|s| self.end(*s)),
            );
            pynode(Kind::Tuple { ctx: Ctx::Load }, l, e, children)
        };
        let mut cases: Vec<PyNode> = vec![];
        if let Some(body) = self.field_node(node, "body") {
            for c in self
                .named(body)
                .iter()
                .filter(|c| c.kind() == "case_clause")
            {
                cases.push(self.translate_case(*c));
            }
        }
        let cases_range = 1..1 + cases.len();
        let mut children = vec![subject];
        children.extend(cases);
        pynode(
            Kind::Match { cases: cases_range },
            Some(self.line(node)),
            Some(self.end(node)),
            children,
        )
    }

    fn translate_case(&self, node: Node) -> PyNode {
        let mut children: Vec<PyNode> = vec![];
        let patterns: Vec<Node> = self
            .named(node)
            .into_iter()
            .filter(|c| c.kind() == "case_pattern")
            .collect();
        if patterns.len() == 1 {
            children.push(self.translate_match_pattern(patterns[0]));
        } else if !patterns.is_empty() {
            let inner: Vec<PyNode> = patterns
                .iter()
                .map(|p| self.translate_match_pattern(*p))
                .collect();
            let (l, e) = (
                Some(self.line(patterns[0])),
                Some(self.end(*patterns.last().unwrap())),
            );
            children.push(pynode(Kind::Generic { op: "Generic" }, l, e, inner));
        }
        if let Some(guard) = self.field_node(node, "guard") {
            let expr = self.named(guard).into_iter().next().unwrap_or(guard);
            children.push(self.translate_expr(expr));
        }
        let body_start = children.len();
        let body = self.suite(self.field_node(node, "consequence").unwrap());
        let body_range = body_start..body_start + body.len();
        children.extend(body);
        // CPython `match_case` has no lineno.
        pynode(Kind::MatchCase { body: body_range }, None, None, children)
    }

    fn translate_import(&self, node: Node, from: bool) -> PyNode {
        let mut aliases: Vec<(String, Option<String>)> = vec![];
        let mut children: Vec<PyNode> = vec![];
        let mut wildcard = false;
        for c in self.all_children(node) {
            if c.kind() == "*" {
                wildcard = true;
            }
        }
        for c in self.named(node) {
            if from
                && node.kind() == "import_from_statement"
                && self
                    .field_nodes(node, "module_name")
                    .iter()
                    .any(|m| m.id() == c.id())
            {
                continue;
            }
            match c.kind() {
                "dotted_name" => {
                    let name = self.text(c);
                    aliases.push((name, None));
                    children.push(pynode(
                        Kind::Alias,
                        Some(self.line(c)),
                        Some(self.end(c)),
                        vec![],
                    ));
                }
                "aliased_import" => {
                    let name_node = self.field_node(c, "name").unwrap();
                    let name = self.text(name_node);
                    let asname = self.field_node(c, "alias").map(|a| self.text(a));
                    aliases.push((name, asname));
                    children.push(pynode(
                        Kind::Alias,
                        Some(self.line(name_node)),
                        Some(self.end(name_node)),
                        vec![],
                    ));
                }
                _ => {}
            }
        }
        if wildcard {
            aliases.push(("*".to_owned(), None));
            children.push(pynode(
                Kind::Alias,
                Some(self.line(node)),
                Some(self.end(node)),
                vec![],
            ));
        }
        let kind = if from {
            let (module, level) = self.import_from_module(node);
            Kind::ImportFrom {
                aliases,
                module,
                level,
            }
        } else {
            Kind::Import { aliases }
        };
        pynode(kind, Some(self.line(node)), Some(self.end(node)), children)
    }

    /// `from <dots><module> import …`: the module name without dots and the
    /// level (dot count). `from . import x` has no module and level 1.
    fn import_from_module(&self, node: Node) -> (Option<String>, u32) {
        let raw = self
            .field_node(node, "module_name")
            .map(|mn| self.text(mn))
            .unwrap_or_default();
        let in_raw = raw.chars().take_while(|c| *c == '.').count() as u32;
        let level = self.leading_dots(node).max(in_raw);
        let module = raw.trim_start_matches('.').to_owned();
        let module = if module.is_empty() {
            None
        } else {
            Some(module)
        };
        (module, level)
    }

    /// Dots between `from` and the module: counted on the source text so a
    /// multi-dot relative import (`from ... import x`) counts each dot even
    /// when the grammar folds them into one token.
    fn leading_dots(&self, node: Node) -> u32 {
        let text = self.text(node);
        let Some(rest) = text.strip_prefix("from") else {
            return 0;
        };
        rest.chars()
            .skip_while(|c| c.is_whitespace())
            .take_while(|c| *c == '.')
            .count() as u32
    }

    fn translate_expr_statement(&self, node: Node) -> PyNode {
        let named = self.named(node);
        if named.len() == 1 {
            let c = named[0];
            match c.kind() {
                "assignment" => return self.translate_assignment(c),
                "augmented_assignment" => {
                    let target =
                        self.translate_pattern(self.field_node(c, "left").unwrap(), Ctx::Store);
                    let value = self.translate_exprs(self.field_node(c, "right").unwrap());
                    let op = self
                        .field_any(c, "operator")
                        .map(|o| aug_op(self.text(o).as_str()))
                        .unwrap_or("Add");
                    return pynode(
                        Kind::AugAssign { op },
                        Some(self.line(c)),
                        Some(self.end(c)),
                        vec![target, value],
                    );
                }
                _ => {
                    let inner = self.translate_expr(c);
                    return pynode(
                        Kind::Generic { op: "Expr" },
                        Some(self.line(c)),
                        Some(self.end(c)),
                        vec![inner],
                    );
                }
            }
        }
        // `a, b` as a statement: CPython wraps them in one Tuple.
        let children: Vec<PyNode> = named.iter().map(|c| self.translate_expr(*c)).collect();
        let tuple = pynode(
            Kind::Tuple { ctx: Ctx::Load },
            Some(self.line(node)),
            Some(self.end(node)),
            children,
        );
        pynode(
            Kind::Generic { op: "Expr" },
            Some(self.line(node)),
            Some(self.end(node)),
            vec![tuple],
        )
    }

    fn translate_assignment(&self, node: Node) -> PyNode {
        if let Some(type_node) = self.field_node(node, "type") {
            // AnnAssign: children target, annotation, value?
            let target = self.translate_pattern(self.field_node(node, "left").unwrap(), Ctx::Store);
            let annotation = self.translate_type(type_node);
            let mut children = vec![target, annotation];
            if let Some(right) = self.field_node(node, "right") {
                children.push(self.translate_exprs(right));
            }
            let simple = matches!(children[0].kind, Kind::Name { .. });
            return pynode(
                Kind::AnnAssign { simple },
                Some(self.line(node)),
                Some(self.end(node)),
                children,
            );
        }
        // Plain Assign, possibly chained (`a = b = v`): flatten targets.
        let mut children: Vec<PyNode> = vec![];
        let mut cur = node;
        loop {
            children
                .push(self.translate_pattern(self.field_node(cur, "left").unwrap(), Ctx::Store));
            let right = self.field_node(cur, "right").unwrap();
            if right.kind() == "assignment" && self.field_node(right, "type").is_none() {
                cur = right;
                continue;
            }
            children.push(self.translate_exprs(right));
            break;
        }
        pynode(
            Kind::Generic { op: "Assign" },
            Some(self.line(node)),
            Some(self.end(node)),
            children,
        )
    }

    /// The `for … in <right>` field: one expression, or several (Tuple).
    fn translate_iter(&self, node: Node) -> PyNode {
        let rights = self.field_nodes(node, "right");
        if rights.len() == 1 {
            self.translate_exprs(rights[0])
        } else {
            let children: Vec<PyNode> = rights.iter().map(|r| self.translate_expr(*r)).collect();
            let (l, e) = (
                rights.first().map(|r| self.line(*r)),
                rights.last().map(|r| self.end(*r)),
            );
            pynode(Kind::Tuple { ctx: Ctx::Load }, l, e, children)
        }
    }

    // -------------------------------------------------------- function/class

    fn translate_function(&self, node: Node, decorators: Vec<PyNode>) -> PyNode {
        let name = self
            .field_node(node, "name")
            .map(|n| self.text(n))
            .unwrap_or_default();
        let params = self.field_node(node, "parameters");
        let arguments = self.translate_parameters(params);
        let body = self.suite(self.field_node(node, "body").unwrap());
        let returns: Option<PyNode> = self
            .field_node(node, "return_type")
            .map(|r| self.translate_type(r));
        let has_returns = returns.is_some();
        let type_params = self.translate_type_params(node);
        let body_range = 1..1 + body.len();
        let dec_start = 1 + body.len();
        let decorators_range = dec_start..dec_start + decorators.len();
        let mut children = vec![arguments];
        children.extend(body);
        children.extend(decorators);
        if let Some(r) = returns {
            children.push(r);
        }
        children.extend(type_params);
        let is_async = self
            .all_children(node)
            .iter()
            .any(|c| c.kind() == "async");
        pynode(
            Kind::Function {
                name,
                body: body_range,
                decorators: decorators_range,
                is_async,
                has_returns,
            },
            Some(self.line(node)),
            Some(self.end(node)),
            children,
        )
    }

    fn translate_class(&self, node: Node, decorators: Vec<PyNode>) -> PyNode {
        let name = self
            .field_node(node, "name")
            .map(|n| self.text(n))
            .unwrap_or_default();
        let mut bases: Vec<PyNode> = vec![];
        let mut keywords: Vec<PyNode> = vec![];
        if let Some(args) = self.field_node(node, "superclasses") {
            for c in self.named(args) {
                match c.kind() {
                    "keyword_argument" => keywords.push(self.translate_keyword(c)),
                    "dictionary_splat" => keywords.push(self.translate_dict_splat_keyword(c)),
                    _ => bases.push(self.translate_expr(c)),
                }
            }
        }
        let body = self.suite(self.field_node(node, "body").unwrap());
        let type_params = self.translate_type_params(node);
        let nbases = bases.len();
        let kw_start = nbases + keywords.len();
        let body_range = kw_start..kw_start + body.len();
        let dec_start = body_range.end;
        let decorators_range = dec_start..dec_start + decorators.len();
        let keywords_range = nbases..kw_start;
        let mut children = bases;
        children.extend(keywords);
        children.extend(body);
        children.extend(decorators);
        children.extend(type_params);
        pynode(
            Kind::Class {
                name,
                decorators: decorators_range,
                keywords: keywords_range,
                body: body_range,
            },
            Some(self.line(node)),
            Some(self.end(node)),
            children,
        )
    }

    fn translate_type_params(&self, node: Node) -> Vec<PyNode> {
        let mut out = vec![];
        if let Some(tp) = self.field_node(node, "type_parameters") {
            for c in self.named(tp) {
                // Each child is a `type` node (possibly wrapping
                // `constrained_type` or `splat_type`).
                if let Some(tv) = self.translate_type_var(c) {
                    out.push(tv);
                }
            }
        }
        out
    }

    /// One PEP-695 type parameter: `TypeVar(name, bound?)`,
    /// `TypeVarTuple(name)` for `*Ts`, `ParamSpec(name)` for `**P`.
    /// `None` for shapes the grammar cannot represent (PEP-696 defaults
    /// surface as `ERROR`: such a file fails the parse check anyway).
    fn translate_type_var(&self, node: Node) -> Option<PyNode> {
        let inner = if node.kind() == "type" {
            self.named(node).into_iter().next()?
        } else {
            node
        };
        let (l, e) = (Some(self.line(inner)), Some(self.end(inner)));
        match inner.kind() {
            "constrained_type" => {
                let mut types = self.named(inner).into_iter();
                let name_node = types.next()?;
                let name = self.text(self.named(name_node).into_iter().next().unwrap_or(name_node));
                let mut children = vec![];
                if let Some(bound) = types.next() {
                    children.push(self.translate_type(bound));
                }
                Some(pynode(Kind::TypeVar { name }, l, e, children))
            }
            "splat_type" => {
                let first = self.all_children(inner).into_iter().next()?;
                let ids = self.named(inner);
                let name = ids
                    .into_iter()
                    .next()
                    .map(|id| self.text(id))
                    .unwrap_or_default();
                if self.text(first) == "*" {
                    Some(pynode(Kind::TypeVarTuple { name }, l, e, vec![]))
                } else {
                    Some(pynode(Kind::ParamSpec { name }, l, e, vec![]))
                }
            }
            _ => {
                let id = if inner.kind() == "identifier" {
                    inner
                } else {
                    let mut ids = self.named(inner).into_iter();
                    match ids.next() {
                        Some(id) if id.kind() == "identifier" => id,
                        _ => return None,
                    }
                };
                let name = self.text(id);
                Some(pynode(Kind::TypeVar { name }, l, e, vec![]))
            }
        }
    }

    fn translate_parameters(&self, params: Option<Node>) -> PyNode {
        #[derive(PartialEq, Clone, Copy)]
        enum Cat {
            Args,
            Vararg,
            Kwonly,
            Kwarg,
        }
        let mut posonly: Vec<PyNode> = vec![];
        let mut args: Vec<PyNode> = vec![];
        let mut vararg: Option<PyNode> = None;
        let mut kwonly: Vec<PyNode> = vec![];
        let mut kw_defaults: Vec<PyNode> = vec![];
        let mut kwarg: Option<PyNode> = None;
        let mut defaults: Vec<PyNode> = vec![];
        let mut names: Vec<String> = vec![];
        // Params before a `/` are positional-only; without a `/` every
        // positional param is a plain `args` entry. Buffer the positionals
        // until the separator tells us which bucket they belong to.
        let mut pending: Vec<(PyNode, Option<PyNode>)> = vec![];
        let mut mode_kwonly = false;

        let Some(params) = params else {
            return pynode(
                Kind::Arguments {
                    params: vec![],
                    regular_defaults: vec![],
                    posonly: 0..0,
                    args: 0..0,
                    vararg: None,
                    kwonly: 0..0,
                    kw_defaults: 0..0,
                    kwarg: None,
                    defaults: 0..0,
                },
                None,
                None,
                vec![],
            );
        };

        for p in self.named(params) {
            match p.kind() {
                "positional_separator" => {
                    // Everything buffered so far was positional-only.
                    for (a, d) in pending.drain(..) {
                        if let Some(d) = d {
                            defaults.push(d);
                        }
                        posonly.push(a);
                    }
                    continue;
                }
                "keyword_separator" => {
                    mode_kwonly = true;
                    continue;
                }
                _ => {}
            }
            let (name, name_node, annotation, default, forced): (
                String,
                Node,
                Option<PyNode>,
                Option<PyNode>,
                Option<Cat>,
            ) = match p.kind() {
                "typed_parameter" => {
                    let inner = self.named(p)[0];
                    let ann = self.field_node(p, "type").map(|t| self.translate_type(t));
                    match inner.kind() {
                        "list_splat_pattern" => {
                            let id = self.named(inner)[0];
                            (self.text(id), id, ann, None, Some(Cat::Vararg))
                        }
                        "dictionary_splat_pattern" => {
                            let id = self.named(inner)[0];
                            (self.text(id), id, ann, None, Some(Cat::Kwarg))
                        }
                        _ => (self.text(inner), inner, ann, None, None),
                    }
                }
                "default_parameter" => {
                    let name_node = self.field_node(p, "name").unwrap();
                    let value = self.field_node(p, "value").map(|v| self.translate_expr(v));
                    (self.text(name_node), name_node, None, value, None)
                }
                "typed_default_parameter" => {
                    let name_node = self.field_node(p, "name").unwrap();
                    let ann = self.field_node(p, "type").map(|t| self.translate_type(t));
                    let value = self.field_node(p, "value").map(|v| self.translate_expr(v));
                    (self.text(name_node), name_node, ann, value, None)
                }
                "list_splat_pattern" => {
                    let id = self.named(p)[0];
                    (self.text(id), id, None, None, Some(Cat::Vararg))
                }
                "dictionary_splat_pattern" => {
                    let id = self.named(p)[0];
                    (self.text(id), id, None, None, Some(Cat::Kwarg))
                }
                // Plain identifier (or a tuple_pattern param, invalid in
                // py3 — kept as one Arg with its source text).
                _ => (self.text(p), p, None, None, None),
            };
            names.push(name.clone());
            let end_line = annotation
                .as_ref()
                .and_then(|a| a.end)
                .unwrap_or_else(|| self.end(name_node));
            let arg_node = pynode(
                Kind::Arg { name },
                Some(self.line(name_node)),
                Some(end_line),
                annotation.into_iter().collect(),
            );
            let cat = forced.unwrap_or(if mode_kwonly {
                Cat::Kwonly
            } else {
                Cat::Args
            });
            match cat {
                Cat::Vararg => {
                    vararg = Some(arg_node);
                    mode_kwonly = true;
                }
                Cat::Kwarg => kwarg = Some(arg_node),
                Cat::Kwonly => {
                    kwonly.push(arg_node);
                    if let Some(d) = default {
                        kw_defaults.push(d);
                    }
                }
                // Positional: buffer until `/` (or the end) says whether
                // it was positional-only or plain.
                Cat::Args => {
                    pending.push((arg_node, default));
                }
            }
        }
        // No `/`: everything pending was plain `args`. With a `/`, the
        // post-separator positionals land here too.
        for (a, d) in pending.drain(..) {
            args.push(a);
            if let Some(d) = d {
                defaults.push(d);
            }
        }

        let mut children: Vec<PyNode> = vec![];
        let posonly_range = 0..posonly.len();
        children.extend(posonly);
        let args_range = children.len()..children.len() + args.len();
        children.extend(args);
        let vararg = if let Some(v) = vararg {
            let i = children.len();
            children.push(v);
            Some(i)
        } else {
            None
        };
        let kwonly_range = children.len()..children.len() + kwonly.len();
        children.extend(kwonly);
        let kw_defaults_range = children.len()..children.len() + kw_defaults.len();
        children.extend(kw_defaults);
        let kwarg = if let Some(k) = kwarg {
            let i = children.len();
            children.push(k);
            Some(i)
        } else {
            None
        };
        let defaults_start = children.len();
        let regular_defaults: Vec<usize> =
            (defaults_start..defaults_start + defaults.len()).collect();
        children.extend(defaults);
        let defaults_range = defaults_start..children.len();
        pynode(
            Kind::Arguments {
                params: names,
                regular_defaults,
                posonly: posonly_range,
                args: args_range,
                vararg,
                kwonly: kwonly_range,
                kw_defaults: kw_defaults_range,
                kwarg,
                defaults: defaults_range,
            },
            None,
            None,
            children,
        )
    }

    fn translate_keyword(&self, node: Node) -> PyNode {
        let name_node = self.field_node(node, "name");
        let value = self
            .field_node(node, "value")
            .map(|v| self.translate_expr(v));
        let line = name_node
            .map(|n| self.line(n))
            .unwrap_or_else(|| self.line(node));
        pynode(
            Kind::Keyword { starstar: false },
            Some(line),
            Some(self.end(node)),
            value.into_iter().collect(),
        )
    }

    fn translate_dict_splat_keyword(&self, node: Node) -> PyNode {
        let inner = self.named(node).into_iter().next().unwrap_or(node);
        let value = self.translate_expr(inner);
        pynode(
            Kind::Keyword { starstar: true },
            Some(self.line(node)),
            Some(self.end(node)),
            vec![value],
        )
    }

    // ------------------------------------------------------------ patterns

    /// Assignment/for/with/delete targets.
    pub fn translate_pattern(&self, node: Node, ctx: Ctx) -> PyNode {
        match node.kind() {
            "identifier" | "keyword_identifier" => pynode(
                Kind::Name {
                    id: self.text(node),
                    ctx,
                },
                Some(self.line(node)),
                Some(self.end(node)),
                vec![],
            ),
            "tuple_pattern" | "tuple" => {
                let elems = self.named(node);
                let has_comma = self.all_children(node).iter().any(|c| c.kind() == ",");
                if elems.len() == 1 && !has_comma {
                    // `(q)` is just `q` in CPython's ast (no Tuple node).
                    return self.translate_pattern(elems[0], ctx);
                }
                let children: Vec<PyNode> = elems
                    .iter()
                    .map(|e| self.translate_pattern(*e, ctx))
                    .collect();
                pynode(
                    Kind::Tuple { ctx },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "list_pattern" | "list" => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|e| self.translate_pattern(*e, ctx))
                    .collect();
                pynode(
                    Kind::List { ctx },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "pattern_list" | "expression_list" => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|e| self.translate_pattern(*e, ctx))
                    .collect();
                pynode(
                    Kind::Tuple { ctx },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "list_splat_pattern" | "list_splat" => {
                let inner = self.named(node)[0];
                let child = self.translate_pattern(inner, ctx);
                pynode(
                    Kind::Starred { ctx },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    vec![child],
                )
            }
            "attribute" => {
                let attr = self
                    .field_node(node, "attribute")
                    .map(|a| self.text(a))
                    .unwrap_or_default();
                let obj = self.translate_expr(self.field_node(node, "object").unwrap());
                pynode(
                    Kind::Attribute { attr, ctx },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    vec![obj],
                )
            }
            "subscript" => {
                let value = self.translate_expr(self.field_node(node, "value").unwrap());
                let mut children = vec![value];
                children.push(self.translate_slice_fields(node));
                pynode(
                    Kind::Subscript { ctx },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "parenthesized_expression" => {
                let inner = self.named(node)[0];
                self.translate_pattern(inner, ctx)
            }
            "as_pattern" => {
                let inner = self.named(node)[0];
                self.translate_pattern(inner, ctx)
            }
            _ => self.translate_expr(node),
        }
    }

    /// One `slice` node's slots: children split on the `:` tokens, each
    /// part holding zero or one bound expression (`a[::2]` has two empty
    /// slots). Missing bounds become `NoneLit`, mirroring `ast.dump`'s
    /// `Slice(lower, upper, step)` with skipped `None`s.
    fn translate_slice(&self, node: Node) -> PyNode {
        let mut kids = node.walk();
        let all: Vec<Node> = node.children(&mut kids).collect();
        let mut parts: Vec<Vec<Node>> = vec![vec![]];
        for c in all {
            if !c.is_named() && c.kind() == ":" {
                parts.push(vec![]);
            } else if c.is_named() {
                let last = parts.len() - 1;
                parts[last].push(c);
            }
        }
        while parts.len() < 3 {
            parts.push(vec![]);
        }
        let mut children = vec![];
        for part in parts.into_iter().take(3) {
            match part.as_slice() {
                [] => children.push(self.none_lit(node)),
                [e] => children.push(self.translate_expr(*e)),
                // Unreachable for valid syntax: keep the traversal total.
                many => {
                    let cs: Vec<PyNode> =
                        many.iter().map(|e| self.translate_expr(*e)).collect();
                    children.push(pynode(
                        Kind::Tuple { ctx: Ctx::Load },
                        Some(self.line(node)),
                        Some(self.end(node)),
                        cs,
                    ));
                }
            }
        }
        pynode(
            Kind::Generic { op: "Slice" },
            Some(self.line(node)),
            Some(self.end(node)),
            children,
        )
    }

    fn translate_slice_fields(&self, node: Node) -> PyNode {
        let subs = self.field_nodes(node, "subscript");
        let subs = if subs.is_empty() {
            self.named(node)
        } else {
            subs
        };
        let slot = |s: Node| {
            if s.kind() == "slice" {
                self.translate_slice(s)
            } else {
                self.translate_expr(s)
            }
        };
        if subs.len() == 1 {
            slot(subs[0])
        } else {
            let children: Vec<PyNode> = subs.iter().map(|s| slot(*s)).collect();
            let (l, e) = (
                subs.first().map(|s| self.line(*s)),
                subs.last().map(|s| self.end(*s)),
            );
            pynode(Kind::Tuple { ctx: Ctx::Load }, l, e, children)
        }
    }

    /// `match` case patterns. Capture names are CPython strings, not Name
    /// nodes, so they must not become refs.
    fn push_keyword_pattern(
        &self,
        kwd_attrs: &mut Vec<String>,
        kwds: &mut Vec<PyNode>,
        node: Node,
    ) {
        // `keyword_pattern(attr, value)`: the attribute name is a CPython
        // string, the value a positional slot of the keyword section.
        let inner = self.named(node);
        if let Some(attr) = inner.first() {
            kwd_attrs.push(self.text(*attr));
        }
        if inner.len() >= 2 {
            kwds.push(self.translate_match_pattern(inner[1]));
        }
    }

    fn translate_match_pattern(&self, node: Node) -> PyNode {
        match node.kind() {
            "case_pattern" => {
                let inner = self.named(node);
                if inner.is_empty() {
                    // `case _`: the wildcard is an anonymous token with no
                    // named children — CPython's bare `MatchAs()`.
                    return pynode(
                        Kind::MatchAs { name: None },
                        Some(self.line(node)),
                        Some(self.end(node)),
                        vec![],
                    );
                }
                if inner.len() == 1 {
                    // A leading `-`/`+` with a single literal is
                    // `MatchValue(UnaryOp(...))`, not the bare literal.
                    if let Some(sign) = self.case_sign(node) {
                        let operand = self.match_literal(inner[0]);
                        let operand = pynode(
                            Kind::UnaryOp { op: sign },
                            Some(self.line(node)),
                            Some(self.end(node)),
                            vec![operand],
                        );
                        return pynode(
                            Kind::Generic { op: "MatchValue" },
                            Some(self.line(node)),
                            Some(self.end(node)),
                            vec![operand],
                        );
                    }
                    self.translate_match_pattern(inner[0])
                } else {
                    // comma-separated cases (rare): keep a sequence wrapper
                    let children: Vec<PyNode> = inner
                        .iter()
                        .map(|c| self.translate_match_pattern(*c))
                        .collect();
                    pynode(
                        Kind::Generic { op: "MatchSequence" },
                        Some(self.line(node)),
                        Some(self.end(node)),
                        children,
                    )
                }
            }
            "as_pattern" => {
                // MatchAs(pattern?, name?): only the pattern has children;
                // the name is a CPython string carried on the kind.
                let inner = self.named(node);
                let mut children: Vec<PyNode> = vec![];
                let mut name: Option<String> = None;
                if let Some(first) = inner.first() {
                    children.push(self.translate_match_pattern(*first));
                }
                if let Some(alias) = self.field_node(node, "alias") {
                    name = self
                        .named(alias)
                        .into_iter()
                        .next()
                        .map(|id| self.text(id));
                } else if inner.len() > 1 {
                    name = Some(self.text(inner[1]));
                }
                // `C() as _`… cannot happen; `case _` never builds as_pattern.
                pynode(
                    Kind::MatchAs { name },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "union_pattern" => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_match_pattern(*c))
                    .collect();
                pynode(
                    Kind::Generic { op: "MatchOr" },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "list_pattern" | "tuple_pattern" => {
                // MatchSequence: single-element parens without comma are a
                // parenthesized pattern, not a sequence of one — CPython
                // still sees a sequence for `(x,)` and the bare pattern for
                // `(x)`.
                let elems = self.named(node);
                let has_comma = node.kind() == "tuple_pattern"
                    && self.all_children(node).iter().any(|c| c.kind() == ",");
                if node.kind() == "tuple_pattern" && elems.len() == 1 && !has_comma {
                    return self.translate_match_pattern(elems[0]);
                }
                let mut children: Vec<PyNode> = vec![];
                for e in &elems {
                    if e.kind() == "splat_pattern" {
                        children.push(self.translate_match_star(*e));
                    } else {
                        children.push(self.translate_match_pattern(*e));
                    }
                }
                pynode(
                    Kind::Generic { op: "MatchSequence" },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "dict_pattern" => {
                // MatchMapping(keys, patterns, rest): keys first, then the
                // value patterns, like CPython's field order.
                let kids = self.all_children(node);
                let mut keys: Vec<PyNode> = vec![];
                let mut pats: Vec<PyNode> = vec![];
                let mut rest: Option<String> = None;
                for (i, c) in kids.iter().enumerate() {
                    if !c.is_named() || c.kind() == "comment" {
                        continue;
                    }
                    match c.kind() {
                        "splat_pattern" => {
                            rest = self
                                .named(*c)
                                .into_iter()
                                .next()
                                .map(|id| self.text(id));
                        }
                        _ => match node.field_name_for_child(i as u32) {
                            Some("key") => keys.push(self.translate_match_key(*c)),
                            Some("value") => pats.push(self.translate_match_pattern(*c)),
                            _ => {}
                        },
                    }
                }
                let nkeys = keys.len();
                keys.extend(pats);
                pynode(
                    Kind::MatchMapping { keys: nkeys, rest },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    keys,
                )
            }
            "class_pattern" => {
                // MatchClass(cls, patterns…, kwd_attrs, kwd_patterns…): the
                // keyword attribute names are CPython strings. `npos`
                // counts positional patterns only: `cls` (the dotted
                // name) is children[0] but not a pattern (T-RUST-19L:
                // counting it made `dump_node` slice past the end).
                let mut children: Vec<PyNode> = vec![];
                let mut kwd_attrs: Vec<String> = vec![];
                let mut kwds: Vec<PyNode> = vec![];
                let mut npos = 0usize;
                for c in self.named(node) {
                    match c.kind() {
                        "dotted_name" => children.push(self.translate_dotted_value(c)),
                        "keyword_pattern" => {
                            self.push_keyword_pattern(&mut kwd_attrs, &mut kwds, c);
                        }
                        "case_pattern" => {
                            let inner = self.named(c);
                            if inner.len() == 1 && inner[0].kind() == "keyword_pattern" {
                                // `case C(a, b=c)`: the keyword pattern
                                // arrives wrapped in a `case_pattern` — it
                                // belongs to the keyword slots, not to the
                                // positional count (T-RUST-19L).
                                self.push_keyword_pattern(&mut kwd_attrs, &mut kwds, inner[0]);
                            } else {
                                children.push(self.translate_match_pattern(c));
                                npos += 1;
                            }
                        }
                        "splat_pattern" => {
                            children.push(self.translate_match_star(c));
                            npos += 1;
                        }
                        _ => {}
                    }
                }
                children.extend(kwds);
                pynode(
                    Kind::MatchClass {
                        npos,
                        kwd_attrs,
                    },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "keyword_pattern" => {
                let inner = self.named(node);
                if inner.len() >= 2 {
                    self.translate_match_pattern(inner[1])
                } else {
                    self.match_literal(node)
                }
            }
            "splat_pattern" => self.translate_match_star(node),
            "dotted_name" => self.translate_dotted_pattern(node),
            "_" => pynode(
                Kind::MatchAs { name: None },
                Some(self.line(node)),
                Some(self.end(node)),
                vec![],
            ),
            _ => {
                // Literals (string/number/true/false/none/complex):
                // MatchValue/MatchSingleton leaves. A wrapped literal may
                // still contain an f-string interpolation in theory; plain
                // strings are leaves.
                if node.kind() == "string" || node.kind() == "concatenated_string" {
                    let value = self.translate_string(node);
                    pynode(
                        Kind::Generic { op: "MatchValue" },
                        Some(self.line(node)),
                        Some(self.end(node)),
                        vec![value],
                    )
                } else {
                    self.match_literal(node)
                }
            }
        }
    }

    /// `case *rest`: `MatchStar(name)`.
    fn translate_match_star(&self, node: Node) -> PyNode {
        let name = self
            .named(node)
            .into_iter()
            .next()
            .map(|id| self.text(id))
            .unwrap_or_default();
        pynode(
            Kind::MatchStar { name },
            Some(self.line(node)),
            Some(self.end(node)),
            vec![],
        )
    }

    /// A leading `-`/`+` on a single-literal `case_pattern`: the CPython
    /// unary operator, else `None`.
    fn case_sign(&self, node: Node) -> Option<&'static str> {
        let mut cur = node.walk();
        for c in node.children(&mut cur) {
            if c.is_named() {
                continue;
            }
            match c.kind() {
                "-" => return Some("USub"),
                "+" => return Some("UAdd"),
                _ => {}
            }
        }
        None
    }

    fn translate_match_key(&self, node: Node) -> PyNode {
        // Mapping keys are value expressions in CPython.
        match node.kind() {
            "dotted_name" => self.translate_dotted_value(node),
            _ => self.translate_expr(node),
        }
    }

    /// `a.b.C` as a value: nested Attributes ending in a Name Load.
    fn translate_dotted_value(&self, node: Node) -> PyNode {
        let ids: Vec<Node> = self.named(node);
        let mut cur = {
            let first = ids[0];
            pynode(
                Kind::Name {
                    id: self.text(first),
                    ctx: Ctx::Load,
                },
                Some(self.line(first)),
                Some(self.end(first)),
                vec![],
            )
        };
        for id in &ids[1..] {
            let line = cur.line;
            cur = pynode(
                Kind::Attribute {
                    attr: self.text(*id),
                    ctx: Ctx::Load,
                },
                line,
                Some(self.end(*id)),
                vec![cur],
            );
        }
        cur
    }

    fn translate_dotted_pattern(&self, node: Node) -> PyNode {
        let ids = self.named(node);
        if ids.len() == 1 {
            // A bare name in a pattern is a capture (MatchAs), not a value.
            // `_` is the wildcard: no name at all.
            let text = self.text(ids[0]);
            let name = if text == "_" {
                None
            } else {
                Some(text)
            };
            pynode(
                Kind::MatchAs { name },
                Some(self.line(node)),
                Some(self.end(node)),
                vec![],
            )
        } else {
            // MatchValue wrapping the attribute chain: the chain itself is
            // what carries refs, so no extra wrapper node beyond it.
            let chain = self.translate_dotted_value(node);
            pynode(
                Kind::Generic { op: "MatchValue" },
                Some(self.line(node)),
                Some(self.end(node)),
                vec![chain],
            )
        }
    }

    // ----------------------------------------------------------- expressions

    /// Right-hand sides and `_expressions` slots: an `expression_list` is a
    /// CPython Tuple.
    pub fn translate_exprs(&self, node: Node) -> PyNode {
        match node.kind() {
            "expression_list" | "pattern_list" => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_expr(*c))
                    .collect();
                pynode(
                    Kind::Tuple { ctx: Ctx::Load },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            _ => self.translate_expr(node),
        }
    }

    pub fn translate_expr(&self, node: Node) -> PyNode {
        match node.kind() {
            "identifier" | "keyword_identifier" => pynode(
                Kind::Name {
                    id: self.text(node),
                    ctx: Ctx::Load,
                },
                Some(self.line(node)),
                Some(self.end(node)),
                vec![],
            ),
            "attribute" => {
                let attr = self
                    .field_node(node, "attribute")
                    .map(|a| self.text(a))
                    .unwrap_or_default();
                let obj = self.translate_expr(self.field_node(node, "object").unwrap());
                pynode(
                    Kind::Attribute {
                        attr,
                        ctx: Ctx::Load,
                    },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    vec![obj],
                )
            }
            "parenthesized_expression" => {
                let inner = self.named(node);
                if inner.len() == 1 {
                    self.translate_expr(inner[0])
                } else {
                    // Unreachable for valid syntax (multi-element parens are
                    // a `tuple` node): keep the traversal total.
                    let children: Vec<PyNode> = inner
                        .iter()
                        .map(|c| self.translate_expr(*c))
                        .collect();
                    pynode(
                        Kind::Tuple { ctx: Ctx::Load },
                        Some(self.line(node)),
                        Some(self.end(node)),
                        children,
                    )
                }
            }
            "expression_list" | "pattern_list" => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_expr(*c))
                    .collect();
                pynode(
                    Kind::Tuple { ctx: Ctx::Load },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "tuple" => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_expr(*c))
                    .collect();
                pynode(
                    Kind::Tuple { ctx: Ctx::Load },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "tuple_pattern" => {
                let elems = self.named(node);
                let has_comma = self.all_children(node).iter().any(|c| c.kind() == ",");
                if elems.len() == 1 && !has_comma {
                    return self.translate_expr(elems[0]);
                }
                let children: Vec<PyNode> = elems.iter().map(|c| self.translate_expr(*c)).collect();
                pynode(
                    Kind::Tuple { ctx: Ctx::Load },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "list" | "list_pattern" => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_expr(*c))
                    .collect();
                pynode(
                    Kind::List { ctx: Ctx::Load },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "dictionary" => {
                let mut keys: Vec<PyNode> = vec![];
                let mut values: Vec<PyNode> = vec![];
                for c in self.named(node) {
                    match c.kind() {
                        "pair" => {
                            if let Some(k) = self.field_node(c, "key") {
                                keys.push(self.translate_expr(k));
                            }
                            if let Some(v) = self.field_node(c, "value") {
                                values.push(self.translate_expr(v));
                            }
                        }
                        "dictionary_splat" => {
                            // `**e`: a missing key (`None` in the dump).
                            keys.push(self.none_lit(c));
                            if let Some(inner) = self.named(c).into_iter().next() {
                                values.push(self.translate_expr(inner));
                            }
                        }
                        _ => {}
                    }
                }
                let nkeys = keys.len();
                keys.extend(values);
                pynode(
                    Kind::Dict { keys: nkeys },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    keys,
                )
            }
            "pair" => {
                let mut children = vec![];
                if let Some(k) = self.field_node(node, "key") {
                    children.push(self.translate_expr(k));
                }
                if let Some(v) = self.field_node(node, "value") {
                    children.push(self.translate_expr(v));
                }
                pynode(
                    Kind::Generic { op: "Pair" },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "list_splat" | "list_splat_pattern" => {
                let inner = self.named(node)[0];
                let child = self.translate_expr(inner);
                pynode(
                    Kind::Starred { ctx: Ctx::Load },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    vec![child],
                )
            }
            "dictionary_splat" => {
                let inner = self.named(node).into_iter().next().unwrap_or(node);
                let child = self.translate_expr(inner);
                pynode(
                    Kind::Generic { op: "DictionarySplat" },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    vec![child],
                )
            }
            "call" => self.translate_call(node),
            "keyword_argument" => self.translate_keyword(node),
            "subscript" => {
                let value = self.translate_expr(self.field_node(node, "value").unwrap());
                let mut children = vec![value];
                children.push(self.translate_slice_fields(node));
                pynode(
                    Kind::Subscript { ctx: Ctx::Load },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "slice" => self.translate_slice(node),
            "conditional_expression" => {
                // CPython IfExp fields: test, body, orelse — source order is
                // body, test, orelse.
                let named = self.named(node);
                let (body, test, orelse) = (named[0], named[1], named[2]);
                let children = vec![
                    self.translate_expr(test),
                    self.translate_expr(body),
                    self.translate_expr(orelse),
                ];
                pynode(
                    Kind::Generic { op: "IfExp" },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "boolean_operator" => {
                let op_text = self
                    .field_any(node, "operator")
                    .map(|o| self.text(o))
                    .unwrap_or_default();
                let op = if op_text == "or" { "Or" } else { "And" };
                let mut flat: Vec<Node> = vec![];
                self.flatten_bool(node, &op_text, &mut flat);
                let children: Vec<PyNode> = flat.iter().map(|c| self.translate_expr(*c)).collect();
                pynode(
                    Kind::BoolOp { op },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "binary_operator" => {
                let left = self.translate_expr(self.field_node(node, "left").unwrap());
                let right = self.translate_expr(self.field_node(node, "right").unwrap());
                let op = self
                    .field_any(node, "operator")
                    .map(|o| bin_op(self.text(o).as_str()))
                    .unwrap_or("Add");
                pynode(
                    Kind::BinOp { op },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    vec![left, right],
                )
            }
            "unary_operator" => {
                let operand = self.named(node).into_iter().next().unwrap_or(node);
                let op = self
                    .all_children(node)
                    .iter()
                    .find(|c| !c.is_named())
                    .map(|c| unary_op(self.text(*c).as_str()))
                    .unwrap_or("USub");
                pynode(
                    Kind::UnaryOp { op },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    vec![self.translate_expr(operand)],
                )
            }
            "not_operator" => {
                let operand = self.named(node).into_iter().next().unwrap_or(node);
                pynode(
                    Kind::UnaryOp { op: "Not" },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    vec![self.translate_expr(operand)],
                )
            }
            "comparison_operator" => {
                // CPython Compare fields: left, ops, comparators. The
                // operators are the anonymous children (`>` or a folded
                // `is not` node); operands are the named ones.
                let mut children = vec![];
                let mut ops: Vec<&'static str> = vec![];
                let mut cur = node.walk();
                for c in node.children(&mut cur) {
                    if c.is_named() {
                        children.push(self.translate_expr(c));
                    } else if !matches!(c.kind(), "," | "(" | ")" | "[" | "]") {
                        let t = self.text(c);
                        if !t.is_empty() {
                            ops.push(cmp_op(t.as_str()));
                        }
                    }
                }
                // Unreachable for valid syntax (one operator per pair):
                // pad so the dump keeps its shape.
                while ops.len() + 1 < children.len() {
                    ops.push("Eq");
                }
                pynode(
                    Kind::Compare { ops },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "lambda" => {
                let arguments = self.translate_parameters(self.field_node(node, "parameters"));
                let body = self.translate_expr(self.field_node(node, "body").unwrap());
                pynode(
                    Kind::Lambda,
                    Some(self.line(node)),
                    Some(self.end(node)),
                    vec![arguments, body],
                )
            }
            "named_expression" => {
                let target_node = self.field_node(node, "name").unwrap();
                let target = pynode(
                    Kind::Name {
                        id: self.text(target_node),
                        ctx: Ctx::Store,
                    },
                    Some(self.line(target_node)),
                    Some(self.end(target_node)),
                    vec![],
                );
                let value = self.translate_expr(self.field_node(node, "value").unwrap());
                pynode(
                    Kind::Generic { op: "NamedExpr" },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    vec![target, value],
                )
            }
            "await" => {
                let value = self.named(node).into_iter().next().unwrap_or(node);
                pynode(
                    Kind::Generic { op: "Await" },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    vec![self.translate_expr(value)],
                )
            }
            "set" => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_expr(*c))
                    .collect();
                pynode(
                    Kind::Generic { op: "Set" },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "list_comprehension" => self.translate_comprehension(node, Kind::ListComp),
            "set_comprehension" => self.translate_comprehension(node, Kind::SetComp),
            "dictionary_comprehension" => self.translate_comprehension(node, Kind::DictComp),
            "generator_expression" => self.translate_comprehension(node, Kind::GeneratorExp),
            "string" => self.translate_string(node),
            "concatenated_string" => {
                // Implicit concatenation merges into one literal: plain
                // parts vanish (one Constant), f-string parts merge into one
                // JoinedStr with their segments in order. Adjacent literal
                // runs across the boundary fuse into one Constant, like
                // CPython (`"…never " "rules out."` is one Constant). Any
                // `f` part forces `JoinedStr`, even with zero
                // interpolations (`f"abc" "def"` stays a `JoinedStr`).
                let mut segments: Vec<PyNode> = vec![];
                let mut interps = 0;
                let mut any_f = false;
                for c in self.named(node) {
                    if c.kind() == "string" {
                        any_f |= is_fstring(&self.text(c));
                        let (segs, n) = self.string_segments(c);
                        interps += n;
                        for s in segs {
                            if matches!(s.kind, Kind::Constant { .. })
                                && matches!(
                                    segments.last().map(|p| &p.kind),
                                    Some(Kind::Constant { .. })
                                )
                            {
                                continue;
                            }
                            segments.push(s);
                        }
                    }
                }
                if interps == 0 && !any_f {
                    self.constant(node, !is_bytes_literal(&self.text(node)))
                } else {
                    pynode(
                        Kind::Generic { op: "JoinedStr" },
                        Some(self.line(node)),
                        Some(self.end(node)),
                        segments,
                    )
                }
            }
            "yield" => {
                let value = self
                    .named(node)
                    .into_iter()
                    .next()
                    .map(|c| self.translate_exprs(c));
                let from = self.all_children(node).iter().any(|c| c.kind() == "from");
                let op = if from { "YieldFrom" } else { "Yield" };
                pynode(
                    Kind::Generic { op },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    value.into_iter().collect(),
                )
            }
            "as_pattern" => {
                // Only with/except contexts use this in expressions; callers
                // there unwrap it before reaching translate_expr. Fallback:
                // keep just the context expression.
                let inner = self.named(node);
                if let Some(first) = inner.first() {
                    self.translate_expr(*first)
                } else {
                    self.constant(node, false)
                }
            }
            "type" => self.translate_type(node),
            "generic_type" => {
                // `list[int]`: a Subscript over the type arguments.
                let named = self.named(node);
                let base = self.translate_expr(named[0]);
                let mut slice_children: Vec<PyNode> = vec![];
                if named.len() > 1 {
                    let tp = named[1];
                    for t in self.named(tp) {
                        slice_children.push(self.translate_type(t));
                    }
                }
                let slice = if slice_children.len() == 1 {
                    slice_children.into_iter().next().unwrap()
                } else {
                    let (l, e) = (
                        slice_children.first().and_then(|c| c.line),
                        slice_children.last().and_then(|c| c.end),
                    );
                    pynode(Kind::Tuple { ctx: Ctx::Load }, l, e, slice_children)
                };
                pynode(
                    Kind::Subscript { ctx: Ctx::Load },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    vec![base, slice],
                )
            }
            "union_type" => {
                // `X | Y`: left-associative BinOp over the operands.
                let mut operands = self.named(node).into_iter().map(|c| self.translate_type(c));
                let Some(mut acc) = operands.next() else {
                    return self.constant(node, false);
                };
                for rhs in operands {
                    acc = pynode(
                        Kind::BinOp { op: "BitOr" },
                        Some(self.line(node)),
                        Some(self.end(node)),
                        vec![
                            acc,
                            rhs,
                        ],
                    );
                }
                acc
            }
            "constrained_type" => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_type(*c))
                    .collect();
                pynode(
                    Kind::Generic { op: "ConstrainedType" },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "member_type" => {
                // `a.b` inside an annotation: an Attribute chain of Loads.
                let ids: Vec<Node> = self
                    .named(node)
                    .into_iter()
                    .filter(|c| c.kind() == "identifier")
                    .collect();
                if ids.is_empty() {
                    return self.constant(node, false);
                }
                let mut cur = pynode(
                    Kind::Name {
                        id: self.text(ids[0]),
                        ctx: Ctx::Load,
                    },
                    Some(self.line(ids[0])),
                    Some(self.end(ids[0])),
                    vec![],
                );
                for id in &ids[1..] {
                    let line = cur.line;
                    cur = pynode(
                        Kind::Attribute {
                            attr: self.text(*id),
                            ctx: Ctx::Load,
                        },
                        line,
                        Some(self.end(*id)),
                        vec![cur],
                    );
                }
                cur
            }
            "splat_type" => {
                let first = self.named(node)[0];
                let child = self.translate_expr(first);
                pynode(
                    Kind::Starred { ctx: Ctx::Load },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    vec![child],
                )
            }
            "type_parameter" => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_type(*c))
                    .collect();
                pynode(
                    Kind::Generic { op: "TypeParameter" },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "integer" | "float" | "ellipsis" => self.constant(node, false),
            "true" | "false" | "none" => self.constant(node, false),
            _ => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_expr(*c))
                    .collect();
                pynode(
                    Kind::Generic { op: "Generic" },
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
        }
    }

    fn translate_call(&self, node: Node) -> PyNode {
        let func = self.translate_expr(self.field_node(node, "function").unwrap());
        let mut positional: Vec<PyNode> = vec![];
        let mut keywords: Vec<PyNode> = vec![];
        if let Some(args_node) = self.field_node(node, "arguments") {
            if args_node.kind() == "generator_expression" {
                positional.push(self.translate_comprehension(args_node, Kind::GeneratorExp));
            } else {
                for c in self.named(args_node) {
                    match c.kind() {
                        "keyword_argument" => keywords.push(self.translate_keyword(c)),
                        "dictionary_splat" => keywords.push(self.translate_dict_splat_keyword(c)),
                        _ => positional.push(self.translate_expr(c)),
                    }
                }
            }
        }
        let mut children = vec![func];
        children.extend(positional);
        children.extend(keywords);
        pynode(
            Kind::Call,
            Some(self.line(node)),
            Some(self.end(node)),
            children,
        )
    }

    fn flatten_bool<'t>(&'t self, node: Node<'t>, op: &str, out: &mut Vec<Node<'t>>) {
        if node.kind() == "boolean_operator" {
            let node_op = self
                .field_any(node, "operator")
                .map(|o| self.text(o))
                .unwrap_or_default();
            if node_op == op {
                if let Some(left) = self.field_node(node, "left") {
                    self.flatten_bool(left, op, out);
                }
                if let Some(right) = self.field_node(node, "right") {
                    self.flatten_bool(right, op, out);
                }
                return;
            }
        }
        out.push(node);
    }

    fn translate_comprehension(&self, node: Node, kind: Kind) -> PyNode {
        let is_dict = matches!(kind, Kind::DictComp);
        let mut children: Vec<PyNode> = vec![];
        let body = self.field_node(node, "body").unwrap();
        if is_dict {
            // body is a pair node
            if let Some(k) = self.field_node(body, "key") {
                children.push(self.translate_expr(k));
            }
            if let Some(v) = self.field_node(body, "value") {
                children.push(self.translate_expr(v));
            }
        } else {
            children.push(self.translate_expr(body));
        }
        let clauses: Vec<Node> = self
            .named(node)
            .into_iter()
            .filter(|c| c.kind() == "for_in_clause" || c.kind() == "if_clause")
            .collect();
        children.extend(self.translate_generators(&clauses));
        pynode(kind, Some(self.line(node)), Some(self.end(node)), children)
    }

    fn translate_generators(&self, clauses: &[Node]) -> Vec<PyNode> {
        let mut out: Vec<PyNode> = vec![];
        let mut current: Option<(Vec<PyNode>, bool)> = None; // (target, iter, ifs…), is_async
        let flush = |current: &mut Option<(Vec<PyNode>, bool)>, out: &mut Vec<PyNode>| {
            if let Some((kids, is_async)) = current.take() {
                out.push(pynode(
                    Kind::Comprehension { is_async },
                    None,
                    None,
                    kids,
                ));
            }
        };
        for clause in clauses {
            if clause.kind() == "for_in_clause" {
                flush(&mut current, &mut out);
                let target =
                    self.translate_pattern(self.field_node(*clause, "left").unwrap(), Ctx::Store);
                let iter = self.translate_iter(*clause);
                let is_async = self
                    .all_children(*clause)
                    .iter()
                    .any(|c| c.kind() == "async");
                current = Some((vec![target, iter], is_async));
            } else if clause.kind() == "if_clause" {
                if let Some(expr) = self.named(*clause).into_iter().next() {
                    if let Some((kids, _)) = current.as_mut() {
                        kids.push(self.translate_expr(expr));
                    }
                }
            }
        }
        flush(&mut current, &mut out);
        out
    }

    /// Segments of one `string` node in source order: a `Constant` marker
    /// for every non-empty literal run, a `FormattedValue` per
    /// interpolation. CPython's `JoinedStr` keeps only non-empty literals,
    /// so the count matches the oracle's exactly.
    fn string_segments(&self, node: Node) -> (Vec<PyNode>, usize) {
        let mut segments: Vec<PyNode> = vec![];
        let mut interps = 0;
        for c in self.named(node) {
            match c.kind() {
                "string_content" => {
                    // Empty runs (e.g. the ghost between `}{`) leave no
                    // `Constant` in CPython's `JoinedStr`.
                    if !self.text(c).is_empty() {
                        segments.push(self.constant(c, true));
                    }
                }
                "interpolation" => {
                    interps += 1;
                    segments.push(self.translate_interpolation(c));
                }
                _ => {}
            }
        }
        (segments, interps)
    }

    /// Push a literal-run marker unless it would sit next to another one:
    /// implicit concatenation (`"…never " "rules out."`) and adjacent
    /// format-spec gaps merge into a single `Constant`, like CPython.
    fn push_literal(&self, segments: &mut Vec<PyNode>, node: Node) {
        let consecutive = matches!(
            segments.last().map(|s| &s.kind),
            Some(Kind::Constant { .. })
        );
        if !consecutive {
            segments.push(self.constant(node, true));
        }
    }

    /// `!s`/`!r`/`!a` on an interpolation, else -1.
    fn conversion_of(&self, node: Node) -> i32 {
        let mut cur = node.walk();
        for c in node.children(&mut cur) {
            if c.kind() == "type_conversion" {
                let t = self.text(c);
                return match t.as_str() {
                    "!s" => 115,
                    "!r" => 114,
                    "!a" => 97,
                    _ => -1,
                };
            }
        }
        -1
    }

    fn translate_interpolation(&self, node: Node) -> PyNode {
        let conversion = self.conversion_of(node);
        let mut children: Vec<PyNode> = vec![];
        if let Some(expr) = self.field_node(node, "expression") {
            children.push(self.translate_exprs(expr));
        } else if node.kind() == "format_expression" {
            // Nested interpolations inside a format specifier are aliased
            // `format_expression`, not `interpolation`.
            if let Some(expr) = self.named(node).into_iter().next() {
                children.push(self.translate_exprs(expr));
            }
        }
        if let Some(fmt) = self.field_node(node, "format_specifier") {
            children.push(self.translate_format_spec(fmt));
        }
        pynode(
            Kind::FormattedValue { conversion },
            Some(self.line(node)),
            Some(self.end(node)),
            children,
        )
    }

    /// A `:…` format specifier: a `JoinedStr` over the literal runs and the
    /// nested interpolations (`format_expression` nodes) in source order.
    /// The grammar folds short literals (`>10`, `>`) into the punctuation,
    /// so literal runs are recovered from the source gaps between the
    /// children — exactly the spans CPython parses as `Constant`s.
    fn translate_format_spec(&self, node: Node) -> PyNode {
        let src = self.src.as_bytes();
        let mut segments: Vec<PyNode> = vec![];
        let mut cursor = node.start_byte();
        let mut cur = node.walk();
        let children: Vec<Node> = node.children(&mut cur).collect();
        for c in &children {
            match c.kind() {
                "format_expression" => {
                    if cursor < c.start_byte() && !src[cursor..c.start_byte()].is_empty() {
                        self.push_literal(&mut segments, node);
                    }
                    segments.push(self.translate_interpolation(*c));
                    cursor = c.end_byte();
                }
                "string_content" => {
                    if cursor < c.start_byte() && !src[cursor..c.start_byte()].is_empty() {
                        self.push_literal(&mut segments, node);
                    }
                    if !self.text(*c).is_empty() {
                        self.push_literal(&mut segments, node);
                    }
                    cursor = c.end_byte();
                }
                _ if !c.is_named() => {
                    // The leading `:` (and any other punctuation): advance
                    // past it; the literal text lives in the gaps.
                    if cursor < c.end_byte() {
                        cursor = c.end_byte();
                    }
                }
                _ => {
                    cursor = cursor.max(c.end_byte());
                }
            }
        }
        if cursor < node.end_byte() && !src[cursor..node.end_byte()].is_empty() {
            self.push_literal(&mut segments, node);
        }
        pynode(
            Kind::Generic { op: "JoinedStr" },
            Some(self.line(node)),
            Some(self.end(node)),
            segments,
        )
    }

    fn translate_string(&self, node: Node) -> PyNode {
        let (segments, interps) = self.string_segments(node);
        // An `f"…"` prefix forces `JoinedStr` even with zero
        // interpolations (`f"abc"` → `JoinedStr([Constant])`, `f""` →
        // `JoinedStr([])`); plain strings collapse to one `Constant`.
        if interps == 0 && !is_fstring(&self.text(node)) {
            self.constant(node, !is_bytes_literal(&self.text(node)))
        } else {
            pynode(
                Kind::Generic { op: "JoinedStr" },
                Some(self.line(node)),
                Some(self.end(node)),
                segments,
            )
        }
    }

    pub fn translate_type(&self, node: Node) -> PyNode {
        if node.kind() == "type" {
            let named = self.named(node);
            if named.len() == 1 {
                return self.translate_expr(named[0]);
            }
            let children: Vec<PyNode> = named.iter().map(|c| self.translate_expr(*c)).collect();
            return pynode(
                Kind::Generic { op: "Type" },
                Some(self.line(node)),
                Some(self.end(node)),
                children,
            );
        }
        self.translate_expr(node)
    }
}

/// A `b"…"` literal has a `b` in its prefix; every other string prefix
/// (`r`, `u`, `f`, combinations) is a real `str`.
fn is_bytes_literal(text: &str) -> bool {
    let prefix: String = text.chars().take_while(|c| *c != '"' && *c != '\'').collect();
    prefix.chars().any(|c| c == 'b' || c == 'B')
}

/// An `f"…"` (or `F`, `fr`, `rf`…) prefix forces `JoinedStr` semantics,
/// even with zero interpolations.
fn is_fstring(text: &str) -> bool {
    let prefix: String = text.chars().take_while(|c| *c != '"' && *c != '\'').collect();
    prefix.chars().any(|c| c == 'f' || c == 'F')
}
