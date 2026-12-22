//! Per-file facts from Python source: a literal transcription of
//! `extraction/core.py::_extract`, `_own_bound`, `_bound_only_inside` and
//! `_decorator_name`, run over the CPython-shaped tree from
//! [`crate::py_ast`]. Where the Python has a quirk (the `exc{k}`/`caso{k}`
//! branch marks that are built but never land because they are keyed on
//! non-direct children, `TryStar` not being a `Try`), the transcription
//! reproduces it — parity against the golden is the contract, not the
//! intent. See `crates/facts/tests/golden/facts.json`.

use crate::builtins::is_builtin;
use crate::py_ast::{Ctx, Kind, PyNode, Translator};
use crate::py_skeleton::{blocks_of, skeleton_of, slice as sliced};
use mcview_facts::{BlockEntry, BranchMark, DecoratorEntry, FileFacts, LocaleScope, RefSite, SkeletonEntry, SymbolFact};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

const ATTRIBUTE_WEIGHT: f64 = 0.25;

/// Breadth-first walk, mirroring `ast.walk`.
pub fn walk(root: &PyNode) -> Vec<&PyNode> {
    let mut out = Vec::new();
    let mut queue: VecDeque<&PyNode> = VecDeque::new();
    queue.push_back(root);
    while let Some(node) = queue.pop_front() {
        out.push(node);
        for child in &node.children {
            queue.push_back(child);
        }
    }
    out
}

fn is_function(node: &PyNode) -> Option<&str> {
    match &node.kind {
        Kind::Function { name, .. } => Some(name.as_str()),
        _ => None,
    }
}

fn is_class(node: &PyNode) -> Option<&str> {
    match &node.kind {
        Kind::Class { name, .. } => Some(name.as_str()),
        _ => None,
    }
}

fn is_comp_kind(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::ListComp | Kind::SetComp | Kind::DictComp | Kind::GeneratorExp
    )
}

/// Generator (`comprehension`) children of a comprehension node: elt/key/
/// value come first, then one Comprehension node per `for`.
fn generators_of(node: &PyNode) -> &[PyNode] {
    let start = if matches!(node.kind, Kind::DictComp) {
        2
    } else {
        1
    };
    &node.children[start..]
}

fn arguments_of(node: &PyNode) -> Option<&PyNode> {
    node.children.first()
}

fn params_of(arguments: &PyNode) -> &[String] {
    match &arguments.kind {
        Kind::Arguments { params, .. } => params,
        _ => &[],
    }
}

/// `_bound_only_inside` from `extraction/core.py`.
fn bound_only_inside(fn_node: &PyNode) -> BTreeSet<String> {
    let mut spans: BTreeMap<String, Vec<(u32, u32)>> = BTreeMap::new();
    for n in walk(fn_node) {
        let span = (
            n.line.unwrap_or(0),
            n.end.unwrap_or_else(|| n.line.unwrap_or(0)),
        );
        if is_comp_kind(&n.kind) {
            for g in generators_of(n) {
                let target = &g.children[0];
                for t in walk(target) {
                    if let Kind::Name { id, .. } = &t.kind {
                        spans.entry(id.clone()).or_default().push(span);
                    }
                }
            }
        } else if matches!(n.kind, Kind::Lambda) {
            if let Some(args) = arguments_of(n) {
                for p in params_of(args) {
                    spans.entry(p.clone()).or_default().push(span);
                }
            }
        }
    }
    if spans.is_empty() {
        return BTreeSet::new();
    }
    let mut reads: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for x in walk(fn_node) {
        if let Kind::Name { id, ctx: Ctx::Load } = &x.kind {
            if spans.contains_key(id) {
                reads
                    .entry(id.clone())
                    .or_default()
                    .push(x.line.unwrap_or(0));
            }
        }
    }
    spans
        .iter()
        .filter(|(name, sp)| {
            reads
                .get(*name)
                .map(|rs| {
                    rs.iter()
                        .all(|r| sp.iter().any(|(lo, hi)| lo <= r && r <= hi))
                })
                .unwrap_or(true)
        })
        .map(|(name, _)| name.clone())
        .collect()
}

