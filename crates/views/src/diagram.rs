//! Diagram — the common model every drawing of the project starts from
//! (T-DIA-01): declared modules (or folders, when nothing is declared, the
//! same grouping `--modules` and the atlas use) as nodes, firm aggregated
//! edges between them, and what was left out with its reason.
//!
//! Nothing here knows about any renderer: `archify` (or the drawing DIA-02
//! will add) is a presentation of this model. Mass comes from
//! [`crate::atlas::build`]'s module level and the grouping from
//! [`ProjectConfig::module_of`]; neither is recomputed.
//!
//! Edges are aggregated from the graph's firm (`strong_edges`) pairs. Two
//! kinds exist:
//!
//! * `uses` — a real call site in `call_order` that is not one of the
//!   graph's synthetic links, weighed by distinct call sites;
//! * `implements` — the synthetic link the graph adds from a workspace
//!   trait to each method of its `impl`s (T-RUST-19M). The exported
//!   graph marks those links synthetic but does not name their origin
//!   kind; the other synthetic links (owner→item of the same `impl`
//!   block, the shared star between its items, Go embedding) stay inside
//!   one file, so a cross-file synthetic link whose origin is a `type`
//!   is the trait→impl-method one. Naming the origin kind in the export
//!   belongs to the graph crate (see the ticket report).
//!
//! Edges touching test code are out, at either end: the caller decides
//! what test code is (the CLI passes `Index::test_scope` plus the
//! file-based test rules) and this module only applies the predicate.
//! Synthetic links that are neither real calls nor trait unions are out
//! too, counted under [`OmitReason::Synthetic`].
//!
//! Threshold (point 5 of the ticket): with `--min-refs N` only edges of
//! weight ≥ N enter; without it, each node keeps at most
//! [`DEFAULT_MAX_OUTGOING`] outgoing edges, strongest first. Either way a
//! node never loses all its outgoing edges to the threshold: its
//! strongest dropped edge is restored and is not counted as omitted.

use crate::atlas;
use crate::config::ProjectConfig;
use crate::graph::{Graph, Symbol};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Evidence kept per edge (`archivo:línea`, at most this many).
pub const MAX_EVIDENCE: usize = 3;
/// Outgoing edges kept per node when no `--min-refs` is given.
pub const DEFAULT_MAX_OUTGOING: usize = 3;

/// What an edge of the diagram means.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeKind {
    /// A firm call from one module into another.
    Uses,
    /// The trait→impl-method union of the graph (trait in the origin
    /// module, methods of its `impl`s in the destination).
    Implements,
}

impl EdgeKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            EdgeKind::Uses => "uses",
            EdgeKind::Implements => "implements",
        }
    }
}

/// Why an edge that the graph knows is not in the diagram.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OmitReason {
    /// It starts in test code or arrives at it.
    Test,
    /// The `--min-refs` threshold (or the default per-node cap) cut it.
    Threshold,
    /// A synthetic graph link that is neither a call nor a trait union.
    Synthetic,
}

/// One node: a declared module, or a folder when none is declared.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiagramNode {
    /// The module (or folder) name, as declared.
    pub id: String,
    pub name: String,
    /// Share of the total PageRank mass, from the atlas module level.
    pub mass_pct: f64,
    /// Symbols of the module in the graph.
    pub symbols: usize,
    /// Files of the module in the graph, sorted.
    pub files: Vec<String>,
    /// Drawn sublabel override (T-DIA-04 flow pages): a node that is
    /// not a module has no mass/symbol count to show, so the caller
    /// writes what the box does say (role and counts). `None` keeps
    /// the mass/symbols sublabel — and the serialized model — as
    /// before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sublabel: Option<String>,
}

/// One aggregated firm edge between two nodes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiagramEdge {
    pub from: String,
    pub to: String,
    pub kind: EdgeKind,
    /// Recorded uses: distinct call sites, or synthetic links for
    /// `implements`; a firm pair without a call site counts one.
    pub weight: usize,
    /// Up to [`MAX_EVIDENCE`] `archivo:línea` citations, sorted.
    pub evidence: Vec<String>,
}

/// One omitted aggregated edge, with its reason and recorded weight.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OmittedEdge {
    pub from: String,
    pub to: String,
    pub kind: EdgeKind,
    pub reason: OmitReason,
    pub weight: usize,
}

/// The common diagram model: nodes, edges that enter, edges left out.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Diagram {
    pub nodes: Vec<DiagramNode>,
    pub edges: Vec<DiagramEdge>,
    pub omitted: Vec<OmittedEdge>,
}

impl Diagram {
    /// Omitted edges (not their weight) under one reason.
    pub fn omitted_count(&self, reason: OmitReason) -> usize {
        self.omitted.iter().filter(|o| o.reason == reason).count()
    }
}

/// What happened to a node or an edge between the reference and the
/// working tree (T-DIA-05). The state is computed before any
/// threshold is applied: an edge that only crossed `--min-refs`
/// without changing weight is `Unchanged`, never `Added`/`Removed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeState {
    Added,
    Removed,
    Modified,
    Unchanged,
}

