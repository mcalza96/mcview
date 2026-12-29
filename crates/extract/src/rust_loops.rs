//! T-RUST-19FY: dónde hay bucles en un archivo Rust y qué llamadas
//! directas corren dentro de uno, sobre el árbol sintáctico (nunca
//! sobre texto). Puro: texto entra, marcas salen. Lo calcula quien
//! responde (`--sequence`), una vez por archivo que aparece en el
//! relato; nada de esto vive en `FileFacts` ni en el índice.

use crate::children_of;
use crate::rust_extract::{line_of, rust_tree, text};
use std::collections::BTreeSet;
use tree_sitter::Node;

/// Un sitio de llamada: la llamada directa a `name` en `line` corre
/// dentro de un bucle cuando `inside_loop`; `fn_line` es la línea de
/// la `function_item` que la contiene (0 fuera de toda función).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoopSite {
    pub line: u32,
    pub name: String,
    pub inside_loop: bool,
    pub fn_line: u32,
}

/// El resultado de analizar un archivo: los sitios de llamada y las
/// líneas de las funciones que tienen un bucle propio.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoopMarks {
    pub sites: Vec<LoopSite>,
    pub fns_with_loop: BTreeSet<u32>,
}

/// Métodos de recorrido que son bucle siempre, nazca la cadena donde
/// nazca (`Vec::retain`, `slice::partition_point`, `Iterator::for_each`
/// no existen sobre `Option`/`Result`).
const ALWAYS_TRAVERSAL: &[&str] = &["retain", "partition_point", "for_each", "try_for_each"];

/// Métodos de recorrido por elemento cuando la cadena nace de un
/// iterador visible (`iter()`, un rango, …). Sin nacimiento visible no
/// hay marca: `Option::map` y `Result::map` no son bucles.
const CHAIN_TRAVERSAL: &[&str] = &[
    "any", "all", "position", "rposition", "find", "find_map", "filter", "filter_map",
    "map", "flat_map", "fold", "try_fold", "reduce", "inspect", "scan", "take_while",
    "skip_while", "max_by", "max_by_key", "min_by", "min_by_key", "for_each", "try_for_each",
    "partition_point", "retain",
];

/// Llamadas que hacen nacer una cadena de iterador sobre el receptor.
const ITER_SOURCES: &[&str] = &[
    "iter", "iter_mut", "into_iter", "chars", "char_indices", "bytes", "lines", "keys",
    "values", "split", "split_ascii_whitespace", "split_whitespace", "splitn",
    "rsplit", "rsplitn", "enumerate", "zip", "chain", "copied", "cloned", "flatten",
    "rev", "take", "skip", "step_by", "cycle", "repeat",
];

/// `loop_marks` de un texto Rust. Un texto que no se puede analizar
/// devuelve marcas vacías (sin error): quien llama deja el paso sin
/// marca.
pub fn loop_marks(src: &str) -> LoopMarks {
    let Some(tree) = rust_tree(src) else {
        return LoopMarks::default();
    };
    let mut out = LoopMarks::default();
    visit(tree.root_node(), src, 0, 0, 0, &mut out);
    out
}

/// `loop_marks` de un rango de líneas (la función que va de `start`
/// a `end`, 1-based): el texto se corta y se analiza ese fragmento,
/// con las líneas ya corridas a su número global. Quien responde
/// `--sequence` solo paga el parseo de las funciones del relato, no
/// el archivo entero por cada una.
pub fn loop_marks_range(src: &str, start: u32, end: u32) -> LoopMarks {
    if start == 0 || end < start {
        return LoopMarks::default();
    }
    let mut lo = None;
    let mut hi = src.len();
    let mut pos = 0usize;
    for (i, l) in src.split_inclusive('\n').enumerate() {
        let ln = i as u32 + 1;
        if ln == start {
            lo = Some(pos);
        }
        if ln == end + 1 {
            hi = pos;
            break;
        }
        pos += l.len();
    }
    let Some(lo) = lo else {
        return LoopMarks::default();
    };
    let frag = &src[lo..hi];
    // Pre-escaneo: sin una palabra de bucle ni un nombre de recorrido
    // no puede haber marca (ni bucle propio ni sitio adentro), así que
    // el parseo se ahorra y el resultado es el mismo que daría el
    // árbol. Las marcas, cuando las hay, salen siempre del árbol.
    const NEEDLES: &[&str] = &[
        "for", "while", "loop", "any", "all", "position", "rposition", "find", "filter",
        "map", "flat_map", "fold", "for_each", "try_for_each", "reduce", "inspect", "scan",
        "take_while", "skip_while", "max_by", "min_by", "partition_point", "retain",
    ];
    if !NEEDLES.iter().any(|n| frag.contains(n)) {
        return LoopMarks::default();
    }
    let Some(tree) = parse_frag(frag) else {
        return LoopMarks::default();
    };
    let mut out = LoopMarks::default();
    visit(tree.root_node(), frag, start - 1, 0, 0, &mut out);
    out
}