/// `_own_bound` from `extraction/core.py`.
fn own_bound(fn_node: &PyNode) -> BTreeSet<String> {
    let mut bound: BTreeSet<String> = BTreeSet::new();
    let mut declared_outer: BTreeSet<String> = BTreeSet::new();
    let inner_only = bound_only_inside(fn_node);
    if let (Kind::Function { body, .. }, Some(args)) = (&fn_node.kind, arguments_of(fn_node)) {
        for p in params_of(args) {
            bound.insert(p.clone());
        }
        let mut stack: Vec<&PyNode> = fn_node.children[body.clone()].iter().collect();
        while let Some(n) = stack.pop() {
            match &n.kind {
                Kind::Function { .. } | Kind::Class { .. } => continue,
                Kind::Lambda => {
                    if let Some(args) = arguments_of(n) {
                        for p in params_of(args) {
                            if inner_only.contains(p) {
                                bound.insert(p.clone());
                            }
                        }
                        if let Kind::Arguments {
                            regular_defaults, ..
                        } = &args.kind
                        {
                            stack.extend(regular_defaults.iter().map(|i| &args.children[*i]));
                        }
                    }
                    if n.children.len() > 1 {
                        stack.push(&n.children[1]);
                    }
                    continue;
                }
                k if is_comp_kind(k) => {
                    for g in generators_of(n) {
                        let target = &g.children[0];
                        for t in walk(target) {
                            if let Kind::Name { id, .. } = &t.kind {
                                if inner_only.contains(id) {
                                    bound.insert(id.clone());
                                }
                            }
                        }
                        // iter, ifs, then elt/key/value — as in the oracle.
                        stack.extend(g.children[1..].iter());
                    }
                    let main_len = if matches!(k, Kind::DictComp) { 2 } else { 1 };
                    stack.extend(n.children[..main_len].iter());
                    continue;
                }
                Kind::Global { names } | Kind::Nonlocal { names } => {
                    declared_outer.extend(names.iter().cloned());
                }
                Kind::Name {
                    id,
                    ctx: Ctx::Store,
                } => {
                    bound.insert(id.clone());
                }
                Kind::ExceptHandler {
                    name: Some(name), ..
                } => {
                    bound.insert(name.clone());
                }
                _ => {}
            }
            stack.extend(n.children.iter());
        }
    }
    bound.difference(&declared_outer).cloned().collect()
}

/// `_decorator_name` from `extraction/core.py`.
fn decorator_name(d: &PyNode) -> String {
    let t = if matches!(d.kind, Kind::Call) {
        &d.children[0]
    } else {
        d
    };
    match &t.kind {
        Kind::Name { id, .. } => id.clone(),
        Kind::Attribute { attr, .. } => match &t.children[0].kind {
            Kind::Name { id, .. } => format!("{id}.{attr}"),
            _ => attr.clone(),
        },
        _ => String::new(),
    }
}

fn aliases_of(node: &PyNode) -> &[(String, Option<String>)] {
    match &node.kind {
        Kind::Import { aliases } | Kind::ImportFrom { aliases, .. } => aliases,
        _ => &[],
    }
}

fn descend(node: &PyNode, mark: Option<String>, branches: &mut BTreeMap<u32, String>) {
    let mut marked: HashMap<usize, String> = HashMap::new();
    let ptr = |n: &PyNode| n as *const PyNode as usize;
    match &node.kind {
        Kind::If { body, orelse } => {
            let line = node.line.unwrap_or(0);
            for kid in &node.children[body.clone()] {
                marked.insert(ptr(kid), format!("{line}#si"));
            }
            for kid in &node.children[orelse.clone()] {
                marked.insert(ptr(kid), format!("{line}#no"));
            }
        }
        Kind::Try {
            body,
            handlers,
            orelse,
        } => {
            let line = node.line.unwrap_or(0);
            for kid in &node.children[body.clone()] {
                marked.insert(ptr(kid), format!("{line}#try"));
            }
            for (k, handler) in node.children[handlers.clone()].iter().enumerate() {
                if let Kind::ExceptHandler { body: hbody, .. } = &handler.kind {
                    for kid in &handler.children[hbody.clone()] {
                        marked.insert(ptr(kid), format!("{line}#exc{k}"));
                    }
                }
            }
            for kid in &node.children[orelse.clone()] {
                marked.insert(ptr(kid), format!("{line}#else"));
            }
        }
        Kind::Match { cases } => {
            let line = node.line.unwrap_or(0);
            for (k, case) in node.children[cases.clone()].iter().enumerate() {
                if let Kind::MatchCase { body } = &case.kind {
                    for kid in &case.children[body.clone()] {
                        marked.insert(ptr(kid), format!("{line}#caso{k}"));
                    }
                }
            }
        }
        _ => {}
    }
    for child in &node.children {
        let sub = marked.get(&ptr(child)).cloned().or_else(|| mark.clone());
        if let (Some(m), Some(ln)) = (&sub, child.line) {
            for l in ln..=child.end.unwrap_or(ln) {
                branches.insert(l, m.clone());
            }
        }
        descend(child, sub, branches);
    }
}

fn visit_locales(
    node: &PyNode,
    heredados: &BTreeSet<String>,
    locales: &mut BTreeMap<(u32, String), BTreeSet<String>>,
) {
    for child in &node.children {
        if let Kind::Function { name, .. } = &child.kind {
            let mut own: BTreeSet<String> = heredados.clone();
            own.extend(own_bound(child));
            locales.insert((child.line.unwrap_or(0), name.clone()), own.clone());
            visit_locales(child, &own, locales);
        } else {
            visit_locales(child, heredados, locales);
        }
    }
}

