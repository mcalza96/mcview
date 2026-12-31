//! Per-file facts from Python source: a literal transcription of
//! `extraction/core.py::_extract`, `_own_bound`, `_bound_only_inside` and
//! `_decorator_name`, run over the CPython-shaped tree from
//! [`crate::py_ast`]. Where the Python has a quirk (`except` and `case` bodies
//! get no branch mark of their own, `TryStar` is not a `Try`), the
//! transcription reproduces it — parity against the golden is the contract, not the
//! intent. See `crates/facts/tests/golden/facts.json`.

use crate::builtins::is_builtin;
use crate::py_ast::{Ctx, Kind, PyNode, Translator};
use crate::py_skeleton::{blocks_of, skeleton_of, slice as sliced};
use mcview_facts::{BlockEntry, BranchMark, ConstMember, ConstTable, DecoratorEntry, FileFacts, LocaleScope, RefSite, SkeletonEntry, SymbolFact};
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
                        // Solo los valores por defecto posicionales, no los
                        // kw-only: `_own_bound` empuja `args.defaults`.
                        if let Kind::Arguments { defaults, .. } = &args.kind {
                            stack.extend(&args.children[defaults.clone()]);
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
        Kind::Try { body, orelse, .. } => {
            let line = node.line.unwrap_or(0);
            for kid in &node.children[body.clone()] {
                marked.insert(ptr(kid), format!("{line}#try"));
            }
            for kid in &node.children[orelse.clone()] {
                marked.insert(ptr(kid), format!("{line}#else"));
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
    suprimidas: &BTreeSet<usize>,
) {
    for child in &node.children {
        if let Kind::Function { name, .. } = &child.kind {
            let mut own: BTreeSet<String> = heredados.clone();
            own.extend(own_bound(child));
            // T-RUST-19FF: una firma de sobrecarga suprimida no deja fila
            // de locales propia (el símbolo único es el cuerpo).
            if !suprimidas.contains(&(child as *const PyNode as usize)) {
                locales.insert((child.line.unwrap_or(0), name.clone()), own.clone());
            }
            visit_locales(child, &own, locales, suprimidas);
        } else {
            visit_locales(child, heredados, locales, suprimidas);
        }
    }
}

/// T-RUST-19FG: marca del receptor de un sitio `valor.nombre` según
/// la raíz de la cadena. Ligada por un import de este archivo y sin
/// tapar: absoluto, `PY_MODULE_PATH_PREFIX` + la ruta de módulo de la
/// que cuelga el acceso (el grafo decide si es módulo del proyecto o
/// paquete externo); relativo, `KNOWN_RECEIVER_PATH_PREFIX` + la vía
/// escrita (un import relativo nunca es externo). Un nombre sin ligar
/// ni tapar no lleva marca (`Clase.metodo`, un global): solo se afirma
/// desconocido lo que el archivo muestra ligado como parámetro o `Store`
/// donde está el sitio, o una raíz que no es un nombre (el resultado de
/// una llamada).
fn marca_receptor_modulo(
    nodo: &PyNode,
    absolutos: &BTreeMap<String, String>,
    relativos: &BTreeMap<String, String>,
    tapado: &dyn Fn(&str) -> bool,
) -> String {
    let desconocido = |nombre: &str| {
        format!("{}{nombre}", mcview_facts::UNKNOWN_RECEIVER_PATH_PREFIX)
    };
    let mut intermedios: Vec<String> = Vec::new();
    let mut cur = match nodo.children.first() {
        Some(c) => c,
        None => return desconocido(""),
    };
    loop {
        match &cur.kind {
            Kind::Attribute { attr, .. } => {
                intermedios.push(attr.clone());
                match cur.children.first() {
                    Some(c) => cur = c,
                    None => return desconocido(""),
                }
            }
            Kind::Name { id, ctx: Ctx::Load } => {
                if tapado(id) {
                    return desconocido(id);
                }
                if let Some(modulo) = absolutos.get(id) {
                    let mut ruta = modulo.clone();
                    for seg in intermedios.iter().rev() {
                        ruta.push('.');
                        ruta.push_str(seg);
                    }
                    return format!("{}{ruta}", mcview_facts::PY_MODULE_PATH_PREFIX);
                }
                if let Some(spec) = relativos.get(id) {
                    // T-RUST-19FJ: la vía relativa lleva la ruta completa
                    // al módulo ligado más los atributos intermedios,
                    // como la absoluta, para que el grafo resuelva el
                    // miembro contra ese archivo y no por nombre.
                    let mut ruta = spec.clone();
                    for seg in intermedios.iter().rev() {
                        ruta.push('.');
                        ruta.push_str(seg);
                    }
                    return format!("{}{ruta}", mcview_facts::KNOWN_RECEIVER_PATH_PREFIX);
                }
                return String::new();
            }
            _ => return desconocido(""),
        }
    }
}

/// T-RUST-19GE (B2): ruta de módulo de la que viene un valor, cuando el
/// archivo lo muestra ligado por un import absoluto (`r = urlopen(u)`,
/// `x = paquete.cosa`, `fabrica(u)`, `paquete.fabrica(u)`), o cuando
/// viene de una variable ya ligada así antes en el mismo ámbito.
/// `None`: sin ese dato (un parámetro, una llamada a función propia o
/// local, un import relativo, un builtin pelado). La ruta viaja tal
/// como se escribió; el grafo decide si algún prefijo nombra un archivo
/// del proyecto. Sin nombres de librerías: manda el import.
fn ligado_ext(
    ambitos: &[Vec<(String, Option<String>)>],
    nombre: &str,
) -> Option<Option<String>> {
    ambitos.iter().rev().find_map(|ambito| {
        ambito
            .iter()
            .rev()
            .find(|(n, _)| n == nombre)
            .map(|(_, s)| s.clone())
    })
}

fn origen_ext(
    node: &PyNode,
    ambitos: &[Vec<(String, Option<String>)>],
    absolutos: &BTreeMap<String, String>,
) -> Option<String> {
    match &node.kind {
        Kind::Name {
            id,
            ctx: Ctx::Load,
        } => match ligado_ext(ambitos, id) {
            Some(spec) => spec,
            // Sin builtin: un passthrough del lenguaje (`getattr(f(), x)`,
            // `list(f())`) no dice de dónde viene el valor —lo decide lo
            // que envuelve— y marcarlo externo rompía enlaces ciertos.
            // (`with open(p) as f` ya no es firme por el camino tipado.)
            None => absolutos.get(id).cloned(),
        },
        Kind::Attribute { attr, .. } => {
            let mut segs: Vec<&str> = vec![attr.as_str()];
            let mut cur = node.children.first()?;
            while let Kind::Attribute { attr, .. } = &cur.kind {
                segs.push(attr.as_str());
                cur = cur.children.first()?;
            }
            match &cur.kind {
                Kind::Name {
                    id,
                    ctx: Ctx::Load,
                } => match ligado_ext(ambitos, id) {
                    Some(spec) => spec,
                    None => absolutos.get(id).map(|ruta| {
                        let mut r = ruta.clone();
                        for s in segs.iter().rev() {
                            r.push('.');
                            r.push_str(s);
                        }
                        r
                    }),
                },
                _ => origen_ext(cur, ambitos, absolutos),
            }
        }
        Kind::Call => {
            // Un passthrough de iterables (`list(x)`, `sorted(x)`,
            // `takewhile(p, x)`, `enumerate(x)`...) devuelve elementos
            // de su argumento, no del módulo que lo define: clasificarlo
            // por el import rompería enlaces ciertos de esos elementos
            // (la misma idea que `MISMA_LISTA` en `py_receptores`).
            let passthrough = node.children.first().is_some_and(|f| {
                let nombre = match &f.kind {
                    Kind::Name { id, .. } => Some(id.as_str()),
                    Kind::Attribute { attr, .. } => Some(attr.as_str()),
                    _ => None,
                };
                nombre.is_some_and(|n| {
                    matches!(
                        n,
                        "list" | "tuple" | "set" | "frozenset" | "sorted" | "reversed"
                            | "iter" | "filter" | "map" | "enumerate" | "zip"
                            | "takewhile" | "chain" | "islice"
                    )
                })
            });
            if passthrough {
                return None;
            }
            node.children
                .first()
                .and_then(|f| origen_ext(f, ambitos, absolutos))
        }
        Kind::Subscript { .. } | Kind::Starred { .. } => node
            .children
            .first()
            .and_then(|f| origen_ext(f, ambitos, absolutos)),
        Kind::Generic { op } if *op == "Await" => node
            .children
            .first()
            .and_then(|f| origen_ext(f, ambitos, absolutos)),
        _ => None,
    }
}

/// T-RUST-19GE (B2): la ruta externa del receptor de un sitio
/// `valor.nombre`, o `None` si no se sabe que venga de fuera. Un nombre
/// pelado o una cadena de atributos con raíz importada no entra: eso ya
/// lo marca [`marca_receptor_modulo`] como acceso a módulo. Una variable
/// ligada antes a algo de fuera, o el resultado de una llamada a algo
/// de fuera, sí.
fn receptor_ext(
    node: &PyNode,
    ambitos: &[Vec<(String, Option<String>)>],
    absolutos: &BTreeMap<String, String>,
) -> Option<String> {
    let recv = node.children.first()?;
    match &recv.kind {
        Kind::Name {
            id,
            ctx: Ctx::Load,
        } => ligado_ext(ambitos, id).flatten(),
        Kind::Attribute { .. } => {
            let mut cur = recv;
            while let Kind::Attribute { .. } = &cur.kind {
                cur = cur.children.first()?;
            }
            match &cur.kind {
                Kind::Name {
                    id,
                    ctx: Ctx::Load,
                } => ligado_ext(ambitos, id).flatten(),
                _ => origen_ext(recv, ambitos, absolutos),
            }
        }
        Kind::Call | Kind::Subscript { .. } => origen_ext(recv, ambitos, absolutos),
        _ => None,
    }
}

fn registrar_ext(
    ambito: &mut Vec<(String, Option<String>)>,
    destino: &PyNode,
    spec: Option<String>,
) {
    for n in walk(destino) {
        if let Kind::Name {
            id,
            ctx: Ctx::Store,
        } = &n.kind
        {
            ambito.push((id.clone(), spec.clone()));
        }
    }
}

/// T-RUST-19GE (B2): recorrido en orden del texto con la pila de ámbitos
/// (módulo; cada función suma sus parámetros sin ruta). Anota por nodo
/// de atributo la ruta externa de su receptor cuando la ligadura se vio
/// antes del sitio (`r = fabrica()`, `with fabrica() as f`,
/// `for x in fabrica()`, `x = paquete.cosa`). Una ligadura posterior o
/// de otro ámbito no afirma nada: sin ruta el sitio queda como hoy.
fn externos_por_nodo(
    tree: &PyNode,
    absolutos: &BTreeMap<String, String>,
) -> BTreeMap<usize, String> {
    fn visitar(
        node: &PyNode,
        ambitos: &mut Vec<Vec<(String, Option<String>)>>,
        absolutos: &BTreeMap<String, String>,
        out: &mut BTreeMap<usize, String>,
    ) {
        match &node.kind {
            Kind::Function { body, decorators, .. } => {
                for i in decorators.clone() {
                    visitar(&node.children[i], ambitos, absolutos, out);
                }
                let params: Vec<(String, Option<String>)> = arguments_of(node)
                    .map(params_of)
                    .unwrap_or(&[])
                    .iter()
                    .map(|p| (p.clone(), None))
                    .collect();
                ambitos.push(params);
                for i in body.clone() {
                    visitar(&node.children[i], ambitos, absolutos, out);
                }
                ambitos.pop();
                for i in decorators.end..node.children.len() {
                    visitar(&node.children[i], ambitos, absolutos, out);
                }
            }
            Kind::Lambda => {
                let params: Vec<(String, Option<String>)> = arguments_of(node)
                    .map(params_of)
                    .unwrap_or(&[])
                    .iter()
                    .map(|p| (p.clone(), None))
                    .collect();
                ambitos.push(params);
                if node.children.len() > 1 {
                    visitar(&node.children[1], ambitos, absolutos, out);
                }
                ambitos.pop();
            }
            Kind::Generic { op } if *op == "Assign" && node.children.len() >= 2 => {
                let valor = node.children.last().expect("assign sin valor");
                let spec = origen_ext(valor, ambitos, absolutos);
                visitar(valor, ambitos, absolutos, out);
                let destinos = &node.children[..node.children.len() - 1];
                if destinos.len() == 1
                    && matches!(destinos[0].kind, Kind::Tuple { .. } | Kind::List { .. })
                    && matches!(valor.kind, Kind::Tuple { .. } | Kind::List { .. })
                    && destinos[0].children.len() == valor.children.len()
                {
                    let specs: Vec<Option<String>> = valor
                        .children
                        .iter()
                        .map(|v| origen_ext(v, ambitos, absolutos))
                        .collect();
                    let ambito = ambitos.last_mut().expect("ámbito");
                    for (d, s) in destinos[0].children.iter().zip(specs) {
                        registrar_ext(ambito, d, s);
                    }
                } else {
                    let ambito = ambitos.last_mut().expect("ámbito");
                    for d in destinos {
                        registrar_ext(ambito, d, spec.clone());
                    }
                }
                for d in destinos {
                    visitar(d, ambitos, absolutos, out);
                }
            }
            Kind::AnnAssign { .. } => {
                if node.children.len() >= 3 {
                    let valor = &node.children[2];
                    let spec = origen_ext(valor, ambitos, absolutos);
                    visitar(&node.children[1], ambitos, absolutos, out);
                    visitar(valor, ambitos, absolutos, out);
                    registrar_ext(
                        ambitos.last_mut().expect("ámbito"),
                        &node.children[0],
                        spec,
                    );
                } else if node.children.len() >= 2 {
                    visitar(&node.children[1], ambitos, absolutos, out);
                    if node.children.len() > 2 {
                        visitar(&node.children[2], ambitos, absolutos, out);
                    }
                    registrar_ext(ambitos.last_mut().expect("ámbito"), &node.children[0], None);
                }
                visitar(&node.children[0], ambitos, absolutos, out);
            }
            Kind::Generic { op } if *op == "NamedExpr" && node.children.len() >= 2 => {
                let spec = origen_ext(&node.children[1], ambitos, absolutos);
                visitar(&node.children[1], ambitos, absolutos, out);
                registrar_ext(ambitos.last_mut().expect("ámbito"), &node.children[0], spec);
                visitar(&node.children[0], ambitos, absolutos, out);
            }
            Kind::For { .. } => {
                if node.children.len() >= 2 {
                    let spec = origen_ext(&node.children[1], ambitos, absolutos);
                    visitar(&node.children[1], ambitos, absolutos, out);
                    registrar_ext(ambitos.last_mut().expect("ámbito"), &node.children[0], spec);
                }
                for i in 0..node.children.len() {
                    if i >= 2 || node.children.len() < 2 {
                        visitar(&node.children[i], ambitos, absolutos, out);
                    }
                }
                if node.children.len() >= 2 {
                    visitar(&node.children[0], ambitos, absolutos, out);
                }
            }
            Kind::With { body, .. } => {
                for item in &node.children[..body.start] {
                    if let Kind::Generic { op } = &item.kind {
                        if *op == "withitem" && !item.children.is_empty() {
                            let spec = origen_ext(&item.children[0], ambitos, absolutos);
                            visitar(&item.children[0], ambitos, absolutos, out);
                            if item.children.len() > 1 {
                                registrar_ext(
                                    ambitos.last_mut().expect("ámbito"),
                                    &item.children[1],
                                    spec,
                                );
                                visitar(&item.children[1], ambitos, absolutos, out);
                            }
                            continue;
                        }
                    }
                    visitar(item, ambitos, absolutos, out);
                }
                for i in body.clone() {
                    visitar(&node.children[i], ambitos, absolutos, out);
                }
            }
            k if is_comp_kind(k) => {
                ambitos.push(Vec::new());
                for gen in generators_of(node) {
                    if gen.children.len() >= 2 {
                        let spec = origen_ext(&gen.children[1], ambitos, absolutos);
                        registrar_ext(ambitos.last_mut().expect("ámbito"), &gen.children[0], spec);
                    }
                }
                for child in &node.children {
                    visitar(child, ambitos, absolutos, out);
                }
                ambitos.pop();
            }
            Kind::Attribute { ctx: Ctx::Load, .. } => {
                if let Some(spec) = receptor_ext(node, ambitos, absolutos) {
                    out.insert(node as *const PyNode as usize, spec);
                }
                for child in &node.children {
                    visitar(child, ambitos, absolutos, out);
                }
            }
            _ => {
                for child in &node.children {
                    visitar(child, ambitos, absolutos, out);
                }
            }
        }
    }
    let mut out = BTreeMap::new();
    let mut ambitos: Vec<Vec<(String, Option<String>)>> = vec![Vec::new()];
    visitar(tree, &mut ambitos, absolutos, &mut out);
    out
}

/// The innermost function whose body holds each name or attribute, by node.
/// The defaults and decorators of a function are evaluated outside of it.
fn funcion_por_nodo(tree: &PyNode) -> BTreeMap<usize, (u32, String)> {
    let mut out = BTreeMap::new();
    let mut cola: Vec<(&PyNode, Option<(u32, &str)>)> = vec![(tree, None)];
    while let Some((n, dentro)) = cola.pop() {
        if let (Kind::Attribute { .. } | Kind::Name { .. }, Some((line, name))) =
            (&n.kind, dentro) {
            out.insert(n as *const PyNode as usize, (line, name.to_owned()));
        }
        let propia = match &n.kind {
            Kind::Function { name, body, .. } => Some((body, (n.line.unwrap_or(0), name.as_str()))),
            _ => None,
        };
        for (i, hijo) in n.children.iter().enumerate() {
            let suyo = propia.as_ref().filter(|(body, _)| body.contains(&i)).map(|(_, f)| *f);
            cola.push((hijo, suyo.or(dentro)));
        }
    }
    out
}

/// T-RUST-19FF (punto 1): nombres locales con que se importa `overload`
/// bajo otro nombre (`from typing import overload as ol`), en el módulo
/// o en el cuerpo de una clase. `overload` pelado y `x.overload` ya los
/// reconoce la forma del decorador sin pasar por acá.
fn alias_overload_importados(tree: &PyNode) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    fn en_lista(nodos: &[PyNode], out: &mut BTreeSet<String>) {
        for n in nodos {
            if let Kind::ImportFrom { aliases, .. } = &n.kind {
                for (name, asname) in aliases {
                    if name.rsplit('.').next() == Some("overload") {
                        if let Some(asn) = asname {
                            if !asn.is_empty() {
                                out.insert(asn.clone());
                            }
                        }
                    }
                }
            }
        }
    }
    en_lista(&tree.children, &mut out);
    for n in walk(tree) {
        if let Kind::Class { body, .. } = &n.kind {
            en_lista(&n.children[body.clone()], &mut out);
        }
    }
    out
}

/// T-RUST-19FF (punto 1): `true` cuando el decorador nombra `overload`:
/// pelado, con punto (`typing.overload`, `t.overload`: manda el último
/// segmento) o importado con otro nombre (`@ol`). Un decorador llamado
/// (`@overload(...)`) vale por su función, como en [`decorator_name`].
fn es_decorador_overload(d: &PyNode, alias: &BTreeSet<String>) -> bool {
    let nombre = decorator_name(d);
    nombre.rsplit('.').next() == Some("overload") || alias.contains(&nombre)
}

/// Listas de sentencias de un nodo, en el orden del árbol traducido.
/// Cada lista se procesa sola: dos `def` del mismo nombre en ramas
/// distintas (`if`/`else`) nunca quedan en la misma lista.
fn listas_sentencias(node: &PyNode) -> Vec<&[PyNode]> {
    match &node.kind {
        Kind::Function { body, .. } | Kind::Class { body, .. } => vec![&node.children[body.clone()]],
        Kind::If { body, orelse }
        | Kind::For { body, orelse, .. }
        | Kind::While { body, orelse } => {
            vec![&node.children[body.clone()], &node.children[orelse.clone()]]
        }
        Kind::Try { body, handlers, orelse }
        | Kind::TryStar { body, handlers, orelse } => vec![
            &node.children[body.clone()],
            &node.children[handlers.clone()],
            &node.children[orelse.clone()],
        ],
        Kind::With { body, .. }
        | Kind::MatchCase { body, .. }
        | Kind::ExceptHandler { body, .. } => vec![&node.children[body.clone()]],
        _ => vec![&node.children[..]],
    }
}

/// Module-level `X = …` whose value names something: the names written in
/// it, with their line. What each one is, and who uses `X`, is read from
/// `ref_sites`.
fn tablas_py(tree: &PyNode, liberados: &BTreeSet<String>) -> Vec<ConstTable> {
    fn sentencias(
        lista: &[PyNode],
        out: &mut Vec<ConstTable>,
        liberados: &BTreeSet<String>,
    ) {
        for n in lista {
            let (destinos, valor) = match (&n.kind, n.children.as_slice()) {
                (Kind::Generic { op: "Assign" }, [destinos @ .., valor]) => (destinos, valor),
                (Kind::AnnAssign { .. }, [destino, _, valor]) => {
                    (std::slice::from_ref(destino), valor)
                }
                (
                    Kind::If { .. } | Kind::Try { .. } | Kind::ExceptHandler { .. },
                    _,
                ) => {
                    listas_sentencias(n)
                        .into_iter()
                        .for_each(|l| sentencias(l, out, liberados));
                    continue;
                }
                _ => continue,
            };
            let mut members: Vec<ConstMember> = Vec::new();
            for m in walk(valor) {
                if let Kind::Name { id: name, ctx: Ctx::Load }
                | Kind::Attribute { attr: name, ctx: Ctx::Load } = &m.kind
                {
                    let line = m.line.unwrap_or(0);
                    if (!is_builtin(name) || liberados.contains(name))
                        && !members.iter().any(|x| x.line == line && x.name == *name)
                    {
                        members.push(ConstMember { name: name.clone(), line, spec: String::new(), key: String::new() });
                    }
                }
            }
            if members.is_empty() {
                continue;
            }
            for d in destinos {
                if let Kind::Name { id, .. } = &d.kind {
                    out.push(ConstTable {
                        name: id.clone(),
                        line: n.line.unwrap_or(0),
                        members: members.clone(),
                        exports: Vec::new(),
                        opaque: false,
                        root: String::new(),
                    });
                }
            }
        }
    }
    let mut out = Vec::new();
    sentencias(&tree.children, &mut out, liberados);
    out
}

/// T-RUST-19FF (punto 1): punteros a nodo de las firmas de sobrecarga de
/// Python que no son símbolo propio. En cada lista de sentencias, una
/// racha de `def` **seguidos** con el mismo nombre donde al menos uno
/// lleva `@overload` es una sola función: si la racha trae cuerpo sin
/// decorar (la implementación), se suprimen las decoradas; si solo hay
/// firmas (stub `.pyi`), queda la primera. Dos `def` pelados seguidos
/// (redefinición corriente) y los de ramas o ámbitos distintos no se
/// juntan.
fn firmas_py_suprimidas(tree: &PyNode, alias: &BTreeSet<String>) -> BTreeSet<usize> {
    fn es_firma<'a>(n: &'a PyNode, alias: &BTreeSet<String>) -> Option<(&'a str, bool)> {
        if let Kind::Function { name, decorators, .. } = &n.kind {
            let decorada = n.children[decorators.clone()]
                .iter()
                .any(|d| es_decorador_overload(d, alias));
            Some((name.as_str(), decorada))
        } else {
            None
        }
    }
    fn cerrar(
        racha: &mut Vec<(*const PyNode, bool)>,
        suprimidas: &mut BTreeSet<usize>,
    ) {
        if racha.is_empty() {
            return;
        }
        let hay_firma = racha.iter().any(|(_, decorada)| *decorada);
        if hay_firma {
            let hay_cuerpo = racha.iter().any(|(_, decorada)| !decorada);
            if hay_cuerpo {
                for (ptr, decorada) in racha.iter() {
                    if *decorada {
                        suprimidas.insert(*ptr as usize);
                    }
                }
            } else {
                for (ptr, _) in racha.iter().skip(1) {
                    suprimidas.insert(*ptr as usize);
                }
            }
        }
        racha.clear();
    }
    let mut suprimidas = BTreeSet::new();
    for n in walk(tree) {
        for lista in listas_sentencias(n) {
            let mut racha: Vec<(*const PyNode, bool)> = Vec::new();
            let mut nombre_racha: Option<String> = None;
            for hijo in lista {
                match es_firma(hijo, alias) {
                    Some((name, decorada))
                        if nombre_racha.as_deref() == Some(name) =>
                    {
                        racha.push((hijo as *const PyNode, decorada));
                    }
                    Some((name, decorada)) => {
                        cerrar(&mut racha, &mut suprimidas);
                        nombre_racha = Some(name.to_owned());
                        racha.push((hijo as *const PyNode, decorada));
                    }
                    None => {
                        cerrar(&mut racha, &mut suprimidas);
                        nombre_racha = None;
                    }
                }
            }
            cerrar(&mut racha, &mut suprimidas);
        }
    }
    suprimidas
}

