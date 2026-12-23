//! The observations `[seams]` is read against: decorators, calls and strings
//! of Python and TypeScript, plus the prefix each router ends up mounted
//! under.
//!
//! This is a scan of its own, run only for a project that declares
//! `[seams]`: the per-file facts (and their cache) know nothing about it.
//! A literal that is not certain is left out, never guessed: a wrong seam
//! joins two projects that have nothing to do with each other.

use crate::invocaciones::named_children;
use crate::python_extract::{es_docstring, literal, ruta, texto};
use mcview_facts::seams::{
    CallObs, DecoratorObs, PyObservations, RoutePrefix, StringObs, TsCallObs, TsFileObs, TsStringObs,
};
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::{Language, Node, Parser, Tree};

/// The languages this module reads. A project in any other one can declare
/// `[seams]`, and nothing will be found in it.
pub fn detects(language: &str) -> bool {
    matches!(language, "python" | "typescript")
}

/// Runs one file's scan behind the same barrier as its facts: a file that
/// breaks the scan is named and left out.
fn isolated<T>(rel: &str, f: impl FnOnce() -> Option<T>) -> Option<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(v) => v,
        Err(_) => {
            eprintln!("mcview-extract: warning: could not read the seams of {rel}, skipped");
            None
        }
    }
}

fn parse(language: Language, src: &str) -> Option<Tree> {
    let mut parser = Parser::new();
    parser.set_language(&language).ok()?;
    parser.parse(src, None)
}

fn line_of(n: Node<'_>) -> u64 {
    n.start_position().row as u64 + 1
}

/// A table, a route or a tool name never carries blanks; prose does.
fn is_name(s: &str) -> bool {
    !s.is_empty() && !s.contains(char::is_whitespace)
}

/// Methods that compare a string with a piece of another one: their argument
/// is a filter, not something the code asks for.
const COMPARE: [&str; 4] = ["startswith", "endswith", "startsWith", "endsWith"];

// ------------------------------------------------------------------ Python

/// `(file, variable)`.
type Key = (String, String);

/// Classes whose routes hang from the server's root.
const APPS: [&str; 5] = ["FastAPI", "Flask", "Quart", "Sanic", "Starlette"];

#[derive(Clone, Debug, PartialEq)]
enum Router {
    /// An application: its routes start at the root.
    App,
    /// A router with its own prefix: its routes exist only where something
    /// mounts it.
    Mounted(String),
    /// Assigned from something whose prefix cannot be read.
    Unknown,
}

/// `from <module> import <name> as <alias>`, or `import <module> as <alias>`
/// with no `name`.
struct Import {
    module: String,
    level: usize,
    name: Option<String>,
    alias: String,
}

/// `parent.include_router(child, prefix=…)`; `prefix` is `None` when it is
/// not a plain literal.
struct Mount {
    parent: String,
    child: String,
    prefix: Option<String>,
}

/// One Python file, before its routers are joined with the other files'.
pub struct PyFile {
    rel: String,
    decorators: Vec<DecoratorObs>,
    calls: Vec<CallObs>,
    strings: Vec<StringObs>,
    routers: BTreeMap<String, Router>,
    imports: Vec<Import>,
    mounts: Vec<Mount>,
}

/// Scans one Python source. A test file contributes only what it consumes:
/// its applications, tools and tables are doubles.
pub fn scan_python(rel: &str, src: &str, is_test: bool) -> Option<PyFile> {
    isolated(rel, || {
        let tree = parse(tree_sitter_python::LANGUAGE.into(), src)?;
        let mut out = PyFile {
            rel: rel.to_owned(),
            decorators: Vec::new(),
            calls: Vec::new(),
            strings: Vec::new(),
            routers: BTreeMap::new(),
            imports: Vec::new(),
            mounts: Vec::new(),
        };
        for n in crate::walk_nodes(tree.root_node()) {
            match n.kind() {
                "string" | "concatenated_string" => py_string(n, src, &mut out),
                _ if is_test => {}
                "decorated_definition" => py_decorators(n, src, &mut out),
                "call" => py_call(n, src, &mut out),
                "assignment" => py_assignment(n, src, &mut out),
                "typed_parameter" => py_parameter(n, src, &mut out),
                "import_statement" | "import_from_statement" => py_import(n, src, &mut out),
                _ => {}
            }
        }
        Some(out)
    })
}