/// `_extract` over the translated tree.
pub fn extract_from_py_ast(tree: &PyNode) -> FileFacts {
    // inventory — BFS (ast.walk) order
    let mut symbols = Vec::new();
    for n in walk(tree) {
        if let Some(name) = is_function(n) {
            symbols.push(SymbolFact {
                name: name.to_owned(),
                kind: "function".to_owned(),
                line: n.line.unwrap_or(0),
                end: n.end.unwrap_or_else(|| n.line.unwrap_or(0)),
                // T-RUST-04Q: only the Rust row resolves modules.
                module: String::new(),
            });
        } else if let Some(name) = is_class(n) {
            symbols.push(SymbolFact {
                name: name.to_owned(),
                kind: "class".to_owned(),
                line: n.line.unwrap_or(0),
                end: n.end.unwrap_or_else(|| n.line.unwrap_or(0)),
                // T-RUST-04Q: only the Rust row resolves modules.
                module: String::new(),
            });
        }
    }

    let mut locales_map: BTreeMap<(u32, String), BTreeSet<String>> = BTreeMap::new();
    visit_locales(tree, &BTreeSet::new(), &mut locales_map);

    let mut alias: BTreeMap<String, String> = BTreeMap::new();
    for n in walk(tree) {
        if matches!(n.kind, Kind::Import { .. } | Kind::ImportFrom { .. }) {
            for (name, asname) in aliases_of(n) {
                if let Some(asn) = asname {
                    if !asn.is_empty() && asn != name {
                        alias.insert(asn.clone(), last_component(name));
                    }
                }
            }
        }
    }

    let mut branches_map: BTreeMap<u32, String> = BTreeMap::new();
    descend(tree, None, &mut branches_map);

    let mut ref_sites: Vec<RefSite> = Vec::new();
    let mut decorators_map: BTreeMap<(u32, String), Vec<String>> = BTreeMap::new();
    for n in walk(tree) {
        let (dec_range, dec_name): (Option<std::ops::Range<usize>>, Option<String>) = match &n.kind
        {
            Kind::Function {
                name, decorators, ..
            } => (Some(decorators.clone()), Some(name.clone())),
            Kind::Class { name, decorators, .. } => (Some(decorators.clone()), Some(name.clone())),
            _ => (None, None),
        };
        if let (Some(range), Some(name)) = (dec_range, dec_name) {
            let decs: Vec<String> = n.children[range].iter().map(decorator_name).collect();
            decorators_map.insert((n.line.unwrap_or(0), name), decs);
        }

        if matches!(n.kind, Kind::Import { .. } | Kind::ImportFrom { .. }) {
            for (name, _) in aliases_of(n) {
                ref_sites.push(RefSite {
                    line: n.line.unwrap_or(0),
                    name: last_component(name),
                    fuerza: 1.0,
                    lexico: true,
                    // T-RUST-04Q: only the Rust row resolves paths.
                    path: String::new(),
                });
            }
            continue;
        }

        let found: Option<(String, f64, bool)> = match &n.kind {
            Kind::Name { id, ctx: Ctx::Load } => Some((id.clone(), 1.0, true)),
            Kind::Attribute {
                attr,
                ctx: Ctx::Load,
            } => Some((attr.clone(), ATTRIBUTE_WEIGHT, false)),
            _ => None,
        };
        if let Some((name, fuerza, lexico)) = found {
            if !name.is_empty() && !is_builtin(&name) {
                ref_sites.push(RefSite {
                    line: n.line.unwrap_or(0),
                    name,
                    fuerza,
                    lexico,
                    // T-RUST-04Q: only the Rust row resolves paths.
                    path: String::new(),
                });
            }
        }
    }

    // T-RUST-18J (PEP 562): `__getattr__`/`__dir__` definidos a nivel de
    // módulo los llama el sistema de importaciones al fallar un acceso a
    // atributo, sin que ningún nombre del proyecto los referencie. El módulo
    // declara ese uso implícito con un sitio a nivel de módulo: la línea 0
    // no pertenece a ningún símbolo (las reales empiezan en 1), así que
    // `owner` devuelve `None` y el sitio cae a `module_refs`, que `levels`
    // siembra como raíz. Dentro de una clase la semántica es distinta
    // (descriptor de instancia), así que solo cuentan los hijos directos
    // del módulo. Fuerza y lexico espejan una carga léxica real.
    for child in &tree.children {
        if let Kind::Function { name, .. } = &child.kind {
            if name == "__getattr__" || name == "__dir__" {
                ref_sites.push(RefSite {
                    line: 0,
                    name: name.clone(),
                    fuerza: 1.0,
                    lexico: true,
                    // T-RUST-04Q: only the Rust row resolves paths.
                    path: String::new(),
                });
            }
        }
    }

    // T-RUST-02B: one skeleton per function symbol (walk order) and the
    // nested-block fingerprints (`_nested_bodies` order). The bridge only
    // transports them; the minimum-statements rule is the consumer's, like
    // the Rust row.
    let mut skeletons: Vec<SkeletonEntry> = Vec::new();
    let mut blocks: Vec<BlockEntry> = Vec::new();
    for n in walk(tree) {
        if let Kind::Function { name, body, .. } = &n.kind {
            let line = n.line.unwrap_or(0);
            let body = sliced(n, body.start, body.end);
            skeletons.push(SkeletonEntry {
                line,
                name: name.clone(),
                skeleton: skeleton_of(body),
            });
            for (start, label, skeleton) in blocks_of(body) {
                blocks.push(BlockEntry {
                    line,
                    name: name.clone(),
                    label: label.to_owned(),
                    start,
                    skeleton,
                });
            }
        }
    }

    FileFacts {
        symbols,
        locales: locales_map
            .into_iter()
            .map(|((line, name), names)| LocaleScope {
                line,
                name,
                names: names.into_iter().collect(),
            })
            .collect(),
        alias,
        branches: branches_map
            .into_iter()
            .map(|(line, mark)| BranchMark { line, mark })
            .collect(),
        ref_sites,
        decorators: decorators_map
            .into_iter()
            .map(|((line, name), decorators)| DecoratorEntry {
                line,
                name,
                decorators,
            })
            .collect(),
        skeletons,
        blocks,
        // T-RUST-18M: solo la fila TypeScript registra default-exports.
        default_exports: Vec::new(),
        // T-RUST-18T retorno: solo TS registra named-exports; Python marca
        // exportado por nombre público en el puente (`homonym_exported`).
        named_exports: Vec::new(),
        strings: Vec::new(),
        // T-RUST-19C: solo la fila TypeScript distingue módulos, enlaces
        // de import y ambientes.
        is_module: false,
        imports: BTreeMap::new(),
        ambient: Vec::new(),
        reexports: Vec::new(),
        impl_methods: Vec::new(),
        // T-RUST-19AH: solo la fila Rust registra dueño y condiciones cfg.
        method_owners: Vec::new(),
        cfg_conds: Vec::new(),
        // T-RUST-19AE retorno M-722: solo la fila Rust registra usos de
        // macro de otro archivo.
        macro_uses: Vec::new(),
        // T-RUST-19H: solo la fila TypeScript registra esperas, Suspense
        // y directiva.
        waits: Vec::new(),
        suspense: Vec::new(),
        directive: String::new(),
    }
}

