//! The route — where the system goes to reach a subsystem, and where it
//! continues.
//!
//! Rust mirror of `views/flow.py` (minus `print_rows`, CLI presentation).
//! The target IS the sink; the roots are the declared product roots and
//! the output sinks are discovered. Everything expensive (`rank`) arrives
//! precomputed, exactly as in Python.
//!
//! The graph helpers are NOT copied here (PO decision M-2): the path
//! search and the discovered guards come from `mcview_graph::paths`
//! (T-RUST-03D). Those helpers operate on `mcview_graph::Graph`, so
//! `trace` builds the unambiguous-name view (`_UnambiguousOnly` in
//! Python: `edges := strong_edges`, same symbols) in that layout from
//! the exported graph and calls them there. Parity notes:
//! - `targets` accumulates mass over `sorted(afuera)`, as Python does
//!   explicitly (float addition is not associative).
//! - Every `sum()` the oracle calls is mirrored through `py_sum`
//!   (Neumaier), taken over the `BTreeMap` rank in sorted-id order; the
//!   ranking handed in here is a map, so that order is the declared one.
//! - Ties the Python sorts leave to dict/set order are closed with the
//!   id (or first-seen order where Python's sort is stable over an
//!   ordered input), so no output depends on hashing.

use crate::atlas::py_round;
use crate::config::ProjectConfig;
use crate::display::display;
use crate::graph::{Graph as ExportedGraph, Symbol, SymbolIndex};
use crate::heatmap::py_sum;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// `PATH_CAP`: hops; beyond this a path stops reading as evidence.
pub const PATH_CAP: usize = 12;
/// `STEP_THRESHOLD`: fraction of paths for a node to count as on the path
/// (and for a discovered guard to be reported).
pub const STEP_THRESHOLD: f64 = 0.30;

/// The symbol for `id`, or a panic mirroring Python's `KeyError`.
fn sym<'a>(idx: &SymbolIndex<'a>, id: &str) -> &'a Symbol {
    idx.get(id)
        .unwrap_or_else(|| panic!("flow: unknown symbol id {id:?} (Python raises KeyError)"))
}

/// `Project.file_of`: the file of a symbol id, or the id itself when it
/// names no symbol (a bare file end).
fn file_of<'a>(idx: &SymbolIndex<'a>, extremo: &'a str) -> &'a str {
    match idx.get(extremo) {
        Some(s) => s.file.as_str(),
        None => extremo,
    }
}

/// One `gates` row: a target symbol reached from outside.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlowGate {
    pub name: String,
    pub loc: String,
    pub roots: usize,
    pub declarada: bool,
    pub mass_pct: f64,
}

/// One `common_steps` row: a node ON the paths, by fraction of paths.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommonStep {
    pub name: String,
    pub loc: String,
    pub fraccion: f64,
    pub en: usize,
    pub from: usize,
}

/// One discovered guard: a node the paths CALL without being on them.
/// Field-for-field the row `mcview_graph::paths::discovered_guards`
/// returns (converted, not recomputed).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlowGuard {
    pub id: String,
    pub name: String,
    pub loc: String,
    pub fraccion: f64,
    pub en: usize,
    pub from: usize,
}

/// One `branchings` row: a path node with the most distinct outputs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Branching {
    pub name: String,
    pub loc: String,
    pub outputs: usize,
}

/// One `targets` row: forward reachability aggregated per file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlowTarget {
    pub file: String,
    pub n: usize,
    pub terminales: usize,
    pub mass: f64,
    pub mass_pct: f64,
}

/// One `neighbors_by_module` row: references to/from one line of work.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NeighborModule {
    pub module: String,
    pub refs: f64,
}

/// One `_internal_parts` row: the target's files grouped by directory.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InternalPart {
    pub dir: String,
    pub n: usize,
}

/// One seam crossing drawn by `mermaid_sequence` (the `crossings` the
/// CLI attaches to the trace dict; empty unless a caller sets it).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FlowCrossing {
    pub project: String,
    pub literal: String,
}

/// The `crossings` pair `mermaid_sequence` reads (`entra` / `sale`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FlowCrossings {
    #[serde(default)]
    pub entra: Vec<FlowCrossing>,
    #[serde(default)]
    pub sale: Vec<FlowCrossing>,
}