/// Positional arguments of a call; `None` for a `*args` that hides them.
fn positional<'a>(call: Node<'a>) -> Option<Vec<Node<'a>>> {
    let mut out = Vec::new();
    for a in named_children(call.child_by_field_name("arguments")?) {
        match a.kind() {
            "keyword_argument" | "comment" | "dictionary_splat" => {}
            "list_splat" => return None,
            _ => out.push(a),
        }
    }
    Some(out)
}

fn keyword<'a>(call: Node<'a>, name: &str, src: &str) -> Option<Node<'a>> {
    named_children(call.child_by_field_name("arguments")?)
        .into_iter()
        .filter(|a| a.kind() == "keyword_argument")
        .find(|a| a.child_by_field_name("name").is_some_and(|n| texto(n, src) == name))
        .and_then(|a| a.child_by_field_name("value"))
}

/// The `prefix=` of a router or of a mount: `""` when absent, `None` when it
/// is computed (a `**options` may carry it).
fn prefix_of(call: Node<'_>, src: &str) -> Option<String> {
    match keyword(call, "prefix", src) {
        Some(v) => literal(v, src),
        None => {
            let args = call.child_by_field_name("arguments")?;
            (!named_children(args).iter().any(|a| a.kind() == "dictionary_splat")).then(String::new)
        }
    }
}

fn py_decorators(def: Node<'_>, src: &str, out: &mut PyFile) {
    let Some(func) = def
        .child_by_field_name("definition")
        .filter(|d| d.kind() == "function_definition")
    else {
        return;
    };
    for d in named_children(def).into_iter().filter(|d| d.kind() == "decorator") {
        let Some(call) = d.named_child(0).filter(|c| c.kind() == "call") else {
            continue;
        };
        let Some(f) = call.child_by_field_name("function") else {
            continue;
        };
        let mut obs = DecoratorObs {
            file: out.rel.clone(),
            line: line_of(func),
            kwarg_name: keyword(call, "name", src).and_then(|v| literal(v, src)).filter(|v| is_name(v)),
            ..Default::default()
        };
        match f.kind() {
            "identifier" => obs.func_name = Some(texto(f, src).to_owned()),
            "attribute" => {
                let (Some(o), Some(a)) =
                    (f.child_by_field_name("object"), f.child_by_field_name("attribute"))
                else {
                    continue;
                };
                if o.kind() != "identifier" {
                    continue;
                }
                obs.attr_value = Some(texto(o, src).to_owned());
                obs.attr = Some(texto(a, src).to_owned());
                // `@app.on_event("startup")` is no route: a path is empty
                // (the router's own prefix) or starts at a slash.
                obs.arg_literal = positional(call)
                    .and_then(|p| p.first().copied())
                    .or_else(|| keyword(call, "path", src))
                    .and_then(|v| literal(v, src))
                    .filter(|p| p.is_empty() || (p.starts_with('/') && is_name(p)));
            }
            _ => continue,
        }
        out.decorators.push(obs);
    }
}

fn py_call(call: Node<'_>, src: &str, out: &mut PyFile) {
    let Some(f) = call.child_by_field_name("function").filter(|f| f.kind() == "attribute") else {
        return;
    };
    let Some(attr) = f.child_by_field_name("attribute") else {
        return;
    };
    let name = texto(attr, src);
    let args = positional(call).unwrap_or_default();
    if let Some(lit) = args.first().and_then(|a| literal(*a, src)).filter(|l| is_name(l)) {
        out.calls.push(CallObs {
            file: out.rel.clone(),
            line: line_of(attr),
            attr: name.to_owned(),
            arg_literal: Some(lit),
        });
    }
    let Some(parent) = f.child_by_field_name("object").and_then(|o| ruta(o, src)) else {
        return;
    };
    let (child, prefix) = match name {
        "include_router" => (
            args.first().copied().or_else(|| keyword(call, "router", src)),
            prefix_of(call, src),
        ),
        "mount" => (
            args.get(1).copied().or_else(|| keyword(call, "app", src)),
            args.first()
                .copied()
                .or_else(|| keyword(call, "path", src))
                .and_then(|p| literal(p, src)),
        ),
        _ => return,
    };
    if let Some(child) = child.and_then(|c| ruta(c, src)) {
        out.mounts.push(Mount { parent, child, prefix });
    }
}

