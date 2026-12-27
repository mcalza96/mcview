//! Sequence and reach — what happens, and in what order; and everything
//! reachable from an entry, grouped by line of work.
//!
//! Rust mirror of `views/sequence.py` (426 lines). `trace` narrates the
//! WRITTEN call order (`call_order` from the export), descending by mass at
//! each level and DECLARING every cut (`pruned`, plus `off_path` when a
//! destination is given); `collapse` then compresses repetition without
//! hiding the counter. `reach_all` is the exhaustive counterpart: two
//! closures (complete graph, unambiguous names) and a Markov weighting.
//!
//! Scope notes vs the Python module, forced by the export shape:
//! - Resolution is the shared `orient` resolver (`crate::orient::resolve`,
//!   the single copy of the rules since T-RUST-19DL: `ruta::símbolo`,
//!   `ruta:línea`, `file:symbol`, module, path, symbol name, and
//!   the surfaces the config declares). The export carries no seam
//!   catalog, so a target only Python's seam step would resolve returns
//!   the same `did not resolve: …` error here.
//! - `--to` (`dst`) is ported over this resolver (route `inside` =
//!   forward ∩ backward over the strong graph, plus the no-path error).
//!   Python only takes that branch with a workspace weave (`hasattr
//!   weave, "resolve"`); the Rust consumer has the simple resolver by
//!   construction, so it follows the weave semantics.
//! - The Markov chain (`transitions`/`expected_visits`) is mirrored
//!   privately from `graph/markov.py`: that crate port does not exist in
//!   main yet, and the exported graph has no `applied_seams`, so the seam
//!   exclusion set is empty exactly as on a stub project.

use crate::config::ProjectConfig;
use crate::display::display;
use crate::graph::{Graph, SymbolIndex};
use crate::heatmap::py_sum;
use crate::route::{invert, reachable};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// `TOPE_POR_NIVEL`: most calls expanded per level, chosen by mass.
pub const TOPE_POR_NIVEL: usize = 8;
/// `HONDO`: default recursion depth of the narrative.
pub const HONDO: i64 = 4;
/// `PISO_VISITAS`: expected-visits floor for the per-symbol reach list.
pub const PISO_VISITAS: f64 = 0.01;

const MARKOV_TOLERANCE: f64 = 1e-9;
const MARKOV_MAX_PASSES: usize = 200;
const MARKOV_DAMPING: f64 = 0.85;

fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// Python `s[:n]` (code points).
fn trunc_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Python `f"{s:<width}"` (pads by code points).
fn pad_right(s: &str, width: usize) -> String {
    let len = char_len(s);
    if len < width {
        format!("{}{}", s, " ".repeat(width - len))
    } else {
        s.to_owned()
    }
}

/// One narrative step — the export mirror of the dicts `_step` builds.
/// Optional keys appear exactly where Python sets them (`line` on every
/// non-root step, `repeats` only on a cut leaf, `off_path` only with a
/// destination, `ejecutado` only with runtime observation, `times` /
/// `already_told` / `hidden` only after `collapse`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepNode {
    pub id: String,
    pub name: String,
    pub loc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub steps: Vec<StepNode>,
    pub pruned: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_path: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ejecutado: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeats: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub already_told: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<usize>,
    /// T-RUST-19FY: the function itself contains a loop (or an iterator
    /// traversal). Filled only by `--sequence` at answer time (cli);
    /// absent (false) everywhere else and in every other command.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_loop: bool,
    /// T-RUST-19FY: this step's direct call sits inside a loop of its
    /// caller. Same answer-time filling as `has_loop`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inside_loop: bool,
}

/// The SHAPE of a subtree (`signature`): name, destination (`id`) and
/// children's, recursively (T-RUST-19EH): two homonymous calls to
/// different files have different signatures, so `collapse` neither
/// joins them into «×N» nor omits one as «already told».
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Signature(pub String, pub String, pub Vec<Signature>);

pub fn signature(n: &StepNode) -> Signature {
    Signature(
        n.name.clone(),
        n.id.clone(),
        n.steps.iter().map(signature).collect(),
    )
}

/// `_count_leaves`: 1 + sum over children.
pub fn count_leaves(n: &StepNode) -> usize {
    1 + n.steps.iter().map(count_leaves).sum::<usize>()
}

/// `_collect_ids`: the ids the narrative actually reached.
pub fn collect_ids(n: &StepNode, out: &mut BTreeSet<String>) {
    out.insert(n.id.clone());
    for p in &n.steps {
        collect_ids(p, out);
    }
}

/// `_count`: (observed, total) over the tree, `ejecutado` marking.
pub fn count(n: &StepNode) -> (usize, usize) {
    let mut seen = if n.ejecutado == Some(true) { 1 } else { 0 };
    let mut total = 1usize;
    for p in &n.steps {
        let (v, t) = count(p);
        seen += v;
        total += t;
    }
    (seen, total)
}

/// `_lane`: the line of work of a symbol.
pub fn lane(idx: &SymbolIndex, cfg: &ProjectConfig, sid: &str) -> String {
    let s = idx
        .get(sid)
        .unwrap_or_else(|| panic!("sequence: unknown symbol id {sid:?} (Python raises KeyError)"));
    cfg.module_of(&s.file)
}

/// Compresses what repeats, with the counter in view (`collapse`):
/// consecutive siblings with the same shape AND the same destination
/// (`signature`, which carries each node's `id`) become one with «×N»,
/// and a shape already narrated above is referenced
/// (`already_told`/`hidden`), not repeated. The narration registry is
/// shared across the whole tree.
pub fn collapse(root: StepNode) -> StepNode {
    let mut already_told: BTreeMap<Signature, String> = BTreeMap::new();
    collapse_inner(root, &mut already_told)
}

fn collapse_inner(n: StepNode, already_told: &mut BTreeMap<Signature, String>) -> StepNode {
    let mut n = n;
    let children = std::mem::take(&mut n.steps);
    let mut output: Vec<StepNode> = Vec::new();
    for p in children {
        let f = signature(&p);
        if !p.steps.is_empty() {
            if let Some(loc) = already_told.get(&f) {
                let loc = loc.clone();
                let hidden = count_leaves(&p);
                output.push(StepNode {
                    steps: Vec::new(),
                    already_told: Some(loc),
                    hidden: Some(hidden),
                    ..p
                });
                continue;
            }
            already_told.insert(f, p.loc.clone());
        }
        output.push(collapse_inner(p, already_told));
    }
    let mut compressed: Vec<StepNode> = Vec::new();
    for p in output {
        let same_shape = compressed
            .last()
            .map(|last| signature(last) == signature(&p))
            .unwrap_or(false);
        if same_shape {
            let last = compressed.last_mut().expect("last exists");
            last.times = Some(last.times.unwrap_or(1) + 1);
        } else {
            compressed.push(p);
        }
    }
    n.steps = compressed;
    n
}