/// The trace result (`flow.trace`'s dict), field for field.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FlowResult {
    pub raices_que_llegan: usize,
    pub gates: Vec<FlowGate>,
    pub gates_total: usize,
    pub puertas_declaradas: usize,
    pub steps: Vec<CommonStep>,
    pub guards: Vec<FlowGuard>,
    pub ramifica: Vec<Branching>,
    pub targets: Vec<FlowTarget>,
    pub alcanzados: usize,
    pub camino_ejemplo: Vec<String>,
    pub paths: Vec<Vec<String>>,
    /// Not produced by `trace`; attached by the caller (the CLI's seam
    /// crossings), as Python attaches `r["flow"]["crossings"]`.
    #[serde(default)]
    pub crossings: FlowCrossings,
}

/// `trace`'s two shapes: the error dict, or the route.
#[derive(Clone, Debug, PartialEq)]
pub enum FlowOutcome {
    Error(String),
    Traced(Box<FlowResult>),
}

/// The target symbols reached FROM OUTSIDE, over the unambiguous graph
/// (Python's `gates` called on the `_UnambiguousOnly` view).
pub fn gates(graph: &ExportedGraph, inside: &BTreeSet<String>) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    for (origin, targets) in &graph.strong_edges {
        if inside.contains(origin) {
            continue;
        }
        for t in targets {
            if inside.contains(t) {
                out.insert(t.clone());
            }
        }
    }
    out
}