impl ChangeState {
    pub fn as_str(&self) -> &'static str {
        match self {
            ChangeState::Added => "added",
            ChangeState::Removed => "removed",
            ChangeState::Modified => "modified",
            ChangeState::Unchanged => "unchanged",
        }
    }

    pub fn is_change(&self) -> bool {
        !matches!(self, ChangeState::Unchanged)
    }
}

/// One edge's change, with both weights (0 on the side it is absent).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeChange {
    pub change: ChangeState,
    pub before_weight: usize,
    pub after_weight: usize,
}

/// Counts and provenance of a [`DiagramDiff`]: what `--since REF`
/// compared, and how much the default view left out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SinceInfo {
    pub reference: String,
    pub all: bool,
    pub edges_added: usize,
    pub edges_removed: usize,
    pub edges_modified: usize,
    pub nodes_added: usize,
    pub nodes_removed: usize,
    pub nodes_modified: usize,
    pub hidden_nodes: usize,
    pub hidden_edges: usize,
}

/// The union drawing of two diagrams plus the change of every node
/// and edge (T-DIA-05). `diagram` is a plain [`Diagram`] (the same
/// model the non-`--since` drawing uses); the changes ride alongside
/// so the plain model — and its exact output without `--since` —
/// is untouched.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiagramDiff {
    pub diagram: Diagram,
    /// Node id → change (every union node, `Unchanged` included).
    pub node_changes: BTreeMap<String, ChangeState>,
    /// `(from, to, kind)` → change with both weights (every shown edge).
    pub edge_changes: BTreeMap<(String, String, EdgeKind), EdgeChange>,
    pub since: SinceInfo,
}

impl DiagramDiff {
    /// Any added, removed or modified node or edge.
    pub fn has_changes(&self) -> bool {
        self.since.edges_added + self.since.edges_removed + self.since.edges_modified > 0
            || self.since.nodes_added + self.since.nodes_removed + self.since.nodes_modified > 0
    }

    pub fn edge_change(&self, from: &str, to: &str, kind: EdgeKind) -> Option<EdgeChange> {
        self.edge_changes
            .get(&(from.to_owned(), to.to_owned(), kind))
            .copied()
    }

    pub fn node_change(&self, id: &str) -> Option<ChangeState> {
        self.node_changes.get(id).copied()
    }
}

#[derive(Default)]
struct Acc {
    weight: usize,
    evidence: BTreeSet<String>,
}

/// A synthetic link from a `type` in another file is the trait→impl-method
/// union (see the module note): every other synthetic link the graph adds
/// stays inside the origin's own file.
fn es_union_trait(origen: &Symbol, destino: &Symbol) -> bool {
    origen.kind == "type" && origen.file != destino.file
}

