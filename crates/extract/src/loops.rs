//! T-RUST-19GL: bucles en Python, Go y TypeScript/JavaScript, con la
//! misma salida que Rust (`LoopMarks`/`LoopSite` de `rust_loops`): qué
//! llamadas directas corren dentro de un bucle y qué funciones tienen
//! bucle propio. Lo propio de cada lenguaje es qué nodo es un bucle,
//! qué parte corre en cada vuelta, qué llamada recorre y qué corta el
//! contexto; eso vive acá, por lenguaje. Rust no se toca: sigue en
//! `rust_loops` con su corte por fragmento.
//!
//! Acá se analiza el archivo entero una vez por archivo (quien llama
//! filtra por función): un método de Python cortado solo no parsea
//! (sangría) y uno de clase en TypeScript tampoco es una unidad suelta.
//! Un texto que no se puede analizar da marcas vacías, sin error.

use crate::children_of;
use crate::parse_with;
use crate::python_extract::texto;
use crate::rust_extract::line_of as linea;
use crate::rust_loops::{each, loop_marks, mark_loop, LoopMarks, LoopSite};
use std::collections::BTreeSet;
use tree_sitter::Node;

/// Marcas de bucle de un archivo entero, con el lenguaje que decide su
/// extensión (`entry_for_path`, como el resto de `crates/extract`).
pub fn loop_marks_for_path(path: &str, src: &str) -> LoopMarks {
    match crate::entry_for_path(path).map(|e| e.id) {
        Some("rust") => loop_marks(src),
        Some("python") => {
            const NEEDLES: &[&str] = &["for", "while", "map", "filter", "sorted", "any", "all"];
            if !NEEDLES.iter().any(|n| src.contains(n)) {
                return LoopMarks::default();
            }
            let Some(tree) = parse_with(tree_sitter_python::LANGUAGE.into(), src) else {
                return LoopMarks::default();
            };
            let root = tree.root_node();
            let mut v = Py {
                src,
                out: LoopMarks::default(),
                redefinidos: py_redefinidos(root, src),
            };
            v.visit(root, 0, 0, 0);
            v.out
        }
        Some("go") => {
            if !src.contains("for") && !src.contains("SortFunc") && !src.contains("Slice") {
                return LoopMarks::default();
            }
            let Some(tree) = parse_with(tree_sitter_go::LANGUAGE.into(), src) else {
                return LoopMarks::default();
            };
            let mut v = Go {
                src,
                out: LoopMarks::default(),
            };
            v.visit(tree.root_node(), 0, 0, 0);
            v.out
        }
        Some("typescript") => {
            const NEEDLES: &[&str] = &[
                "for", "while", "map", "forEach", "filter", "some", "every", "find", "reduce",
                "flatMap", "sort",
            ];
            if !NEEDLES.iter().any(|n| src.contains(n)) {
                return LoopMarks::default();
            }
            let Some(tree) = crate::typescript::parse_para_rel(path, src) else {
                return LoopMarks::default();
            };
            let mut v = Ts {
                src,
                out: LoopMarks::default(),
                scopes: Vec::new(),
            };
            v.visit(tree.root_node(), 0, 0, 0);
            v.out
        }
        _ => LoopMarks::default(),
    }
}

// ----------------------------------------------------------------- Python