fn last_component(name: &str) -> String {
    name.rsplit('.').next().unwrap_or(name).to_owned()
}

/// Python source text → facts. A file that does not parse yields empty
/// facts (the oracle's `None`), never a panic.
pub fn extract_python(src: &str) -> FileFacts {
    let mut parser = tree_sitter::Parser::new();
    if parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .is_err()
    {
        return FileFacts::default();
    }
    let Some(tree) = parser.parse(src, None) else {
        return FileFacts::default();
    };
    let root = tree.root_node();
    if root.has_error() {
        return FileFacts::default();
    }
    let py = Translator::new(src).translate_module(root);
    extract_from_py_ast(&py)
}

// ------------------------------------------------------------- invocaciones

/// Métodos de `subprocess` que lanzan un proceso (T-RUST-19CV).
const LANZAN: &[&str] = &["run", "Popen", "call", "check_call", "check_output"];

fn texto<'a>(n: tree_sitter::Node<'_>, src: &'a str) -> &'a str {
    &src[n.byte_range()]
}

/// Ruta punteada de una expresión (`subprocess.run`, `sys.executable`):
/// solo nombres y atributos; cualquier otra cosa no es una ruta.
fn ruta(n: tree_sitter::Node<'_>, src: &str) -> Option<String> {
    match n.kind() {
        "identifier" => Some(texto(n, src).to_owned()),
        "attribute" => {
            let obj = n.child_by_field_name("object")?;
            let attr = n.child_by_field_name("attribute")?;
            Some(format!("{}.{}", ruta(obj, src)?, texto(attr, src)))
        }
        _ => None,
    }
}

/// Valor del literal de cadena en `n`, o `None` si no es un literal de
/// cadena estático (un nombre, un número, una f-string con interpolación).
fn literal(n: tree_sitter::Node<'_>, src: &str) -> Option<String> {
    match n.kind() {
        "string" => cadena(texto(n, src)),
        // Concatenación implícita (`"env-" "cache"`): una sola cadena.
        "concatenated_string" => {
            let mut out = String::new();
            for c in crate::invocaciones::named_children(n) {
                out.push_str(&cadena(texto(c, src))?);
            }
            Some(out)
        }
        _ => None,
    }
}