// ------------------------------------------------------------- resolution

/// Lo que el resolutor compartido devolvió para un entry, con lo que la
/// salida necesita nombrar (T-RUST-19DL).
struct Resolved {
    ids: BTreeSet<String>,
    /// Formas calificadas de las definiciones conservadas, cuando hay varias.
    candidates: Vec<String>,
    /// Formas calificadas de las definiciones externas dejadas fuera.
    excluded: Vec<String>,
}

/// Resuelve por el resolutor compartido de `--orient` (`crate::orient`):
/// una sola copia de las reglas, con `ruta::símbolo` y `ruta:línea`. Un
/// nombre que matchea símbolos se fija a esos símbolos exactos
/// (T-RUST-19BX: no al más pesado de su archivo); un área se ensancha a
/// todos los símbolos de sus archivos.
fn resolve_target(graph: &Graph, cfg: &ProjectConfig, target: &str) -> Result<Resolved, String> {
    let d = match crate::orient::resolve(graph, cfg, target) {
        crate::orient::ResolveOutcome::Target(d) => d,
        crate::orient::ResolveOutcome::Error(e) => return Err(e.error),
    };
    let candidates: Vec<String> = crate::orient::qualified_choices(graph, &d.choices);
    let excluded: Vec<String> = crate::orient::qualified_choices(graph, &d.excluded);
    let ids: BTreeSet<String> = if let Some(ids) = d.symbol_ids.filter(|v| !v.is_empty()) {
        ids.into_iter().collect()
    } else if !d.choices.is_empty() {
        crate::orient::ids_of_choices(graph, &d.choices)
    } else {
        let wanted: BTreeSet<&str> = d.files.iter().map(String::as_str).collect();
        graph
            .symbols
            .iter()
            .filter(|s| wanted.contains(s.file.as_str()))
            .map(|s| s.id.clone())
            .collect()
    };
    if ids.is_empty() {
        // Python reads `d.get('class', '?')` over orient dicts that carry
        // "kind", never "class" — the '?' is the literal output. Mirrored.
        return Err(format!(
            "«{}» resolved to ? with no symbols",
            display(target)
        ));
    }
    Ok(Resolved {
        ids,
        candidates,
        excluded,
    })
}

/// `locks._resolve` over the exported graph: declared target → symbol ids.
pub fn resolve(
    graph: &Graph,
    cfg: &ProjectConfig,
    target: &str,
) -> Result<BTreeSet<String>, String> {
    resolve_target(graph, cfg, target).map(|r| r.ids)
}

// ------------------------------------------------------------------- trace

struct StepCtx<'a> {
    rank: &'a BTreeMap<String, f64>,
    top: usize,
    inside: Option<&'a BTreeSet<String>>,
    obs: Option<&'a BTreeSet<String>>,
}

fn step(
    graph: &Graph,
    idx: &SymbolIndex,
    ctx: &StepCtx,
    sid: &str,
    depth: i64,
    seen: &BTreeSet<String>,
) -> StepNode {
    let StepCtx {
        rank,
        top,
        inside,
        obs,
    } = *ctx;
    let s = idx
        .get(sid)
        .unwrap_or_else(|| panic!("sequence: unknown symbol id {sid:?} (Python raises KeyError)"));
    let mut node = StepNode {
        id: sid.to_owned(),
        name: s.name.clone(),
        loc: s.loc(),
        line: None,
        steps: Vec::new(),
        pruned: 0,
        off_path: None,
        ejecutado: obs.map(|o| o.contains(sid)),
        repeats: None,
        times: None,
        already_told: None,
        hidden: None,
        has_loop: false,
        inside_loop: false,
    };
    if depth <= 0 || seen.contains(sid) {
        // A cycle is cut and marked, not recursed forever nor omitted.
        node.repeats = Some(seen.contains(sid));
        return node;
    }
    let mut seen2 = seen.clone();
    seen2.insert(sid.to_owned());

    // Written order first: by line, stable for same-line ties.
    let mut calls: Vec<(u32, String)> = graph.call_order.get(sid).cloned().unwrap_or_default();
    calls.sort_by_key(|(line, _)| *line);
    let mut vistos_destino: BTreeSet<String> = BTreeSet::new();
    let mut ordered: Vec<(u32, String)> = Vec::new();
    for (line, target) in calls {
        if target == sid || !vistos_destino.insert(target.clone()) {
            continue; // the same function called thrice is ONE narrative step
        }
        // Belonging to the same type or `impl` is not calling. With a target
        // the path may go that way; from a type, its methods are its content.
        if inside.is_none()
            && idx.get(sid).is_some_and(|s| s.kind != "type")
            && crate::orient::only_a_link(graph, idx, sid, &target)
        {
            continue;
        }
        // A type never runs: it is not a step (`types_left_out` counts them).
        if inside.is_none() && idx.get(&target).is_some_and(|t| t.kind == "type") {
            continue;
        }
        ordered.push((line, target));
    }

    let chosen: Vec<(u32, String)>;
    if let Some(inside) = inside {
        // With a target, relevance is being on some path to it.
        chosen = ordered
            .iter()
            .filter(|(_, d)| inside.contains(d))
            .cloned()
            .collect();
        node.pruned = 0;
        node.off_path = Some(ordered.len() - chosen.len());
    } else {
        let mut by_mass = ordered.clone();
        by_mass.sort_by(|a, b| {
            rank.get(b.1.as_str())
                .copied()
                .unwrap_or(0.0)
                .partial_cmp(&rank.get(a.1.as_str()).copied().unwrap_or(0.0))
                .unwrap_or(Ordering::Equal)
        });
        // What the entry itself calls is the question: at the default cap that
        // level is whole. A caller asking for fewer gets fewer everywhere.
        if !(seen.is_empty() && top == TOPE_POR_NIVEL) {
            by_mass.truncate(top);
        }
        node.pruned = ordered.len() - by_mass.len();
        chosen = by_mass;
    }
    // Chosen by mass, narrated by line.
    let mut narrated = chosen;
    narrated.sort_by_key(|(line, _)| *line);
    for (line, target) in narrated {
        let mut child = step(graph, idx, ctx, &target, depth - 1, &seen2);
        child.line = Some(line);
        node.steps.push(child);
    }
    node
}