thread_local! {
    /// Un parser por hilo, reutilizado entre fragmentos: crearlo y
    /// fijarle el lenguaje por fragmento pesaba en el `--sequence`
    /// caliente de un árbol con cientos de funciones.
    static FRAG_PARSER: std::cell::RefCell<Option<tree_sitter::Parser>> =
        const { std::cell::RefCell::new(None) };
}

fn parse_frag(frag: &str) -> Option<tree_sitter::Tree> {
    FRAG_PARSER.with(|p| {
        let mut p = p.borrow_mut();
        if p.is_none() {
            let mut parser = tree_sitter::Parser::new();
            let language: tree_sitter::Language = tree_sitter_rust::LANGUAGE.into();
            if parser.set_language(&language).is_err() {
                return None;
            }
            *p = Some(parser);
        }
        p.as_mut().expect("parser set above").parse(frag, None)
    })
}

pub(crate) fn mark_loop(fn_line: u32, out: &mut LoopMarks) {
    if fn_line != 0 {
        out.fns_with_loop.insert(fn_line);
    }
}

/// El nombre llamado por un `call_expression`: el identificador, el
/// campo de un método (`self.guardar` → `guardar`) o el último tramo
/// de una ruta (`a::b::guardar` → `guardar`). Algo más complicado
/// (un cierre invocado, un paréntesis) no tiene nombre que comparar.
fn called_name(call: Node<'_>, src: &str) -> String {
    let Some(f) = call.child_by_field_name("function") else {
        return String::new();
    };
    name_of(f, src)
}

fn name_of(f: Node<'_>, src: &str) -> String {
    match f.kind() {
        "identifier" => text(f, src).to_owned(),
        "field_expression" => f
            .child_by_field_name("field")
            .map(|n| text(n, src).to_owned())
            .unwrap_or_default(),
        "scoped_identifier" => f
            .child_by_field_name("name")
            .map(|n| text(n, src).to_owned())
            .unwrap_or_default(),
        "generic_function" => children_of(f)
            .into_iter()
            .next()
            .map(|n| name_of(n, src))
            .unwrap_or_default(),
        _ => String::new(),
    }
}

/// El método `m` y su receptor de un `call_expression` de la forma
/// `receptor.m(...)`; `None` si no es llamada de método.
fn method_and_receiver<'a>(call: Node<'a>, src: &str) -> Option<(String, Node<'a>)> {
    let f = call.child_by_field_name("function")?;
    let f = if f.kind() == "generic_function" {
        children_of(f).into_iter().next()?
    } else {
        f
    };
    if f.kind() != "field_expression" {
        return None;
    }
    let field = f.child_by_field_name("field")?;
    let receiver = f.child_by_field_name("value")?;
    Some((text(field, src).to_owned(), receiver))
}

/// ¿La cadena que trae `n` nace, a la vista, de un iterador? Se baja
/// por la cadena de métodos hasta la fuente: una llamada fuente
/// (`iter()`, `chars()`, …), un rango, `&` o paréntesis alrededor de
/// algo así. Un identificador a secas no dice de dónde nace: fuera.
fn born_from_iterator(n: Node<'_>, src: &str) -> bool {
    let mut cur = n;
    loop {
        match cur.kind() {
            "call_expression" => match method_and_receiver(cur, src) {
                Some((m, _)) if ITER_SOURCES.contains(&m.as_str()) => return true,
                Some((_, recv)) => cur = recv,
                None => return false,
            },
            "range_expression" => return true,
            "parenthesized_expression" | "reference_expression" => {
                match children_of(cur).into_iter().find(|c| c.is_named()) {
                    Some(inner) => cur = inner,
                    None => return false,
                }
            }
            _ => return false,
        }
    }
}