/// Texto de un literal de cadena de Python: prefijo y comillas fuera, escapes
/// resueltos salvo en los raw. `None` para f-strings (dinámicas).
fn cadena(raw: &str) -> Option<String> {
    let mut s = raw;
    let mut prefix = String::new();
    while let Some(c) = s.chars().next() {
        if !c.is_ascii_alphabetic() {
            break;
        }
        prefix.push(c);
        s = &s[c.len_utf8()..];
    }
    let p = prefix.to_ascii_lowercase();
    if p.contains('f') {
        return None;
    }
    let quote = s.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let q = if s.starts_with(&format!("{quote}{quote}{quote}")) {
        3
    } else {
        1
    };
    let fence: String = std::iter::repeat(quote).take(q).collect();
    let body = s.strip_prefix(&fence)?.strip_suffix(&fence)?;
    Some(if p.contains('r') {
        body.to_owned()
    } else {
        desescapar(body)
    })
}

/// Escapes de un literal de Python no raw; un escape desconocido conserva su
/// barra, como CPython.
fn desescapar(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let Some(e) = it.next() else {
            out.push('\\');
            break;
        };
        match e {
            '\n' => {}
            '\\' | '\'' | '"' => out.push(e),
            'a' => out.push('\u{7}'),
            'b' => out.push('\u{8}'),
            'f' => out.push('\u{c}'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'v' => out.push('\u{b}'),
            '0'..='7' => {
                let mut v = e.to_digit(8).unwrap_or(0);
                for _ in 0..2 {
                    match it.peek().and_then(|c| c.to_digit(8)) {
                        Some(d) => {
                            v = v * 8 + d;
                            it.next();
                        }
                        None => break,
                    }
                }
                out.push(char::from_u32(v).unwrap_or('\u{fffd}'));
            }
            'x' | 'u' | 'U' => {
                let want = match e {
                    'x' => 2,
                    'u' => 4,
                    _ => 8,
                };
                let mut v = 0u32;
                let mut got = 0;
                for _ in 0..want {
                    match it.peek().and_then(|c| c.to_digit(16)) {
                        Some(d) => {
                            v = v * 16 + d;
                            it.next();
                            got += 1;
                        }
                        None => break,
                    }
                }
                if got == want {
                    out.push(char::from_u32(v).unwrap_or('\u{fffd}'));
                }
            }
            other => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    out
}

/// Un docstring no es código: el literal que ocupa el primer enunciado de un
/// módulo, función o clase solo documenta.
fn es_docstring(n: tree_sitter::Node<'_>) -> bool {
    let Some(stmt) = n.parent() else {
        return false;
    };
    if stmt.kind() != "expression_statement" || stmt.named_child_count() != 1 {
        return false;
    }
    let Some(block) = stmt.parent() else {
        return false;
    };
    if block.kind() == "module" {
        return block.named_child(0) == Some(stmt);
    }
    if block.kind() != "block" {
        return false;
    }
    let Some(owner) = block.parent() else {
        return false;
    };
    matches!(owner.kind(), "function_definition" | "class_definition")
        && block.named_child(0) == Some(stmt)
}

/// ¿Algún decorador de `d` (un `decorated_definition`) termina en `test`?
fn decorador_de_test(d: tree_sitter::Node<'_>, src: &str) -> bool {
    let mut cursor = d.walk();
    let mut hay = false;
    for ch in d.children(&mut cursor) {
        if ch.kind() != "decorator" {
            continue;
        }
        let raw = texto(ch, src);
        let head = raw.trim_start_matches('@').split('(').next().unwrap_or("");
        if head.split('.').last() == Some("test") {
            hay = true;
            break;
        }
    }
    hay
}

/// ¿Cae en una función de test? Su nombre (`test_*`) o un decorador cuyo
/// último componente es `test`; el área del archivo la decide el llamador.
/// Los decoradores cuelgan del `decorated_definition`, no de la función.
fn en_test(n: tree_sitter::Node<'_>, src: &str) -> bool {
    let mut cur = Some(n);
    while let Some(x) = cur {
        match x.kind() {
            "function_definition" => {
                let name = x
                    .child_by_field_name("name")
                    .map(|m| texto(m, src))
                    .unwrap_or("");
                if name.starts_with("test_") {
                    return true;
                }
                if let Some(d) = x.parent().filter(|p| p.kind() == "decorated_definition") {
                    if decorador_de_test(d, src) {
                        return true;
                    }
                }
            }
            "decorated_definition" => {
                if decorador_de_test(x, src) {
                    return true;
                }
            }
            _ => {}
        }
        cur = x.parent();
    }
    false
}

// --------------------------------------------------------------- listas

/// Una asignación `nombre = <lista>` del archivo, con el ámbito que la
/// contiene y su posición: vale la última antes del uso.
struct Asignacion<'a> {
    scope: Option<tree_sitter::Node<'a>>,
    name: String,
    at: usize,
    rhs: tree_sitter::Node<'a>,
}

/// Ámbito de una expresión: la función (o lambda) que la contiene; `None` en
/// el módulo.
fn scope_de(n: tree_sitter::Node<'_>) -> Option<tree_sitter::Node<'_>> {
    let mut cur = n.parent();
    while let Some(x) = cur {
        if matches!(x.kind(), "function_definition" | "lambda") {
            return Some(x);
        }
        cur = x.parent();
    }
    None
}

fn asignaciones<'a>(
    root: tree_sitter::Node<'a>,
    src: &str,
) -> Vec<Asignacion<'a>> {
    let mut out = Vec::new();
    for n in crate::walk_nodes(root) {
        if n.kind() != "assignment" {
            continue;
        }
        let (Some(left), Some(right)) = (
            n.child_by_field_name("left"),
            n.child_by_field_name("right"),
        ) else {
            continue;
        };
        if left.kind() != "identifier" {
            continue;
        }
        out.push(Asignacion {
            scope: scope_de(n),
            name: texto(left, src).to_owned(),
            at: n.start_byte(),
            rhs: right,
        });
    }
    out
}