fn reaches_exists(
    edges: &BTreeMap<String, Vec<String>>,
    src: &BTreeSet<String>,
    dst: &BTreeSet<String>,
) -> bool {
    if src.is_empty() || dst.is_empty() {
        return false;
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut stack: Vec<String> = Vec::new();
    for s in src {
        if seen.insert(s.clone()) {
            stack.push(s.clone());
        }
    }
    while let Some(cur) = stack.pop() {
        if dst.contains(&cur) {
            return true;
        }
        if let Some(nexts) = edges.get(&cur) {
            for nxt in nexts {
                if seen.insert(nxt.clone()) {
                    stack.push(nxt.clone());
                }
            }
        }
    }
    false
}

/// The `inside` set of `route.trace` (sequence consumes only that and the
/// no-path error), over this crate's resolver.
fn route_inside(
    graph: &Graph,
    cfg: &ProjectConfig,
    src: &str,
    dst: &str,
) -> Result<BTreeSet<String>, String> {
    let origin = resolve(graph, cfg, src)?;
    let sink = resolve(graph, cfg, dst)?;
    if !reaches_exists(&graph.strong_edges, &origin, &sink) {
        // T-RUST-19CB: say how far the origin gets instead of leaving an
        // empty walk. The count is the same reachable set `--sequence --all`
        // reports (the origin included).
        let reached = reachable(&graph.strong_edges, &origin).len();
        return Err(format!(
            "no path from «{src}» to «{dst}»: «{src}» reaches {reached} symbols. \
             If there has to be one, the junction is probably a seam that is \
             not declared in the `.toml` of the project that uses it."
        ));
    }
    let forward = reachable(&graph.strong_edges, &origin);
    let backward = reachable(&invert(&graph.strong_edges), &sink);
    Ok(forward.intersection(&backward).cloned().collect())
}

/// A successful `trace` (Python's dict without the `error` key).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TraceResult {
    pub entry: String,
    pub steps_before_collapse: usize,
    pub steps: usize,
    pub dst: Option<String>,
    pub starts_at: String,
    pub of_candidates: usize,
    pub tree: StepNode,
    pub en_algun_camino: Option<usize>,
    /// `_count(tree)` = (observed, total) when observation was given
    /// (Python stores the whole tuple under `runtime.observados_en_el_relato`).
    pub runtime_observados: Option<(usize, usize)>,
    /// T-RUST-19DL: con varias definiciones del mismo nombre, cada una con
    /// la forma calificada que la elige (`ruta::símbolo`). Vacío con una.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
    /// T-RUST-19DL: definiciones externas (`external = [...]`) que quedaron
    /// fuera porque el nombre también existe en producto.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TraceOutcome {
    Error(String),
    Traced(Box<TraceResult>),
}

/// Knobs of `trace_with` (Python's `depth`/`top`/`dst`/`obs` parameters).
/// `obs` is the observed set (Python's `dict[str, int]`; only membership
/// is ever read).
#[derive(Clone, Copy, Debug)]
pub struct TraceOptions<'a> {
    pub depth: i64,
    pub top: usize,
    pub dst: Option<&'a str>,
    pub obs: Option<&'a BTreeSet<String>>,
}

impl Default for TraceOptions<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl TraceOptions<'_> {
    /// Python's defaults: `HONDO` depth, `TOPE_POR_NIVEL` per level.
    pub fn new() -> Self {
        TraceOptions {
            depth: HONDO,
            top: TOPE_POR_NIVEL,
            dst: None,
            obs: None,
        }
    }
}

/// `trace` with explicit knobs.
pub fn trace_with(
    graph: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    entry: &str,
    options: &TraceOptions,
) -> TraceOutcome {
    let dst = options.dst;
    let resolved = match resolve_target(graph, cfg, entry) {
        Ok(r) => r,
        Err(e) => return TraceOutcome::Error(e),
    };
    let inside = match dst {
        None => None,
        Some(d) => match route_inside(graph, cfg, entry, d) {
            Ok(s) => Some(s),
            Err(e) => return TraceOutcome::Error(e),
        },
    };
    let mut outcome = trace_core(graph, rank, entry, &resolved.ids, inside, options);
    if let TraceOutcome::Traced(r) = &mut outcome {
        r.candidates = resolved.candidates;
        r.excluded = resolved.excluded;
    }
    outcome
}

/// `trace_with` with the entry (and the route's inside set) already
/// resolved by the caller (T-RUST-07C: over the weave, resolution is
/// `weave.resolve`'s project dispatch, which this crate's resolver
/// cannot reproduce from the prefixed ids alone). `options.dst`
/// carries the destination label for the result, as in Python.
pub fn trace_with_resolved(
    graph: &Graph,
    rank: &BTreeMap<String, f64>,
    entry: &str,
    ids: &BTreeSet<String>,
    inside: Option<BTreeSet<String>>,
    options: &TraceOptions,
) -> TraceOutcome {
    trace_core(graph, rank, entry, ids, inside, options)
}

fn trace_core(
    graph: &Graph,
    rank: &BTreeMap<String, f64>,
    entry: &str,
    ids: &BTreeSet<String>,
    inside: Option<BTreeSet<String>>,
    options: &TraceOptions,
) -> TraceOutcome {
    let (depth, top, dst, obs) = (options.depth, options.top, options.dst, options.obs);
    // The entry is ONE symbol: the heaviest candidate. Python takes max
    // over a set (hash-ordered on ties); here the smallest id wins a tie.
    let mut sid: Option<String> = None;
    let mut best = 0.0f64;
    for id in ids.iter() {
        let r = rank.get(id).copied().unwrap_or(0.0);
        if sid.is_none() || r > best {
            sid = Some(id.clone());
            best = r;
        }
    }
    let sid = sid.expect("resolve returned no ids");
    let idx = graph.index();
    let starts_at = idx.get(&sid).expect("resolved id in symbols").loc();
    let ctx = StepCtx {
        rank,
        top,
        inside: inside.as_ref(),
        obs,
    };
    let tree0 = step(graph, &idx, &ctx, &sid, depth, &BTreeSet::new());
    let before = count_leaves(&tree0);
    let tree = collapse(tree0);
    let en_algun_camino = inside.as_ref().map(|s| s.len());
    let runtime_observados = obs.map(|_| count(&tree));
    TraceOutcome::Traced(Box::new(TraceResult {
        entry: entry.to_owned(),
        steps_before_collapse: before,
        steps: count_leaves(&tree),
        dst: dst.map(str::to_owned),
        starts_at,
        of_candidates: ids.len(),
        tree,
        en_algun_camino,
        runtime_observados,
        candidates: Vec::new(),
        excluded: Vec::new(),
    }))
}