/// Nodes present ON the paths, by the fraction of paths crossing them
/// (root and sink excluded: they are there by construction).
pub fn common_steps(idx: &SymbolIndex, paths: &[Vec<String>], threshold: f64) -> Vec<CommonStep> {
    if paths.is_empty() {
        return Vec::new();
    }
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for c in paths {
        if c.len() <= 2 {
            continue;
        }
        let middle: BTreeSet<&String> = c[1..c.len() - 1].iter().collect();
        for n in middle {
            *count.entry(n.clone()).or_insert(0) += 1;
        }
    }
    let total = paths.len();
    let mut out: Vec<CommonStep> = count
        .into_iter()
        .filter(|(_, v)| *v as f64 / total as f64 >= threshold)
        .map(|(id, v)| {
            let s = sym(idx, &id);
            CommonStep {
                name: s.name.clone(),
                loc: s.loc(),
                fraccion: v as f64 / total as f64,
                en: v,
                from: total,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.fraccion
            .partial_cmp(&a.fraccion)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.loc.cmp(&b.loc))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

/// Where the flow DECIDES: the path nodes with the most distinct
/// outputs over the unambiguous graph.
pub fn branchings(
    graph: &ExportedGraph,
    idx: &SymbolIndex,
    paths: &[Vec<String>],
    top: usize,
) -> Vec<Branching> {
    let seen: BTreeSet<&String> = paths.iter().flat_map(|c| c.iter()).collect();
    let mut rows: Vec<Branching> = seen
        .into_iter()
        .map(|n| {
            let s = sym(idx, n);
            Branching {
                name: s.name.clone(),
                loc: s.loc(),
                outputs: graph
                    .strong_edges
                    .get(n)
                    .map(|ds| ds.iter().collect::<BTreeSet<_>>().len())
                    .unwrap_or(0),
            }
        })
        .filter(|r| r.outputs > 1)
        .collect();
    rows.sort_by(|a, b| {
        b.outputs
            .cmp(&a.outputs)
            .then_with(|| a.loc.cmp(&b.loc))
            .then_with(|| a.name.cmp(&b.name))
    });
    rows.truncate(top);
    rows
}

/// Where the flow continues: forward reachability from `inside` over
/// the unambiguous graph, aggregated PER FILE. Returns the top rows
/// and the total number of outside symbols reached.
pub fn targets(
    graph: &ExportedGraph,
    idx: &SymbolIndex,
    inside: &BTreeSet<String>,
    rank: &BTreeMap<String, f64>,
    top: usize,
) -> (Vec<FlowTarget>, usize) {
    let mut seen: BTreeSet<String> = inside.clone();
    let mut queue: Vec<String> = inside.iter().cloned().collect();
    while let Some(cur) = queue.pop() {
        if let Some(ds) = graph.strong_edges.get(&cur) {
            for d in ds {
                if seen.insert(d.clone()) {
                    queue.push(d.clone());
                }
            }
        }
    }
    let afuera: BTreeSet<String> = seen.difference(inside).cloned().collect();
    let total = {
        let t = py_sum(rank.values().copied());
        if t == 0.0 {
            1.0
        } else {
            t
        }
    };
    #[derive(Default)]
    struct Acc {
        n: usize,
        terminales: usize,
        mass: f64,
    }
    let mut por_arch: BTreeMap<String, Acc> = BTreeMap::new();
    // Sorted: `afuera` is a set and the masses are accumulated; float
    // addition is not associative (Python's own note says the same).
    for sid in &afuera {
        let s = sym(idx, sid);
        let e = por_arch.entry(s.file.clone()).or_default();
        e.n += 1;
        e.mass += rank.get(sid).copied().unwrap_or(0.0) / total;
        if graph
            .strong_edges
            .get(sid)
            .map(|ds| ds.is_empty())
            .unwrap_or(true)
        {
            e.terminales += 1;
        }
    }
    let mut rows: Vec<FlowTarget> = por_arch
        .into_iter()
        .map(|(file, e)| {
            let mass_pct = 100.0 * e.mass;
            FlowTarget {
                file,
                n: e.n,
                terminales: e.terminales,
                mass: e.mass,
                mass_pct,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        b.mass_pct
            .partial_cmp(&a.mass_pct)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.file.cmp(&b.file))
    });
    rows.truncate(top);
    (rows, afuera.len())
}

/// Which paths deserve to enter the sequence diagram: the doors with
/// the most MASS, several paths from each, the LONG ones first within
/// a door. Returned as symbol NAMES, as Python returns them.
pub fn for_sequence(
    idx: &SymbolIndex,
    paths: &[Vec<String>],
    rank: &BTreeMap<String, f64>,
    puertas_tope: usize,
    por_puerta: usize,
) -> Vec<Vec<String>> {
    // Doors in first-appearance order; Python's stable sort by -mass
    // keeps that order inside a tie.
    let mut order: Vec<String> = Vec::new();
    let mut por_g: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
    for c in paths {
        let gate = c.last().expect("path is not empty").clone();
        if !por_g.contains_key(&gate) {
            order.push(gate.clone());
        }
        por_g.entry(gate).or_default().push(c.clone());
    }
    order.sort_by(|a, b| {
        rank.get(b.as_str())
            .copied()
            .unwrap_or(0.0)
            .partial_cmp(&rank.get(a.as_str()).copied().unwrap_or(0.0))
            .unwrap_or(Ordering::Equal)
    });
    let mut out: Vec<Vec<String>> = Vec::new();
    for gate in order.into_iter().take(puertas_tope) {
        let mut door_paths = por_g.remove(&gate).unwrap_or_default();
        door_paths.sort_by(|a, b| b.len().cmp(&a.len()));
        for c in door_paths.into_iter().take(por_puerta) {
            out.push(
                c.iter()
                    .map(|n| sym(idx, n).name.clone())
                    .collect::<Vec<String>>(),
            );
        }
    }
    out
}

/// `heatmap._is_product` over the declared product roots (roots naming
/// no symbol raise, as Python's `symbols[s]` does).
fn product_roots(graph: &ExportedGraph, cfg: &ProjectConfig, idx: &SymbolIndex) -> BTreeSet<String> {
    graph
        .product_roots
        .iter()
        .filter(|s| cfg.is_product(&sym(idx, s).file))
        .cloned()
        .collect()
}

/// The unambiguous view in the graph crate's layout:
/// `mcview_graph::Graph` with `edges := strong_edges`.
fn unambiguous_view(graph: &ExportedGraph) -> mcview_graph::Graph {
    let mut g = mcview_graph::Graph::default();
    for s in &graph.symbols {
        g.symbols.insert(
            s.id.clone(),
            mcview_graph::Symbol {
                name: s.name.clone(),
                kind: s.kind.clone(),
                file: s.file.clone(),
                line: s.line as i64,
                end: s.end as i64,
            },
        );
    }
    for (origin, ds) in &graph.strong_edges {
        g.edges.insert(
            origin.clone(),
            ds.iter().cloned().collect::<BTreeSet<String>>(),
        );
    }
    g
}

/// `trace` with `top = 6`, Python's default.
pub fn trace(
    graph: &ExportedGraph,
    cfg: &ProjectConfig,
    inside: &BTreeSet<String>,
    rank: &BTreeMap<String, f64>,
) -> FlowOutcome {
    trace_with(graph, cfg, inside, rank, 6)
}

/// The target's complete route, with `top` rows per section.
pub fn trace_with(
    graph: &ExportedGraph,
    cfg: &ProjectConfig,
    inside: &BTreeSet<String>,
    rank: &BTreeMap<String, f64>,
    top: usize,
) -> FlowOutcome {
    let idx = graph.index();
    let entries = gates(graph, inside);
    if entries.is_empty() {
        return FlowOutcome::Error(
            "nothing from outside enters this target through an unambiguous \
             reference — not enough evidence to trace a flow"
                .to_owned(),
        );
    }
    let view = unambiguous_view(graph);
    let roots: BTreeSet<String> = product_roots(graph, cfg, &idx)
        .difference(inside)
        .cloned()
        .collect();
    let paths = mcview_graph::paths::paths_to(&view, &entries, &roots, PATH_CAP);
    let guards: Vec<FlowGuard> =
        mcview_graph::paths::discovered_guards(&view, &paths, STEP_THRESHOLD)
            .into_iter()
            .map(|g| FlowGuard {
                id: g.id,
                name: g.name,
                loc: g.loc,
                fraccion: g.fraccion,
                en: g.en,
                from: g.from,
            })
            .collect();
    let (output, alcanzados) = targets(graph, &idx, inside, rank, top);

    let declaradas: BTreeSet<String> = graph.product_roots.iter().cloned().collect();
    let mut por_puerta: BTreeMap<String, usize> = BTreeMap::new();
    for c in &paths {
        *por_puerta
            .entry(c.last().expect("path is not empty").clone())
            .or_insert(0) += 1;
    }
    let rank_total = {
        let t = py_sum(rank.values().copied());
        if t == 0.0 {
            1.0
        } else {
            t
        }
    };
    // Declared roots first, then by mass, then by id (the id closes a
    // tie Python would leave to set order).
    let mut gate_order: Vec<String> = entries.iter().cloned().collect();
    gate_order.sort_by(|a, b| {
        let da = declaradas.contains(a);
        let db = declaradas.contains(b);
        db.cmp(&da)
            .then_with(|| {
                rank.get(b.as_str())
                    .copied()
                    .unwrap_or(0.0)
                    .partial_cmp(&rank.get(a.as_str()).copied().unwrap_or(0.0))
                    .unwrap_or(Ordering::Equal)
            })
            .then_with(|| a.cmp(b))
    });
    let gate_rows: Vec<FlowGate> = gate_order
        .into_iter()
        .take(top)
        .map(|p| {
            let s = sym(&idx, &p);
            FlowGate {
                name: s.name.clone(),
                loc: s.loc(),
                roots: por_puerta.get(&p).copied().unwrap_or(0),
                declarada: declaradas.contains(&p),
                mass_pct: 100.0 * rank.get(&p).copied().unwrap_or(0.0) / rank_total,
            }
        })
        .collect();
    let puertas_declaradas = entries.intersection(&declaradas).count();

    let mut steps = common_steps(&idx, &paths, STEP_THRESHOLD);
    steps.truncate(top);
    let mut guards = guards;
    guards.truncate(top);
    let ramifica = branchings(graph, &idx, &paths, top);

    // The example path is the LONGEST, ties by the path itself.
    let ejemplo: Option<&Vec<String>> = paths
        .iter()
        .max_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));

    FlowOutcome::Traced(Box::new(FlowResult {
        raices_que_llegan: paths.len(),
        gates: gate_rows,
        gates_total: entries.len(),
        puertas_declaradas,
        steps,
        guards,
        ramifica,
        targets: output,
        alcanzados,
        camino_ejemplo: ejemplo
            .map(|c| c.iter().map(|n| sym(&idx, n).name.clone()).collect())
            .unwrap_or_default(),
        paths: for_sequence(&idx, &paths, rank, 5, 3),
        crossings: FlowCrossings::default(),
    }))
}

/// Who uses the target and what it depends on, aggregated per LINE OF
/// WORK. Tests and scripts (non-product ends) are excluded.
pub fn neighbors_by_module(
    graph: &ExportedGraph,
    cfg: &ProjectConfig,
    inside: &BTreeSet<String>,
    files: &BTreeSet<String>,
) -> (Vec<NeighborModule>, Vec<NeighborModule>) {
    let idx = graph.index();
    // Only the origins a weight asks about get a set, and it borrows the
    // graph's ids instead of copying them: `strong_edges` and
    // `strong_module_refs` are never cloned whole.
    let mut fuertes: HashMap<&str, HashSet<&str>> = HashMap::new();

    let mut inbound: BTreeMap<String, f64> = BTreeMap::new();
    let mut outbound: BTreeMap<String, f64> = BTreeMap::new();
    for w in &graph.weights {
        let o_dentro = inside.contains(&w.origin) || files.contains(file_of(&idx, &w.origin));
        let d_inside = inside.contains(&w.target);
        if o_dentro == d_inside {
            continue;
        }
        let unambiguous = fuertes
            .entry(w.origin.as_str())
            .or_insert_with(|| {
                graph
                    .strong_edges
                    .get(&w.origin)
                    .into_iter()
                    .flatten()
                    .chain(
                        graph
                            .strong_module_refs
                            .get(&w.origin)
                            .into_iter()
                            .flatten(),
                    )
                    .map(String::as_str)
                    .collect()
            })
            .contains(w.target.as_str());
        if !unambiguous {
            continue;
        }
        let other = file_of(&idx, if d_inside { &w.origin } else { &w.target });
        if !cfg.is_product(other) {
            continue;
        }
        let bucket = if d_inside {
            &mut inbound
        } else {
            &mut outbound
        };
        *bucket.entry(cfg.module_of(other)).or_insert(0.0) += w.weight;
    }

    let order = |d: &BTreeMap<String, f64>| -> Vec<NeighborModule> {
        let mut rows: Vec<NeighborModule> = d
            .iter()
            .map(|(m, v)| NeighborModule {
                module: m.clone(),
                refs: py_round(*v, 1),
            })
            .collect();
        rows.sort_by(|a, b| {
            b.refs
                .partial_cmp(&a.refs)
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.module.cmp(&b.module))
        });
        rows
    };
    (order(&inbound), order(&outbound))
}