/// Two different routers under one name leave the name unreadable: which one
/// a decorator means depends on the scope.
fn set_router(out: &mut PyFile, name: &str, router: Router) {
    out.routers
        .entry(name.to_owned())
        .and_modify(|r| {
            if *r != router {
                *r = Router::Unknown;
            }
        })
        .or_insert(router);
}

fn py_assignment(n: Node<'_>, src: &str, out: &mut PyFile) {
    let (Some(left), Some(right)) =
        (n.child_by_field_name("left"), n.child_by_field_name("right"))
    else {
        return;
    };
    if left.kind() != "identifier" {
        return;
    }
    let class = (right.kind() == "call")
        .then(|| right.child_by_field_name("function").and_then(|f| ruta(f, src)))
        .flatten();
    let router = match class.as_deref().and_then(|c| c.rsplit('.').next()) {
        Some("APIRouter") => prefix_of(right, src).map_or(Router::Unknown, Router::Mounted),
        Some(c) if APPS.contains(&c) => Router::App,
        _ => Router::Unknown,
    };
    set_router(out, texto(left, src), router);
}

/// `def register(app: FastAPI)`: the parameter is the application.
fn py_parameter(n: Node<'_>, src: &str, out: &mut PyFile) {
    let (Some(name), Some(ty)) = (n.named_child(0), n.child_by_field_name("type")) else {
        return;
    };
    let class = texto(ty, src).rsplit('.').next().unwrap_or("");
    if name.kind() == "identifier" && APPS.contains(&class) {
        set_router(out, texto(name, src), Router::App);
    }
}

fn py_import(n: Node<'_>, src: &str, out: &mut PyFile) {
    let from = n.child_by_field_name("module_name");
    let dotted = from.map(|m| texto(m, src).replace(char::is_whitespace, "")).unwrap_or_default();
    let module = dotted.trim_start_matches('.').to_owned();
    let level = dotted.len() - module.len();
    let mut cursor = n.walk();
    for c in n.children_by_field_name("name", &mut cursor) {
        let (name, alias) = if c.kind() == "aliased_import" {
            match (c.child_by_field_name("name"), c.child_by_field_name("alias")) {
                (Some(n), Some(a)) => (texto(n, src), texto(a, src)),
                _ => continue,
            }
        } else {
            (texto(c, src), texto(c, src))
        };
        out.imports.push(Import {
            module: if from.is_some() { module.clone() } else { name.to_owned() },
            level,
            name: from.map(|_| name.to_owned()),
            alias: alias.to_owned(),
        });
    }
}

/// The path a string node asks for, when the code gives it whole: a plain
/// literal, or an f-string that only puts the host in front
/// (`f"{BASE}/api/v1/ops"`).
fn py_string(n: Node<'_>, src: &str, out: &mut PyFile) {
    let Some(parent) = n.parent() else { return };
    if parent.kind() == "concatenated_string"
        || parent.kind() == "expression_statement"
        || es_docstring(n)
        || in_python_declaration(n, src)
    {
        return;
    }
    let value = literal(n, src).or_else(|| {
        let parts = named_children(n);
        let (last, before) = parts
            .iter()
            .filter(|c| !matches!(c.kind(), "string_start" | "string_end"))
            .copied()
            .collect::<Vec<_>>()
            .split_last()
            .map(|(l, b)| (*l, b.to_vec()))?;
        let hosted = n.kind() == "string"
            && last.kind() == "string_content"
            && !before.is_empty()
            && before.iter().all(|c| c.kind() == "interpolation");
        let tail = texto(last, src);
        (hosted && tail.starts_with('/') && !tail.contains(['\\', '{', '}'])).then(|| tail.to_owned())
    });
    if let Some(value) = value.filter(|v| is_name(v)) {
        out.strings.push(StringObs { file: out.rel.clone(), line: line_of(n), value });
    }
}