/// Distinct types named by the expanded steps of a walk without
/// destination: they are not steps, and the answer says how many there were.
pub fn types_left_out(graph: &Graph, r: &TraceResult) -> usize {
    fn descend(graph: &Graph, idx: &SymbolIndex, n: &StepNode, out: &mut BTreeSet<String>) {
        if n.steps.is_empty() && n.repeats.is_some() {
            return; // cut by depth or by a cycle: not expanded
        }
        for (_, t) in graph.call_order.get(&n.id).into_iter().flatten() {
            if t != &n.id && idx.get(t).is_some_and(|s| s.kind == "type") {
                out.insert(t.clone());
            }
        }
        for s in &n.steps {
            descend(graph, idx, s, out);
        }
    }
    if r.dst.is_some() {
        return 0;
    }
    let mut out = BTreeSet::new();
    descend(graph, &graph.index(), &r.tree, &mut out);
    out.len()
}

// ------------------------------------------------------------------- reach

fn transitions(graph: &Graph, inside: &BTreeSet<String>) -> BTreeMap<String, Vec<(String, f64)>> {
    // raw[i] as insertion-ordered targets: Python's dict order is the
    // golden weights order, and the stable sort below ties on it.
    let mut raw: Vec<(String, Vec<(String, f64)>)> = Vec::new();
    // Indexes over `raw` and each row: same first-seen order, no linear scans.
    let mut origin_slot: HashMap<&str, usize> = HashMap::new();
    let mut target_slot: Vec<HashMap<&str, usize>> = Vec::new();
    for w in &graph.weights {
        if !inside.contains(&w.origin) || !inside.contains(&w.target) {
            continue;
        }
        if w.origin == w.target {
            continue;
        }
        let i = match origin_slot.get(w.origin.as_str()) {
            Some(&i) => i,
            None => {
                origin_slot.insert(w.origin.as_str(), raw.len());
                raw.push((w.origin.clone(), Vec::new()));
                target_slot.push(HashMap::new());
                raw.len() - 1
            }
        };
        let ds = &mut raw[i].1;
        match target_slot[i].get(w.target.as_str()) {
            Some(&t) => ds[t].1 += w.weight,
            None => {
                target_slot[i].insert(w.target.as_str(), ds.len());
                ds.push((w.target.clone(), w.weight));
            }
        }
    }
    let mut out: BTreeMap<String, Vec<(String, f64)>> = BTreeMap::new();
    for (i, ds) in raw {
        let total = py_sum(ds.iter().map(|(_, w)| *w));
        if total <= 0.0 {
            continue;
        }
        let mut row: Vec<(String, f64)> = ds.into_iter().map(|(j, w)| (j, w / total)).collect();
        row.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal));
        out.insert(i, row);
    }
    out
}

/// An insertion-ordered sum with an index on the key (issue: `--sequence
/// --all` spent >97% of its time in a linear `find` here). Keys get their
/// slot in first-seen order and every delta lands in the same order as
/// before, so the float sums are bit-identical.
struct OrderedSum<'a> {
    rows: Vec<(&'a str, f64)>,
    slot: HashMap<&'a str, usize>,
}

impl<'a> OrderedSum<'a> {
    fn new() -> Self {
        OrderedSum {
            rows: Vec::new(),
            slot: HashMap::new(),
        }
    }

    fn add(&mut self, key: &'a str, delta: f64) {
        match self.slot.get(key) {
            Some(&i) => self.rows[i].1 += delta,
            None => {
                self.slot.insert(key, self.rows.len());
                self.rows.push((key, delta));
            }
        }
    }
}

/// `markov.expected_visits`, preserving insertion order (entry sorted,
/// then pass order) because float sums follow it.
fn expected_visits(
    p: &BTreeMap<String, Vec<(String, f64)>>,
    entry: &BTreeSet<String>,
) -> Vec<(String, f64)> {
    let mut visits = OrderedSum::new();
    for e in entry {
        visits.add(e.as_str(), 1.0);
    }
    let mut front: Vec<(&str, f64)> = visits.rows.clone();
    for _ in 0..MARKOV_MAX_PASSES {
        let mut nxt = OrderedSum::new();
        for &(i, mass) in &front {
            if let Some(row) = p.get(i) {
                for (j, prob) in row {
                    nxt.add(j.as_str(), mass * prob * MARKOV_DAMPING);
                }
            }
        }
        let movement = py_sum(nxt.rows.iter().map(|(_, v)| *v));
        if movement < MARKOV_TOLERANCE {
            break;
        }
        for &(j, v) in &nxt.rows {
            visits.add(j, v);
        }
        front = nxt.rows;
    }
    visits
        .rows
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect()
}

/// One `lines` row of `reach_all`, aggregated by line of work.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReachLine {
    pub line: String,
    pub symbols: usize,
    pub unambiguous: usize,
    pub share: f64,
    pub executed: usize,
}

/// One `symbols` row of `reach_all` (above the visits floor).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReachSymbol {
    pub id: String,
    pub name: String,
    pub loc: String,
    pub line: String,
    pub visits: f64,
    pub unambiguous: bool,
    /// Reached only because a type holds it (`ReachResult::through_types`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub through_type: bool,
}

/// File -> `line:name` of each symbol reached in it, with a final `~` when
/// only a type leads to it (`ReachResult::through_types`). Without the mark
/// and joined to the file with `:`, an entry is the symbol's id again.
pub type SymbolsByFile = BTreeMap<String, Vec<String>>;

/// The whole reach by file, each file in one part only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReachByFile {
    /// Some of its code is reached by calls.
    pub code: SymbolsByFile,
    /// Only a type leads to it, or only its types are reached, and it does
    /// have code: a method call that did not resolve leaves just the type.
    pub to_check: SymbolsByFile,
    /// The graph has no function or class in it, only types (and, in Rust,
    /// constants). What the extractor does not see as code lands here too.
    pub only_types: SymbolsByFile,
}