/// The target's pieces, grouped by directory.
pub fn internal_parts(files: &BTreeSet<String>, top: usize) -> Vec<InternalPart> {
    let mut grupos: BTreeMap<String, usize> = BTreeMap::new();
    for a in files {
        let parts: Vec<&str> = a.split('/').collect();
        let key = if parts.len() > 1 {
            format!("{}/", parts[..parts.len() - 1].join("/"))
        } else {
            parts[0].to_owned()
        };
        *grupos.entry(key).or_insert(0) += 1;
    }
    let mut rows: Vec<InternalPart> = grupos
        .into_iter()
        .map(|(dir, n)| InternalPart { dir, n })
        .collect();
    rows.sort_by(|a, b| b.n.cmp(&a.n).then_with(|| a.dir.cmp(&b.dir)));
    rows.truncate(top);
    rows
}

/// A Mermaid-safe label: no quotes, no brackets, truncated by code
/// points (Python `s[:n]`).
fn nickname(text: &str, longest: usize) -> String {
    // T-SEG-01: un rótulo de mermaid es una línea; un nombre con saltos o
    // invisibles se muestra escapado, no como otra línea del diagrama.
    let t: String = display(text)
        .chars()
        .map(|c| match c {
            '"' => '\'',
            '[' => '(',
            ']' => ')',
            other => other,
        })
        .collect();
    if t.chars().count() <= longest {
        t
    } else {
        let cut: String = t.chars().take(longest - 1).collect();
        format!("{cut}…")
    }
}