/// Whether the string is a piece of something else: a declaration (a
/// decorator, a router's prefix), a comparison, or the start of a text the
/// code goes on to build.
fn in_python_declaration(n: Node<'_>, src: &str) -> bool {
    let mut at = n;
    while let Some(p) = at.parent() {
        match p.kind() {
            "decorator" => return true,
            "binary_operator" if at == n => {
                let left = p.child_by_field_name("left") == Some(n);
                if left {
                    return true;
                }
            }
            // `"/x/{}".format(id)`
            "attribute" if at == n => return true,
            "call" => {
                let f = p.child_by_field_name("function").and_then(|f| ruta(f, src));
                let name = f.as_deref().and_then(|f| f.rsplit('.').next()).unwrap_or("");
                if matches!(name, "APIRouter" | "include_router" | "mount") || COMPARE.contains(&name) {
                    return true;
                }
            }
            "block" | "module" => return false,
            _ => {}
        }
        at = p;
    }
    false
}

/// Joins the files: resolves the imports, follows the mounts and leaves each
/// decorator with a path only when its router's prefix is known.
pub fn link_python(files: Vec<PyFile>) -> PyObservations {
    let links = Links::new(&files);
    let mut out = PyObservations::default();
    let mut known: BTreeMap<Key, bool> = BTreeMap::new();
    for f in files.iter() {
        for d in &f.decorators {
            let mut d = d.clone();
            if let Some(var) = d.attr_value.clone().filter(|_| d.arg_literal.is_some()) {
                let key = (f.rel.clone(), var);
                let resolved = *known.entry(key.clone()).or_insert_with(|| {
                    let prefixes = links.prefixes(&links.origin(&key), &mut Vec::new());
                    for prefix in &prefixes {
                        out.route_prefixes.push(RoutePrefix {
                            file: key.0.clone(),
                            var: key.1.clone(),
                            prefix: prefix.clone(),
                        });
                    }
                    !prefixes.is_empty()
                });
                if !resolved {
                    d.arg_literal = None;
                }
            }
            out.decorators.push(d);
        }
    }
    for f in files {
        out.calls.extend(f.calls);
        out.strings.extend(f.strings);
    }
    out
}

struct Links<'a> {
    rels: BTreeSet<&'a str>,
    routers: BTreeMap<Key, &'a Router>,
    /// Imported name → where it comes from.
    names: BTreeMap<Key, Key>,
    /// Imported module → its file.
    modules: BTreeMap<Key, String>,
    /// Router → who mounts it, and under which prefix.
    parents: BTreeMap<Key, Vec<(Key, Option<&'a str>)>>,
}

impl<'a> Links<'a> {
    fn new(files: &'a [PyFile]) -> Self {
        let mut links = Links {
            rels: files.iter().map(|f| f.rel.as_str()).collect(),
            routers: BTreeMap::new(),
            names: BTreeMap::new(),
            modules: BTreeMap::new(),
            parents: BTreeMap::new(),
        };
        for f in files {
            for (name, r) in &f.routers {
                links.routers.insert((f.rel.clone(), name.clone()), r);
            }
            for i in &f.imports {
                let here = (f.rel.clone(), i.alias.clone());
                let Some(name) = &i.name else {
                    if let Some(file) = links.module_file(&i.module, &f.rel, 0) {
                        links.modules.insert(here, file);
                    }
                    continue;
                };
                // `from api.routers import ops` may bring a submodule, a name
                // of the package, or a name that hides the submodule.
                let sub = if i.module.is_empty() { name.clone() } else { format!("{}.{name}", i.module) };
                if let Some(file) = links.module_file(&sub, &f.rel, i.level) {
                    links.modules.insert(here.clone(), file);
                }
                if let Some(file) = links.module_file(&i.module, &f.rel, i.level) {
                    links.names.insert(here, (file, name.clone()));
                }
            }
        }
        for f in files {
            for m in &f.mounts {
                let child = links.named(&f.rel, &m.child);
                let parent = links.named(&f.rel, &m.parent);
                if let (Some(child), Some(parent)) = (child, parent) {
                    links.parents.entry(child).or_default().push((parent, m.prefix.as_deref()));
                }
            }
        }
        links
    }