/// Los elementos de la lista que `n` vale, siguiendo asignaciones de
/// variables y sumas `a + b`. El segundo valor es `true` cuando la lista
/// queda abierta: se conocen los primeros elementos y el resto no.
fn lista<'a>(
    n: tree_sitter::Node<'a>,
    src: &str,
    asigs: &[Asignacion<'a>],
    at: usize,
    vistos: &mut std::collections::BTreeSet<usize>,
) -> Option<(Vec<tree_sitter::Node<'a>>, bool)> {
    use crate::invocaciones::named_children;
    match n.kind() {
        "list" => {
            // Un `*args` dentro de la lista se abre con lo que la variable
            // vale: `[b, *args]` es la misma invocación que la lista entera.
            let mut elems = Vec::new();
            let mut abierto = false;
            for c in named_children(n).into_iter().filter(|c| !c.is_extra()) {
                if c.kind() != "list_splat" {
                    elems.push(c);
                    continue;
                }
                let Some(inner) = c.named_child(0) else {
                    abierto = true;
                    break;
                };
                match lista(inner, src, asigs, at, vistos) {
                    Some((mut resto, mas_abierto)) => {
                        elems.append(&mut resto);
                        if mas_abierto {
                            abierto = true;
                            break;
                        }
                    }
                    None => {
                        abierto = true;
                        break;
                    }
                }
            }
            Some((elems, abierto))
        }
        "parenthesized_expression" => lista(n.named_child(0)?, src, asigs, at, vistos),
        "identifier" => {
            let name = texto(n, src);
            let scope = scope_de(n);
            let a = asigs
                .iter()
                .filter(|a| a.at < at && a.name == name && (a.scope == scope || a.scope.is_none()))
                .max_by_key(|a| (a.scope == scope, a.at))?;
            if !vistos.insert(a.at) {
                return None;
            }
            lista(a.rhs, src, asigs, a.at, vistos)
        }
        "binary_operator" => {
            let op = n.child_by_field_name("operator")?;
            if texto(op, src) != "+" {
                return None;
            }
            let (mut elems, abierto) =
                lista(n.child_by_field_name("left")?, src, asigs, at, vistos)?;
            if abierto {
                return Some((elems, true));
            }
            match lista(n.child_by_field_name("right")?, src, asigs, at, vistos) {
                Some((resto, abierto)) => {
                    elems.extend(resto);
                    Some((elems, abierto))
                }
                None => Some((elems, true)),
            }
        }
        _ => None,
    }
}

