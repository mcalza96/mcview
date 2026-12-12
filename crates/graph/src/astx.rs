//! Fingerprint estructural (`core._fingerprint`, `skeleton`, `blocks`)
//! sobre el árbol AST serializado con la forma de CPython.
//!
//! Python anonima (`_Anonymizer`) y vuelca con `ast.dump(...,
//! annotate_fields=False)`. Este módulo replica ambas cosas sobre un árbol
//! JSON con la misma forma que produce un walker de `ast`:
//! `{"t": tipo, "_line": n, "_end": n, "f": [[campo, valor], ...]}` con los
//! campos en el orden de `_fields` y un marcador `{"__missing": true}` para
//! el atributo ausente. La extracción (otro crate) es quien debe emitir esta
//! forma; aquí se porta la selección de bloques, la anonimización, el
//! formato de volcado y su comparación por igualdad de string.

use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::Symbol;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NodeMeta {
    /// Campos cuyo default de clase es `None` (el volcado de CPython los
    /// omite y pasa a modo keyword desde ahí).
    #[serde(default)]
    pub none_defaults: BTreeSet<String>,
    /// Campos anotados como `list[...]` (el volcado los bufferiza si van
    /// vacíos en vez de descartarlos al instante).
    #[serde(default)]
    pub list_fields: BTreeSet<String>,
}

pub type AstMeta = BTreeMap<String, NodeMeta>;

fn is_missing(v: &Value) -> bool {
    v.get("__missing").and_then(|x| x.as_bool()) == Some(true)
}

fn node_type(v: &Value) -> Option<&str> {
    v.get("t").and_then(|x| x.as_str())
}

fn fields(v: &Value) -> Option<&Vec<Value>> {
    v.get("f").and_then(|x| x.as_array())
}

pub fn field<'a>(v: &'a Value, name: &str) -> Option<&'a Value> {
    fields(v)?.iter().find_map(|pair| {
        if pair.get(0).and_then(|x| x.as_str()) == Some(name) {
            pair.get(1)
        } else {
            None
        }
    })
}

fn field_list<'a>(v: &'a Value, name: &str) -> Vec<&'a Value> {
    match field(v, name).and_then(|x| x.as_array()) {
        Some(items) => items.iter().collect(),
        None => Vec::new(),
    }
}

/// Hijos nodo en el orden de `ast.iter_child_nodes`: por campo de `_fields`,
/// extendiendo las listas en orden.
fn child_nodes<'a>(v: &'a Value) -> Vec<&'a Value> {
    let mut out = Vec::new();
    if let Some(fs) = fields(v) {
        for pair in fs {
            if let Some(val) = pair.get(1) {
                if node_type(val).is_some() {
                    out.push(val);
                } else if let Some(items) = val.as_array() {
                    for item in items {
                        if node_type(item).is_some() {
                            out.push(item);
                        }
                    }
                }
            }
        }
    }
    out
}

/// `ast.walk`: BFS con cola.
fn walk<'a>(root: &'a Value) -> Vec<&'a Value> {
    let mut out = Vec::new();
    let mut queue: VecDeque<&Value> = VecDeque::new();
    queue.push_back(root);
    while let Some(n) = queue.pop_front() {
        out.push(n);
        for c in child_nodes(n) {
            queue.push_back(c);
        }
    }
    out
}

fn lineno(v: &Value) -> Option<i64> {
    v.get("_line").and_then(|x| x.as_i64())
}

/// `_def_of`: primer FunctionDef/AsyncFunctionDef del walk con esa línea y nombre.
fn def_of<'a>(tree: &'a Value, s: &Symbol) -> Option<&'a Value> {
    for n in walk(tree) {
        let t = node_type(n)?;
        if (t == "FunctionDef" || t == "AsyncFunctionDef")
            && lineno(n) == Some(s.line)
            && field(n, "name").and_then(|x| x.as_str()) == Some(s.name.as_str())
        {
            return Some(n);
        }
    }
    None
}

// ---------------------------------------------------------- nested bodies

fn compuestos(t: &str) -> Option<Vec<(&'static str, &'static str)>> {
    let v: Vec<(&'static str, &'static str)> = match t {
        "If" => vec![("body", "if"), ("orelse", "else")],
        "For" | "AsyncFor" => vec![("body", "for"), ("orelse", "for-else")],
        "While" => vec![("body", "while"), ("orelse", "while-else")],
        "With" | "AsyncWith" => vec![("body", "with")],
        "Try" => vec![("body", "try"), ("orelse", "try-else"), ("finalbody", "finally")],
        "ExceptHandler" => vec![("body", "except")],
        _ => return None,
    };
    Some(v)
}

struct NestedBody {
    node: Value,
    label: &'static str,
    body: Vec<Value>,
}