    /// The file of a module. An absolute one may hang from a source root the
    /// config does not name (`src/`): it counts when a single file matches.
    fn module_file(&self, module: &str, rel: &str, level: usize) -> Option<String> {
        let path = module.replace('.', "/");
        let candidates = |base: &str| {
            let stem = [base, path.as_str()].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join("/");
            [format!("{stem}.py"), if stem.is_empty() { "__init__.py".to_owned() } else { format!("{stem}/__init__.py") }]
        };
        let hit = |c: &[String; 2]| c.iter().find(|c| self.rels.contains(c.as_str())).cloned();
        if level > 0 {
            let mut base = rel;
            for _ in 0..level {
                base = base.rsplit_once('/').map_or("", |(a, _)| a);
            }
            return hit(&candidates(base));
        }
        if path.is_empty() {
            return None;
        }
        let exact = candidates("");
        hit(&exact).or_else(|| {
            let mut found = self
                .rels
                .iter()
                .filter(|r| exact.iter().any(|c| r.strip_suffix(c.as_str()).is_some_and(|p| p.ends_with('/'))));
            let first = found.next()?;
            found.next().is_none().then(|| (*first).to_owned())
        })
    }

    /// Follows re-exports to the file that creates the router.
    fn origin(&self, key: &Key) -> Key {
        self.follow(key, |k| self.routers.contains_key(k))
    }

    /// Follows re-exports until `found`, or to where they end.
    fn follow(&self, key: &Key, found: impl Fn(&Key) -> bool) -> Key {
        let mut at = key.clone();
        for _ in 0..16 {
            if found(&at) {
                break;
            }
            match self.names.get(&at) {
                Some(next) => at = next.clone(),
                None => break,
            }
        }
        at
    }

    /// The router a dotted text names inside `rel`: `ops`, `ops.router`,
    /// `api.routers.ops.router`.
    fn named(&self, rel: &str, dotted: &str) -> Option<Key> {
        let Some((module, name)) = dotted.rsplit_once('.') else {
            return Some(self.origin(&(rel.to_owned(), dotted.to_owned())));
        };
        let at = self.follow(&(rel.to_owned(), module.to_owned()), |k| self.modules.contains_key(k));
        let file = self.modules.get(&at)?;
        Some(self.origin(&(file.clone(), name.to_owned())))
    }

    /// Every full prefix `key`'s routes end up under. Empty when it cannot be
    /// told: nobody mounts it, or some piece of the chain is computed.
    fn prefixes(&self, key: &Key, path: &mut Vec<Key>) -> BTreeSet<String> {
        let own = match self.routers.get(key) {
            Some(Router::App) => "",
            Some(Router::Mounted(p)) => p.as_str(),
            _ => return BTreeSet::new(),
        };
        let Some(parents) = self.parents.get(key) else {
            let app = matches!(self.routers.get(key), Some(Router::App));
            return app.then(String::new).into_iter().collect();
        };
        if path.contains(key) {
            return BTreeSet::new();
        }
        path.push(key.clone());
        let mut out = BTreeSet::new();
        for (parent, extra) in parents {
            let Some(extra) = extra else { continue };
            for p in self.prefixes(parent, path) {
                out.insert(format!("{p}{extra}{own}"));
            }
        }
        path.pop();
        out
    }
}

// -------------------------------------------------------------- TypeScript

/// Scans one TypeScript source (`.astro` included, through its code blocks).
pub fn scan_typescript(rel: &str, src: &str, is_test: bool) -> Option<TsFileObs> {
    isolated(rel, || {
        let mut out = TsFileObs { rel: rel.to_owned(), ..Default::default() };
        let chunks = if rel.ends_with(".astro") {
            crate::typescript::astro_chunks(src)
        } else {
            vec![(src.to_owned(), 0)]
        };
        for (code, base) in chunks {
            let tree = parse(tree_sitter_typescript::LANGUAGE_TSX.into(), &code)?;
            for n in crate::walk_nodes(tree.root_node()) {
                match n.kind() {
                    "call_expression" if !is_test => {
                        if let Some(mut c) = ts_call(n, &code) {
                            c.line += u64::from(base);
                            out.calls.push(c);
                        }
                    }
                    "string" | "template_string" if !ts_is_piece(n, &code) => {
                        if let Some(v) = ts_path(n, &code).filter(|v| is_name(v)) {
                            out.strings.push(TsStringObs { line: line_of(n) + u64::from(base), lits: vec![v] });
                        }
                    }
                    _ => {}
                }
            }
        }
        Some(out)
    })
}