/// Palabras de una lista literal que sigue viva como argumento de una llamada
/// (`lanza(b, ["config", "limpiar", "--json"])`), con la misma condición que
/// en Rust: la lista trae alguna opción. Solo da holgura a HEAD; nunca crea
/// avisos. Una tabla o una comparación no son argumentos de una llamada.
fn indirectas(
    root: tree_sitter::Node<'_>,
    src: &str,
    asigs: &[Asignacion<'_>],
) -> Vec<crate::invocaciones::Lanzamiento> {
    use crate::invocaciones::{named_children, Lanzamiento};
    let mut out = Vec::new();
    for n in crate::walk_nodes(root) {
        if n.kind() != "call" {
            continue;
        }
        let Some(args) = n.child_by_field_name("arguments") else {
            continue;
        };
        for a in named_children(args) {
            if matches!(
                a.kind(),
                "keyword_argument" | "list_splat" | "dictionary_splat" | "generator_expression"
            ) {
                continue;
            }
            let mut vistos = std::collections::BTreeSet::new();
            let Some((elems, _)) = lista(a, src, asigs, n.start_byte(), &mut vistos) else {
                continue;
            };
            let mut palabras = Vec::new();
            let mut flag = false;
            for e in &elems {
                let Some(w) = literal(*e, src) else {
                    break;
                };
                if w.starts_with('-') {
                    flag = true;
                    break;
                }
                palabras.push(w);
            }
            if palabras.is_empty() || !flag {
                continue;
            }
            out.push(Lanzamiento {
                line: n.start_position().row as u32 + 1,
                binario: None,
                palabras,
                test: en_test(n, src),
            });
        }
    }
    out
}

/// T-RUST-19CV: invocaciones de proceso y literales de cadena de un archivo
/// Python, leídos del AST de tree-sitter (el árbol traducido anonimiza los
/// literales, que son justo las palabras que hay que comparar).
pub fn invocaciones(src: &str) -> crate::invocaciones::Lanzamientos {
    use crate::invocaciones::{named_children, Lanzamiento, Lanzamientos, Literal};
    let mut out = Lanzamientos::default();
    let mut parser = tree_sitter::Parser::new();
    if parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .is_err()
    {
        return out;
    }
    let Some(tree) = parser.parse(src, None) else {
        return out;
    };
    let all = crate::walk_nodes(tree.root_node());
    let asigs = asignaciones(tree.root_node(), src);
    // Tramos de las invocaciones: un literal dentro de una no es un literal
    // aparte (`--diff` pregunta por literales que no sean otra invocación).
    let mut tramos: Vec<(usize, usize)> = Vec::new();
    for &n in &all {
        if n.kind() != "call" {
            continue;
        }
        let Some(f) = n.child_by_field_name("function") else {
            continue;
        };
        let Some(full) = ruta(f, src) else {
            continue;
        };
        let Some((modulo, metodo)) = full.rsplit_once('.') else {
            continue;
        };
        if modulo != "subprocess" || !LANZAN.contains(&metodo) {
            continue;
        }
        let Some(args) = n.child_by_field_name("arguments") else {
            continue;
        };
        // Primer argumento posicional: una lista literal, una variable que
        // vale una lista o una suma de listas se comparan.
        let Some(arg) = named_children(args).into_iter().find(|c| {
            !matches!(
                c.kind(),
                "keyword_argument" | "list_splat" | "dictionary_splat" | "generator_expression"
            )
        }) else {
            continue;
        };
        let mut vistos = std::collections::BTreeSet::new();
        let Some((elems, _)) = lista(arg, src, &asigs, n.start_byte(), &mut vistos) else {
            continue;
        };
        let Some(first) = elems.first() else {
            continue;
        };
        let binario = literal(*first, src);
        let mut palabras: Vec<String> = Vec::new();
        for e in &elems[1..] {
            let Some(w) = literal(*e, src) else {
                break;
            };
            if w.starts_with('-') {
                break;
            }
            palabras.push(w);
        }
        if palabras.is_empty() {
            continue;
        }
        tramos.push((n.start_position().row, n.end_position().row));
        out.invocaciones.push(Lanzamiento {
            line: n.start_position().row as u32 + 1,
            binario,
            palabras,
            test: en_test(n, src),
        });
    }
    out.indirectas = indirectas(tree.root_node(), src, &asigs);
    for &n in &all {
        if n.kind() != "string" || es_docstring(n) {
            continue;
        }
        // Las partes de una concatenación se leen en su nodo padre.
        if n.parent().is_some_and(|p| p.kind() == "concatenated_string") {
            continue;
        }
        if tramos
            .iter()
            .any(|(a, b)| n.start_position().row >= *a && n.end_position().row <= *b)
        {
            continue;
        }
        let Some(value) = literal(n, src) else {
            continue;
        };
        out.literales.push(Literal {
            line: n.start_position().row as u32 + 1,
            value,
            test: en_test(n, src),
        });
    }
    out.invocaciones
        .sort_by(|a, b| (a.line, &a.palabras).cmp(&(b.line, &b.palabras)));
    out.literales
        .sort_by(|a, b| (a.line, &a.value).cmp(&(b.line, &b.value)));
    out
}

#[cfg(test)]
mod invocaciones_tests {
    use super::invocaciones;

    #[test]
    fn subprocess_con_lista_de_literales() {
        let l = invocaciones(
            "import subprocess\nsubprocess.run([\"relay\", \"config\", \"env-cache\", \"--json\", d])\n",
        );
        assert_eq!(l.invocaciones.len(), 1, "{l:?}");
        let i = &l.invocaciones[0];
        assert_eq!(i.binario.as_deref(), Some("relay"));
        assert_eq!(i.palabras, ["config", "env-cache"]);
        assert_eq!(i.line, 2);
        assert!(!i.test);
        // El literal del subcomando vive dentro de la invocación: no se
        // cuenta como literal aparte.
        assert!(!l.literales.iter().any(|x| x.value == "env-cache"), "{l:?}");
    }

    #[test]
    fn binario_en_variable() {
        let l = invocaciones("import subprocess\nsubprocess.run([cli, \"limpiar\"])\n");
        assert_eq!(l.invocaciones.len(), 1, "{l:?}");
        assert_eq!(l.invocaciones[0].binario, None);
        assert_eq!(l.invocaciones[0].palabras, ["limpiar"]);
    }

    #[test]
    fn sin_palabras_no_hay_invocacion() {
        // Solo el binario, o el primer argumento ya es una opción.
        let l = invocaciones("import subprocess\nsubprocess.run([\"relay\"])\nsubprocess.run([\"relay\", \"--json\"])\n");
        assert!(l.invocaciones.is_empty(), "{l:?}");
    }

    #[test]
    fn un_run_cualquiera_no_cuenta() {
        let l = invocaciones("run([\"relay\", \"config\"])\n");
        assert!(l.invocaciones.is_empty(), "{l:?}");
    }

    #[test]
    fn literales_fuera_de_invocaciones_y_sin_docstrings() {
        let l = invocaciones(
            "\"\"\"doc: env-cache\"\"\"\nSUB = {\"env-cache\": 1}\n# env-cache en comentario\n",
        );
        let vals: Vec<&str> = l.literales.iter().map(|x| x.value.as_str()).collect();
        assert_eq!(vals, ["env-cache"], "{l:?}");
    }

    #[test]
    fn concatenacion_implicita_es_una_palabra() {
        let l = invocaciones("import subprocess\nsubprocess.run([\"relay\", \"env-\" \"cache\"])\n");
        assert_eq!(l.invocaciones[0].palabras, ["env-cache"], "{l:?}");
    }

    #[test]
    fn test_por_area_o_funcion() {
        let l = invocaciones("import subprocess\ndef test_x():\n    subprocess.run([\"relay\", \"x\"])\n");
        assert!(l.invocaciones[0].test, "{l:?}");
    }

    #[test]
    fn comentarios_dentro_de_la_lista_no_cortan_las_palabras() {
        for src in [
            "import subprocess\nsubprocess.run([b, # uno\n \"config\", \"limpiar\"])\n",
            "import subprocess\nsubprocess.run([b, \"config\", # dos\n \"limpiar\"])\n",
        ] {
            let l = invocaciones(src);
            assert_eq!(l.invocaciones.len(), 1, "{src}: {l:?}");
            assert_eq!(l.invocaciones[0].palabras, ["config", "limpiar"], "{src}: {l:?}");
        }
    }

    #[test]
    fn lista_sumada_a_otra_conserva_la_parte_conocida() {
        let l = invocaciones(
            "import subprocess\nsubprocess.run([b, \"config\", \"limpiar\", \"--json\"] + extra)\n",
        );
        assert_eq!(l.invocaciones.len(), 1, "{l:?}");
        assert_eq!(l.invocaciones[0].palabras, ["config", "limpiar"], "{l:?}");
    }

    #[test]
    fn lista_en_variable() {
        let l = invocaciones(
            "import subprocess\ncmd = [b, \"config\", \"limpiar\"]\nsubprocess.run(cmd)\n",
        );
        assert_eq!(l.invocaciones.len(), 1, "{l:?}");
        assert_eq!(l.invocaciones[0].palabras, ["config", "limpiar"], "{l:?}");
    }

    #[test]
    fn el_decorador_de_test_cuelga_del_decorated_definition() {
        // El nombre no empieza con `test_`: solo el decorador lo marca.
        let l = invocaciones("@test\ndef limpia():\n    subprocess.run([\"relay\", \"x\"])\n");
        assert_eq!(l.invocaciones.len(), 1, "{l:?}");
        assert!(l.invocaciones[0].test, "{l:?}");
    }

    #[test]
    fn el_splat_de_una_lista_conocida_se_abre() {
        let l = invocaciones(
            "import subprocess\nargs = [\"config\", \"limpiar\"]\nsubprocess.run([b, *args])\n",
        );
        assert_eq!(l.invocaciones.len(), 1, "{l:?}");
        assert_eq!(l.invocaciones[0].palabras, ["config", "limpiar"], "{l:?}");
    }

    #[test]
    fn la_lista_pasada_a_un_auxiliar_deja_holgura() {
        let l = invocaciones("lanza(b, [\"config\", \"limpiar\", \"--json\"])\n");
        assert!(
            l.indirectas
                .iter()
                .any(|i| i.palabras == ["config", "limpiar"]),
            "{l:?}"
        );
    }

    #[test]
    fn una_comparacion_o_una_tabla_no_deja_holgura() {
        // El CLI que recibe el subcomando también nombra las palabras: eso no
        // es un lanzamiento y no debe callar el aviso.
        for src in [
            "import sys\nif sys.argv[1:] == [\"config\", \"limpiar\", \"--json\"]:\n    pass\n",
            "tabla = [\"config\", \"limpiar\"]\nregistra(tabla)\n",
        ] {
            let l = invocaciones(src);
            assert!(l.indirectas.is_empty(), "{src}: {l:?}");
        }
    }
}