impl ReachByFile {
    /// `reach` must come from this same `graph`.
    pub fn new(graph: &Graph, reach: &ReachResult) -> Self {
        let idx = graph.index();
        let through_types: BTreeSet<&str> =
            reach.through_types_ids.iter().map(String::as_str).collect();
        let mut all = SymbolsByFile::new();
        let mut by_calls: BTreeSet<&str> = BTreeSet::new();
        for s in reach.reachable_ids.iter().filter_map(|sid| idx.get(sid)) {
            let past = through_types.contains(s.id.as_str());
            if !past && s.kind != "type" {
                by_calls.insert(&s.file);
            }
            let mark = if past { "~" } else { "" };
            all.entry(s.file.clone())
                .or_default()
                .push(format!("{}:{}{mark}", s.line, s.name));
        }
        let with_code: BTreeSet<&str> = graph
            .symbols
            .iter()
            .filter(|s| s.kind != "type")
            .map(|s| s.file.as_str())
            .collect();
        let mut out = Self::default();
        for (file, symbols) in all {
            let part = if by_calls.contains(file.as_str()) {
                &mut out.code
            } else if with_code.contains(file.as_str()) {
                &mut out.to_check
            } else {
                &mut out.only_types
            };
            part.insert(file, symbols);
        }
        out
    }
}

/// A successful `reach_all` (Python's dict without the `error` key).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReachResult {
    pub entry: String,
    pub entries: usize,
    pub reachable: usize,
    pub unambiguous: usize,
    pub edges: usize,
    pub of_project: usize,
    pub weighted: bool,
    pub lines: Vec<ReachLine>,
    pub symbols: Vec<ReachSymbol>,
    pub floor: f64,
    pub not_listed: usize,
    pub executed: Option<usize>,
    pub narrated: Option<usize>,
    /// Firm-only reach (the default since T-RUST-19BX): how many more
    /// symbols the weak edges (a name several symbols share) would add.
    /// `None` when the weak edges were followed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weak_only: Option<usize>,
    /// Of `reachable`, how many are reached only by going on past a type
    /// (what it names or implements) or because a type or trait holds them
    /// (the other methods of one `impl`), with no path of uses that avoids
    /// both; types themselves are not counted. In Rust a constant has the
    /// kind of a type and counts as one here. Naming a type does not run what
    /// hangs from it, so this part is far less certain than the rest. Firm
    /// reach only, and `None` when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub through_types: Option<usize>,
    /// Those ids, sorted. Never serialized: the text of `--full` marks each
    /// one, and repeating them in the JSON would add up to a fifth to it.
    #[serde(skip)]
    pub through_types_ids: Vec<String>,
    /// T-RUST-19CH: every reached id, sorted, under the same edge rule as
    /// `reachable`. Never serialized here: the CLI and MCP add it to the
    /// JSON only when `--full` / `full: true` asks for it.
    #[serde(skip)]
    pub reachable_ids: Vec<String>,
    /// T-RUST-19DL: con varias definiciones del mismo nombre, cada una con
    /// la forma calificada que la elige (`ruta::símbolo`). Vacío con una.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
    /// T-RUST-19DL: definiciones externas (`external = [...]`) que quedaron
    /// fuera porque el nombre también existe en producto.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ReachOutcome {
    Error(String),
    Reached(ReachResult),
}

/// Everything reachable from `entry`, weighted by the expected-visits
/// chain. All resolved symbols are entries. Python also receives `rank`;
/// `reach_all` never reads it (the weighting is the chain's), so it is
/// not a parameter here.
pub fn reach_all(
    graph: &Graph,
    cfg: &ProjectConfig,
    entry: &str,
    obs: Option<&BTreeSet<String>>,
    narrated: Option<&BTreeSet<String>>,
    firm_only: bool,
) -> ReachOutcome {
    let resolved = match resolve_target(graph, cfg, entry) {
        Ok(r) => r,
        Err(e) => return ReachOutcome::Error(e),
    };
    let mut outcome = reach_all_core(graph, cfg, entry, &resolved.ids, obs, narrated, firm_only);
    if let ReachOutcome::Reached(r) = &mut outcome {
        r.candidates = resolved.candidates;
        r.excluded = resolved.excluded;
    }
    outcome
}

/// `reach_all` with the entry already resolved by the caller
/// (T-RUST-07C: the weave's prefixed entries; `cfg` is the composed
/// weave config, for the lane names).
pub fn reach_all_resolved(
    graph: &Graph,
    cfg: &ProjectConfig,
    entry: &str,
    ids: &BTreeSet<String>,
    obs: Option<&BTreeSet<String>>,
    narrated: Option<&BTreeSet<String>>,
    firm_only: bool,
) -> ReachOutcome {
    reach_all_core(graph, cfg, entry, ids, obs, narrated, firm_only)
}