/// ¿Un argumento es el cierre o la ruta de un recorrido? El cierre
/// corre por elemento; la ruta también (la nombra, no la ejecuta acá).
fn is_traversal_arg(n: Node<'_>) -> bool {
    matches!(
        n.kind(),
        "closure_expression" | "identifier" | "scoped_identifier" | "field_expression"
    )
}

/// Si `call` es un recorrido por elemento: devuelve `true` y deja en
/// `closure_args` qué argumentos suyos corren por elemento.
fn traversal_args(call: Node<'_>, src: &str) -> Option<BTreeSet<usize>> {
    let (method, receiver) = method_and_receiver(call, src)?;
    let always = ALWAYS_TRAVERSAL.contains(&method.as_str());
    if !always
        && !(CHAIN_TRAVERSAL.contains(&method.as_str()) && born_from_iterator(receiver, src))
    {
        return None;
    }
    let args = call.child_by_field_name("arguments")?;
    let mut hit = BTreeSet::new();
    for (i, a) in children_of(args)
        .into_iter()
        .filter(|c| c.is_named())
        .enumerate()
    {
        if is_traversal_arg(a) {
            hit.insert(i);
        }
    }
    if hit.is_empty() {
        return None;
    }
    Some(hit)
}

/// Cada hijo de `node`, con un cursor: sin asignar un vector por nodo
/// (el árbol entero pasa por acá y `--sequence` no puede demorarse).
pub(crate) fn each<'a>(node: Node<'a>, mut f: impl FnMut(Node<'a>)) {
    let mut cur = node.walk();
    if cur.goto_first_child() {
        loop {
            f(cur.node());
            if !cur.goto_next_sibling() {
                break;
            }
        }
    }
}

