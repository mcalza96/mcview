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