/// Nodes, every aggregated edge and the test/synthetic omissions,
/// before the threshold: the raw material [`build`] thresholds and
/// [`compare`] diffs (T-DIA-05).
fn construir(
    graph: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    statuses: &BTreeMap<String, String>,
    roots: &BTreeSet<String>,
    is_test: impl Fn(&str, u32, &str) -> bool,
) -> (
    Vec<DiagramNode>,
    Vec<DiagramEdge>,
    BTreeMap<(String, String, EdgeKind, OmitReason), usize>,
) {
    let idx = graph.index();

    // Nodes and mass: the atlas module level, not a recount. Files and
    // the symbol census come from the same grouping over the symbols.
    let modelo = atlas::build(graph, cfg, rank, statuses, roots, None, None, "layer");
    let mut files_of: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut symbols_of: BTreeMap<String, usize> = BTreeMap::new();
    for s in &graph.symbols {
        let m = cfg.module_of(&s.file);
        files_of.entry(m.clone()).or_default().insert(s.file.clone());
        *symbols_of.entry(m).or_default() += 1;
    }
    let mut nodes: Vec<DiagramNode> = modelo
        .levels
        .module_
        .nodes
        .iter()
        .map(|n| {
            let files: Vec<String> = files_of
                .get(&n.id)
                .map(|f| f.iter().cloned().collect())
                .unwrap_or_default();
            DiagramNode {
                id: n.id.clone(),
                name: n.name.clone(),
                mass_pct: n.pct,
                symbols: n.symbols.unwrap_or_else(|| symbols_of.get(&n.id).copied().unwrap_or(0)),
                files,
                sublabel: None,
            }
        })
        .collect();
    nodes.sort_by(|a, b| {
        b.mass_pct
            .partial_cmp(&a.mass_pct)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.id.cmp(&b.id))
    });

    // Edges: firm pairs aggregated module → module, first seen over the
    // graph's own order (BTreeMap origins, sorted targets), then sorted.
    let mut edges_map: BTreeMap<(String, String, EdgeKind), Acc> = BTreeMap::new();
    let mut omitted_map: BTreeMap<(String, String, EdgeKind, OmitReason), usize> = BTreeMap::new();
    for (o, ds) in &graph.strong_edges {
        let Some(so) = idx.get(o) else { continue };
        let from = cfg.module_of(&so.file);
        let synthetic: BTreeSet<(u32, String)> = graph
            .synthetic_call_order
            .get(o)
            .map(|v| v.iter().cloned().collect())
            .unwrap_or_default();
        let mut targets: Vec<&String> = ds.iter().collect();
        targets.sort();
        targets.dedup();
        for d in targets {
            let Some(sd) = idx.get(d) else { continue };
            let to = cfg.module_of(&sd.file);
            if from == to {
                continue;
            }
            let sites: Vec<u32> = graph
                .call_order
                .get(o)
                .map(|rows| {
                    rows.iter()
                        .filter(|(_, t)| t == d)
                        .map(|(l, _)| *l)
                        .collect()
                })
                .unwrap_or_default();
            let synth_lines: BTreeSet<u32> = sites
                .iter()
                .copied()
                .filter(|l| synthetic.contains(&(*l, d.clone())))
                .collect();
            let real_lines: BTreeSet<u32> = sites
                .iter()
                .copied()
                .filter(|l| !synthetic.contains(&(*l, d.clone())))
                .collect();
            let en_sinteticos = synthetic.iter().any(|(_, t)| t == d);
            let union = es_union_trait(so, sd);

            // (kind, weight, evidence, reason when it does not enter)
            let mut aportes: Vec<(EdgeKind, usize, Vec<String>, Option<OmitReason>)> = Vec::new();
            if !real_lines.is_empty() {
                let ev = real_lines
                    .iter()
                    .map(|l| format!("{}:{}", so.file, l))
                    .collect();
                aportes.push((EdgeKind::Uses, real_lines.len(), ev, None));
            }
            if !synth_lines.is_empty() {
                if union {
                    let ev = synth_lines
                        .iter()
                        .map(|l| format!("{}:{}", sd.file, l))
                        .collect();
                    aportes.push((EdgeKind::Implements, synth_lines.len(), ev, None));
                } else {
                    aportes.push((EdgeKind::Uses, synth_lines.len(), Vec::new(), Some(OmitReason::Synthetic)));
                }
            }
            if sites.is_empty() {
                if en_sinteticos && union {
                    aportes.push((EdgeKind::Implements, 1, vec![sd.loc()], None));
                } else if en_sinteticos {
                    aportes.push((EdgeKind::Uses, 1, Vec::new(), Some(OmitReason::Synthetic)));
                } else {
                    aportes.push((EdgeKind::Uses, 1, vec![so.loc()], None));
                }
            }

            let toca_test = is_test(&so.file, so.line, &so.name)
                || is_test(&sd.file, sd.line, &sd.name);
            for (kind, weight, evidence, reason) in aportes {
                let reason = if toca_test { Some(OmitReason::Test) } else { reason };
                match reason {
                    None => {
                        let acc = edges_map
                            .entry((from.clone(), to.clone(), kind))
                            .or_default();
                        acc.weight += weight;
                        acc.evidence.extend(evidence);
                    }
                    Some(reason) => {
                        *omitted_map
                            .entry((from.clone(), to.clone(), kind, reason))
                            .or_default() += weight;
                    }
                }
            }
        }
    }

    let mut todas: Vec<DiagramEdge> = edges_map
        .into_iter()
        .map(|((from, to, kind), acc)| DiagramEdge {
            from,
            to,
            kind,
            weight: acc.weight,
            evidence: acc.evidence.into_iter().take(MAX_EVIDENCE).collect(),
        })
        .collect();
    todas.sort_by(|a, b| (&a.from, &a.to, a.kind).cmp(&(&b.from, &b.to, b.kind)));
    (nodes, todas, omitted_map)
}

/// The threshold [`build`] applies (and [`compare`] applies only to
/// unchanged edges): with `min_refs`, a weight floor; without it, at
/// most [`DEFAULT_MAX_OUTGOING`] outgoing edges per origin, strongest
/// first. Either way a node never loses all its outgoing edges: its
/// strongest dropped edge is restored. Returns `(kept, dropped)`.
fn split_threshold(
    todas: Vec<DiagramEdge>,
    min_refs: Option<usize>,
) -> (Vec<DiagramEdge>, Vec<DiagramEdge>) {
    let mut kept: Vec<DiagramEdge> = Vec::new();
    let mut dropped: Vec<DiagramEdge> = Vec::new();
    match min_refs {
        Some(n) => {
            for e in todas {
                if e.weight >= n {
                    kept.push(e);
                } else {
                    dropped.push(e);
                }
            }
        }
        None => {
            let mut por_origen: BTreeMap<String, Vec<DiagramEdge>> = BTreeMap::new();
            for e in todas {
                por_origen.entry(e.from.clone()).or_default().push(e);
            }
            for (_, mut es) in por_origen {
                es.sort_by(|a, b| {
                    b.weight
                        .cmp(&a.weight)
                        .then_with(|| a.to.cmp(&b.to))
                        .then_with(|| a.kind.cmp(&b.kind))
                });
                for (i, e) in es.into_iter().enumerate() {
                    if i < DEFAULT_MAX_OUTGOING {
                        kept.push(e);
                    } else {
                        dropped.push(e);
                    }
                }
            }
        }
    }

    // A node never loses all its outgoing edges to the threshold:
    // restore its strongest dropped outgoing edge (deterministic
    // tie-break).
    let recortados: BTreeSet<String> = dropped.iter().map(|e| e.from.clone()).collect();
    let con_salida: BTreeSet<String> = kept.iter().map(|e| e.from.clone()).collect();
    for node in recortados.difference(&con_salida) {
        let mut candidatas: Vec<DiagramEdge> = dropped
            .iter()
            .filter(|e| &e.from == node)
            .cloned()
            .collect();
        candidatas.sort_by(|a, b| {
            b.weight
                .cmp(&a.weight)
                .then_with(|| (&a.from, &a.to, a.kind).cmp(&(&b.from, &b.to, b.kind)))
        });
        if let Some(mejor) = candidatas.into_iter().next() {
            dropped.retain(|e| e != &mejor);
            kept.push(mejor);
        }
    }
    (kept, dropped)
}