/// Nombres que el archivo redefine (función, clase, variable,
/// parámetro, destino de bucle o alias de import): con alguno de
/// estos nombres ocupado, `map`/`filter`/… ya no es el builtin.
fn py_redefinidos(root: Node<'_>, src: &str) -> BTreeSet<String> {
    fn identificadores(n: Node<'_>, src: &str, out: &mut BTreeSet<String>) {
        for x in crate::walk_nodes(n) {
            if x.kind() == "identifier" {
                out.insert(texto(x, src).to_owned());
            }
        }
    }
    let mut out = BTreeSet::new();
    for n in crate::walk_nodes(root) {
        match n.kind() {
            "function_definition" | "class_definition" => {
                if let Some(name) = n.child_by_field_name("name") {
                    out.insert(texto(name, src).to_owned());
                }
            }
            "assignment" | "augmented_assignment" => {
                if let Some(l) = n.child_by_field_name("left") {
                    identificadores(l, src, &mut out);
                }
            }
            "named_expression" => {
                if let Some(l) = n.child_by_field_name("target") {
                    identificadores(l, src, &mut out);
                }
            }
            "for_statement" | "for_in_clause" => {
                if let Some(l) = n.child_by_field_name("left") {
                    identificadores(l, src, &mut out);
                }
            }
            _ => {}
        }
        if matches!(n.kind(), "function_definition" | "lambda") {
            if let Some(p) = n.child_by_field_name("parameters") {
                identificadores(p, src, &mut out);
            }
        }
        if n.kind() == "aliased_import" {
            if let Some(a) = n.child_by_field_name("alias") {
                out.insert(texto(a, src).to_owned());
            }
        }
        if n.kind() == "import_from_statement" {
            for c in children_of(n) {
                if c.kind() == "identifier" {
                    out.insert(texto(c, src).to_owned());
                }
            }
        }
        if n.kind() == "import_statement" {
            for c in children_of(n) {
                if c.kind() == "dotted_name" {
                    if let Some(last) = crate::walk_nodes(c)
                        .into_iter()
                        .rev()
                        .find(|x| x.kind() == "identifier")
                    {
                        out.insert(texto(last, src).to_owned());
                    }
                }
            }
        }
    }
    out
}

struct Py<'a> {
    src: &'a str,
    out: LoopMarks,
    redefinidos: BTreeSet<String>,
}