/// `_nested_bodies`: pila LIFO explícita que poda en def/class. El orden de
/// emisión es observable (es el orden de `blocks()`), así que se replica tal
/// cual: se apilan los cuerpos emitidos y los `handlers`, en ese orden.
fn nested_bodies(root: &Value) -> Vec<NestedBody> {
    let mut out = Vec::new();
    let mut stack: Vec<Value> = field_list(root, "body").iter().map(|v| (*v).clone()).collect();
    while let Some(n) = stack.pop() {
        let t = match node_type(&n) {
            Some(t) => t.to_string(),
            None => continue,
        };
        if t == "FunctionDef" || t == "AsyncFunctionDef" || t == "ClassDef" {
            continue;
        }
        let campos = match compuestos(&t) {
            Some(c) => c,
            None => continue,
        };
        for (campo, label) in campos {
            let body = field_list(&n, campo);
            if !body.is_empty() {
                let body_vals: Vec<Value> = body.iter().map(|v| (*v).clone()).collect();
                out.push(NestedBody {
                    node: n.clone(),
                    label,
                    body: body_vals.clone(),
                });
                stack.extend(body_vals);
            }
        }
        stack.extend(field_list(&n, "handlers").iter().map(|v| (*v).clone()));
    }
    out
}

// ------------------------------------------------------------ anonymizer

fn anonymize_value(v: &Value) -> Value {
    match v {
        Value::Array(items) => Value::Array(items.iter().map(anonymize_value).collect()),
        _ if node_type(v).is_some() => anonymize_node(v),
        _ => v.clone(),
    }
}

fn anonymize_node(v: &Value) -> Value {
    let t = node_type(v).unwrap_or("").to_string();
    let fs = fields(v).cloned().unwrap_or_default();
    let null = Value::Null;
    let get = |name: &str| -> Value {
        fs.iter()
            .find(|p| p.get(0).and_then(|x| x.as_str()) == Some(name))
            .and_then(|p| p.get(1).cloned())
            .unwrap_or_else(|| null.clone())
    };
    let mk = |pairs: Vec<(String, Value)>| -> Value {
        json!({
            "t": t,
            "f": pairs.into_iter().map(|(k, val)| json!([k, val])).collect::<Vec<_>>(),
        })
    };
    let _line = v.get("_line").cloned();
    match t.as_str() {
        // visit_Name: Name(id="_", ctx=ctx) con la ubicación copiada.
        "Name" => {
            let mut node = mk(vec![
                ("id".to_string(), json!("_")),
                ("ctx".to_string(), anonymize_value(&get("ctx"))),
            ]);
            if let Some(l) = _line {
                node["_line"] = l;
            }
            node
        }
        // visit_Constant: Constant(value="_") — `kind` queda AUSENTE.
        "Constant" => {
            let mut node = mk(vec![
                ("value".to_string(), json!("_")),
                ("kind".to_string(), json!({"__missing": true})),
            ]);
            if let Some(l) = _line {
                node["_line"] = l;
            }
            node
        }
        // visit_arg: arg="_", annotation=None (sin visitar hijos).
        "arg" => {
            let mut node = mk(vec![
                ("arg".to_string(), json!("_")),
                ("annotation".to_string(), Value::Null),
                ("type_comment".to_string(), get("type_comment")),
            ]);
            if let Some(l) = _line {
                node["_line"] = l;
            }
            node
        }
        // visit_Attribute: generic_visit primero, attr="_" después.
        "Attribute" => {
            let mut node = mk(vec![
                ("value".to_string(), anonymize_value(&get("value"))),
                ("attr".to_string(), json!("_")),
                ("ctx".to_string(), anonymize_value(&get("ctx"))),
            ]);
            if let Some(l) = _line {
                node["_line"] = l;
            }
            node
        }
        // visit_keyword: generic_visit primero, arg="_" después (también si era None).
        "keyword" => {
            let mut node = mk(vec![
                ("arg".to_string(), json!("_")),
                ("value".to_string(), anonymize_value(&get("value"))),
            ]);
            if let Some(l) = _line {
                node["_line"] = l;
            }
            node
        }
        _ => {
            let mut node = json!({
                "t": t,
                "f": fs.iter().map(|p| {
                    let name = p.get(0).cloned().unwrap_or(Value::Null);
                    let val = p.get(1).cloned().unwrap_or(Value::Null);
                    json!([name, anonymize_value(&val)])
                }).collect::<Vec<_>>(),
            });
            if let Some(l) = _line {
                node["_line"] = l;
            }
            node
        }
    }
}

// ------------------------------------------------------------------ dump