/// T-RUST-19FJ: una ligadura `from <spec> import <imported> [as <local>]`
/// de este archivo, con su ámbito: el puntero del `Function`/`Class`
/// contenedor más cercano, o `0` a nivel de módulo. Importada con `*`:
/// `local` e `imported` en `"*"`.
struct LigaduraPy {
    local: String,
    imported: String,
    spec: String,
    ambito: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum AmbitoPy {
    Funcion,
    Clase,
    Lambda,
}

/// Nombres que un ámbito liga sin importar (parámetros, asignaciones,
/// `def`/`class` anidados, manejadores `except`): la versión por ámbito
/// de [`own_bound`], sin heredar (la herencia la resuelve la cadena al
/// marcar) y sin el refinamiento de variables de comprensión de
/// [`bound_only_inside`] — una variable de comprensión cuenta como
/// ligada en todo el ámbito, que ante la duda solo evita la marca (el
/// sitio cae al pase por nombre, como hasta hoy). Sin cruzar a un
/// `Function`/`Class`/`Lambda` interior.
fn bound_directo_py(node: &PyNode) -> BTreeSet<String> {
    let mut bound: BTreeSet<String> = BTreeSet::new();
    let mut declared_outer: BTreeSet<String> = BTreeSet::new();
    let params: &[String] = match &node.kind {
        Kind::Function { .. } | Kind::Lambda => arguments_of(node).map(params_of).unwrap_or(&[]),
        _ => &[],
    };
    bound.extend(params.iter().cloned());
    let cuerpo: &[PyNode] = match &node.kind {
        Kind::Function { body, .. } | Kind::Class { body, .. } => &node.children[body.clone()],
        Kind::Lambda => &node.children[1..],
        _ => &[],
    };
    let mut stack: Vec<&PyNode> = cuerpo.iter().collect();
    while let Some(n) = stack.pop() {
        match &n.kind {
            Kind::Function { name, .. } | Kind::Class { name, .. } => {
                bound.insert(name.clone());
                continue;
            }
            Kind::Lambda => continue,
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
    bound.difference(&declared_outer).cloned().collect()
}

/// T-RUST-19FJ: recoge las ligaduras `from … import …` con su ámbito
/// (pasada 1: completa antes de marcar ningún sitio, porque un uso
/// puede preceder a su import en el texto) y, de paso, los ámbitos de
/// cada función/clase/lambda con su tipo.
fn ligaduras_py(
    tree: &PyNode,
) -> (
    Vec<LigaduraPy>,
    BTreeMap<usize, AmbitoPy>,
    BTreeMap<usize, BTreeSet<String>>,
) {
    fn visitar(
        node: &PyNode,
        cadena: &mut Vec<usize>,
        tipos: &mut BTreeMap<usize, AmbitoPy>,
        directos: &mut BTreeMap<usize, BTreeSet<String>>,
        ligaduras: &mut Vec<LigaduraPy>,
    ) {
        let ptr = node as *const PyNode as usize;
        let tipo = match &node.kind {
            Kind::Function { .. } => Some(AmbitoPy::Funcion),
            Kind::Class { .. } => Some(AmbitoPy::Clase),
            Kind::Lambda => Some(AmbitoPy::Lambda),
            _ => None,
        };
        if let Some(t) = tipo {
            tipos.insert(ptr, t);
            directos.insert(ptr, bound_directo_py(node));
            cadena.push(ptr);
        }
        if let Kind::ImportFrom {
            aliases,
            module,
            level,
        } = &node.kind
        {
            // Un import no puede vivir en un lambda: el ámbito más
            // cercano útil es el último Function/Class de la cadena.
            let ambito = cadena
                .iter()
                .rev()
                .copied()
                .find(|p| tipos.get(p) != Some(&AmbitoPy::Lambda))
                .unwrap_or(0);
            let mut spec = if *level > 0 {
                ".".repeat(*level as usize)
            } else {
                String::new()
            };
            if let Some(m) = module {
                spec.push_str(m);
            }
            for (name, asname) in aliases {
                let local = asname
                    .as_deref()
                    .filter(|a| !a.is_empty())
                    .unwrap_or(name.as_str())
                    .to_owned();
                ligaduras.push(LigaduraPy {
                    local,
                    imported: name.clone(),
                    spec: spec.clone(),
                    ambito: if name == "*" { 0 } else { ambito },
                });
            }
        }
        for child in &node.children {
            visitar(child, cadena, tipos, directos, ligaduras);
        }
        if tipo.is_some() {
            cadena.pop();
        }
    }
    let mut ligaduras = Vec::new();
    let mut tipos = BTreeMap::new();
    let mut directos = BTreeMap::new();
    visitar(
        tree,
        &mut Vec::new(),
        &mut tipos,
        &mut directos,
        &mut ligaduras,
    );
    (ligaduras, tipos, directos)
}

/// T-RUST-19GT: punteros de nodo de las sentencias `import`/
/// `from … import …` cuyo ámbito más cercano que no es lambda es una
/// función (un método cuenta; el cuerpo de una clase, no). Esos sitios
/// llevan `PY_IMPORT_STMT_ORIGIN` para que el grafo no los anote
/// como uso real, sin dejar de enlazarlos.
fn imports_en_funcion(tree: &PyNode) -> BTreeSet<usize> {
    fn visitar(node: &PyNode, cadena: &mut Vec<AmbitoPy>, out: &mut BTreeSet<usize>) {
        let tipo = match &node.kind {
            Kind::Function { .. } => Some(AmbitoPy::Funcion),
            Kind::Class { .. } => Some(AmbitoPy::Clase),
            Kind::Lambda => Some(AmbitoPy::Lambda),
            _ => None,
        };
        if let Some(t) = tipo {
            cadena.push(t);
        }
        if matches!(node.kind, Kind::Import { .. } | Kind::ImportFrom { .. })
            && cadena
                .iter()
                .rev()
                .find(|t| **t != AmbitoPy::Lambda)
                .is_some_and(|t| *t == AmbitoPy::Funcion)
        {
            out.insert(node as *const PyNode as usize);
        }
        for child in &node.children {
            visitar(child, cadena, out);
        }
        if tipo.is_some() {
            cadena.pop();
        }
    }
    let mut out = BTreeSet::new();
    visitar(tree, &mut Vec::new(), &mut out);
    out
}

/// T-RUST-19GT (devolución): un ámbito de la pasada de lecturas de
/// imports locales, con lo que esa pasada necesita para atribuir una
/// lectura al import que liga el nombre: tipo, rango (del que sale el
/// dueño por línea, como en el grafo), ligados sin importar,
/// declarados `global`/`nonlocal` e índices de sus ligaduras.
struct AmbitoImportLocal {
    tipo: AmbitoPy,
    linea: u32,
    fin: u32,
    directos: BTreeSet<String>,
    globales: BTreeSet<String>,
    no_locales: BTreeSet<String>,
    ligaduras: Vec<usize>,
}

/// T-RUST-19GT (devolución): una ligadura de import de cualquier
/// ámbito (`from … import x [as y]`, `import a.b [as y]`,
/// `import *`). `dudosa` es el caso que no se decide: `import a.b`
/// sin alias e `import *` (punto 4: firmes como hoy).
struct LigaduraImportLocal {
    nombre: String,
    ambito: usize,
    sentencia: usize,
    linea_sentencia: u32,
    alias: usize,
    dudosa: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum TipoEventoLectura {
    Nombre,
    Global,
    NoLocal,
    Cadena,
}

/// Una lectura candidata hallada en la pasada 2: un `Name` leído, un
/// `global`/`nonlocal`, o un literal de texto en posición de
/// anotación (con los identificadores que el literal encierra).
struct EventoLectura {
    tipo: TipoEventoLectura,
    nombre: String,
    tokens: Vec<String>,
    linea: u32,
    cadena: Vec<usize>,
}

/// T-RUST-19GT (devolución): los `global`/`nonlocal` declarados en el
/// cuerpo propio de `node`, sin bajar a ámbitos anidados.
fn declarados_py(node: &PyNode) -> (BTreeSet<String>, BTreeSet<String>) {
    let cuerpo: &[PyNode] = match &node.kind {
        Kind::Function { body, .. } | Kind::Class { body, .. } => &node.children[body.clone()],
        Kind::Lambda => &node.children[1..],
        _ => &[],
    };
    let mut globales = BTreeSet::new();
    let mut no_locales = BTreeSet::new();
    let mut stack: Vec<&PyNode> = cuerpo.iter().collect();
    while let Some(n) = stack.pop() {
        match &n.kind {
            Kind::Function { .. } | Kind::Class { .. } | Kind::Lambda => continue,
            Kind::Global { names } => {
                globales.extend(names.iter().cloned());
            }
            Kind::Nonlocal { names } => {
                no_locales.extend(names.iter().cloned());
            }
            _ => {}
        }
        stack.extend(n.children.iter());
    }
    (globales, no_locales)
}

/// T-RUST-19GT (devolución): nombre que liga un alias de import y si
/// el caso es dudoso. En `from … import x as y` liga `y`; en
/// `import a.b as y` liga `y`; sin alias, `import a.b` liga `a` pero
/// es dudoso, igual que `import *`.
fn ligadura_local(name: &str, asname: &Option<String>, es_from: bool) -> (String, bool) {
    if es_from {
        if name == "*" {
            return ("*".to_owned(), true);
        }
        return (
            asname
                .as_deref()
                .filter(|a| !a.is_empty())
                .unwrap_or(name)
                .to_owned(),
            false,
        );
    }
    match asname {
        Some(a) if !a.is_empty() => (a.clone(), false),
        _ => (name.split('.').next().unwrap_or(name).to_owned(), true),
    }
}

/// T-RUST-19GT (devolución), pasada 1: ámbitos con sus ligaduras de
/// import (las de módulo van en el tercer valor, sin ámbito).
fn ambitos_import_local(
    tree: &PyNode,
    directos_ambito: &BTreeMap<usize, BTreeSet<String>>,
) -> (
    BTreeMap<usize, AmbitoImportLocal>,
    Vec<LigaduraImportLocal>,
    Vec<usize>,
) {
    fn visitar(
        node: &PyNode,
        cadena: &mut Vec<usize>,
        ambitos: &mut BTreeMap<usize, AmbitoImportLocal>,
        ligaduras: &mut Vec<LigaduraImportLocal>,
        modulo: &mut Vec<usize>,
        directos_ambito: &BTreeMap<usize, BTreeSet<String>>,
    ) {
        let ptr = node as *const PyNode as usize;
        let tipo = match &node.kind {
            Kind::Function { .. } => Some(AmbitoPy::Funcion),
            Kind::Class { .. } => Some(AmbitoPy::Clase),
            Kind::Lambda => Some(AmbitoPy::Lambda),
            _ => None,
        };
        if let Some(t) = tipo {
            let (globales, no_locales) = declarados_py(node);
            ambitos.insert(
                ptr,
                AmbitoImportLocal {
                    tipo: t,
                    linea: node.line.unwrap_or(0),
                    fin: node.end.unwrap_or_else(|| node.line.unwrap_or(0)),
                    // Ya calculado por `ligaduras_py` en esta misma
                    // extracción; sin esa pasada, sin ligados.
                    directos: directos_ambito.get(&ptr).cloned().unwrap_or_default(),
                    globales,
                    no_locales,
                    ligaduras: Vec::new(),
                },
            );
            cadena.push(ptr);
        }
        if matches!(node.kind, Kind::Import { .. } | Kind::ImportFrom { .. }) {
            let es_from = matches!(node.kind, Kind::ImportFrom { .. });
            let ambito = cadena
                .iter()
                .rev()
                .copied()
                .find(|p| ambitos.get(p).is_some_and(|a| a.tipo != AmbitoPy::Lambda))
                .unwrap_or(0);
            for (alias, (name, asname)) in aliases_of(node).iter().enumerate() {
                let (nombre, dudosa) = ligadura_local(name, asname, es_from);
                let idx = ligaduras.len();
                ligaduras.push(LigaduraImportLocal {
                    nombre,
                    ambito,
                    sentencia: ptr,
                    linea_sentencia: node.line.unwrap_or(0),
                    alias,
                    dudosa,
                });
                if ambito == 0 {
                    modulo.push(idx);
                } else if let Some(a) = ambitos.get_mut(&ambito) {
                    a.ligaduras.push(idx);
                }
            }
        }
        for child in &node.children {
            visitar(child, cadena, ambitos, ligaduras, modulo, directos_ambito);
        }
        if tipo.is_some() {
            cadena.pop();
        }
    }
    let mut ambitos = BTreeMap::new();
    let mut ligaduras = Vec::new();
    let mut modulo = Vec::new();
    visitar(
        tree,
        &mut Vec::new(),
        &mut ambitos,
        &mut ligaduras,
        &mut modulo,
        directos_ambito,
    );
    (ambitos, ligaduras, modulo)
}

/// T-RUST-19GT (devolución), pasada 2: eventos de lectura con su
/// cadena de ámbitos. Los encabezados se visitan con la cadena del
/// entorno (decoradores, valores por defecto y anotaciones se
/// evalúan fuera del ámbito que abren); el cuerpo, con el suyo.
fn eventos_lectura(tree: &PyNode, lineas_src: &[&str]) -> Vec<EventoLectura> {
    fn visitar(
        node: &PyNode,
        cadena: &mut Vec<usize>,
        en_anotacion: bool,
        lineas_src: &[&str],
        out: &mut Vec<EventoLectura>,
    ) {
        let ptr = node as *const PyNode as usize;
        let linea = node.line.unwrap_or(0);
        match &node.kind {
            Kind::Function { body, decorators, .. } => {
                for i in decorators.clone() {
                    visitar(&node.children[i], cadena, false, lineas_src, out);
                }
                for (i, hijo) in node.children.iter().enumerate() {
                    if body.contains(&i) || decorators.contains(&i) {
                        continue;
                    }
                    let es_args = matches!(hijo.kind, Kind::Arguments { .. });
                    visitar(hijo, cadena, !es_args, lineas_src, out);
                }
                cadena.push(ptr);
                for i in body.clone() {
                    visitar(&node.children[i], cadena, false, lineas_src, out);
                }
                cadena.pop();
            }
            Kind::Class { body, decorators, .. } => {
                for (i, hijo) in node.children.iter().enumerate() {
                    if body.contains(&i) || decorators.contains(&i) {
                        continue;
                    }
                    visitar(hijo, cadena, false, lineas_src, out);
                }
                for i in decorators.clone() {
                    visitar(&node.children[i], cadena, false, lineas_src, out);
                }
                cadena.push(ptr);
                for i in body.clone() {
                    visitar(&node.children[i], cadena, false, lineas_src, out);
                }
                cadena.pop();
            }
            Kind::Lambda => {
                if let Some(args) = node.children.first() {
                    visitar(args, cadena, false, lineas_src, out);
                }
                cadena.push(ptr);
                for hijo in &node.children[1..] {
                    visitar(hijo, cadena, false, lineas_src, out);
                }
                cadena.pop();
            }
            Kind::Arg { .. } => {
                for hijo in &node.children {
                    visitar(hijo, cadena, true, lineas_src, out);
                }
            }
            Kind::AnnAssign { .. } => {
                for (i, hijo) in node.children.iter().enumerate() {
                    visitar(hijo, cadena, i == 1, lineas_src, out);
                }
            }
            Kind::Name {
                id,
                ctx: Ctx::Load,
            } => {
                out.push(EventoLectura {
                    tipo: TipoEventoLectura::Nombre,
                    nombre: id.clone(),
                    tokens: Vec::new(),
                    linea,
                    cadena: cadena.clone(),
                });
            }
            Kind::Global { names } => {
                for nombre in names {
                    out.push(EventoLectura {
                        tipo: TipoEventoLectura::Global,
                        nombre: nombre.clone(),
                        tokens: Vec::new(),
                        linea,
                        cadena: cadena.clone(),
                    });
                }
            }
            Kind::Nonlocal { names } => {
                for nombre in names {
                    out.push(EventoLectura {
                        tipo: TipoEventoLectura::NoLocal,
                        nombre: nombre.clone(),
                        tokens: Vec::new(),
                        linea,
                        cadena: cadena.clone(),
                    });
                }
            }
            Kind::Constant if en_anotacion => {
                let fin = node.end.unwrap_or(linea);
                let tokens = tokens_cadena(lineas_src, linea, fin);
                if !tokens.is_empty() {
                    out.push(EventoLectura {
                        tipo: TipoEventoLectura::Cadena,
                        nombre: String::new(),
                        tokens,
                        linea,
                        cadena: cadena.clone(),
                    });
                }
            }
            _ => {
                for hijo in &node.children {
                    visitar(hijo, cadena, en_anotacion, lineas_src, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    visitar(tree, &mut Vec::new(), false, lineas_src, &mut out);
    out
}

/// T-RUST-19GT (devolución): identificadores dentro del literal de
/// texto de las líneas `linea..=fin` del fuente (el árbol traducido
/// anonimiza los literales; el texto solo está en el fuente).
fn tokens_cadena(lineas: &[&str], linea: u32, fin: u32) -> Vec<String> {
    if linea == 0 || fin < linea {
        return Vec::new();
    }
    let texto: String = lineas
        .iter()
        .skip((linea - 1) as usize)
        .take((fin - linea + 1) as usize)
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    let Some((inicio, q)) = texto
        .char_indices()
        .find(|(_, c)| *c == '"' || *c == '\'')
        .map(|(i, c)| (i, c))
    else {
        return Vec::new();
    };
    let triple = format!("{q}{q}{q}");
    let (desde, cierre) = if texto[inicio..].starts_with(&triple) {
        (inicio + triple.len(), triple)
    } else {
        (inicio + q.len_utf8(), q.to_string())
    };
    let Some(hasta) = texto[desde..].find(&cierre).map(|i| desde + i) else {
        return Vec::new();
    };
    let contenido = &texto[desde..hasta];
    let mut tokens = Vec::new();
    let mut actual = String::new();
    for c in contenido.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            actual.push(c);
        } else if !actual.is_empty() {
            tokens.push(std::mem::take(&mut actual));
        }
    }
    if !actual.is_empty() {
        tokens.push(actual);
    }
    tokens
}

/// T-RUST-19GT (devolución): la ligadura que liga `nombre` desde la
/// cadena de ámbitos del evento (de dentro afuera, con el corte de
/// clase de Python, como en [`marca_import_py`]), o `None` si lo
/// liga otra cosa (sombra, `global` ajeno) o nada.
fn atribuir_lectura(
    cadena: &[usize],
    nombre: &str,
    ambitos: &BTreeMap<usize, AmbitoImportLocal>,
    ligaduras: &[LigaduraImportLocal],
    modulo: &[usize],
) -> Option<usize> {
    let mut aplicables: Vec<usize> = Vec::new();
    let mut vi_funcion = false;
    for &p in cadena.iter().rev() {
        match ambitos.get(&p) {
            Some(a) if a.tipo == AmbitoPy::Clase => {
                if vi_funcion {
                    break;
                }
                aplicables.push(p);
            }
            Some(_) => {
                vi_funcion = true;
                aplicables.push(p);
            }
            None => {}
        }
    }
    for p in aplicables {
        let a = &ambitos[&p];
        if a.globales.contains(nombre) {
            return a
                .ligaduras
                .iter()
                .copied()
                .find(|&l| ligaduras[l].nombre == nombre);
        }
        if a.no_locales.contains(nombre) {
            continue;
        }
        if a.directos.contains(nombre) {
            return None;
        }
        if let Some(&l) = a
            .ligaduras
            .iter()
            .find(|&&l| ligaduras[l].nombre == nombre)
        {
            return Some(l);
        }
    }
    modulo
        .iter()
        .copied()
        .find(|&l| ligaduras[l].nombre == nombre)
}

/// T-RUST-19GT (devolución): el ámbito-símbolo (función o clase) de
/// menor rango que contiene `linea`, el mismo dueño que asigna el
/// grafo por línea en el archivo.
fn dueno_import_local(
    linea: u32,
    ambitos: &BTreeMap<usize, AmbitoImportLocal>,
) -> Option<usize> {
    ambitos
        .iter()
        .filter(|(_, a)| a.tipo != AmbitoPy::Lambda && a.linea <= linea && linea <= a.fin)
        .min_by_key(|(_, a)| (a.fin.saturating_sub(a.linea), std::cmp::Reverse(a.linea)))
        .map(|(p, _)| *p)
}

/// T-RUST-19GT (devolución): por ligadura de import dentro de una
/// función, `(sentencia, alias) -> (primera lectura propia, lecturas
/// anidadas)`. Lectura propia: el dueño por línea de la lectura es la
/// propia función; anidada: es una función o clase interior. Los
/// casos dudosos llevan su propia sentencia como lectura propia
/// (firmes como hoy, punto 4).
fn lecturas_import_local(
    tree: &PyNode,
    src: &str,
    directos_ambito: &BTreeMap<usize, BTreeSet<String>>,
) -> BTreeMap<(usize, usize), (u32, Vec<u32>)> {
    let (ambitos, ligaduras, modulo) = ambitos_import_local(tree, directos_ambito);
    let lineas: Vec<&str> = src.lines().collect();
    let eventos = eventos_lectura(tree, &lineas);
    let mut out: BTreeMap<(usize, usize), (u32, Vec<u32>)> = BTreeMap::new();
    for (idx, lig) in ligaduras.iter().enumerate() {
        let es_funcion = ambitos
            .get(&lig.ambito)
            .is_some_and(|a| a.tipo == AmbitoPy::Funcion);
        if !es_funcion {
            continue;
        }
        if lig.dudosa {
            out.insert(
                (lig.sentencia, lig.alias),
                (lig.linea_sentencia, Vec::new()),
            );
            continue;
        }
        let mut propia: u32 = 0;
        let mut anidadas: BTreeSet<u32> = BTreeSet::new();
        for ev in &eventos {
            let coincide = match ev.tipo {
                TipoEventoLectura::Nombre => {
                    ev.nombre == lig.nombre
                        && atribuir_lectura(&ev.cadena, &ev.nombre, &ambitos, &ligaduras, &modulo)
                            == Some(idx)
                }
                TipoEventoLectura::Cadena => {
                    ev.tokens.iter().any(|t| t == &lig.nombre)
                        && atribuir_lectura(&ev.cadena, &lig.nombre, &ambitos, &ligaduras, &modulo)
                            == Some(idx)
                }
                TipoEventoLectura::Global => {
                    ev.nombre == lig.nombre && ev.cadena.last().copied() == Some(lig.ambito)
                }
                TipoEventoLectura::NoLocal => {
                    ev.nombre == lig.nombre
                        && ev.cadena.len() > 1
                        && atribuir_lectura(
                            &ev.cadena[..ev.cadena.len() - 1],
                            &lig.nombre,
                            &ambitos,
                            &ligaduras,
                            &modulo,
                        ) == Some(idx)
                }
            };
            if !coincide {
                continue;
            }
            match dueno_import_local(ev.linea, &ambitos) {
                Some(d) if d == lig.ambito => {
                    if propia == 0 || ev.linea < propia {
                        propia = ev.linea;
                    }
                }
                Some(d) => {
                    if let (Some(f), Some(o)) = (ambitos.get(&lig.ambito), ambitos.get(&d)) {
                        if o.linea >= f.linea && o.fin <= f.fin {
                            anidadas.insert(ev.linea);
                        }
                    }
                }
                None => {}
            }
        }
        out.insert(
            (lig.sentencia, lig.alias),
            (propia, anidadas.into_iter().collect()),
        );
    }
    out
}

/// T-RUST-19FJ: la marca `<py-import>:…` de un sitio `Name` pelado, o
/// `None` cuando el ámbito más cercano que liga el nombre lo liga sin
/// importar (sombra) o ningún ámbito lo liga por import. La cadena de
/// ámbitos se recorre de dentro afuera con el corte de Python: un
/// método no ve lo que hay más allá de su clase, y el cuerpo de la
/// clase sí ve a la función que la contiene. El módulo va último.
fn marca_import_py(
    id: &str,
    cadena: &[usize],
    tipos: &BTreeMap<usize, AmbitoPy>,
    directos: &BTreeMap<usize, BTreeSet<String>>,
    ligaduras: &[LigaduraPy],
) -> Option<String> {
    let mut aplicables: Vec<Option<usize>> = Vec::new();
    let mut vi_funcion = false;
    for &p in cadena.iter().rev() {
        match tipos.get(&p) {
            Some(AmbitoPy::Clase) => {
                if vi_funcion {
                    break;
                }
                aplicables.push(Some(p));
            }
            Some(_) => {
                vi_funcion = true;
                aplicables.push(Some(p));
            }
            None => {}
        }
    }
    aplicables.push(None);
    for ambito in aplicables {
        let clave = ambito.unwrap_or(0);
        if clave != 0
            && directos
                .get(&clave)
                .is_some_and(|bound| bound.contains(id))
        {
            return None;
        }
        let mut entradas: Vec<String> = Vec::new();
        for l in ligaduras {
            if l.ambito == clave && l.local == id && l.imported != "*" {
                entradas.push(format!("{}|{}", l.spec, l.imported));
            }
        }
        if entradas.is_empty() && clave == 0 {
            for l in ligaduras {
                if l.ambito == 0 && l.imported == "*" {
                    entradas.push(format!("{}|*", l.spec));
                }
            }
        }
        if !entradas.is_empty() {
            return Some(format!(
                "{}{}",
                mcview_facts::PY_IMPORT_PATH_PREFIX,
                entradas.join(";")
            ));
        }
    }
    None
}

/// T-RUST-19FJ (pasada 2): marca por puntero de nodo `Name`, con la
/// cadena de ámbitos de cada sitio ya completa. El sitio del propio
/// `from … import …` no se marca (sigue como hasta hoy); la cadena de
/// reexportes va por `py_imports`.
fn marcas_import_py(
    tree: &PyNode,
    tipos: &BTreeMap<usize, AmbitoPy>,
    directos: &BTreeMap<usize, BTreeSet<String>>,
    ligaduras: &[LigaduraPy],
) -> BTreeMap<usize, String> {
    fn visitar(
        node: &PyNode,
        cadena: &mut Vec<usize>,
        tipos: &BTreeMap<usize, AmbitoPy>,
        directos: &BTreeMap<usize, BTreeSet<String>>,
        ligaduras: &[LigaduraPy],
        por_nodo: &mut BTreeMap<usize, String>,
    ) {
        let ptr = node as *const PyNode as usize;
        let es_ambito = matches!(
            node.kind,
            Kind::Function { .. } | Kind::Class { .. } | Kind::Lambda
        );
        if es_ambito {
            cadena.push(ptr);
        }
        if let Kind::Name {
            id,
            ctx: Ctx::Load,
        } = &node.kind
        {
            if let Some(marca) = marca_import_py(id, cadena, tipos, directos, ligaduras) {
                por_nodo.insert(ptr, marca);
            }
        }
        for child in &node.children {
            visitar(child, cadena, tipos, directos, ligaduras, por_nodo);
        }
        if es_ambito {
            cadena.pop();
        }
    }
    let mut por_nodo = BTreeMap::new();
    visitar(
        tree,
        &mut Vec::new(),
        tipos,
        directos,
        ligaduras,
        &mut por_nodo,
    );
    por_nodo
}

/// `_extract` over the translated tree. `src` is the source text, for
/// annotations written as strings (the translated tree drops literals).
fn extract_from_py_ast(tree: &PyNode, src: &str) -> FileFacts {
    // T-RUST-19FF (punto 1): firmas de `@overload` suprimidas (punteros a
    // nodo); el inventario BFS conserva el orden de los que quedan.
    let alias_overload = alias_overload_importados(tree);
    let firmas_suprimidas = firmas_py_suprimidas(tree, &alias_overload);
    let es_suprimida = |n: &PyNode| firmas_suprimidas.contains(&(n as *const PyNode as usize));
    // inventory — BFS (ast.walk) order
    let mut symbols = Vec::new();
    for n in walk(tree) {
        if es_suprimida(n) {
            continue;
        }
        if let Some(name) = is_function(n) {
            symbols.push(SymbolFact {
                name: name.to_owned(),
                kind: "function".to_owned(),
                line: n.line.unwrap_or(0),
                end: n.end.unwrap_or_else(|| n.line.unwrap_or(0)),
                module: String::new(),
            });
        } else if let Some(name) = is_class(n) {
            symbols.push(SymbolFact {
                name: name.to_owned(),
                kind: "class".to_owned(),
                line: n.line.unwrap_or(0),
                end: n.end.unwrap_or_else(|| n.line.unwrap_or(0)),
                module: String::new(),
            });
        }
    }

    let mut locales_map: BTreeMap<(u32, String), BTreeSet<String>> = BTreeMap::new();
    visit_locales(tree, &BTreeSet::new(), &mut locales_map, &firmas_suprimidas);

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

    // T-RUST-19BE (rework): a Name/Attribute site is a call only when it
    // is the function of a Call node (its first child in the CPython
    // shape); every other load (field read, bare name read) is not.
    let call_funcs: BTreeSet<usize> = walk(tree)
        .into_iter()
        .filter(|n| matches!(n.kind, Kind::Call))
        .filter_map(|n| n.children.first())
        .map(|f| f as *const PyNode as usize)
        .collect();

    // T-RUST-19FJ: ligaduras `from … import …` con ámbito y sombreado,
    // para marcar los sitios pelados que el import tapa (pasada 2
    // completa: un uso puede preceder a su import en el texto).
    let (ligaduras, tipos_ambito, directos_ambito) = ligaduras_py(tree);
    // T-RUST-19GT: la sentencia de import dentro de una función lleva
    // la marca de origen de abajo; a nivel de archivo o de clase, no.
    let import_en_funcion = imports_en_funcion(tree);
    // T-RUST-19GT (devolución): si el nombre que liga cada import
    // local se lee en la propia función o en una anidada (lo decide
    // esta pasada, que ve el ámbito); viaja en la marca de origen.
    let lecturas_locales = lecturas_import_local(tree, src, &directos_ambito);
    let marca_por_nodo = marcas_import_py(tree, &tipos_ambito, &directos_ambito, &ligaduras);
    let py_imports: Vec<mcview_facts::PyImport> = ligaduras
        .iter()
        .filter(|l| l.ambito == 0)
        .map(|l| mcview_facts::PyImport {
            local: l.local.clone(),
            imported: l.imported.clone(),
            spec: l.spec.clone(),
        })
        .collect();
    // T-RUST-19HD: nombres que a nivel de módulo quedan ligados a una
    // def/clase o a un import (nunca método, parámetro, anidada ni
    // `import *`): un builtin con uno de estos nombres deja de ser el
    // builtin en los sitios pelados de este archivo. El recorrido va
    // en orden y una asignación pelada o un `del` al mismo nombre lo tapa
    // (`max = otra` o `del max` ya no es la `def max` ni el import): al
    // final manda la última ligadura de módulo. El tapado por locales sigue
    // decidiendo en el grafo, como con cualquier nombre.
    let mut nombres_modulo: BTreeSet<String> = BTreeSet::new();
    {
        fn recoger(n: &PyNode, dentro: bool, out: &mut BTreeSet<String>) {
            match &n.kind {
                Kind::Function { name, .. } | Kind::Class { name, .. } => {
                    if !dentro {
                        out.insert(name.clone());
                    }
                    for c in &n.children {
                        recoger(c, true, out);
                    }
                }
                Kind::Import { aliases } if !dentro => {
                    for (name, asname) in aliases {
                        let local = asname
                            .as_deref()
                            .filter(|a| !a.is_empty())
                            .unwrap_or_else(|| name.split('.').next().unwrap_or(name.as_str()));
                        out.insert(local.to_owned());
                    }
                }
                Kind::ImportFrom { aliases, .. } if !dentro => {
                    for (name, asname) in aliases {
                        if name == "*" {
                            continue;
                        }
                        out.insert(
                            asname
                                .as_deref()
                                .filter(|a| !a.is_empty())
                                .unwrap_or(name.as_str())
                                .to_owned(),
                        );
                    }
                }
                Kind::Lambda
                | Kind::ListComp
                | Kind::SetComp
                | Kind::DictComp
                | Kind::GeneratorExp => {
                    for c in &n.children {
                        recoger(c, true, out);
                    }
                }
                Kind::Name {
                    id,
                    ctx: Ctx::Store | Ctx::Del,
                } if !dentro => {
                    out.remove(id);
                }
                _ => {
                    for c in &n.children {
                        recoger(c, dentro, out);
                    }
                }
            }
        }
        for hijo in &tree.children {
            recoger(hijo, false, &mut nombres_modulo);
        }
    }
    // Fuera del módulo o planos: sin ligadura local, solo para file_refs.
    let mut file_imports: Vec<mcview_facts::PyImport> = ligaduras
        .iter()
        .filter(|l| l.ambito != 0)
        .map(|l| mcview_facts::PyImport {
            local: String::new(),
            imported: l.imported.clone(),
            spec: l.spec.clone(),
        })
        .collect();
    for n in walk(tree) {
        if let Kind::Import { aliases } = &n.kind {
            for (name, _) in aliases {
                file_imports.push(mcview_facts::PyImport {
                    local: String::new(),
                    imported: String::new(),
                    spec: name.clone(),
                });
            }
        }
    }

    // T-RUST-19FG: nombres que este archivo liga con un import, para
    // marcar el receptor de los sitios de atributo. Absolutos: nombre
    // local → ruta de módulo punteada. Relativos (`from . import x`):
    // nombre local → vía escrita. Tapados: lo que liga la función del
    // sitio o una que la envuelve. `def os(self, os)` tapa al módulo ahí
    // dentro, no en el resto del archivo.
    let mut mod_absolutos: BTreeMap<String, String> = BTreeMap::new();
    let mut mod_relativos: BTreeMap<String, String> = BTreeMap::new();
    let funciones = funcion_por_nodo(tree);
    let locales_de = |n: &PyNode| {
        funciones.get(&(n as *const PyNode as usize)).and_then(|f| locales_map.get(f))
    };
    // Lo que se liga fuera de toda función (o con `global`) tapa en todo
    // el archivo.
    let mut tapados_modulo: BTreeSet<String> = BTreeSet::new();
    for n in walk(tree) {
        match &n.kind {
            Kind::Import { aliases } => {
                for (name, asname) in aliases {
                    match asname {
                        Some(asn) if !asn.is_empty() => {
                            mod_absolutos.entry(asn.clone()).or_insert_with(|| name.clone());
                        }
                        _ => {
                            let raiz = name.split('.').next().unwrap_or(name.as_str());
                            mod_absolutos
                                .entry(raiz.to_owned())
                                .or_insert_with(|| raiz.to_owned());
                        }
                    }
                }
            }
            Kind::ImportFrom { aliases, module, level } => {
                for (name, asname) in aliases {
                    if name == "*" {
                        continue;
                    }
                    let local = asname
                        .as_deref()
                        .filter(|a| !a.is_empty())
                        .unwrap_or(name.as_str());
                    if *level > 0 {
                        // T-RUST-19FJ: la vía ligada es la ruta completa
                        // al submódulo importado (`.impl`, `..x.y`), igual
                        // que la absoluta de abajo; el receptor deja con
                        // ella la ruta entera hasta el miembro usado.
                        let mut spec = ".".repeat(*level as usize);
                        if let Some(m) = module {
                            spec.push_str(m);
                            spec.push('.');
                        }
                        spec.push_str(name);
                        mod_relativos.entry(local.to_owned()).or_insert(spec);
                    } else {
                        let ruta = match module {
                            Some(m) => format!("{m}.{name}"),
                            None => name.clone(),
                        };
                        mod_absolutos.entry(local.to_owned()).or_insert(ruta);
                    }
                }
            }
            Kind::Name { id, ctx: Ctx::Store } => {
                if !locales_de(n).is_some_and(|bound| bound.contains(id)) {
                    tapados_modulo.insert(id.clone());
                }
            }
            _ => {}
        }
    }

    // T-RUST-19GE (B2): receptor ligado antes del sitio a algo de un
    // import absoluto (o un builtin), por nodo de atributo.
    let externos_nodo = externos_por_nodo(tree, &mod_absolutos);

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
            // T-RUST-19FF: la firma suprimida no deja fila de decoradores.
            if !es_suprimida(n) {
                let decs: Vec<String> = n.children[range].iter().map(decorator_name).collect();
                decorators_map.insert((n.line.unwrap_or(0), name), decs);
            }
        }

        if matches!(n.kind, Kind::Import { .. } | Kind::ImportFrom { .. }) {
            let ptr_n = n as *const PyNode as usize;
            for (alias_idx, (name, _)) in aliases_of(n).iter().enumerate() {
                // T-RUST-19GT (devolución): la marca lleva la lectura
                // que la pasada por ámbito decidió (ver
                // `PY_IMPORT_STMT_ORIGIN`); sin lectura, la marca pelada.
                let origin = if import_en_funcion.contains(&ptr_n) {
                    match lecturas_locales.get(&(ptr_n, alias_idx)) {
                        Some((propia, _)) if *propia > 0 => format!("import+{propia}"),
                        Some((_, anidadas)) if !anidadas.is_empty() => {
                            let lista: Vec<String> =
                                anidadas.iter().map(|l| l.to_string()).collect();
                            format!("import~{}", lista.join(","))
                        }
                        _ => mcview_facts::PY_IMPORT_STMT_ORIGIN.to_owned(),
                    }
                } else {
                    String::new()
                };
                ref_sites.push(RefSite {
                    is_call: false,
                    line: n.line.unwrap_or(0),
                    name: last_component(name),
                    fuerza: 1.0,
                    lexico: true,
                    path: String::new(),
                    origin: origin.clone(),
                });
            }
            continue;
        }

        let found: Option<(String, f64, bool, String)> = match &n.kind {
            Kind::Name { id, ctx: Ctx::Load } => Some((id.clone(), 1.0, true, String::new())),
            Kind::Attribute {
                attr,
                ctx: Ctx::Load,
            } => Some((
                attr.clone(),
                ATTRIBUTE_WEIGHT,
                false,
                marca_receptor_modulo(
                    n,
                    &mod_absolutos,
                    &mod_relativos,
                    &|id| {
                        tapados_modulo.contains(id)
                            || locales_de(n).is_some_and(|bound| bound.contains(id))
                    },
                ),
            )),
            _ => None,
        };
        if let Some((name, fuerza, lexico, path)) = found {
            // T-RUST-19FJ: un `Name` pelado ligado por un import lleva
            // la marca de ese enlace; el grafo manda ese import sobre
            // el pase por nombre cuando resuelve a un módulo propio.
            let path = if matches!(n.kind, Kind::Name { .. }) {
                marca_por_nodo
                    .get(&(n as *const PyNode as usize))
                    .cloned()
                    .unwrap_or(path)
            } else if let Some(spec) = externos_nodo.get(&(n as *const PyNode as usize)) {
                // T-RUST-19GE (B2): mismo prefijo de desconocido, con la
                // ruta externa tras `ext:`; el grafo confirma si algún
                // prefijo es módulo del proyecto antes de debilitar.
                format!(
                    "{}{}",
                    mcview_facts::UNKNOWN_RECEIVER_PATH_PREFIX,
                    format!("ext:{spec}")
                )
            } else {
                path
            };
            // T-RUST-19HD: un `Name` pelado de un builtin ligado a nivel
            // de módulo (propio o importado) sí es sitio; el atributo
            // (`builtins.max`, `obj.max`) queda como hoy.
            let liberado = matches!(n.kind, Kind::Name { .. })
                && nombres_modulo.contains(&name);
            if !name.is_empty() && (!is_builtin(&name) || liberado) {
                ref_sites.push(RefSite {
                    is_call: call_funcs.contains(&(n as *const PyNode as usize)),
                    line: n.line.unwrap_or(0),
                    name,
                    fuerza,
                    lexico,
                    path,
                    origin: String::new(),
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
                    is_call: false,
                    line: 0,
                    name: name.clone(),
                    fuerza: 1.0,
                    lexico: true,
                    path: String::new(),
                    origin: String::new(),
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
        // T-RUST-19FF: una firma suprimida no deja esqueleto ni bloques.
        if es_suprimida(n) {
            continue;
        }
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
        export_aliases: BTreeMap::new(),
        strings: Vec::new(),
        // T-RUST-19C: solo la fila TypeScript distingue módulos, enlaces
        // de import y ambientes.
        is_module: false,
        imports: BTreeMap::new(),
        ambient: Vec::new(),
        reexports: Vec::new(),
        ns_imports: BTreeMap::new(),
        impl_methods: Vec::new(),
        impl_headers: Vec::new(),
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
        decl_fields: Vec::new(),
        pattern_receivers: Vec::new(),
        deferred_receivers: Vec::new(),
        fn_returns: Vec::new(),
        type_aliases: Vec::new(),
        const_tables: tablas_py(tree, &nombres_modulo),
        const_uses: Vec::new(),
        predeclared_refs: Vec::new(),
        mutated_consts: Vec::new(),
        const_use_collisions: Vec::new(),
        py_imports,
        file_imports,
        types: Default::default(),
    }
}

fn last_component(name: &str) -> String {
    name.rsplit('.').next().unwrap_or(name).to_owned()
}

/// Python source text → facts. As in the other languages, a syntax error
/// does not drop the file: the statements that parse still count.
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
    // Syntax the grammar does not know only loses the statement around it.
    let py = Translator::new(src).translate_module(root);
    let mut facts = extract_from_py_ast(&py, src);
    // T-RUST-19DB: `globals()["f"]` / `globals().get("f")` con literal de
    // texto cuentan como referencia a `f` de nivel de módulo del mismo
    // archivo. El árbol traducido anonimiza los literales, así que el
    // nombre solo se puede leer de este árbol de tree-sitter.
    facts
        .ref_sites
        .extend(referencias_globals(root, src, &facts.locales));
    facts.types = crate::py_receptores::tipos_python(root, src);
    facts
}

/// Desenvuelve `parenthesized_expression` hasta el nodo útil.
fn desenvolver<'a>(mut n: tree_sitter::Node<'a>) -> tree_sitter::Node<'a> {
    while n.kind() == "parenthesized_expression" {
        let Some(inner) = crate::invocaciones::named_children(n)
            .into_iter()
            .next()
        else {
            break;
        };
        n = inner;
    }
    n
}

/// ¿Es una llamada sin argumentos al `globals` pelado (no `obj.globals()`)?
fn es_llamada_globals(n: tree_sitter::Node<'_>, src: &str) -> bool {
    let n = desenvolver(n);
    if n.kind() != "call" {
        return false;
    }
    let Some(func) = n.child_by_field_name("function") else {
        return false;
    };
    let func = desenvolver(func);
    if func.kind() != "identifier" || texto(func, src) != "globals" {
        return false;
    }
    // El builtin `globals` no recibe argumentos.
    n.child_by_field_name("arguments")
        .is_some_and(|a| a.named_child_count() == 0)
}

/// Nombre del literal de texto en `n`, o `None` si no es un literal estático
/// (variable, `"a" + b`, f-string, bytes): sin literal no se inventa sitio.
fn literal_globals(n: tree_sitter::Node<'_>, src: &str) -> Option<String> {
    let raw = texto(n, src);
    let prefix: String = raw
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_lowercase();
    if prefix.contains('b') || prefix.contains('f') {
        return None;
    }
    let value = literal(n, src)?;
    (!value.is_empty()).then_some(value)
}

/// Identificadores bajo `n` (incluido `n` mismo si lo es).
fn identificadores(n: tree_sitter::Node<'_>, src: &str) -> Vec<String> {
    crate::walk_nodes(n)
        .into_iter()
        .filter(|x| x.kind() == "identifier")
        .map(|x| texto(x, src).to_owned())
        .collect()
}

/// ¿Liga el nombre `globals` un enunciado de nivel de módulo (sin bajar a un
/// cuerpo de función/clase/lambda)?
fn liga_globals_en_modulo(n: tree_sitter::Node<'_>, src: &str) -> bool {
    match n.kind() {
        "assignment" | "augmented_assignment" | "annotated_assignment"
        | "pattern_assignment" => n
            .child_by_field_name("left")
            .is_some_and(|l| identificadores(l, src).iter().any(|x| x == "globals")),
        "for_statement" => n
            .child_by_field_name("left")
            .is_some_and(|l| identificadores(l, src).iter().any(|x| x == "globals")),
        "except_clause" => n
            .child_by_field_name("name")
            .is_some_and(|x| texto(x, src) == "globals"),
        "import_statement" | "import_from_statement" => {
            let mut cursor = n.walk();
            let hay = n.children_by_field_name("name", &mut cursor).any(|c| {
                if c.kind() == "aliased_import" {
                    match c.child_by_field_name("alias") {
                        Some(a) => texto(a, src) == "globals",
                        None => texto(c, src)
                            .split('.')
                            .next()
                            .is_some_and(|p| p.trim() == "globals"),
                    }
                } else {
                    texto(c, src)
                        .split('.')
                        .next()
                        .is_some_and(|p| p.trim() == "globals")
                }
            });
            hay
        }
        _ => crate::children_of(n)
            .into_iter()
            .filter(|c| !matches!(c.kind(), "function_definition" | "class_definition" | "lambda"))
            .any(|c| liga_globals_en_modulo(c, src)),
    }
}

/// Símbolos de nivel de módulo (sin otro función/clase/lambda por fuera).
fn simbolos_de_modulo(root: tree_sitter::Node<'_>, src: &str) -> BTreeSet<String> {
    fn recoger(
        n: tree_sitter::Node<'_>,
        src: &str,
        dentro: bool,
        out: &mut BTreeSet<String>,
    ) {
        for c in crate::children_of(n) {
            match c.kind() {
                "function_definition" | "class_definition" => {
                    if !dentro {
                        if let Some(name) = c.child_by_field_name("name") {
                            out.insert(texto(name, src).to_owned());
                        }
                    }
                    recoger(c, src, true, out);
                }
                "lambda" => recoger(c, src, true, out),
                _ => recoger(c, src, dentro, out),
            }
        }
    }
    let mut out = BTreeSet::new();
    recoger(root, src, false, &mut out);
    out
}

/// ¿Sombrea el `globals` pelado algún ámbito que envuelve a `n`? Nivel de
/// módulo lo decide el llamador; aquí van la función/lambda que lo contiene
/// (sus locales ya calculados) y el cuerpo de clase directo.
fn globals_sombreado_en(n: tree_sitter::Node<'_>, src: &str, locales: &[LocaleScope]) -> bool {
    let mut cur = n.parent();
    let mut en_funcion = false;
    while let Some(x) = cur {
        match x.kind() {
            "lambda" => {
                en_funcion = true;
                if x.child_by_field_name("parameters")
                    .is_some_and(|p| identificadores(p, src).iter().any(|i| i == "globals"))
                {
                    return true;
                }
            }
            "function_definition" => {
                en_funcion = true;
                let line = x.start_position().row as u32 + 1;
                let name = x
                    .child_by_field_name("name")
                    .map(|m| texto(m, src))
                    .unwrap_or("");
                if locales
                    .iter()
                    .filter(|l| l.line == line && l.name == name)
                    .any(|l| l.names.iter().any(|i| i == "globals"))
                {
                    return true;
                }
            }
            "class_definition" if !en_funcion => {
                if let Some(body) = x.child_by_field_name("body") {
                    if crate::children_of(body)
                        .into_iter()
                        .any(|s| liga_globals_en_modulo(s, src))
                    {
                        return true;
                    }
                }
            }
            _ => {}
        }
        cur = x.parent();
    }
    false
}

/// Sitios `globals()["nombre"]` y `globals().get("nombre"…)` con literal de
/// texto (T-RUST-19DB): referencia léxica al símbolo de nivel de módulo de
/// este archivo. Otro diccionario (`tabla["f"]`), una clave no literal y un
/// `globals` definido por el propio archivo no cuentan.
fn referencias_globals(
    root: tree_sitter::Node<'_>,
    src: &str,
    locales: &[LocaleScope],
) -> Vec<RefSite> {
    // Casi ningún archivo lo usa: sin la palabra no se recorre el árbol.
    if !src.contains("globals") {
        return Vec::new();
    }
    let de_modulo = simbolos_de_modulo(root, src);
    if de_modulo.is_empty() {
        return Vec::new();
    }
    // El archivo define su propia función `globals` (o liga el nombre a
    // nivel de módulo): el `globals()` pelado ya no es el builtin.
    let sombra_total = crate::walk_nodes(root).into_iter().any(|n| {
        matches!(n.kind(), "function_definition" | "class_definition")
            && n.child_by_field_name("name")
                .is_some_and(|m| texto(m, src) == "globals")
    }) || liga_globals_en_modulo(root, src);
    if sombra_total {
        return Vec::new();
    }

    let mut out = Vec::new();
    for n in crate::walk_nodes(root) {
        let nombre = (|| -> Option<String> {
            match n.kind() {
                "subscript" => {
                    let value = n.child_by_field_name("value")?;
                    if !es_llamada_globals(value, src) {
                        return None;
                    }
                    let index = n
                        .child_by_field_name("subscript")
                        .or_else(|| n.named_child(1))?;
                    literal_globals(index, src)
                }
                "call" => {
                    let func = n.child_by_field_name("function").map(desenvolver)?;
                    if func.kind() != "attribute" {
                        return None;
                    }
                    let attr = func.child_by_field_name("attribute")?;
                    if texto(attr, src) != "get" {
                        return None;
                    }
                    let obj = func.child_by_field_name("object")?;
                    if !es_llamada_globals(obj, src) {
                        return None;
                    }
                    let args = n.child_by_field_name("arguments")?;
                    let first = args.named_child(0)?;
                    if first.kind() == "keyword_argument" {
                        return None;
                    }
                    literal_globals(first, src)
                }
                _ => None,
            }
        })();
        let Some(nombre) = nombre else { continue };
        // T-RUST-19HD: definido en el módulo manda, aunque sea builtin.
        if !de_modulo.contains(&nombre) {
            continue;
        }
        if globals_sombreado_en(n, src, locales) {
            continue;
        }
        out.push(RefSite {
            is_call: false,
            line: n.start_position().row as u32 + 1,
            name: nombre,
            fuerza: 1.0,
            lexico: true,
            path: mcview_facts::PY_GLOBALS_REF_PATH.to_owned(),
            origin: String::new(),
        });
    }
    out
}

// ------------------------------------------------------------- invocaciones

/// Métodos de `subprocess` que lanzan un proceso (T-RUST-19CV).
const LANZAN: &[&str] = &["run", "Popen", "call", "check_call", "check_output"];

pub(crate) fn texto<'a>(n: tree_sitter::Node<'_>, src: &'a str) -> &'a str {
    &src[n.byte_range()]
}

/// Ruta punteada de una expresión (`subprocess.run`, `sys.executable`):
/// solo nombres y atributos; cualquier otra cosa no es una ruta.
pub(crate) fn ruta(n: tree_sitter::Node<'_>, src: &str) -> Option<String> {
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
pub(crate) fn literal(n: tree_sitter::Node<'_>, src: &str) -> Option<String> {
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
pub(crate) fn es_docstring(n: tree_sitter::Node<'_>) -> bool {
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