fn reach_all_core(
    graph: &Graph,
    cfg: &ProjectConfig,
    entry: &str,
    ids: &BTreeSet<String>,
    obs: Option<&BTreeSet<String>>,
    narrated: Option<&BTreeSet<String>>,
    firm_only: bool,
) -> ReachOutcome {
    let ids = ids.clone();
    let sym_idx = graph.index();

    let closure = |edges: &BTreeMap<String, Vec<String>>, past_types: bool| -> BTreeSet<String> {
        let mut seen: BTreeSet<String> = ids.clone();
        let mut frontier: BTreeSet<String> = ids.clone();
        while !frontier.is_empty() {
            let mut next: BTreeSet<String> = BTreeSet::new();
            for sid in &frontier {
                let is_type = sym_idx.get(sid).is_some_and(|s| s.kind == "type");
                let asked = ids.contains(sid);
                if !past_types && is_type && !asked {
                    continue;
                }
                // What the type asked about holds is its content.
                let links = past_types || is_type;
                if let Some(ds) = edges.get(sid) {
                    for d in ds {
                        if !seen.contains(d)
                            && sym_idx.get(d).is_some()
                            && (links || !crate::orient::only_a_link(graph, &sym_idx, sid, d))
                        {
                            seen.insert(d.clone());
                            next.insert(d.clone());
                        }
                    }
                }
            }
            frontier = next;
        }
        seen
    };
    let unambiguous = closure(&graph.strong_edges, true);
    // Firm-only: the reach stands on unambiguous names; the weak edges are
    // only counted, since a name like `new` reaches half a project.
    let (reachable, weak_only) = if firm_only {
        let all = closure(&graph.edges, true);
        let extra = all.len().saturating_sub(unambiguous.len());
        (unambiguous.clone(), Some(extra))
    } else {
        (closure(&graph.edges, true), None)
    };
    let through_types: BTreeSet<String> = if firm_only {
        let direct = closure(&graph.strong_edges, false);
        reachable
            .difference(&direct)
            .filter(|sid| sym_idx.get(sid).is_some_and(|s| s.kind != "type"))
            .cloned()
            .collect()
    } else {
        BTreeSet::new()
    };
    let edge_map = if firm_only { &graph.strong_edges } else { &graph.edges };

    let aristas: usize = reachable
        .iter()
        .map(|s| {
            edge_map
                .get(s)
                .map(|ds| ds.iter().filter(|d| reachable.contains(*d)).count())
                .unwrap_or(0)
        })
        .sum();

    let chain = transitions(graph, &reachable);
    let visitas = expected_visits(&chain, &ids);
    let weighted = !visitas.is_empty();
    let total_raw = py_sum(visitas.iter().map(|(_, v)| *v));
    let total = if total_raw == 0.0 { 1.0 } else { total_raw };

    let visitas_idx: HashMap<&str, f64> =
        visitas.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    let visits_of = |sid: &str| -> f64 { visitas_idx.get(sid).copied().unwrap_or(0.0) };

    // Insertion order = first lane seen over sorted(reachable); the stable
    // sort by (-share, -symbols) keeps it on ties, as Python's does.
    let mut lines: Vec<ReachLine> = Vec::new();
    for sid in &reachable {
        let linea = lane(&sym_idx, cfg, sid);
        let idx = match lines.iter().position(|r| r.line == linea) {
            Some(i) => i,
            None => {
                lines.push(ReachLine {
                    line: linea,
                    symbols: 0,
                    unambiguous: 0,
                    share: 0.0,
                    executed: 0,
                });
                lines.len() - 1
            }
        };
        let row = &mut lines[idx];
        row.symbols += 1;
        if unambiguous.contains(sid) {
            row.unambiguous += 1;
        }
        row.share += visits_of(sid) / total;
        if obs.map(|o| o.contains(sid)).unwrap_or(false) {
            row.executed += 1;
        }
    }
    lines.sort_by(|a, b| {
        b.share
            .partial_cmp(&a.share)
            .unwrap_or(Ordering::Equal)
            .then_with(|| b.symbols.cmp(&a.symbols))
    });

    let mut per_symbol: Vec<ReachSymbol> = visitas
        .iter()
        .filter(|(sid, v)| *v >= PISO_VISITAS && reachable.contains(sid.as_str()))
        .map(|(sid, v)| {
            let s = sym_idx.get(sid).expect("visited id is a symbol");
            ReachSymbol {
                id: sid.clone(),
                name: s.name.clone(),
                loc: s.loc(),
                line: lane(&sym_idx, cfg, sid),
                visits: (v * 10000.0).round_ties_even() / 10000.0,
                unambiguous: unambiguous.contains(sid),
                through_type: through_types.contains(sid),
            }
        })
        .collect();
    per_symbol.sort_by(|a, b| {
        b.visits
            .partial_cmp(&a.visits)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.id.cmp(&b.id))
    });

    ReachOutcome::Reached(ReachResult {
        entry: entry.to_owned(),
        entries: ids.len(),
        reachable: reachable.len(),
        unambiguous: unambiguous.len(),
        edges: aristas,
        of_project: graph.symbols.len(),
        weighted,
        not_listed: reachable.len() - per_symbol.len(),
        symbols: per_symbol,
        floor: PISO_VISITAS,
        lines,
        executed: obs.map(|o| reachable.iter().filter(|s| o.contains(s.as_str())).count()),
        narrated: narrated.map(|n| n.intersection(&reachable).count()),
        weak_only,
        through_types: (!through_types.is_empty()).then_some(through_types.len()),
        through_types_ids: through_types.into_iter().collect(),
        reachable_ids: reachable.iter().cloned().collect(),
        candidates: Vec::new(),
        excluded: Vec::new(),
    })
}

// ------------------------------------------------------------------ report

/// `blueprint.door_candidates` over the exported graph (top 8). Only the
/// branch this crate can reach is not special-cased: `roots_by_reason`
/// drives it, exactly as Python.
fn door_candidates(graph: &Graph) -> (Vec<String>, String) {
    let idx = graph.index();
    let mut puertas: Vec<(String, usize)> = Vec::new();
    for (razon, ids) in &graph.roots_by_reason {
        if razon == "root_module" {
            continue;
        }
        for sid in ids {
            if let Some(s) = idx.get(sid) {
                match puertas.iter_mut().find(|(a, _)| *a == s.file) {
                    Some(e) => e.1 += 1,
                    None => puertas.push((s.file.clone(), 1)),
                }
            }
        }
    }
    if !puertas.is_empty() {
        puertas.sort_by_key(|a| std::cmp::Reverse(a.1));
        let candidates = puertas
            .into_iter()
            .take(8)
            .map(|(a, n)| format!("{a}  ({n} entries)"))
            .collect();
        return (
            candidates,
            "ASK THE USER which of these files are the doors of the product and how to \
             GROUP them (\"the web app\", \"the Telegram webhook\"). The grouping is a \
             statement about the product; nothing in the code knows it. Then declare them \
             under [surfaces] and run this again."
                .to_owned(),
        );
    }
    let n = graph
        .roots_by_reason
        .get("root_module")
        .map(|v| v.len())
        .unwrap_or(0);
    (
        Vec::new(),
        format!(
            "There are no route or handler roots to propose: all {n} roots come from \
             declaring DIRECTORIES in `dirs`. When everything is an entrance there is no \
             'how do you get in', and surfaces will not fix that. ASK THE USER what really \
             starts this project — `mcview --init` finds it — before trusting any flow."
        ),
    )
}