/// The diagram over `graph`, grouped by `cfg`, with the threshold
/// applied.
///
/// `rank`/`statuses`/`roots` feed [`atlas::build`] exactly as `--atlas`
/// calls it (module nodes and their mass come from there); `is_test(file,
/// line, name)` marks test code; `min_refs` is the `--min-refs` value,
/// `None` for the default per-node cap.
pub fn build(
    graph: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    statuses: &BTreeMap<String, String>,
    roots: &BTreeSet<String>,
    is_test: impl Fn(&str, u32, &str) -> bool,
    min_refs: Option<usize>,
) -> Diagram {
    let (nodes, todas, mut omitted_map) = construir(graph, cfg, rank, statuses, roots, is_test);
    let (mut kept, dropped) = split_threshold(todas, min_refs);
    for e in dropped {
        *omitted_map
            .entry((e.from, e.to, e.kind, OmitReason::Threshold))
            .or_default() += e.weight;
    }
    kept.sort_by(|a, b| (&a.from, &a.to, a.kind).cmp(&(&b.from, &b.to, b.kind)));
    let omitted: Vec<OmittedEdge> = omitted_map
        .into_iter()
        .map(|((from, to, kind, reason), weight)| OmittedEdge {
            from,
            to,
            kind,
            reason,
            weight,
        })
        .collect();
    Diagram {
        nodes,
        edges: kept,
        omitted,
    }
}

/// [`build`] without the threshold: every aggregated firm edge, for
/// [`compare`] (T-DIA-05), which computes each edge's change before
/// any threshold can pretend one appeared or vanished.
pub fn build_unthresholded(
    graph: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    statuses: &BTreeMap<String, String>,
    roots: &BTreeSet<String>,
    is_test: impl Fn(&str, u32, &str) -> bool,
) -> Diagram {
    let (nodes, todas, omitted_map) = construir(graph, cfg, rank, statuses, roots, is_test);
    let omitted: Vec<OmittedEdge> = omitted_map
        .into_iter()
        .map(|((from, to, kind, reason), weight)| OmittedEdge {
            from,
            to,
            kind,
            reason,
            weight,
        })
        .collect();
    Diagram {
        nodes,
        edges: todas,
        omitted,
    }
}