fn guards_note(guards: &[FlowGuard]) -> String {
    guards
        .iter()
        .take(3)
        .map(|x| format!("{} {:.0}%", x.name, 100.0 * x.fraccion))
        .collect::<Vec<String>>()
        .join(" · ")
}

/// The real paths, merged into a DAG: who TRIGGERS, through which
/// STEPS, and where it enters the subsystem.
pub fn mermaid_sequence(r: &FlowOutcome, target: &str, tope_caminos: usize) -> String {
    let (result, error) = match r {
        FlowOutcome::Error(e) => (None, Some(e.as_str())),
        FlowOutcome::Traced(t) => (Some(t.as_ref()), None),
    };
    let paths: &[Vec<String>] = result.map(|t| t.paths.as_slice()).unwrap_or(&[]);
    if result.is_none() || paths.is_empty() {
        let msg = error.unwrap_or("no paths to trace");
        return format!("flowchart LR\n  err[\"{}\"]", nickname(msg, 60));
    }
    let result = result.expect("traced with paths");
    let paths = &paths[..paths.len().min(tope_caminos)];

    let mut ids: BTreeMap<String, String> = BTreeMap::new();
    let mut edges: BTreeSet<(String, String)> = BTreeSet::new();
    let roots: BTreeSet<&String> = paths.iter().map(|p| p.first().expect("path")).collect();
    let puertas: BTreeSet<&String> = paths.iter().map(|p| p.last().expect("path")).collect();

    let mut l: Vec<String> = vec!["flowchart LR".to_owned()];
    for path in paths {
        for name in path {
            if ids.contains_key(name) {
                continue;
            }
            let n = format!("N{}", ids.len());
            ids.insert(name.clone(), n.clone());
            if roots.contains(name) {
                l.push(format!("  {n}([\"{}\"])", nickname(name, 28)));
            } else if puertas.contains(name) {
                l.push(format!("  {n}[\"<b>{}</b>\"]", nickname(name, 28)));
            } else {
                l.push(format!("  {n}[\"{}\"]", nickname(name, 28)));
            }
        }
        for (a, b) in path.iter().zip(path.iter().skip(1)) {
            edges.insert((ids[a].clone(), ids[b].clone()));
        }
    }
    for (a, b) in &edges {
        l.push(format!("  {a} --> {b}"));
    }
    l.push(format!("  subgraph DENTRO[\"{}\"]", nickname(target, 26)));
    let mut puertas_sorted: Vec<&String> = puertas.into_iter().collect();
    puertas_sorted.sort();
    for n in puertas_sorted {
        l.push(format!("    {}", ids[n]));
    }
    l.push("  end".to_owned());

    if !result.guards.is_empty() {
        let g = guards_note(&result.guards);
        l.push(format!(
            "  GUARD[\"crosses first:<br/>{}\"]",
            nickname(&g, 70)
        ));
        l.push("  DENTRO -.-> GUARD".to_owned());
        l.push("  style GUARD stroke-dasharray:4 4".to_owned());
    }

    for (i, x) in result.crossings.entra.iter().take(4).enumerate() {
        l.push(format!(
            "  IN{i}([\"{}<br/><i>{}</i>\"])",
            nickname(&x.project, 20),
            nickname(&x.literal, 30)
        ));
        l.push(format!("  IN{i} ==> DENTRO"));
    }
    for (i, x) in result.crossings.sale.iter().take(4).enumerate() {
        l.push(format!(
            "  OUT{i}([\"{}<br/><i>{}</i>\"])",
            nickname(&x.project, 20),
            nickname(&x.literal, 30)
        ));
        l.push(format!("  DENTRO ==> OUT{i}"));
    }
    l.join("\n")
}