impl<'a> Py<'a> {
    fn nombre_llamado(&self, call: Node<'_>) -> String {
        let Some(f) = call.child_by_field_name("function") else {
            return String::new();
        };
        match f.kind() {
            "identifier" => texto(f, self.src).to_owned(),
            "attribute" => f
                .child_by_field_name("attribute")
                .map(|n| texto(n, self.src).to_owned())
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// Índices (entre los argumentos con nombre) que corren por
    /// elemento en `map`/`filter`/`sorted`/`min`/`max` pelados y no
    /// redefinidos en el archivo. `any`/`all` no van acá: su
    /// generador ya es un bucle con sus propias vueltas.
    fn traversal_args(&self, call: Node<'_>) -> Option<BTreeSet<usize>> {
        let f = call.child_by_field_name("function")?;
        if f.kind() != "identifier" {
            return None;
        }
        let name = texto(f, self.src);
        if !matches!(name, "map" | "filter" | "sorted" | "min" | "max")
            || self.redefinidos.contains(name)
        {
            return None;
        }
        let args = call.child_by_field_name("arguments")?;
        let named: Vec<Node<'_>> = children_of(args)
            .into_iter()
            .filter(|c| c.is_named())
            .collect();
        let es_funcion = |n: Node<'_>| matches!(n.kind(), "identifier" | "attribute" | "lambda");
        let mut hit = BTreeSet::new();
        match name {
            "map" | "filter" => {
                if let Some((i, a)) = named
                    .iter()
                    .enumerate()
                    .find(|(_, a)| a.kind() != "keyword_argument")
                {
                    if es_funcion(*a) {
                        hit.insert(i);
                    }
                }
            }
            _ => {
                for (i, a) in named.iter().enumerate() {
                    if a.kind() == "keyword_argument"
                        && a.child_by_field_name("name")
                            .is_some_and(|n| texto(n, self.src) == "key")
                        && a.child_by_field_name("value").is_some_and(es_funcion)
                    {
                        hit.insert(i);
                    }
                }
            }
        }
        if hit.is_empty() {
            None
        } else {
            Some(hit)
        }
    }

    fn visit_lambda_body(&mut self, node: Node<'_>, depth: u32, base: u32, fn_line: u32) {
        // El cuerpo de una lambda pasada a un recorrido corre por
        // elemento; sus parámetros (valores por defecto) corren al definirla.
        let body = node.child_by_field_name("body");
        each(node, |c| {
            let d = if Some(c.id()) == body.map(|b| b.id()) {
                depth + 1
            } else {
                depth
            };
            self.visit(c, d, base, fn_line);
        });
    }

    fn visit(&mut self, node: Node<'_>, depth: u32, base: u32, fn_line: u32) {
        match node.kind() {
            "function_definition" => {
                let fl = linea(node);
                each(node, |c| self.visit(c, 0, 0, fl));
            }
            "lambda" => {
                let body = node.child_by_field_name("body");
                each(node, |c| {
                    let d = if Some(c.id()) == body.map(|b| b.id()) {
                        0
                    } else {
                        depth
                    };
                    let b = if Some(c.id()) == body.map(|b| b.id()) { 0 } else { base };
                    self.visit(c, d, b, fn_line);
                });
            }
            "for_statement" => {
                mark_loop(fn_line, &mut self.out);
                let body = node.child_by_field_name("body");
                each(node, |c| {
                    // El iterable corre una vez; el cuerpo, por vuelta;
                    // el `else` no es del bucle: corre una vez.
                    let d = if Some(c.id()) == body.map(|b| b.id()) {
                        depth + 1
                    } else {
                        depth
                    };
                    self.visit(c, d, base, fn_line);
                });
            }
            "while_statement" => {
                mark_loop(fn_line, &mut self.out);
                let cond = node.child_by_field_name("condition");
                let body = node.child_by_field_name("body");
                each(node, |c| {
                    let es_alt = node
                        .child_by_field_name("alternative")
                        .is_some_and(|a| a.id() == c.id());
                    let d = if es_alt {
                        depth
                    } else if Some(c.id()) == cond.map(|b| b.id())
                        || Some(c.id()) == body.map(|b| b.id())
                    {
                        depth + 1
                    } else {
                        depth
                    };
                    self.visit(c, d, base, fn_line);
                });
            }
            "list_comprehension" | "set_comprehension" | "dictionary_comprehension"
            | "generator_expression" => {
                mark_loop(fn_line, &mut self.out);
                let body = node.child_by_field_name("body");
                let mut primero = true;
                each(node, |c| {
                    let d = match c.kind() {
                        "for_in_clause" => {
                            let d = if primero { depth } else { depth + 1 };
                            primero = false;
                            d
                        }
                        "if_clause" => depth + 1,
                        _ if Some(c.id()) == body.map(|b| b.id()) => depth + 1,
                        _ => depth,
                    };
                    self.visit(c, d, base, fn_line);
                });
            }
            "return_statement" | "raise_statement" => {
                each(node, |c| self.visit(c, base, base, fn_line));
            }
            "call" => {
                self.out.sites.push(LoopSite {
                    line: linea(node),
                    name: self.nombre_llamado(node),
                    inside_loop: depth > 0,
                    fn_line,
                });
                if let Some(per_elem) = self.traversal_args(node) {
                    mark_loop(fn_line, &mut self.out);
                    if let Some(f) = node.child_by_field_name("function") {
                        self.visit(f, depth, base, fn_line);
                    }
                    if let Some(args) = node.child_by_field_name("arguments") {
                        let mut i = 0usize;
                        each(args, |a| {
                            if !a.is_named() {
                                return;
                            }
                            let mine = per_elem.contains(&i);
                            i += 1;
                            let eff = if a.kind() == "keyword_argument" {
                                a.child_by_field_name("value").unwrap_or(a)
                            } else {
                                a
                            };
                            if mine && eff.kind() == "lambda" {
                                self.visit_lambda_body(eff, depth, base, fn_line);
                            } else if mine {
                                self.visit(a, depth + 1, base, fn_line);
                            } else {
                                self.visit(a, depth, base, fn_line);
                            }
                        });
                    }
                } else {
                    each(node, |c| self.visit(c, depth, base, fn_line));
                }
            }
            _ => {
                each(node, |c| self.visit(c, depth, base, fn_line));
            }
        }
    }
}

// --------------------------------------------------------------------- Go

struct Go<'a> {
    src: &'a str,
    out: LoopMarks,
}

impl<'a> Go<'a> {
    fn nombre_llamado(&self, call: Node<'_>) -> String {
        let Some(f) = call.child_by_field_name("function") else {
            return String::new();
        };
        match f.kind() {
            "identifier" => texto(f, self.src).to_owned(),
            "selector_expression" => f
                .child_by_field_name("field")
                .map(|n| texto(n, self.src).to_owned())
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// `slices.SortFunc`/`IndexFunc`/`ContainsFunc` y `sort.Slice` con
    /// una función (literal o nombre) como segundo argumento.
    fn es_recorrido(&self, call: Node<'_>) -> bool {
        let Some(f) = call.child_by_field_name("function") else {
            return false;
        };
        if f.kind() != "selector_expression" {
            return false;
        }
        let (Some(op), Some(field)) = (
            f.child_by_field_name("operand"),
            f.child_by_field_name("field"),
        ) else {
            return false;
        };
        let ok = (texto(op, self.src) == "slices"
            && matches!(
                texto(field, self.src),
                "SortFunc" | "IndexFunc" | "ContainsFunc"
            ))
            || (texto(op, self.src) == "sort" && texto(field, self.src) == "Slice");
        if !ok {
            return false;
        }
        let Some(args) = call.child_by_field_name("arguments") else {
            return false;
        };
        let named: Vec<Node<'_>> = children_of(args)
            .into_iter()
            .filter(|c| c.is_named())
            .collect();
        named.get(1).is_some_and(|a| {
            matches!(
                a.kind(),
                "func_literal" | "identifier" | "selector_expression"
            )
        })
    }

    fn visit_func_body_per_elem(
        &mut self,
        node: Node<'_>,
        depth: u32,
        fn_line: u32,
    ) {
        // Un `func` literal pasado a un recorrido: su cuerpo corre por
        // elemento y su `return` es de él (base = esa vuelta).
        if node.kind() == "func_literal" {
            let body = node.child_by_field_name("body");
            each(node, |c| {
                if Some(c.id()) == body.map(|b| b.id()) {
                    self.visit(c, depth + 1, depth + 1, fn_line);
                } else {
                    self.visit(c, depth, depth, fn_line);
                    // el base de los parámetros no importa: sin sentencias
                }
            });
        } else {
            self.visit(node, depth + 1, depth + 1, fn_line);
        }
    }

    fn visit(&mut self, node: Node<'_>, depth: u32, base: u32, fn_line: u32) {
        match node.kind() {
            "function_declaration" | "method_declaration" => {
                let fl = linea(node);
                each(node, |c| self.visit(c, 0, 0, fl));
            }
            "func_literal" => {
                let body = node.child_by_field_name("body");
                each(node, |c| {
                    if Some(c.id()) == body.map(|b| b.id()) {
                        self.visit(c, 0, 0, fn_line);
                    } else {
                        self.visit(c, depth, base, fn_line);
                    }
                });
            }
            "for_statement" => {
                mark_loop(fn_line, &mut self.out);
                let body = node.child_by_field_name("body");
                each(node, |c| {
                    if Some(c.id()) == body.map(|b| b.id()) {
                        self.visit(c, depth + 1, base, fn_line);
                    } else if c.kind() == "for_clause" {
                        let init = c.child_by_field_name("initializer");
                        each(c, |g| {
                            let d = if Some(g.id()) == init.map(|b| b.id()) {
                                depth
                            } else if g.is_named() {
                                depth + 1
                            } else {
                                depth
                            };
                            self.visit(g, d, base, fn_line);
                        });
                    } else if c.kind() == "range_clause" {
                        // Lo recorrido (y la inicialización) corren una vez.
                        self.visit(c, depth, base, fn_line);
                    } else if c.is_named() {
                        // Condición suelta de un `for` sin cláusula.
                        self.visit(c, depth + 1, base, fn_line);
                    } else {
                        self.visit(c, depth, base, fn_line);
                    }
                });
            }
            "return_statement" => {
                each(node, |c| self.visit(c, base, base, fn_line));
            }
            "call_expression" => {
                self.out.sites.push(LoopSite {
                    line: linea(node),
                    name: self.nombre_llamado(node),
                    inside_loop: depth > 0,
                    fn_line,
                });
                if self.es_recorrido(node) {
                    mark_loop(fn_line, &mut self.out);
                    if let Some(f) = node.child_by_field_name("function") {
                        self.visit(f, depth, base, fn_line);
                    }
                    if let Some(args) = node.child_by_field_name("arguments") {
                        let mut i = 0usize;
                        each(args, |a| {
                            if !a.is_named() {
                                return;
                            }
                            let mine = i == 1;
                            i += 1;
                            if mine {
                                self.visit_func_body_per_elem(a, depth, fn_line);
                            } else {
                                self.visit(a, depth, base, fn_line);
                            }
                        });
                    }
                } else {
                    each(node, |c| self.visit(c, depth, base, fn_line));
                }
            }
            _ => {
                each(node, |c| self.visit(c, depth, base, fn_line));
            }
        }
    }
}

// ------------------------------------------------------- TypeScript/JavaScript

const TS_METODOS: &[&str] = &[
    "map", "forEach", "filter", "some", "every", "find", "findIndex", "reduce", "flatMap",
    "sort",
];

fn ts_es_funcion(kind: &str) -> bool {
    matches!(
        kind,
        "arrow_function"
            | "function_expression"
            | "generator_function"
            | "function"
            | "function_declaration"
            | "generator_function_declaration"
            | "method_definition"
    )
}

fn ts_es_tipo_arreglo(tipo: Node<'_>, src: &str) -> bool {
    let t = texto(tipo, src).trim().trim_start_matches(':').trim();
    t.ends_with("[]")
        || t.starts_with("Array<")
        || t.starts_with("ReadonlyArray<")
        || t.starts_with('[')
}

fn ts_tiene_funcion_arg(call: Node<'_>) -> bool {
    let Some(args) = call.child_by_field_name("arguments") else {
        return false;
    };
    children_of(args)
        .into_iter()
        .filter(|c| c.is_named())
        .next()
        .is_some_and(|a| {
            ts_es_funcion(a.kind())
                || matches!(a.kind(), "identifier" | "member_expression")
        })
}

/// ¿Se ve que `n` es un arreglo? Literal, `Array.from`,
/// `Object.keys/values/entries`, un `.split(…)`, encadenado a otro
/// recorrido así, o un nombre anotado como arreglo en `vars`.
fn ts_es_arreglo(n: Node<'_>, src: &str, vars: &BTreeSet<String>) -> bool {
    match n.kind() {
        "array" => true,
        "parenthesized_expression" => children_of(n)
            .into_iter()
            .find(|c| c.is_named())
            .is_some_and(|c| ts_es_arreglo(c, src, vars)),
        "identifier" => vars.contains(texto(n, src)),
        "call_expression" => {
            let Some(f) = n.child_by_field_name("function") else {
                return false;
            };
            if f.kind() != "member_expression" {
                return false;
            }
            let (Some(obj), Some(prop)) = (
                f.child_by_field_name("object"),
                f.child_by_field_name("property"),
            ) else {
                return false;
            };
            let p = texto(prop, src);
            if p == "split" {
                return true;
            }
            if obj.kind() == "identifier" {
                let o = texto(obj, src);
                if o == "Array" && p == "from" {
                    return true;
                }
                if o == "Object" && matches!(p, "keys" | "values" | "entries") {
                    return true;
                }
            }
            TS_METODOS.contains(&p)
                && ts_tiene_funcion_arg(n)
                && ts_es_arreglo(obj, src, vars)
        }
        _ => false,
    }
}

/// Variables y parámetros anotados como arreglo (o inicializados con
/// un arreglo visible) en esta misma unidad de función, sin bajar a
/// funciones anidadas.
fn ts_colectar_arreglos(root: Node<'_>, src: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if let Some(params) = root.child_by_field_name("parameters") {
        for n in crate::walk_nodes(params) {
            if matches!(n.kind(), "required_parameter" | "optional_parameter") {
                let es = n
                    .child_by_field_name("type")
                    .is_some_and(|t| ts_es_tipo_arreglo(t, src));
                if es {
                    if let Some(p) = n.child_by_field_name("pattern") {
                        if p.kind() == "identifier" {
                            out.insert(texto(p, src).to_owned());
                        }
                    }
                }
            }
        }
    }
    let mut declaradores: Vec<(String, Option<Node<'_>>)> = Vec::new();
    fn recoger<'a>(
        n: Node<'a>,
        src: &str,
        out: &mut BTreeSet<String>,
        declaradores: &mut Vec<(String, Option<Node<'a>>)>,
        es_raiz: bool,
    ) {
        if !es_raiz && ts_es_funcion(n.kind()) {
            return;
        }
        if n.kind() == "variable_declarator" {
            if let Some(name) = n.child_by_field_name("name") {
                if name.kind() == "identifier" {
                    let nombre = texto(name, src).to_owned();
                    if n.child_by_field_name("type")
                        .is_some_and(|t| ts_es_tipo_arreglo(t, src))
                    {
                        out.insert(nombre.clone());
                    }
                    declaradores.push((nombre, n.child_by_field_name("value")));
                }
            }
        }
        each(n, |c| recoger(c, src, out, declaradores, false));
    }
    recoger(root, src, &mut out, &mut declaradores, true);
    loop {
        let mut cambio = false;
        for (nombre, valor) in &declaradores {
            if !out.contains(nombre) {
                if valor.is_some_and(|v| ts_es_arreglo(v, src, &out)) {
                    out.insert(nombre.clone());
                    cambio = true;
                }
            }
        }
        if !cambio {
            break;
        }
    }
    out
}

/// La línea de símbolo de una función escrita con flecha o
/// `function` cuando es el valor de un declarador (o un campo con
/// función), también a través de una envoltura `memo(() => …)`.
fn ts_linea_nombrada(node: Node<'_>) -> Option<u32> {
    let mut cur = node.parent()?;
    loop {
        match cur.kind() {
            "variable_declarator" => return Some(linea(cur)),
            "public_field_definition" | "field_definition" => {
                let l = cur
                    .child_by_field_name("name")
                    .map(linea)
                    .unwrap_or_else(|| linea(cur));
                return Some(l);
            }
            "arguments" | "call_expression" | "parenthesized_expression" => {
                cur = cur.parent()?;
            }
            _ => return None,
        }
    }
}

struct Ts<'a> {
    src: &'a str,
    out: LoopMarks,
    scopes: Vec<BTreeSet<String>>,
}

impl<'a> Ts<'a> {
    fn nombre_llamado(&self, call: Node<'_>) -> String {
        let Some(f) = call.child_by_field_name("function") else {
            return String::new();
        };
        match f.kind() {
            "identifier" => texto(f, self.src).to_owned(),
            "member_expression" => f
                .child_by_field_name("property")
                .map(|n| texto(n, self.src).to_owned())
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    fn es_recorrido(&self, call: Node<'_>) -> bool {
        let Some(f) = call.child_by_field_name("function") else {
            return false;
        };
        if f.kind() != "member_expression" {
            return false;
        }
        let (Some(obj), Some(prop)) = (
            f.child_by_field_name("object"),
            f.child_by_field_name("property"),
        ) else {
            return false;
        };
        if !TS_METODOS.contains(&texto(prop, self.src)) || !ts_tiene_funcion_arg(call) {
            return false;
        }
        match self.scopes.last() {
            Some(vars) => ts_es_arreglo(obj, self.src, vars),
            None => false,
        }
    }

    fn visitar_funcion(&mut self, node: Node<'_>, fn_line: u32) {
        let vars = ts_colectar_arreglos(node, self.src);
        self.scopes.push(vars);
        each(node, |c| self.visit(c, 0, 0, fn_line));
        self.scopes.pop();
    }

    fn visitar_cierre(&mut self, node: Node<'_>, depth: u32, base: u32, fn_line: u32, body: Node<'_>) {
        let vars = ts_colectar_arreglos(node, self.src);
        self.scopes.push(vars);
        each(node, |c| {
            if Some(c.id()) == Some(body.id()) {
                self.visit(c, 0, 0, fn_line)
            } else {
                self.visit(c, depth, base, fn_line)
            }
        });
        self.scopes.pop();
    }

    fn visitar_por_elemento(
        &mut self,
        node: Node<'_>,
        depth: u32,
        base: u32,
        fn_line: u32,
    ) {
        if ts_es_funcion(node.kind()) {
            let vars = ts_colectar_arreglos(node, self.src);
            self.scopes.push(vars);
            let body = node.child_by_field_name("body");
            each(node, |c| {
                if Some(c.id()) == body.map(|b| b.id()) {
                    // Su `return` es de este cierre y corre por elemento.
                    self.visit(c, depth + 1, depth + 1, fn_line);
                } else {
                    self.visit(c, depth, base, fn_line);
                }
            });
            self.scopes.pop();
        } else {
            self.visit(node, depth + 1, base, fn_line);
        }
    }

    fn visit(&mut self, node: Node<'_>, depth: u32, base: u32, fn_line: u32) {
        match node.kind() {
            "function_declaration" | "generator_function_declaration" => {
                let fl = linea(node);
                self.visitar_funcion(node, fl);
            }
            "method_definition" => {
                let fl = node
                    .child_by_field_name("name")
                    .or_else(|| node.child_by_field_name("property"))
                    .map(linea)
                    .unwrap_or_else(|| linea(node));
                self.visitar_funcion(node, fl);
            }
            "public_field_definition" | "field_definition" => {
                let valor = node.child_by_field_name("value");
                let es_funcion = valor.is_some_and(|v| ts_es_funcion(v.kind()));
                if es_funcion {
                    // La flecha del campo pone su propia línea (la del nombre).
                    let fl = node
                        .child_by_field_name("name")
                        .map(linea)
                        .unwrap_or_else(|| linea(node));
                    each(node, |c| self.visit(c, 0, 0, fl));
                } else {
                    // Un inicializador de campo no corre al definirse la
                    // clase ni en la función que la envuelve: sin marca.
                    each(node, |c| self.visit(c, 0, 0, 0));
                }
            }
            "arrow_function" | "function_expression" | "generator_function" | "function" => {
                if let Some(fl) = ts_linea_nombrada(node) {
                    self.visitar_funcion(node, fl);
                } else if let Some(body) = node.child_by_field_name("body") {
                    self.visitar_cierre(node, depth, base, fn_line, body);
                } else {
                    let vars = ts_colectar_arreglos(node, self.src);
                    self.scopes.push(vars);
                    each(node, |c| self.visit(c, depth, base, fn_line));
                    self.scopes.pop();
                }
            }
            "for_statement" => {
                mark_loop(fn_line, &mut self.out);
                let init = node.child_by_field_name("initializer");
                each(node, |c| {
                    // Inicialización una vez; condición, paso y cuerpo, por vuelta.
                    let d = if Some(c.id()) == init.map(|b| b.id()) {
                        depth
                    } else if c.is_named() {
                        depth + 1
                    } else {
                        depth
                    };
                    self.visit(c, d, base, fn_line);
                });
            }
            "for_in_statement" => {
                mark_loop(fn_line, &mut self.out);
                let body = node.child_by_field_name("body");
                each(node, |c| {
                    let d = if Some(c.id()) == body.map(|b| b.id()) {
                        depth + 1
                    } else {
                        depth
                    };
                    self.visit(c, d, base, fn_line);
                });
            }
            "while_statement" | "do_statement" => {
                mark_loop(fn_line, &mut self.out);
                each(node, |c| {
                    let d = if c.is_named() { depth + 1 } else { depth };
                    self.visit(c, d, base, fn_line);
                });
            }
            "return_statement" | "throw_statement" => {
                each(node, |c| self.visit(c, base, base, fn_line));
            }
            "call_expression" => {
                self.out.sites.push(LoopSite {
                    line: linea(node),
                    name: self.nombre_llamado(node),
                    inside_loop: depth > 0,
                    fn_line,
                });
                if self.es_recorrido(node) {
                    mark_loop(fn_line, &mut self.out);
                    if let Some(f) = node.child_by_field_name("function") {
                        self.visit(f, depth, base, fn_line);
                    }
                    if let Some(args) = node.child_by_field_name("arguments") {
                        let mut i = 0usize;
                        each(args, |a| {
                            if !a.is_named() {
                                return;
                            }
                            let mine = i == 0;
                            i += 1;
                            if mine {
                                self.visitar_por_elemento(a, depth, base, fn_line);
                            } else {
                                self.visit(a, depth, base, fn_line);
                            }
                        });
                    }
                } else {
                    each(node, |c| self.visit(c, depth, base, fn_line));
                }
            }
            _ => {
                each(node, |c| self.visit(c, depth, base, fn_line));
            }
        }
    }
}