fn report_descend(
    idx: &SymbolIndex,
    cfg: &ProjectConfig,
    n: &StepNode,
    depth_lvl: usize,
    f: &mut Vec<String>,
) {
    let indent = format!("   {}", "  ".repeat(depth_lvl));
    for p in &n.steps {
        let mark = if p.repeats == Some(true) { "↻ " } else { "" };
        let run = match p.ejecutado {
            None => "",
            Some(true) => "✓ ",
            Some(false) => "· ",
        };
        let times = match p.times {
            Some(t) if t != 0 => format!("  ×{t}"),
            _ => String::new(),
        };
        let echo_note = match &p.already_told {
            Some(loc) if !loc.is_empty() => {
                format!(
                    "  ↑ already told at {} ({} steps)",
                    display(loc),
                    p.hidden.unwrap_or(0)
                )
            }
            _ => String::new(),
        };
        let loop_note = match (p.has_loop, p.inside_loop) {
            (true, true) => "  loop, inside a loop",
            (true, false) => "  loop",
            (false, true) => "  inside a loop",
            (false, false) => "",
        };
        f.push(format!(
            "{indent}{run}{mark}{} {}   [{}]{times}{echo_note}{loop_note}",
            pad_right(&display(&p.name), 34),
            display(&p.loc),
            display(&lane(idx, cfg, &p.id))
        ));
        report_descend(idx, cfg, p, depth_lvl + 1, f);
    }
    if let Some(off) = n.off_path {
        if off != 0 {
            f.push(format!(
                "{indent}({off} calls from {} that do not llevan al target_node)",
                display(&n.name)
            ));
        }
    }
    if n.pruned != 0 {
        f.push(format!(
            "{indent}… {} more calls from {}, not expanded (it descends through the heaviest)",
            n.pruned,
            display(&n.name)
        ));
    }
}

/// T-RUST-19FY: algún paso con bucle propio llamado desde dentro de un bucle.
fn tree_has_loop_inside(n: &StepNode) -> bool {
    (n.has_loop && n.inside_loop)
        || n.steps.iter().any(tree_has_loop_inside)
}

/// `sequence.report` as text. With several candidates it says how to name
/// another start: the qualified forms of the homonyms, or the declared
/// `[surfaces]`, or that none is declared.
pub fn report(graph: &Graph, cfg: &ProjectConfig, outcome: &TraceOutcome) -> String {
    let r = match outcome {
        TraceOutcome::Error(e) => return format!("\n  {e}\n"),
        TraceOutcome::Traced(r) => r,
    };
    let idx = graph.index();
    let heaviest = if r.of_candidates > 1 {
        format!("  (the heaviest of {} symbols)", r.of_candidates)
    } else {
        String::new()
    };
    let mut f: Vec<String> = vec![
        format!("\n  SEQUENCE — {}", display(&r.entry)),
        format!(
            "  {} steps (of {} before collapsing repetition)",
            r.steps, r.steps_before_collapse
        ),
        format!(
            "  starts at {}{}{}\n",
            display(&r.starts_at),
            heaviest,
            if r.tree.has_loop { "  loop" } else { "" }
        ),
        "  the order is the WRITTEN one, not the executed one: a call inside an `if`".to_owned(),
        "  shows up anyway, and a dynamically dispatched one does not\n".to_owned(),
    ];
    if r.of_candidates > 1 && !r.candidates.is_empty() {
        // A symbol name with homonyms: the user named the start, what is
        // open is which of them (T-RUST-19BX). The doors are not the question.
        // Each one is listed with the qualified form that selects it.
        f.push(format!(
            "  ⚠ «{}» names {} symbols; this walk began at the heaviest. To start at another,",
            display(&r.entry),
            r.of_candidates
        ));
        f.push("    give it as path::symbol:".to_owned());
        f.push(String::new());
        for c in r.candidates.iter().take(8) {
            f.push(format!("      {}", display(c)));
        }
        if r.candidates.len() > 8 {
            f.push(format!("      and {} more", r.candidates.len() - 8));
        }
        f.push(String::new());
    } else if r.of_candidates > 1 && !cfg.surfaces.is_empty() {
        // A module, file or directory in a project that declares its doors:
        // say what was chosen and how to name another start.
        let names: Vec<String> = cfg.surfaces.keys().map(|k| display(k)).collect();
        f.push(format!(
            "  ⚠ «{}» holds {} symbols; this walk began at the heaviest. To start at another,",
            display(&r.entry),
            r.of_candidates
        ));
        f.push(format!(
            "    give it as path::symbol (or file:symbol), or name a declared surface: {}",
            names.join(", ")
        ));
        f.push(String::new());
    } else if r.of_candidates > 1 {
        // A module, file or directory: its heaviest symbol was chosen by
        // mass, as in Python.
        let (candidates, question) = door_candidates(graph);
        f.push(
            "  ⚠ no [surfaces] declared: this origin was CHOSEN BY MASS, not by a door.".to_owned(),
        );
        f.push(
            "    Everything below is conditioned on a starting point nobody declared.".to_owned(),
        );
        f.push(String::new());
        for c in &candidates {
            f.push(format!("      {}", display(c)));
        }
        f.push(String::new());
        f.push(format!("    {question}"));
        f.push(String::new());
    }
    if !r.excluded.is_empty() {
        f.push(format!(
            "  ⚠ «{}» also names {} definition(s) in external code (external = [...]); left out:",
            display(&r.entry),
            r.excluded.len()
        ));
        for c in r.excluded.iter().take(8) {
            f.push(format!("      {}", display(c)));
        }
        if r.excluded.len() > 8 {
            f.push(format!("      and {} more", r.excluded.len() - 8));
        }
        f.push(String::new());
    }
    report_descend(&idx, cfg, &r.tree, 0, &mut f);
    let types = types_left_out(graph, r);
    if types != 0 {
        f.push(format!(
            "\n  {types} types are named along the way; they do not run, so they are not steps"
        ));
    }
    if tree_has_loop_inside(&r.tree) {
        // T-RUST-19FY: says where to measure, never what is slow — how
        // many items each side walks is not something mcview can see.
        f.push(
            "\n  loop inside a loop: a step above loops itself and is called from inside a loop.\n  \
             Measure there first: how many items each side walks is yours to know — mcview does not see the sizes."
                .to_owned(),
        );
    }
    f.join("\n") + "\n"
}

// ----------------------------------------------------------------- mermaid

/// `_id`: Mermaid-safe participant id (alphanumerics kept, else `_`,
/// first 24 chars).
pub fn mermaid_id(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| if ch.is_alphanumeric() { ch } else { '_' })
        .collect();
    trunc_chars(&cleaned, 24)
}

fn mermaid_descend(
    idx: &SymbolIndex,
    cfg: &ProjectConfig,
    n: &StepNode,
    lanes: &mut Vec<String>,
    messages: &mut Vec<(String, String, String, Option<bool>)>,
) {
    let c_parent = lane(idx, cfg, &n.id);
    if !lanes.contains(&c_parent) {
        lanes.push(c_parent.clone());
    }
    for p in &n.steps {
        let c = lane(idx, cfg, &p.id);
        if !lanes.contains(&c) {
            lanes.push(c.clone());
        }
        messages.push((c_parent.clone(), c, p.name.clone(), p.repeats));
        mermaid_descend(idx, cfg, p, lanes, messages);
    }
}