fn py_float_repr(v: f64) -> String {
    if v.is_nan() {
        return "nan".to_string();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".to_string() } else { "-inf".to_string() };
    }
    let s = format!("{v:?}");
    if let Some((mant, exp)) = s.split_once('e') {
        let e: i32 = exp.parse().unwrap_or(0);
        if (-4..16).contains(&e) {
            // Python escribe fijo en este rango: expandir el mantisse corto.
            let (neg, mant) = if let Some(m) = mant.strip_prefix('-') {
                (true, m)
            } else {
                (false, mant)
            };
            let digits: String = mant.chars().filter(|c| *c != '.').collect();
            let point = (e + 1) as usize;
            let mut out = String::new();
            if neg {
                out.push('-');
            }
            if point >= digits.len() {
                out.push_str(&digits);
                for _ in digits.len()..point {
                    out.push('0');
                }
                out.push_str(".0");
            } else if point == 0 {
                out.push_str("0.");
                out.push_str(&digits);
            } else {
                out.push_str(&digits[..point]);
                out.push('.');
                out.push_str(&digits[point..]);
            }
            out
        } else {
            let sign = if e >= 0 { "+" } else { "-" };
            format!("{mant}e{sign}{:02}", e.abs())
        }
    } else {
        s
    }
}

fn py_str_is_printable(c: char) -> bool {
    if c == ' ' {
        return true;
    }
    if c.is_control() {
        return false;
    }
    // Zs/Zl/Zp/Cf que Python marca no imprimibles (aproximación suficiente
    // para los nombres que sobreviven a la anonimización).
    matches!(
        c,
        '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}'
            | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}' | '\u{00ad}'
    ) == false
}

fn py_str_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::new();
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ if c == quote => {
                out.push('\\');
                out.push(c);
            }
            _ if py_str_is_printable(c) => out.push(c),
            _ => {
                let cp = c as u32;
                if cp <= 0xff {
                    out.push_str(&format!("\\x{cp:02x}"));
                } else if cp <= 0xffff {
                    out.push_str(&format!("\\u{cp:04x}"));
                } else {
                    out.push_str(&format!("\\U{cp:08x}"));
                }
            }
        }
    }
    out.push(quote);
    out
}

fn py_bytes_repr(hex: &str) -> String {
    let mut bytes = Vec::new();
    let b = hex.as_bytes();
    let mut i = 0;
    while i + 1 < b.len() {
        let hi = (b[i] as char).to_digit(16).unwrap_or(0);
        let lo = (b[i + 1] as char).to_digit(16).unwrap_or(0);
        bytes.push(((hi << 4) | lo) as u8);
        i += 2;
    }
    let text: String = bytes.iter().map(|&x| x as char).collect();
    format!("b{}", py_str_repr(&text))
}

fn py_repr(v: &Value) -> String {
    match v {
        Value::Null => "None".to_string(),
        Value::Bool(b) => {
            if *b {
                "True".to_string()
            } else {
                "False".to_string()
            }
        }
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(u) = n.as_u64() {
                u.to_string()
            } else if let Some(f) = n.as_f64() {
                py_float_repr(f)
            } else {
                n.to_string()
            }
        }
        Value::String(s) => py_str_repr(s),
        Value::Array(_) => "[]".to_string(),
        Value::Object(_) => {
            if let Some(hex) = v.get("__bytes__").and_then(|x| x.as_str()) {
                py_bytes_repr(hex)
            } else if v.get("__ellipsis").is_some() {
                "Ellipsis".to_string()
            } else if let Some(c) = v.get("__complex__").and_then(|x| x.as_array()) {
                let re = c.first().and_then(|x| x.as_f64()).unwrap_or(0.0);
                let im = c.get(1).and_then(|x| x.as_f64()).unwrap_or(0.0);
                if re == 0.0 {
                    format!("{}j", py_float_repr(im))
                } else {
                    let sign = if im < 0.0 { "-" } else { "+" };
                    format!("({}{sign}{}j)", py_float_repr(re), py_float_repr(im.abs()))
                }
            } else {
                "{}".to_string()
            }
        }
    }
}

fn format_value(v: &Value, meta: &AstMeta) -> String {
    if node_type(v).is_some() {
        format_node(v, meta)
    } else if let Some(items) = v.as_array() {
        let parts: Vec<String> = items.iter().map(|x| format_value(x, meta)).collect();
        format!("[{}]", parts.join(", "))
    } else {
        py_repr(v)
    }
}