/// The subsystem as a map: who uses it, what it contains, what it
/// depends on — at subsystem altitude, not symbol altitude.
pub fn mermaid(
    r: &FlowOutcome,
    target: &str,
    arriba: &[NeighborModule],
    abajo: &[NeighborModule],
    parts: &[InternalPart],
) -> String {
    let result = match r {
        FlowOutcome::Error(e) => {
            return format!("flowchart LR\n  err[\"{}\"]", nickname(e, 60));
        }
        FlowOutcome::Traced(t) => t.as_ref(),
    };

    let mut l: Vec<String> = vec!["flowchart TB".to_owned()];
    if !arriba.is_empty() {
        l.push("  subgraph USA[\"who uses it\"]".to_owned());
        for (i, m) in arriba.iter().take(5).enumerate() {
            l.push(format!(
                "    U{i}[\"{}<br/><i>{:.0} refs</i>\"]",
                nickname(&m.module, 24),
                m.refs
            ));
        }
        l.push("  end".to_owned());
    }

    l.push(format!("  subgraph OBJ[\"{}\"]", nickname(target, 28)));
    for (i, p) in parts.iter().enumerate() {
        l.push(format!(
            "    P{i}[\"{}<br/><i>{} arch</i>\"]",
            nickname(&p.dir, 30),
            p.n
        ));
    }
    l.push("  end".to_owned());

    if !abajo.is_empty() {
        l.push("  subgraph DEP[\"what it depends on\"]".to_owned());
        for (i, m) in abajo.iter().take(5).enumerate() {
            l.push(format!(
                "    D{i}[\"{}<br/><i>{:.0} refs</i>\"]",
                nickname(&m.module, 24),
                m.refs
            ));
        }
        l.push("  end".to_owned());
    }

    for i in 0..arriba.len().min(5) {
        l.push(format!("  U{i} --> OBJ"));
    }
    for i in 0..abajo.len().min(5) {
        l.push(format!("  OBJ --> D{i}"));
    }

    if !result.guards.is_empty() {
        let guardias = guards_note(&result.guards);
        l.push(format!(
            "  GUARD[\"crosses first:<br/>{}\"]",
            nickname(&guardias, 70)
        ));
        l.push("  OBJ -.-> GUARD".to_owned());
        l.push("  style GUARD stroke-dasharray:4 4".to_owned());
    }

    l.push("  style OBJ stroke-width:3px".to_owned());
    l.join("\n")
}