/// `sequence.mermaid`: a sequence diagram with lanes by line of work.
pub fn mermaid(graph: &Graph, cfg: &ProjectConfig, outcome: &TraceOutcome) -> String {
    let r = match outcome {
        TraceOutcome::Error(e) => return e.clone(),
        TraceOutcome::Traced(r) => r,
    };
    let idx = graph.index();
    let mut lanes: Vec<String> = Vec::new();
    let mut messages: Vec<(String, String, String, Option<bool>)> = Vec::new();
    mermaid_descend(&idx, cfg, &r.tree, &mut lanes, &mut messages);
    let mut lines: Vec<String> = vec!["sequenceDiagram".to_owned()];
    for c in &lanes {
        lines.push(format!("  participant {} as {}", mermaid_id(c), display(c)));
    }
    for (frm, to, what, repeats) in &messages {
        let arrow = if *repeats == Some(true) {
            "-->>"
        } else {
            "->>"
        };
        lines.push(format!(
            "  {}{arrow}{}: {}",
            mermaid_id(frm),
            mermaid_id(to),
            display(what)
        ));
    }
    lines.join("\n")
}

// ------------------------------------------------------------- report_reach

/// `sequence.report_reach` as text.
pub fn report_reach(outcome: &ReachOutcome) -> String {
    let r = match outcome {
        ReachOutcome::Error(e) => return format!("\n  {e}\n"),
        ReachOutcome::Reached(r) => r,
    };
    let pct = 100.0 * r.reachable as f64 / r.of_project.max(1) as f64;
    let unamb_pct = 100.0 * r.unambiguous as f64 / r.reachable.max(1) as f64;
    let mut f: Vec<String> = vec![
        format!(
            "\n  REACHABLE FROM — {}   ({} entry symbol(s))",
            display(&r.entry),
            r.entries
        ),
        format!(
            "  {} symbols · {} edges · {:.0}% of the project",
            r.reachable, r.edges, pct
        ),
        match r.weak_only {
            Some(extra) => format!(
                "  only through UNAMBIGUOUS names; {extra} more arrive only through a name several\n  symbols share (`--weak` adds them: no proof)\n"
            ),
            None => format!(
                "  {} of them through UNAMBIGUOUS names ({:.0}%) — the rest arrive only through a name\n  several symbols share, which is reach you cannot stand on\n",
                r.unambiguous, unamb_pct
            ),
        },
    ];
    if let Some(n) = r.through_types {
        f.push(format!(
            "  {n} only past a type or trait, not by a call (`~type`)\n"
        ));
    }
    if let Some(narrated) = r.narrated {
        let pct_n = 100.0 * narrated as f64 / r.reachable.max(1) as f64;
        f.push(format!(
            "  the narrative (`--sequence` without `--all`) shows {narrated} of them — {pct_n:.1}%\n"
        ));
    }
    if !r.excluded.is_empty() {
        f.push(format!(
            "  ⚠ «{}» also names {} definition(s) in external code (external = [...]); left out:",
            display(&r.entry),
            r.excluded.len()
        ));
        for c in r.excluded.iter().take(8) {
            f.push(format!("      {}", display(c)));
        }
        if r.excluded.len() > 8 {
            f.push(format!("      and {} more", r.excluded.len() - 8));
        }
        f.push(String::new());
    }
    if r.candidates.len() > 1 {
        f.push(format!(
            "  «{}» names {} symbols; each one is chosen by:",
            display(&r.entry),
            r.candidates.len()
        ));
        for c in r.candidates.iter().take(8) {
            f.push(format!("      {}", display(c)));
        }
        if r.candidates.len() > 8 {
            f.push(format!("      and {} more", r.candidates.len() - 8));
        }
        f.push(String::new());
    }
    let ancho = r
        .lines
        .iter()
        .map(|x| char_len(&x.line))
        .max()
        .unwrap_or(10);
    let cab = if r.weighted { "  share" } else { "" };
    let executed_col = if r.executed.is_some() {
        "  executed"
    } else {
        ""
    };
    f.push(format!(
        "  {}  {:>8}  {:>6}{}{}",
        pad_right("line of work", ancho),
        "symbols",
        "unamb",
        cab,
        executed_col
    ));
    f.push(format!("  {}", "-".repeat(ancho + 26)));
    for x in r.lines.iter().take(20) {
        let share = if r.weighted {
            format!("  {:5.1}%", 100.0 * x.share)
        } else {
            String::new()
        };
        let vis = if r.executed.is_some() {
            format!("  {:8}", x.executed)
        } else {
            String::new()
        };
        f.push(format!(
            "  {}  {:8}  {:6}{}{}",
            pad_right(&display(&trunc_chars(&x.line, ancho)), ancho),
            x.symbols,
            x.unambiguous,
            share,
            vis
        ));
    }
    if r.lines.len() > 20 {
        f.push(format!("  … and {} more lines of work", r.lines.len() - 20));
    }

    if !r.symbols.is_empty() {
        f.push(format!(
            "\n  {} {:>7}  where — expected visits ≥ {}, the other {} are below it",
            pad_right("symbol", 34),
            "visits",
            r.floor,
            r.not_listed
        ));
        for x in r.symbols.iter().take(20) {
            let weak = match (x.unambiguous, x.through_type) {
                (false, _) => "  ~only through a shared name",
                (true, true) => "  ~type",
                (true, false) => "",
            };
            f.push(format!(
                "  {} {:7.4}  {}{}",
                pad_right(&display(&trunc_chars(&x.name, 34)), 34),
                x.visits,
                display(&x.loc),
                weak
            ));
        }
        if r.symbols.len() > 20 {
            f.push(format!(
                "  … and {} more above the floor",
                r.symbols.len() - 20
            ));
        }
    }

    f.push(String::new());
    f.push(
        "  This is what the flow CAN traverse, not what it does. The set is reachability"
            .to_owned(),
    );
    f.push(
        "  over the WRITTEN call graph: a call inside an `if` is in here, and one made by"
            .to_owned(),
    );
    f.push("  dynamic dispatch is not.".to_owned());
    if !r.weighted {
        f.push("  No share column: the chain could not be built. The set above is complete — it is the weighting that is missing, not the reach.".to_owned());
    }
    if let Some(executed) = r.executed {
        f.push(format!(
            "  {executed} of them were seen executing — that CONFIRMS, it never rules out."
        ));
    }
    f.join("\n") + "\n"
}
