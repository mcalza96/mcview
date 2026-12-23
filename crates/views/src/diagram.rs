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

/// The diagram over `graph`, grouped by `cfg`.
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

    // Threshold. `min_refs` is a weight floor; without it, at most
    // DEFAULT_MAX_OUTGOING outgoing edges per origin, strongest first.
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
    let orígenes: BTreeSet<String> = dropped.iter().map(|e| e.from.clone()).collect();
    let orígenes_kept: BTreeSet<String> = kept.iter().map(|e| e.from.clone()).collect();
    for node in orígenes.difference(&orígenes_kept) {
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
}
