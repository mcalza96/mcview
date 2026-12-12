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
    },
    Class {
        name: String,
        decorators: Range<usize>,
    },
    Arguments {
        /// Every parameter name (posonly+args+vararg+kwonly+kwarg): the union
        /// `_own_bound` and `_bound_only_inside` both read.
        params: Vec<String>,
        /// Child indices of the *regular* defaults (not kw-only defaults):
        /// `_own_bound` pushes exactly `args.defaults` for a lambda.
        regular_defaults: Vec<usize>,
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
    Import {
        aliases: Vec<(String, Option<String>)>,
    },
    ImportFrom {
        aliases: Vec<(String, Option<String>)>,
    },
    Alias,
    If {
        body: Range<usize>,
        orelse: Range<usize>,
    },
    Try {
        body: Range<usize>,
        handlers: Range<usize>,
        orelse: Range<usize>,
    },
    /// `except*`: CPython's `TryStar` is not an `ast.Try`, so `_extract`'s
    /// branch pass never marks its lines. Kept distinct on purpose.
    TryStar,
    Match {
        cases: Range<usize>,
    },
    MatchCase {
        body: Range<usize>,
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
    Comprehension,
    Global {
        names: Vec<String>,
    },
    Nonlocal {
        names: Vec<String>,
    },
    Call,
    Keyword,
    Dict,
    Starred {
        ctx: Ctx,
    },
    Tuple {
        ctx: Ctx,
    },
    List {
        ctx: Ctx,
    },
    /// Any other CPython node (BinOp, Expr, Assign, Return, …): the fact
    /// algorithms only traverse these, so one kind is enough.
    Generic,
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

    fn leaf(&self, node: Node) -> PyNode {
        pynode(
            Kind::Generic,
            Some(self.line(node)),
            Some(self.end(node)),
            vec![],
        )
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
                let mut children = vec![
                    self.translate_pattern(self.field_node(node, "left").unwrap(), Ctx::Store),
                    self.translate_iter(node),
                ];
                let body = self.suite(self.field_node(node, "body").unwrap());
                children.extend(body);
                if let Some(else_node) = self.field_node(node, "alternative") {
                    children.extend(self.suite(self.field_node(else_node, "body").unwrap()));
                }
                pynode(
                    Kind::Generic,
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "while_statement" => {
                let mut children =
                    vec![self.translate_expr(self.field_node(node, "condition").unwrap())];
                children.extend(self.suite(self.field_node(node, "body").unwrap()));
                if let Some(else_node) = self.field_node(node, "alternative") {
                    children.extend(self.suite(self.field_node(else_node, "body").unwrap()));
                }
                pynode(
                    Kind::Generic,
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
                children.extend(self.suite(self.field_node(node, "body").unwrap()));
                pynode(
                    Kind::Generic,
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
                    Kind::Generic,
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
                    Kind::Generic,
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "raise_statement" | "assert_statement" => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_exprs(*c))
                    .collect();
                pynode(
                    Kind::Generic,
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "expression_statement" => self.translate_expr_statement(node),
            "type_alias_statement" => {
                // CPython 3.12 `type X = T`: TypeAlias(name=Name(Store), value).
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
                if let Some(right) = self.field_node(node, "right") {
                    children.push(self.translate_type(right));
                }
                pynode(
                    Kind::Generic,
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            _ => {
                // pass/break/continue and anything unhandled: leaf or generic
                // traversal over expression children.
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_expr(*c))
                    .collect();
                pynode(
                    Kind::Generic,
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
        pynode(Kind::Generic, None, None, children)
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
            Kind::TryStar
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
            children.push(pynode(Kind::Generic, l, e, inner));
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
            // Only the import list: dotted_name / aliased_import children of
            // the statement. For `import_from_statement` the module_name
            // field node (dotted_name / relative_import) must be skipped.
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
            Kind::ImportFrom { aliases }
        } else {
            Kind::Import { aliases }
        };
        pynode(kind, Some(self.line(node)), Some(self.end(node)), children)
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
                    return pynode(
                        Kind::Generic,
                        Some(self.line(c)),
                        Some(self.end(c)),
                        vec![target, value],
                    );
                }
                _ => {
                    let inner = self.translate_expr(c);
                    return pynode(
                        Kind::Generic,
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
            Kind::Generic,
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
            return pynode(
                Kind::Generic,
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
            Kind::Generic,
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
        pynode(
            Kind::Function {
                name,
                body: body_range,
                decorators: decorators_range,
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
        let dec_start = bases.len() + keywords.len() + body.len();
        let decorators_range = dec_start..dec_start + decorators.len();
        let mut children = bases;
        children.extend(keywords);
        children.extend(body);
        children.extend(decorators);
        children.extend(type_params);
        pynode(
            Kind::Class {
                name,
                decorators: decorators_range,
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
                let child = self.translate_type(c);
                out.push(pynode(
                    Kind::Generic,
                    Some(self.line(c)),
                    Some(self.end(c)),
                    vec![child],
                ));
            }
        }
        out
    }

    fn translate_parameters(&self, params: Option<Node>) -> PyNode {
        #[derive(PartialEq, Clone, Copy)]
        enum Cat {
            Posonly,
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
        let mut mode_posonly = true;
        let mut mode_kwonly = false;

        let Some(params) = params else {
            return pynode(
                Kind::Arguments {
                    params: vec![],
                    regular_defaults: vec![],
                },
                None,
                None,
                vec![],
            );
        };

        for p in self.named(params) {
            match p.kind() {
                "positional_separator" => {
                    mode_posonly = false;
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
            } else if mode_posonly {
                Cat::Posonly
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
                Cat::Posonly => {
                    posonly.push(arg_node);
                    if let Some(d) = default {
                        defaults.push(d);
                    }
                }
                Cat::Args => {
                    args.push(arg_node);
                    if let Some(d) = default {
                        defaults.push(d);
                    }
                }
            }
        }

        let mut children: Vec<PyNode> = vec![];
        children.extend(posonly);
        children.extend(args);
        if let Some(v) = vararg {
            children.push(v);
        }
        children.extend(kwonly);
        children.extend(kw_defaults);
        if let Some(k) = kwarg {
            children.push(k);
        }
        let defaults_start = children.len();
        let regular_defaults: Vec<usize> =
            (defaults_start..defaults_start + defaults.len()).collect();
        children.extend(defaults);
        pynode(
            Kind::Arguments {
                params: names,
                regular_defaults,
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
            Kind::Keyword,
            Some(line),
            Some(self.end(node)),
            value.into_iter().collect(),
        )
    }

    fn translate_dict_splat_keyword(&self, node: Node) -> PyNode {
        let inner = self.named(node).into_iter().next().unwrap_or(node);
        let value = self.translate_expr(inner);
        pynode(
            Kind::Keyword,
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
                    Kind::Generic,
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

    fn translate_slice_fields(&self, node: Node) -> PyNode {
        let subs = self.field_nodes(node, "subscript");
        if subs.len() == 1 {
            self.translate_expr(subs[0])
        } else {
            let children: Vec<PyNode> = subs.iter().map(|s| self.translate_expr(*s)).collect();
            let (l, e) = (
                subs.first().map(|s| self.line(*s)),
                subs.last().map(|s| self.end(*s)),
            );
            pynode(Kind::Tuple { ctx: Ctx::Load }, l, e, children)
        }
    }

    /// `match` case patterns. Capture names are CPython strings, not Name
    /// nodes, so they must not become refs.
    fn translate_match_pattern(&self, node: Node) -> PyNode {
        match node.kind() {
            "case_pattern" => {
                let inner = self.named(node);
                if inner.len() == 1 {
                    self.translate_match_pattern(inner[0])
                } else {
                    // comma-separated cases (rare): keep a sequence wrapper
                    let children: Vec<PyNode> = inner
                        .iter()
                        .map(|c| self.translate_match_pattern(*c))
                        .collect();
                    pynode(
                        Kind::Generic,
                        Some(self.line(node)),
                        Some(self.end(node)),
                        children,
                    )
                }
            }
            "as_pattern" => {
                // MatchAs(pattern, name): only the pattern has children.
                let inner = self.named(node);
                let children: Vec<PyNode> = inner
                    .iter()
                    .take(1)
                    .map(|c| self.translate_match_pattern(*c))
                    .collect();
                pynode(
                    Kind::Generic,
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
                    Kind::Generic,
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
                let children: Vec<PyNode> = elems
                    .iter()
                    .map(|c| self.translate_match_pattern(*c))
                    .collect();
                pynode(
                    Kind::Generic,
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
                for (i, c) in kids.iter().enumerate() {
                    if !c.is_named() || c.kind() == "comment" {
                        continue;
                    }
                    match c.kind() {
                        "splat_pattern" => {}
                        _ => match node.field_name_for_child(i as u32) {
                            Some("key") => keys.push(self.translate_match_key(*c)),
                            Some("value") => pats.push(self.translate_match_pattern(*c)),
                            _ => {}
                        },
                    }
                }
                keys.extend(pats);
                pynode(
                    Kind::Generic,
                    Some(self.line(node)),
                    Some(self.end(node)),
                    keys,
                )
            }
            "class_pattern" => {
                // MatchClass(cls, patterns…, kwd_patterns…): keyword
                // patterns lose their attribute name (a CPython string).
                let mut children: Vec<PyNode> = vec![];
                let mut kwds: Vec<PyNode> = vec![];
                for c in self.named(node) {
                    match c.kind() {
                        "dotted_name" => children.push(self.translate_dotted_value(c)),
                        "keyword_pattern" => {
                            let inner = self.named(c);
                            kwds.push(self.translate_match_pattern(inner[1]));
                        }
                        "case_pattern" => children.push(self.translate_match_pattern(c)),
                        _ => {}
                    }
                }
                children.extend(kwds);
                pynode(
                    Kind::Generic,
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
                    self.leaf(node)
                }
            }
            "splat_pattern" => self.leaf(node),
            "dotted_name" => self.translate_dotted_pattern(node),
            _ => {
                // Literals (string/number/true/false/none/complex) and `_`:
                // MatchValue/MatchSingleton leaves. A wrapped literal may
                // still contain an f-string interpolation in theory; plain
                // strings are leaves.
                if node.kind() == "string" || node.kind() == "concatenated_string" {
                    self.translate_string(node)
                } else {
                    self.leaf(node)
                }
            }
        }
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
            self.leaf(node)
        } else {
            // MatchValue wrapping the attribute chain: the chain itself is
            // what carries refs, so no extra wrapper node beyond it.
            self.translate_dotted_value(node)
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
                    self.leaf(node)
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
                            if let Some(inner) = self.named(c).into_iter().next() {
                                values.push(self.translate_expr(inner));
                            }
                        }
                        _ => {}
                    }
                }
                keys.extend(values);
                pynode(
                    Kind::Dict,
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
                    Kind::Generic,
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
                    Kind::Generic,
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
                    Kind::Generic,
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "slice" => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_expr(*c))
                    .collect();
                pynode(
                    Kind::Generic,
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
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
                    Kind::Generic,
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "boolean_operator" => {
                let op = self
                    .field_any(node, "operator")
                    .map(|o| self.text(o))
                    .unwrap_or_default();
                let mut flat: Vec<Node> = vec![];
                self.flatten_bool(node, &op, &mut flat);
                let children: Vec<PyNode> = flat.iter().map(|c| self.translate_expr(*c)).collect();
                pynode(
                    Kind::Generic,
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
                    Kind::Generic,
                    Some(self.line(node)),
                    Some(self.end(node)),
                    vec![target, value],
                )
            }
            "list_comprehension" => self.translate_comprehension(node, Kind::ListComp),
            "set_comprehension" => self.translate_comprehension(node, Kind::SetComp),
            "dictionary_comprehension" => self.translate_comprehension(node, Kind::DictComp),
            "generator_expression" => self.translate_comprehension(node, Kind::GeneratorExp),
            "string" => self.translate_string(node),
            "concatenated_string" => {
                let mut children: Vec<PyNode> = vec![];
                for c in self.named(node) {
                    if c.kind() == "string" {
                        children.extend(self.string_formatted_values(c));
                    }
                }
                if children.is_empty() {
                    self.leaf(node)
                } else {
                    pynode(
                        Kind::Generic,
                        Some(self.line(node)),
                        Some(self.end(node)),
                        children,
                    )
                }
            }
            "yield" => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_exprs(*c))
                    .collect();
                pynode(
                    Kind::Generic,
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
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
                    self.leaf(node)
                }
            }
            "type" => self.translate_type(node),
            "generic_type" => {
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
                    Kind::Generic,
                    Some(self.line(node)),
                    Some(self.end(node)),
                    vec![base, slice],
                )
            }
            "union_type" | "constrained_type" => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_type(*c))
                    .collect();
                pynode(
                    Kind::Generic,
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            "member_type" => {
                let first = self.named(node)[0];
                let obj = self.translate_type(first);
                pynode(
                    Kind::Generic,
                    Some(self.line(node)),
                    Some(self.end(node)),
                    vec![obj],
                )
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
                    Kind::Generic,
                    Some(self.line(node)),
                    Some(self.end(node)),
                    children,
                )
            }
            _ => {
                let children: Vec<PyNode> = self
                    .named(node)
                    .iter()
                    .map(|c| self.translate_expr(*c))
                    .collect();
                pynode(
                    Kind::Generic,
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
        let mut current: Vec<PyNode> = vec![]; // target, iter, ifs…
        for clause in clauses {
            if clause.kind() == "for_in_clause" {
                if !current.is_empty() {
                    out.push(pynode(
                        Kind::Comprehension,
                        None,
                        None,
                        std::mem::take(&mut current),
                    ));
                }
                let target =
                    self.translate_pattern(self.field_node(*clause, "left").unwrap(), Ctx::Store);
                let iter = self.translate_iter(*clause);
                current = vec![target, iter];
            } else if clause.kind() == "if_clause" {
                if let Some(expr) = self.named(*clause).into_iter().next() {
                    current.push(self.translate_expr(expr));
                }
            }
        }
        if !current.is_empty() {
            out.push(pynode(Kind::Comprehension, None, None, current));
        }
        out
    }

    fn string_formatted_values(&self, node: Node) -> Vec<PyNode> {
        let mut out = vec![];
        for c in self
            .named(node)
            .iter()
            .filter(|c| c.kind() == "interpolation")
        {
            out.push(self.translate_interpolation(*c));
        }
        out
    }

    fn translate_interpolation(&self, node: Node) -> PyNode {
        let mut children: Vec<PyNode> = vec![];
        if let Some(expr) = self.field_node(node, "expression") {
            children.push(self.translate_exprs(expr));
        }
        if let Some(fmt) = self.field_node(node, "format_specifier") {
            // Nested interpolations inside a format specifier are aliased
            // `format_expression`, not `interpolation`.
            let inner: Vec<PyNode> = self
                .named(fmt)
                .iter()
                .filter(|c| c.kind() == "interpolation" || c.kind() == "format_expression")
                .map(|c| self.translate_interpolation(*c))
                .collect();
            children.push(pynode(
                Kind::Generic,
                Some(self.line(fmt)),
                Some(self.end(fmt)),
                inner,
            ));
        }
        pynode(
            Kind::Generic,
            Some(self.line(node)),
            Some(self.end(node)),
            children,
        )
    }

    fn translate_string(&self, node: Node) -> PyNode {
        let values = self.string_formatted_values(node);
        if values.is_empty() {
            self.leaf(node)
        } else {
            pynode(
                Kind::Generic,
                Some(self.line(node)),
                Some(self.end(node)),
                values,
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
                Kind::Generic,
                Some(self.line(node)),
                Some(self.end(node)),
                children,
            );
        }
        self.translate_expr(node)
    }
}