/// The value of a string or of a template with nothing to substitute. One
/// with escapes is left out: no table or route needs them.
fn ts_literal(n: Node<'_>, src: &str) -> Option<String> {
    if !matches!(n.kind(), "string" | "template_string") {
        return None;
    }
    let mut out = String::new();
    for c in named_children(n) {
        if c.kind() != "string_fragment" {
            return None;
        }
        out.push_str(texto(c, src));
    }
    Some(out)
}

/// As [`ts_literal`], plus the template that only puts the host in front
/// (`${BASE}/api/v1/ops`).
fn ts_path(n: Node<'_>, src: &str) -> Option<String> {
    ts_literal(n, src).or_else(|| {
        let parts = named_children(n);
        let (last, before) = parts.split_last()?;
        let hosted = n.kind() == "template_string"
            && last.kind() == "string_fragment"
            && before.iter().all(|c| c.kind() == "template_substitution");
        let tail = texto(*last, src);
        (hosted && tail.starts_with('/')).then(|| tail.to_owned())
    })
}

fn ts_call(n: Node<'_>, src: &str) -> Option<TsCallObs> {
    let f = n.child_by_field_name("function").filter(|f| f.kind() == "member_expression")?;
    let prop = f.child_by_field_name("property")?;
    let name = texto(prop, src);
    if name == "from" && !ts_is_query(f.child_by_field_name("object")?, src) {
        return None;
    }
    let first = named_children(n.child_by_field_name("arguments")?)
        .into_iter()
        .find(|a| a.kind() != "comment")?;
    let lit = ts_literal(first, src).filter(|l| is_name(l))?;
    Some(TsCallObs {
        line: line_of(prop),
        prop: Some(name.to_owned()),
        arg_child_strings: vec![vec![lit]],
    })
}

/// `db.from("users")` reads a table; `Array.from("abc")` builds a value and
/// `db.storage.from("avatars")` opens a bucket.
fn ts_is_query(object: Node<'_>, src: &str) -> bool {
    match object.kind() {
        "identifier" => !texto(object, src).starts_with(|c: char| c.is_ascii_uppercase()),
        "member_expression" => object
            .child_by_field_name("property")
            .is_none_or(|p| texto(p, src) != "storage"),
        _ => true,
    }
}