/// The union of the `before` (at REF) and `after` (working tree)
/// diagrams, each node and edge marked [`ChangeState`] (T-DIA-05):
/// both sides must come from [`build_unthresholded`] over the same
/// configuration, so a renamed module is one node on both sides.
///
/// The change is computed before the threshold: every added,
/// removed or weight-modified edge is always shown, and the
/// threshold (or the default per-node cap) filters only unchanged
/// edges, exactly as [`build`] would on the `after` side. Without
/// `all`, the view is the touched modules and their neighbours
/// (one hop over the shown edges); `reference` is carried into
/// [`SinceInfo`] for the drawing and the archify export.
pub fn compare(
    before: &Diagram,
    after: &Diagram,
    min_refs: Option<usize>,
    all: bool,
    reference: &str,
) -> DiagramDiff {
    type Key = (String, String, EdgeKind);
    fn index<'a>(d: &'a Diagram) -> BTreeMap<Key, &'a DiagramEdge> {
        d.edges
            .iter()
            .map(|e| ((e.from.clone(), e.to.clone(), e.kind), e))
            .collect()
    }
    let b_edges = index(before);
    let a_edges = index(after);
    let (kept_after, dropped_after) = split_threshold(after.edges.clone(), min_refs);
    let kept_keys: BTreeSet<Key> = kept_after
        .iter()
        .map(|e| (e.from.clone(), e.to.clone(), e.kind))
        .collect();

    let mut keys: BTreeSet<Key> = BTreeSet::new();
    keys.extend(b_edges.keys().cloned());
    keys.extend(a_edges.keys().cloned());

    let mut edge_changes: BTreeMap<Key, EdgeChange> = BTreeMap::new();
    let mut shown: Vec<DiagramEdge> = Vec::new();
    let (mut n_added, mut n_removed, mut n_modified) = (0usize, 0usize, 0usize);
    for key in &keys {
        let b = b_edges.get(key);
        let a = a_edges.get(key);
        let wb = b.map(|e| e.weight).unwrap_or(0);
        let wa = a.map(|e| e.weight).unwrap_or(0);
        let change = match (b, a) {
            (None, Some(_)) => ChangeState::Added,
            (Some(_), None) => ChangeState::Removed,
            (Some(_), Some(_)) if wb != wa => ChangeState::Modified,
            _ => ChangeState::Unchanged,
        };
        match change {
            ChangeState::Added => n_added += 1,
            ChangeState::Removed => n_removed += 1,
            ChangeState::Modified => n_modified += 1,
            ChangeState::Unchanged => {}
        }
        edge_changes.insert(
            key.clone(),
            EdgeChange {
                change,
                before_weight: wb,
                after_weight: wa,
            },
        );
        if change.is_change() || kept_keys.contains(key) {
            let src = match change {
                ChangeState::Removed => b.expect("removed has a before edge"),
                _ => a.expect("non-removed has an after edge"),
            };
            shown.push(DiagramEdge {
                from: key.0.clone(),
                to: key.1.clone(),
                kind: key.2,
                // A removed arrow keeps its before weight (its only
                // weight); every other shown edge carries the after one.
                weight: if change == ChangeState::Removed { wb } else { wa },
                evidence: src.evidence.clone(),
            });
        }
    }

    // Nodes: identity is the module id under the shared config; the
    // after node wins, a before-only node draws as it was.
    let b_nodes: BTreeMap<&str, &DiagramNode> =
        before.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let a_nodes: BTreeMap<&str, &DiagramNode> =
        after.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut node_changes: BTreeMap<String, ChangeState> = BTreeMap::new();
    let mut union_nodes: Vec<DiagramNode> = Vec::new();
    let (mut nd_added, mut nd_removed, mut nd_modified) = (0usize, 0usize, 0usize);
    for (id, an) in &a_nodes {
        let change = match b_nodes.get(id) {
            None => {
                nd_added += 1;
                ChangeState::Added
            }
            Some(bn) => {
                // Mass is not the node's change signal: atlas mass
                // shifts a little whenever any edge anywhere changes,
                // which would mark every module modified. A node is
                // modified when its own census (symbols, files) did.
                let modified = bn.symbols != an.symbols || bn.files != an.files;
                if modified {
                    nd_modified += 1;
                }
                if modified {
                    ChangeState::Modified
                } else {
                    ChangeState::Unchanged
                }
            }
        };
        node_changes.insert(id.to_string(), change);
        union_nodes.push((*an).clone());
    }
    for (id, bn) in &b_nodes {
        if !a_nodes.contains_key(id) {
            nd_removed += 1;
            node_changes.insert(id.to_string(), ChangeState::Removed);
            union_nodes.push((*bn).clone());
        }
    }

    // The default view: touched modules (changed nodes, plus the
    // ends of changed edges) and their neighbours over shown edges.
    let mut touched: BTreeSet<String> = node_changes
        .iter()
        .filter(|(_, c)| c.is_change())
        .map(|(id, _)| id.clone())
        .collect();
    for (key, ec) in &edge_changes {
        if ec.change.is_change() {
            touched.insert(key.0.clone());
            touched.insert(key.1.clone());
        }
    }
    let view: BTreeSet<String> = if all {
        union_nodes.iter().map(|n| n.id.clone()).collect()
    } else {
        let mut v = touched.clone();
        for e in &shown {
            if touched.contains(&e.from) || touched.contains(&e.to) {
                v.insert(e.from.clone());
                v.insert(e.to.clone());
            }
        }
        v
    };
    let total_edges = shown.len();
    shown.retain(|e| view.contains(&e.from) && view.contains(&e.to));
    let hidden_edges = total_edges - shown.len();
    let hidden_nodes = union_nodes.len() - view.len();
    union_nodes.retain(|n| view.contains(&n.id));
    union_nodes.sort_by(|x, y| {
        y.mass_pct
            .partial_cmp(&x.mass_pct)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| x.id.cmp(&y.id))
    });
    shown.sort_by(|x, y| (&x.from, &x.to, x.kind).cmp(&(&y.from, &y.to, y.kind)));

    // Threshold omissions belong to unchanged edges only: a changed
    // edge the threshold dropped is drawn, not omitted.
    let mut omitted: Vec<OmittedEdge> = after.omitted.clone();
    for e in dropped_after {
        let state = edge_changes[&(e.from.clone(), e.to.clone(), e.kind)].change;
        if state == ChangeState::Unchanged {
            omitted.push(OmittedEdge {
                from: e.from,
                to: e.to,
                kind: e.kind,
                reason: OmitReason::Threshold,
                weight: e.weight,
            });
        }
    }
    omitted.sort_by(|x, y| {
        (&x.from, &x.to, x.kind, x.reason).cmp(&(&y.from, &y.to, y.kind, y.reason))
    });

    DiagramDiff {
        diagram: Diagram {
            nodes: union_nodes,
            edges: shown,
            omitted,
        },
        node_changes,
        edge_changes,
        since: SinceInfo {
            reference: reference.to_owned(),
            all,
            edges_added: n_added,
            edges_removed: n_removed,
            edges_modified: n_modified,
            nodes_added: nd_added,
            nodes_removed: nd_removed,
            nodes_modified: nd_modified,
            hidden_nodes,
            hidden_edges,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Symbol;

    fn sym(id: &str, name: &str, kind: &str, file: &str, line: u32) -> Symbol {
        Symbol {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: kind.to_owned(),
            file: file.to_owned(),
            line,
            end: line + 9,
        }
    }

    fn config() -> ProjectConfig {
        ProjectConfig {
            modules: [
                ("A".to_owned(), vec!["a/".to_owned()]),
                ("B".to_owned(), vec!["b/".to_owned()]),
                ("C".to_owned(), vec!["c/".to_owned()]),
                ("D".to_owned(), vec!["d/".to_owned()]),
                ("E".to_owned(), vec!["e/".to_owned()]),
            ]
            .into_iter()
            .collect(),
            ..ProjectConfig::default()
        }
    }

    fn rank_de(graph: &Graph) -> BTreeMap<String, f64> {
        graph
            .symbols
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id.clone(), 1.0 + i as f64))
            .collect()
    }

    fn no_test(_: &str, _: u32, _: &str) -> bool {
        false
    }

    /// Candado (a): A→B con 3 usos y sus líneas; el test de A que usa C no
    /// entra, y queda contado como omitido por test.
    #[test]
    fn usos_firmes_sin_test_con_peso_y_lineas() {
        let a1 = sym("a1", "usa_b", "function", "a/x.rs", 5);
        let b1 = sym("b1", "b", "function", "b/y.rs", 3);
        let c1 = sym("c1", "c", "function", "c/z.rs", 3);
        let prueba = sym("a2", "prueba", "function", "a/x.rs", 40);
        let graph = Graph {
            symbols: vec![a1, b1.clone(), c1.clone(), prueba],
            strong_edges: BTreeMap::from([
                ("a1".to_owned(), vec!["b1".to_owned()]),
                ("a2".to_owned(), vec!["c1".to_owned()]),
            ]),
            call_order: BTreeMap::from([
                (
                    "a1".to_owned(),
                    vec![(10, "b1".to_owned()), (20, "b1".to_owned()), (30, "b1".to_owned())],
                ),
                ("a2".to_owned(), vec![(44, "c1".to_owned())]),
            ]),
            ..Graph::default()
        };
        let es_test = |_: &str, _: u32, name: &str| name == "prueba";
        let d = build(
            &graph,
            &config(),
            &rank_de(&graph),
            &BTreeMap::new(),
            &BTreeSet::new(),
            es_test,
            None,
        );
        let ab = d
            .edges
            .iter()
            .find(|e| e.from == "A" && e.to == "B")
            .expect("A uses B");
        assert_eq!(ab.kind, EdgeKind::Uses);
        assert_eq!(ab.weight, 3);
        assert_eq!(ab.evidence, vec!["a/x.rs:10", "a/x.rs:20", "a/x.rs:30"]);
        assert!(!d.edges.iter().any(|e| e.from == "A" && e.to == "C"));
        assert_eq!(d.omitted_count(OmitReason::Test), 1);
        let _ = (b1, c1);
    }

    /// Candado (b): el trait declarado en A y su `impl` en B sale
    /// `implements`, nunca A `uses` B.
    #[test]
    fn trait_de_a_implementado_en_b_es_implements() {
        let rasgo = sym("t1", "Rasgo", "type", "a/t.rs", 2);
        let metodo = sym("m1", "metodo", "function", "b/i.rs", 7);
        let graph = Graph {
            symbols: vec![rasgo, metodo],
            strong_edges: BTreeMap::from([("t1".to_owned(), vec!["m1".to_owned()])]),
            call_order: BTreeMap::from([("t1".to_owned(), vec![(7, "m1".to_owned())])]),
            synthetic_call_order: BTreeMap::from([("t1".to_owned(), vec![(7, "m1".to_owned())])]),
            ..Graph::default()
        };
        let d = build(
            &graph,
            &config(),
            &rank_de(&graph),
            &BTreeMap::new(),
            &BTreeSet::new(),
            no_test,
            None,
        );
        assert_eq!(d.edges.len(), 1, "{d:?}");
        assert_eq!(d.edges[0].kind, EdgeKind::Implements);
        assert_eq!((d.edges[0].from.as_str(), d.edges[0].to.as_str()), ("A", "B"));
        assert_eq!(d.edges[0].evidence, vec!["b/i.rs:7"]);
    }

    /// Sin `--min-refs`, a lo más 3 aristas salientes por nodo (las más
    /// fuertes); lo cortado queda contado como omitido por umbral.
    #[test]
    fn umbral_por_defecto_deja_tres_salientes_por_nodo() {
        let mut symbols = vec![sym("a1", "usa", "function", "a/x.rs", 1)];
        let mut destinos: Vec<String> = Vec::new();
        let mut calls = Vec::new();
        for (i, (modulo, peso)) in [("B", 5), ("C", 4), ("D", 3), ("E", 2)].iter().enumerate() {
            let id = format!("t{i}");
            symbols.push(sym(&id, "t", "function", &format!("{}/y.rs", modulo.to_lowercase()), 2));
            destinos.push(id.clone());
            for l in 0..*peso {
                calls.push((10 + l, id.clone()));
            }
        }
        let mut strong = BTreeMap::new();
        strong.insert("a1".to_owned(), destinos);
        let graph = Graph {
            symbols,
            strong_edges: strong,
            call_order: BTreeMap::from([("a1".to_owned(), calls)]),
            ..Graph::default()
        };
        let d = build(
            &graph,
            &config(),
            &rank_de(&graph),
            &BTreeMap::new(),
            &BTreeSet::new(),
            no_test,
            None,
        );
        let salientes: Vec<&str> = d
            .edges
            .iter()
            .filter(|e| e.from == "A")
            .map(|e| e.to.as_str())
            .collect();
        assert_eq!(salientes, ["B", "C", "D"]);
        assert_eq!(d.omitted_count(OmitReason::Threshold), 1);
    }

    /// Con `--min-refs`, un nodo nunca pierde todas sus aristas: la más
    /// fuerte se restaura aunque no alcance el umbral.
    #[test]
    fn min_refs_nunca_deja_un_nodo_sin_aristas() {
        let graph = Graph {
            symbols: vec![
                sym("a1", "usa", "function", "a/x.rs", 1),
                sym("b1", "b", "function", "b/y.rs", 1),
            ],
            strong_edges: BTreeMap::from([("a1".to_owned(), vec!["b1".to_owned()])]),
            call_order: BTreeMap::from([("a1".to_owned(), vec![(9, "b1".to_owned())])]),
            ..Graph::default()
        };
        let d = build(
            &graph,
            &config(),
            &rank_de(&graph),
            &BTreeMap::new(),
            &BTreeSet::new(),
            no_test,
            Some(4),
        );
        assert_eq!(d.edges.len(), 1, "{d:?}");
        assert_eq!(d.omitted_count(OmitReason::Threshold), 0);
    }

    fn nodo_cmp(id: &str, mass_pct: f64, symbols: usize) -> DiagramNode {
        DiagramNode {
            id: id.to_owned(),
            name: id.to_owned(),
            mass_pct,
            symbols,
            files: vec![format!("{}/x.rs", id.to_lowercase())],
            sublabel: None,
        }
    }

    fn arco_cmp(from: &str, to: &str, weight: usize, evidence: &[&str]) -> DiagramEdge {
        DiagramEdge {
            from: from.to_owned(),
            to: to.to_owned(),
            kind: EdgeKind::Uses,
            weight,
            evidence: evidence.iter().map(|e| e.to_string()).collect(),
        }
    }

    fn diagrama_cmp(nodes: Vec<DiagramNode>, edges: Vec<DiagramEdge>) -> Diagram {
        Diagram {
            nodes,
            edges,
            omitted: Vec::new(),
        }
    }

    /// Candado (a): agregar A→C y borrar el único B→C da una flecha
    /// `added` y una `removed`, cada una con sus líneas de evidencia.
    #[test]
    fn compare_agregada_y_quitada_con_lineas() {
        let nodes = || {
            vec![
                nodo_cmp("A", 40.0, 3),
                nodo_cmp("B", 30.0, 2),
                nodo_cmp("C", 30.0, 2),
            ]
        };
        let before = diagrama_cmp(
            nodes(),
            vec![arco_cmp("B", "C", 1, &["b/y.rs:4"])],
        );
        let after = diagrama_cmp(
            nodes(),
            vec![arco_cmp("A", "C", 2, &["a/x.rs:9", "a/x.rs:12"])],
        );
        let d = compare(&before, &after, None, true, "HEAD~1");
        let added = d.edge_change("A", "C", EdgeKind::Uses).unwrap();
        assert_eq!(added.change, ChangeState::Added);
        assert_eq!((added.before_weight, added.after_weight), (0, 2));
        let removed = d.edge_change("B", "C", EdgeKind::Uses).unwrap();
        assert_eq!(removed.change, ChangeState::Removed);
        assert_eq!((removed.before_weight, removed.after_weight), (1, 0));
        let a_c = d
            .diagram
            .edges
            .iter()
            .find(|e| e.from == "A" && e.to == "C")
            .expect("la agregada se dibuja");
        assert_eq!(a_c.evidence, vec!["a/x.rs:9", "a/x.rs:12"]);
        let b_c = d
            .diagram
            .edges
            .iter()
            .find(|e| e.from == "B" && e.to == "C")
            .expect("la quitada se dibuja");
        assert_eq!(b_c.weight, 1);
        assert_eq!(b_c.evidence, vec!["b/y.rs:4"]);
        assert!(d.has_changes());
    }

    /// Candado (b): pasar de 7 a 8 usos con umbral 8 da `modified`,
    /// no `added`; y una modificada bajo el umbral en ambos lados
    /// también se muestra (el umbral no finge cambios).
    #[test]
    fn compare_modificada_no_agregada_con_umbral() {
        let nodos = || vec![nodo_cmp("A", 50.0, 2), nodo_cmp("B", 50.0, 2)];
        let before = diagrama_cmp(nodos(), vec![arco_cmp("A", "B", 7, &["a/x.rs:3"])]);
        let after = diagrama_cmp(nodos(), vec![arco_cmp("A", "B", 8, &["a/x.rs:3"])]);
        let d = compare(&before, &after, Some(8), true, "base");
        let c = d.edge_change("A", "B", EdgeKind::Uses).unwrap();
        assert_eq!(c.change, ChangeState::Modified);
        assert_eq!((c.before_weight, c.after_weight), (7, 8));
        assert_eq!(d.diagram.edges.len(), 1, "{d:?}");
        assert_eq!(d.diagram.omitted_count(OmitReason::Threshold), 0);

        let before = diagrama_cmp(nodos(), vec![arco_cmp("A", "B", 6, &[])]);
        let after = diagrama_cmp(nodos(), vec![arco_cmp("A", "B", 7, &[])]);
        let d = compare(&before, &after, Some(8), true, "base");
        assert_eq!(
            d.edge_change("A", "B", EdgeKind::Uses).unwrap().change,
            ChangeState::Modified
        );
        assert_eq!(d.diagram.edges.len(), 1, "la modificada bajo el umbral se dibuja");

        // Sin cambio de peso, el umbral no inventa nada: la flecha
        // sigue `unchanged` (y la restaura la regla de nunca dejar
        // un nodo sin salientes); la otra saliente sin cambios sí
        // queda omitida por umbral, sin fingir una baja.
        let nodos3 = || {
            vec![
                nodo_cmp("A", 40.0, 2),
                nodo_cmp("B", 30.0, 2),
                nodo_cmp("C", 30.0, 2),
            ]
        };
        let flechas = || {
            vec![
                arco_cmp("A", "B", 7, &[]),
                arco_cmp("A", "C", 6, &[]),
            ]
        };
        let before = diagrama_cmp(nodos3(), flechas());
        let after = diagrama_cmp(nodos3(), flechas());
        let d = compare(&before, &after, Some(8), true, "base");
        assert_eq!(
            d.edge_change("A", "B", EdgeKind::Uses).unwrap().change,
            ChangeState::Unchanged
        );
        assert_eq!(
            d.edge_change("A", "C", EdgeKind::Uses).unwrap().change,
            ChangeState::Unchanged
        );
        assert_eq!(d.diagram.edges.len(), 1, "la más fuerte se restaura: {d:?}");
        assert_eq!(d.diagram.omitted_count(OmitReason::Threshold), 1);
        assert!(!d.has_changes());
    }

    /// Nodos: agregado, quitado y modificado (misma config en ambos
    /// lados); la vista por omisión esconde lo no tocado y `--all`
    /// lo muestra, contando ambos.
    #[test]
    fn compare_nodos_y_vista_por_defecto() {
        let before = diagrama_cmp(
            vec![
                nodo_cmp("A", 30.0, 2),
                nodo_cmp("B", 30.0, 2),
                nodo_cmp("C", 15.0, 1),
                nodo_cmp("D", 15.0, 1),
                nodo_cmp("F", 10.0, 1),
            ],
            vec![
                arco_cmp("A", "B", 1, &[]),
                arco_cmp("C", "D", 1, &[]),
                arco_cmp("B", "F", 1, &[]),
            ],
        );
        let after = diagrama_cmp(
            vec![
                nodo_cmp("A", 30.0, 5),
                nodo_cmp("B", 30.0, 2),
                nodo_cmp("C", 15.0, 1),
                nodo_cmp("D", 15.0, 1),
                nodo_cmp("E", 10.0, 1),
            ],
            vec![
                arco_cmp("A", "B", 3, &[]),
                arco_cmp("C", "D", 1, &[]),
            ],
        );
        let d = compare(&before, &after, None, false, "base");
        assert_eq!(d.node_change("A"), Some(ChangeState::Modified));
        assert_eq!(d.node_change("B"), Some(ChangeState::Unchanged));
        assert_eq!(d.node_change("F"), Some(ChangeState::Removed));
        assert_eq!(d.node_change("E"), Some(ChangeState::Added));
        assert_eq!(d.node_change("C"), Some(ChangeState::Unchanged));
        let vistos: Vec<&str> = d.diagram.nodes.iter().map(|n| n.id.as_str()).collect();
        assert!(vistos.contains(&"A") && vistos.contains(&"B"), "{vistos:?}");
        assert!(vistos.contains(&"F"), "el módulo quitado se dibuja: {vistos:?}");
        assert!(!vistos.contains(&"C"), "lo no tocado queda fuera: {vistos:?}");
        assert!(!vistos.contains(&"D"), "lo no tocado queda fuera: {vistos:?}");
        assert_eq!(d.since.hidden_nodes, 2);
        assert_eq!(d.since.hidden_edges, 1, "la C→D sin tocar no se dibuja: {d:?}");
        assert_eq!(d.since.nodes_added, 1);
        assert_eq!(d.since.nodes_removed, 1);
        assert_eq!(d.since.nodes_modified, 1);
        assert_eq!(d.since.edges_modified, 1);
        assert_eq!(d.since.edges_removed, 1);

        let todo = compare(&before, &after, None, true, "base");
        assert_eq!(todo.diagram.nodes.len(), 6);
        assert_eq!(todo.since.hidden_nodes, 0);
        assert_eq!(todo.since.hidden_edges, 0);
    }
}