/// Réplica de `ast.dump(node, annotate_fields=False)` (Python 3.14): omite
/// campos `None` con default de clase `None` y listas vacías, bufferiza las
/// listas vacías de campos `list[...]` hasta el próximo campo con valor, y
/// pasa a `nombre=valor` desde el primer campo omitido por esas dos reglas.
fn format_node(node: &Value, meta: &AstMeta) -> String {
    let t = node_type(node).unwrap_or("");
    let empty_meta = NodeMeta::default();
    let m = meta.get(t).unwrap_or(&empty_meta);
    let mut args: Vec<String> = Vec::new();
    let mut buffer: Vec<String> = Vec::new();
    let mut keywords = false;
    if let Some(fs) = fields(node) {
        for pair in fs {
            let name = pair.get(0).and_then(|x| x.as_str()).unwrap_or("");
            let value = pair.get(1).cloned().unwrap_or(Value::Null);
            if is_missing(&value) {
                keywords = true;
                continue;
            }
            if value.is_null() && m.none_defaults.contains(name) {
                keywords = true;
                continue;
            }
            if value.as_array().map(|a| a.is_empty()).unwrap_or(false)
                && m.list_fields.contains(name)
            {
                if !keywords {
                    buffer.push("[]".to_string());
                }
                continue;
            }
            if !keywords {
                args.append(&mut buffer);
            }
            let formatted = format_value(&value, meta);
            if keywords {
                args.push(format!("{name}={formatted}"));
            } else {
                args.push(formatted);
            }
        }
    }
    format!("{t}({})", args.join(", "))
}

pub fn dump(node: &Value, meta: &AstMeta) -> String {
    format_node(node, meta)
}

// ------------------------------------------------------------- fingerprint

fn is_expr_constant(stmt: &Value) -> bool {
    node_type(stmt) == Some("Expr")
        && field(stmt, "value")
            .map(|v| node_type(v) == Some("Constant"))
            .unwrap_or(false)
}

/// `_fingerprint`: filtra statements Expr(Constant) (docstrings), exige el
/// mínimo, anonima y vuelca. Devuelve el string de `ast.dump`.
pub fn fingerprint(body: &[Value], min_statements: usize, meta: &AstMeta) -> Option<String> {
    let body: Vec<Value> = body
        .iter()
        .filter(|s| !is_expr_constant(s))
        .cloned()
        .collect();
    if body.len() < min_statements {
        return None;
    }
    let module = json!({
        "t": "Module",
        "f": [["body", body], ["type_ignores", []]],
    });
    let anon = anonymize_node(&module);
    Some(dump(&anon, meta))
}

pub fn skeleton(tree: &Value, s: &Symbol, min_statements: usize, meta: &AstMeta) -> Option<String> {
    let def = def_of(tree, s)?;
    let body = field_list(def, "body");
    let body: Vec<Value> = body.iter().map(|v| (*v).clone()).collect();
    fingerprint(&body, min_statements, meta)
}

/// `Project.blocks`: (línea del nodo compuesto, etiqueta, fingerprint) por
/// bloque anidado. La guarda `body is not root.body` de Python nunca excluye
/// nada (los cuerpos compuestos nunca son el cuerpo de la función).
pub fn blocks(
    tree: &Value,
    s: &Symbol,
    min_statements: usize,
    meta: &AstMeta,
) -> Vec<(i64, String, String)> {
    let root = match def_of(tree, s) {
        Some(r) => r.clone(),
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    for nb in nested_bodies(&root) {
        if let Some(h) = fingerprint(&nb.body, min_statements, meta) {
            out.push((
                lineno(&nb.node).unwrap_or(s.line),
                nb.label.to_string(),
                h,
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn volcado_sin_campos_replica_ast_dump() {
        // FunctionDef('f', arguments([], [arg('a')], [Constant(2)]), ...) en
        // Python es arguments([], [arg('a'), arg('b')], arg('c'), [arg('d')],
        // [None], arg('e'), [Constant(2)]) — los campos vacíos intermedios
        // se bufferizan y aparecen; los finales se omiten.
        let meta: AstMeta = [
            (
                "arguments".to_string(),
                NodeMeta {
                    none_defaults: ["vararg".to_string(), "kwarg".to_string()]
                        .into_iter()
                        .collect(),
                    list_fields: [
                        "posonlyargs".to_string(),
                        "args".to_string(),
                        "kwonlyargs".to_string(),
                        "kw_defaults".to_string(),
                        "defaults".to_string(),
                    ]
                    .into_iter()
                    .collect(),
                },
            ),
            (
                "arg".to_string(),
                NodeMeta {
                    none_defaults: ["annotation".to_string(), "type_comment".to_string()]
                        .into_iter()
                        .collect(),
                    list_fields: BTreeSet::new(),
                },
            ),
        ]
        .into_iter()
        .collect();
        let node = json!({
            "t": "arguments",
            "f": [
                ["posonlyargs", []],
                ["args", [{"t": "arg", "f": [["arg", "a"], ["annotation", null], ["type_comment", null]]}]],
                ["vararg", null],
                ["kwonlyargs", []],
                ["kw_defaults", [null]],
                ["kwarg", null],
                ["defaults", []]
            ]
        });
        assert_eq!(
            dump(&node, &meta),
            "arguments([], [arg('a')], kw_defaults=[None])"
        );
    }
}