/// One transition weight for the diagrams below: recorded refs
/// rounded, at least one (a drawn line never weighs nothing).
fn peso_refs(refs: f64) -> usize {
    refs.round().max(1.0) as usize
}

/// The route as a [`Diagram`](crate::diagram::Diagram) (T-DIA-04):
/// one node per distinct name on the shown paths, one aggregated
/// edge per transition, weighted by the shown routes through it.
/// Roots start a route, gates end one inside the target; a name
/// that does both says both. Names pass through `display` first,
/// as in the mermaid labels, so a hostile name cannot come out raw.
pub fn route_diagram(result: &FlowResult) -> crate::diagram::Diagram {
    use crate::diagram::{Diagram, DiagramEdge, DiagramNode, EdgeKind};
    let paths: Vec<&Vec<String>> = result
        .paths
        .iter()
        .filter(|p| !p.is_empty())
        .collect();
    let shown = paths.len();
    let mut order: Vec<String> = Vec::new();
    let mut roots: BTreeSet<String> = BTreeSet::new();
    let mut gates: BTreeSet<String> = BTreeSet::new();
    let mut en_caminos: BTreeMap<String, usize> = BTreeMap::new();
    let mut transitions: BTreeMap<(String, String), usize> = BTreeMap::new();
    for path in &paths {
        let mut in_path: BTreeSet<String> = BTreeSet::new();
        for name in path.iter() {
            let id = display(name);
            if !order.contains(&id) {
                order.push(id.clone());
            }
            in_path.insert(id);
        }
        if let (Some(first), Some(last)) = (path.first(), path.last()) {
            roots.insert(display(first));
            gates.insert(display(last));
        }
        for id in in_path {
            *en_caminos.entry(id).or_insert(0) += 1;
        }
        for (a, b) in path.iter().zip(path.iter().skip(1)) {
            *transitions.entry((display(a), display(b))).or_insert(0) += 1;
        }
    }
    let nodes: Vec<DiagramNode> = order
        .into_iter()
        .map(|id| {
            let c = en_caminos.get(&id).copied().unwrap_or(0);
            let role = match (roots.contains(&id), gates.contains(&id)) {
                (true, true) => "root and gate",
                (true, false) => "root",
                (false, true) => "gate",
                (false, false) => "step",
            };
            DiagramNode {
                name: id.clone(),
                sublabel: Some(format!("{role} · {c} of {shown} routes")),
                id,
                mass_pct: 0.0,
                symbols: 0,
                files: Vec::new(),
            }
        })
        .collect();
    let edges: Vec<DiagramEdge> = transitions
        .into_iter()
        .map(|((from, to), weight)| DiagramEdge {
            from,
            to,
            kind: EdgeKind::Uses,
            weight,
            evidence: Vec::new(),
        })
        .collect();
    Diagram {
        nodes,
        edges,
        omitted: Vec::new(),
    }
}