/// Whether the string is a piece of something else: a module path, a type, a
/// decorator, a comparison, or the start of a text the code goes on to build.
fn ts_is_piece(n: Node<'_>, src: &str) -> bool {
    let Some(p) = n.parent() else { return true };
    match p.kind() {
        "import_statement" | "export_statement" | "literal_type" | "external_module_reference"
        | "expression_statement" | "member_expression" => true,
        "binary_expression" => {
            p.child_by_field_name("left") == Some(n)
                && p.child_by_field_name("operator").is_some_and(|o| texto(o, src) == "+")
        }
        "arguments" => p.parent().is_some_and(|call| {
            if call.parent().is_some_and(|d| d.kind() == "decorator") {
                return true;
            }
            let Some(f) = call.child_by_field_name("function") else { return false };
            let name = f.child_by_field_name("property").unwrap_or(f);
            f.kind() == "import" || texto(name, src) == "require" || COMPARE.contains(&texto(name, src))
        }),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn python(files: &[(&str, &str)]) -> PyObservations {
        link_python(files.iter().map(|(rel, src)| scan_python(rel, src, rel.starts_with("tests/")).unwrap()).collect())
    }

    /// `prefix + path` of every route decorator, as `seams::detect` joins them.
    fn routes(files: &[(&str, &str)]) -> Vec<String> {
        let o = python(files);
        let mut out = Vec::new();
        for d in &o.decorators {
            let Some(path) = &d.arg_literal else { continue };
            for r in &o.route_prefixes {
                if r.file == d.file && Some(&r.var) == d.attr_value.as_ref() {
                    out.push(format!("{}{path}", r.prefix));
                }
            }
        }
        out.sort();
        out
    }

    fn strings(src: &str) -> Vec<String> {
        python(&[("a.py", src)]).strings.into_iter().map(|s| s.value).collect()
    }

    #[test]
    fn a_route_carries_the_prefix_of_every_mount_across_files() {
        let files = [
            ("app/main.py", "from fastapi import FastAPI\nfrom .api import v1\nfrom .api import admin\nfrom . import side\napp = FastAPI()\napp.include_router(v1)\napp.include_router(side.router, prefix='/side')\napp.include_router(admin.router, prefix='/admin')\n"),
            ("app/admin.py", "router = APIRouter()\n@router.get('/who')\ndef who(): ...\n"),
            ("app/api/__init__.py", "from .v1 import v1\nfrom .. import admin\n"),
            ("app/api/v1.py", "from fastapi import APIRouter\nfrom app.api.routers.ops import router as ops\nv1 = APIRouter(prefix='/api/v1')\nv1.include_router(ops, prefix='/ops')\nv1.include_router(router=ops, prefix='/old')\n"),
            ("app/api/routers/ops.py", "from fastapi import APIRouter\nrouter = APIRouter()\n@router.post('/{id}/run')\nasync def run(id): ...\n@router.get('')\ndef index(): ...\n"),
            ("app/side.py", "import fastapi\nrouter = fastapi.APIRouter()\n@router.get('/ping')\ndef ping(): ...\n"),
        ];
        assert_eq!(
            routes(&files),
            ["/admin/who", "/api/v1/old", "/api/v1/old/{id}/run", "/api/v1/ops", "/api/v1/ops/{id}/run", "/side/ping"]
        );
    }

    #[test]
    fn a_route_whose_prefix_cannot_be_read_is_left_out() {
        let route = "@router.get('/x')\ndef x(): ...\n";
        for head in [
            // Nobody mounts it.
            "router = APIRouter(prefix='/a')\n",
            // The prefix is computed, on either side.
            "app = FastAPI()\nrouter = APIRouter(prefix=BASE)\napp.include_router(router)\n",
            "app = FastAPI()\nrouter = APIRouter()\napp.include_router(router, prefix=BASE)\n",
            "app = FastAPI()\nrouter = APIRouter(**opts)\napp.include_router(router)\n",
            // Two routers under one name; one that comes from elsewhere.
            "app = FastAPI()\nrouter = APIRouter(prefix='/a')\nrouter = APIRouter(prefix='/b')\napp.include_router(router)\n",
            "router = make()\n",
            "def f(router):\n    pass\n",
        ] {
            assert_eq!(routes(&[("a.py", &format!("{head}{route}"))]), Vec::<String>::new(), "{head}");
        }
    }

    #[test]
    fn a_test_file_mounts_and_declares_nothing() {
        let o = python(&[
            ("ops.py", "router = APIRouter()\n@router.get('/x')\ndef x(): ...\n"),
            ("tests/test_ops.py", "from ops import router\napp = FastAPI()\napp.include_router(router)\ndb.table('fake')\nget('/api/v1/x')\n@tool(name='t')\ndef t(): ...\n"),
        ]);
        assert!(o.route_prefixes.is_empty() && o.calls.iter().all(|c| c.file == "ops.py"), "{o:?}");
        assert_eq!(o.decorators.len(), 1);
        assert!(o.strings.iter().any(|s| s.value == "/api/v1/x"));
    }

    #[test]
    fn an_application_parameter_is_a_root_and_events_are_no_routes() {
        let src = "router = APIRouter(prefix='/r')\n@router.get('/x')\ndef x(): ...\ndef setup(app: FastAPI):\n    app.include_router(router)\n    @app.on_event('startup')\n    def up(): ...\n    @app.get(path='/health')\n    def health(): ...\n";
        assert_eq!(routes(&[("a.py", src)]), ["/health", "/r/x"]);
    }

    #[test]
    fn a_python_tool_keeps_its_decorator_and_its_literal_name() {
        let o = python(&[("a.py", "@tool(name='one')\ndef a(): ...\n@mcp.tool(name='two')\nasync def b(): ...\n@tool(name=N)\ndef c(): ...\n@tool\ndef d(): ...\n")]);
        let seen: Vec<_> = o
            .decorators
            .iter()
            .map(|d| (d.line, d.func_name.as_deref(), d.attr.as_deref(), d.kwarg_name.as_deref()))
            .collect();
        assert_eq!(
            seen,
            [(2, Some("tool"), None, Some("one")), (4, None, Some("tool"), Some("two")), (6, Some("tool"), None, None)]
        );
    }

    #[test]
    fn only_a_whole_literal_is_a_call_argument() {
        let o = python(&[("a.py", "(db\n  .table('users'))\ndb.table(name)\ndb.table(f'{x}_log')\ndb.table('a ' 'b')\ndb.table(*args)\n")]);
        assert_eq!(o.calls.len(), 1, "{:?}", o.calls);
        assert_eq!((o.calls[0].line, o.calls[0].arg_literal.as_deref()), (2, Some("users")));
    }

    #[test]
    fn a_python_string_counts_only_when_the_code_gives_it_whole() {
        assert_eq!(strings("get('/api/v1/a')\nget(f'{BASE}/api/v1/b')\nget(BASE + '/api/v1/c')\nget('/api/' 'v1/d')\n"),
            ["/api/v1/a", "/api/v1/b", "/api/v1/c", "/api/v1/d"]);
        for src in [
            "'/api/v1/doc'\n",
            "def f():\n    '/api/v1/doc'\n",
            "get(f'/api/v1/x/{id}')\n",
            "get(f'{BASE}/api/v1/{id}/x')\n",
            "get('/api/v1/x/' + id)\n",
            "get('/api/v1/%s' % id)\n",
            "get('/api/v1/{}'.format(id))\n",
            "p.startswith('/api/v1/')\n",
            "r = APIRouter(prefix='/api/v1/x')\n",
            "@router.get('/api/v1/x')\ndef x(): ...\n",
            "log('see /api/v1/x')\n",
        ] {
            assert_eq!(strings(src), Vec::<String>::new(), "{src}");
        }
    }

    #[test]
    fn typescript_calls_leave_out_what_reads_no_table() {
        let f = scan_typescript("a.ts", "const r = await db\n  .from('users')\n  .select('id');\ndb.from(`plans`);\nArray.from('abc');\ndb.storage.from('avatars');\ndb.from(name);\ndb.from(`${p}_log`);\ndb.rpc(x, 'second');\n", false).unwrap();
        let froms: Vec<_> = f
            .calls
            .iter()
            .filter(|c| c.prop.as_deref() == Some("from"))
            .map(|c| (c.line, c.arg_child_strings[0][0].as_str()))
            .collect();
        assert_eq!(froms, [(2, "users"), (4, "plans")]);
        assert!(!f.calls.iter().any(|c| c.prop.as_deref() == Some("rpc")));
    }

    #[test]
    fn typescript_strings_leave_out_modules_types_and_pieces() {
        let src = "import a from '/api/v1/import';\nexport * from '/api/v1/export';\ntype T = '/api/v1/type';\nfetch('/api/v1/a');\nfetch(`${BASE}/api/v1/b`);\nfetch(`/api/v1/c/${id}`);\nfetch('/api/v1/d/' + id);\np.startsWith('/api/v1/e');\nconst x = <a href=\"/api/v1/f\">z</a>;\nimport('/api/v1/g');\n";
        let f = scan_typescript("a.tsx", src, false).unwrap();
        let seen: Vec<_> = f.strings.iter().map(|s| (s.line, s.lits[0].as_str())).collect();
        assert_eq!(seen, [(4, "/api/v1/a"), (5, "/api/v1/b"), (9, "/api/v1/f")]);
    }

    #[test]
    fn an_astro_file_reports_the_lines_of_the_file() {
        let f = scan_typescript("p.astro", "---\nconst r = await db.from('users');\n---\n<p/>\n<script>\nfetch('/api/v1/a');\n</script>\n", false).unwrap();
        assert_eq!(f.calls[0].line, 2);
        assert_eq!((f.strings.last().unwrap().line, f.strings.last().unwrap().lits[0].as_str()), (6, "/api/v1/a"));
    }
}