fn visit(node: Node<'_>, src: &str, base: u32, depth: u32, fn_line: u32, out: &mut LoopMarks) {
    match node.kind() {
        // Otra función: su cuerpo no corre con esta; lo que tenga
        // dentro es de ella (sitios y bucle propio).
        "function_item" | "function_signature_item" => {
            let fl = line_of(node) + base;
            each(node, |c| visit(c, src, base, 0, fl, out));
        }
        // Un cierre no pasado a un recorrido no corre por la definición:
        // su contenido no cuenta como dentro del bucle que lo envuelve.
        "closure_expression" => {
            let body = node.child_by_field_name("body");
            each(node, |c| {
                let d = if Some(c.id()) == body.map(|b| b.id()) { 0 } else { depth };
                visit(c, src, base, d, fn_line, out);
            });
        }
        "for_expression" => {
            mark_loop(fn_line, out);
            let body = node.child_by_field_name("body");
            each(node, |c| {
                // La expresión que recorre (`for x in f(y)`) corre una
                // vez; el cuerpo, en cada vuelta.
                let d = if Some(c.id()) == body.map(|b| b.id()) { depth + 1 } else { depth };
                visit(c, src, base, d, fn_line, out);
            });
        }
        "while_expression" => {
            mark_loop(fn_line, out);
            // Condición y cuerpo corren en cada vuelta.
            each(node, |c| visit(c, src, base, depth + 1, fn_line, out));
        }
        "loop_expression" => {
            mark_loop(fn_line, out);
            each(node, |c| visit(c, src, base, depth + 1, fn_line, out));
        }
        // Lo que sale con `return`/`break` ya no da otra vuelta.
        "return_expression" | "break_expression" => {
            each(node, |c| visit(c, src, base, 0, fn_line, out));
        }
        "call_expression" => {
            out.sites.push(LoopSite {
                line: line_of(node) + base,
                name: called_name(node, src),
                inside_loop: depth > 0,
                fn_line,
            });
            if let Some(per_elem) = traversal_args(node, src) {
                mark_loop(fn_line, out);
                if let Some(recv) = method_and_receiver(node, src).map(|(_, r)| r) {
                    // El receptor se evalúa una vez (él decide sus
                    // propios cierres de recorrido hacia adentro).
                    visit(recv, src, base, depth, fn_line, out);
                } else if let Some(f) = node.child_by_field_name("function") {
                    visit(f, src, base, depth, fn_line, out);
                }
                if let Some(args) = node.child_by_field_name("arguments") {
                    let mut i = 0usize;
                    each(args, |a| {
                        if !a.is_named() {
                            return;
                        }
                        let mine = per_elem.contains(&i);
                        i += 1;
                        let d = if mine { depth + 1 } else { depth };
                        if mine && a.kind() == "closure_expression" {
                            // El cuerpo del cierre de recorrido corre por
                            // elemento; no pasa por la rama genérica, que
                            // resetea los cierres no pasados a un recorrido.
                            let body = a.child_by_field_name("body");
                            each(a, |c| {
                                let cd = if Some(c.id()) == body.map(|b| b.id()) { d } else { depth };
                                visit(c, src, base, cd, fn_line, out);
                            });
                        } else {
                            visit(a, src, base, d, fn_line, out);
                        }
                    });
                }
            } else {
                each(node, |c| visit(c, src, base, depth, fn_line, out));
            }
        }
        // El cuerpo de una macro no es árbol de llamadas: no se baja.
        "macro_invocation" => {}
        _ => {
            each(node, |c| visit(c, src, base, depth, fn_line, out));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(src: &str, name: &str) -> Option<bool> {
        loop_marks(src)
            .sites
            .iter()
            .find(|s| s.name == name)
            .map(|s| s.inside_loop)
    }

    #[test]
    fn for_body_counts_header_does_not() {
        let src = "fn f(v: Vec<i32>) { for x in g(v) { h(x); } }";
        let m = loop_marks(src);
        assert_eq!(inside(src, "h"), Some(true));
        assert_eq!(inside(src, "g"), Some(false));
        assert!(m.fns_with_loop.contains(&1));
    }

    #[test]
    fn while_condition_counts_return_does_not() {
        let src = "fn f() { while g() { if x() { return h(); } } }";
        assert_eq!(inside(src, "g"), Some(true));
        assert_eq!(inside(src, "h"), Some(false));
    }

    #[test]
    fn iterator_closure_counts_option_map_does_not() {
        let src = "fn f(v: Vec<i32>, o: Option<i32>) { \
             v.iter().any(|x| h(*x)); o.map(|x| h(x)); }";
        let m = loop_marks(src);
        assert_eq!(
            m.sites.iter().filter(|s| s.name == "h").map(|s| s.inside_loop).collect::<Vec<_>>(),
            vec![true, false]
        );
        assert!(m.fns_with_loop.contains(&1));
    }

    #[test]
    fn option_map_alone_is_no_loop() {
        let src = "fn f(o: Option<i32>) { o.map(|x| h(x)); }";
        let m = loop_marks(src);
        assert_eq!(inside(src, "h"), Some(false));
        assert!(m.fns_with_loop.is_empty());
    }

    #[test]
    fn unpassed_closure_body_does_not_count() {
        let src = "fn f(v: Vec<i32>) { for x in &v { let c = || h(x); c(); } }";
        // `c()` sí está en el cuerpo del for; `h` vive en el cierre.
        let m = loop_marks(src);
        assert_eq!(
            m.sites.iter().find(|s| s.name == "h").map(|s| s.inside_loop),
            Some(false)
        );
        assert_eq!(
            m.sites.iter().find(|s| s.name == "c").map(|s| s.inside_loop),
            Some(true)
        );
    }

    #[test]
    fn path_argument_is_a_traversal() {
        let src = "fn es_vacia(s: &str) -> bool { s.is_empty() } \
             fn f(v: Vec<String>) { let _ = v.iter().any(es_vacia); }";
        let m = loop_marks(src);
        assert!(m.fns_with_loop.contains(&1) || m.fns_with_loop.len() == 1);
    }

    #[test]
    fn nested_function_resets() {
        let src = "fn f(v: Vec<i32>) { for x in &v { fn g() { h(); } g(); } }";
        let m = loop_marks(src);
        assert_eq!(inside(src, "h"), Some(false));
        assert_eq!(
            m.sites.iter().find(|s| s.name == "g").map(|s| s.inside_loop),
            Some(true)
        );
    }
}