/// The neighbourhood as a [`Diagram`](crate::diagram::Diagram)
/// (T-DIA-04): who uses the target (`usan`, arrows in), what it
/// depends on (`depende`, arrows out), at most `cap` modules a
/// side. Modules past the cap are not drawn and are counted as
/// omitted by threshold, so the drawing's own legend says what
/// the diagram leaves out.
pub fn map_diagram(
    target: &str,
    usan: &[NeighborModule],
    depende: &[NeighborModule],
    cap: usize,
) -> crate::diagram::Diagram {
    use crate::diagram::{Diagram, DiagramEdge, DiagramNode, EdgeKind, OmitReason, OmittedEdge};
    fn push_node(
        nodes: &mut Vec<DiagramNode>,
        seen: &mut BTreeSet<String>,
        id: String,
        sublabel: String,
    ) {
        if seen.insert(id.clone()) {
            nodes.push(DiagramNode {
                name: id.clone(),
                sublabel: Some(sublabel),
                id,
                mass_pct: 0.0,
                symbols: 0,
                files: Vec::new(),
            });
        }
    }
    let target_id = display(target);
    let mut nodes: Vec<DiagramNode> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    push_node(
        &mut nodes,
        &mut seen,
        target_id.clone(),
        "target subsystem".to_owned(),
    );
    let mut edges: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut omitted: Vec<OmittedEdge> = Vec::new();
    for (i, m) in usan.iter().enumerate() {
        let id = display(&m.module);
        if id == target_id {
            continue;
        }
        if i < cap {
            push_node(
                &mut nodes,
                &mut seen,
                id.clone(),
                format!("{:.0} refs · uses it", m.refs),
            );
            *edges.entry((id, target_id.clone())).or_insert(0) += peso_refs(m.refs);
        } else {
            omitted.push(OmittedEdge {
                from: id,
                to: target_id.clone(),
                kind: EdgeKind::Uses,
                reason: OmitReason::Threshold,
                weight: peso_refs(m.refs),
            });
        }
    }
    for (i, m) in depende.iter().enumerate() {
        let id = display(&m.module);
        if id == target_id {
            continue;
        }
        if i < cap {
            push_node(
                &mut nodes,
                &mut seen,
                id.clone(),
                format!("{:.0} refs · target depends on it", m.refs),
            );
            // A module on both sides is one box: it states both counts.
            if let Some(user) = usan.iter().take(cap).find(|u| display(&u.module) == id) {
                if let Some(node) = nodes.iter_mut().find(|n| n.id == id) {
                    node.sublabel = Some(format!(
                        "uses it {:.0} · target uses it {:.0}",
                        user.refs, m.refs
                    ));
                }
            }
            *edges.entry((target_id.clone(), id)).or_insert(0) += peso_refs(m.refs);
        } else {
            omitted.push(OmittedEdge {
                from: target_id.clone(),
                to: id,
                kind: EdgeKind::Uses,
                reason: OmitReason::Threshold,
                weight: peso_refs(m.refs),
            });
        }
    }
    let edges: Vec<DiagramEdge> = edges
        .into_iter()
        .map(|((from, to), weight)| DiagramEdge {
            from,
            to,
            kind: EdgeKind::Uses,
            weight,
            evidence: Vec::new(),
        })
        .collect();
    nodes.sort_by(|a, b| a.id.cmp(&b.id));
    Diagram {
        nodes,
        edges,
        omitted,
    }
}
