//! The turn as a DECISION TREE: where the system chooses, with the split
//! on each branch.
//!
//! Rust mirror of `views/decisions.py`. It composes, it does not
//! recompute: the route comes from `crate::route`, the depths and the
//! row layout from `crate::atlas`, and the Markov chain (`transitions`,
//! `expected_visits`, `decisions`, `forks`, `annotate_with_runtime`,
//! `seam_pairs`) and the block condensation (`condense`) come from the
//! graph crate by their API (T-RUST-05I, M-2) — none of that logic is
//! copied here.
//!
//! Scope notes vs the Python module, forced by the export shape:
//! - The Python input is a live weave (`weave.build` over loaded
//!   configs/factories). Here the weave arrives EXPORTED
//!   (`WeaveInput`: the prefixed exported graph, one `ProjectConfig`
//!   per label, and the applied seams), exactly as the fixture under
//!   `tests/golden/composed/` carries it. Building projects or weaving
//!   is not this module's job.
//! - `module_of` dispatches on the `label▸` prefix to that label's
//!   config, mirroring `weave._WeaveConfig.module_of`; an unknown label
//!   leaves the path untouched, as Python does.
//! - `project▸target` is resolved here, with that project's own config over
//!   its own symbols ([`WeaveInput::resolve`]); `--sequence --to` and
//!   `--route` take their route from the same place, so the same ends mean
//!   the same symbols with and without `--decisions`.
//! - The graph crate's helpers take its own `Graph`; the view built
//!   here carries exactly the fields they read (`symbols`, `weights`,
//!   `call_order`, `branches`, `seams` from the applied seams), the
//!   same adaptation `locks` already uses for `contracts::verify`.
//!   Seams stay OUT of the transition matrix (the graph crate reads
//!   them off the graph) and are drawn as edges with no probability.
//! - `blocks::condense` returns the reduced node/edge shape; the full
//!   node dict Python inherits from the block head is rebuilt here
//!   from the head's own node plus the block fields, and the block
//!   edges regain their integer `weight`/`p` (every input weight is
//!   an integer-valued float, exactly representable).

use crate::atlas::{depths, py_round, sort_rows, AtlasEdge};
use crate::display::display;
use crate::config::ProjectConfig;
use crate::graph::{Graph, Symbol};
use crate::route::{RouteOutcome, RouteSeam, SEP};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Below this the branch is an exception, not a decision.
pub const MINIMO_ROTULO: f64 = 0.08;

/// The exported weave: prefixed graph + per-label configs + seams.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WeaveInput {
    pub graph: Graph,
    #[serde(default)]
    pub cfgs: BTreeMap<String, ProjectConfig>,
    #[serde(default)]
    pub applied_seams: Vec<RouteSeam>,
}

impl WeaveInput {
    /// `weave.cfg.module_of`: dispatch on the prefix before `▸`.
    pub fn module_of(&self, file: &str) -> String {
        let (label, rest) = match file.split_once(SEP) {
            Some((label, rest)) => (label, rest),
            None => (file, ""),
        };
        match self.cfgs.get(label) {
            Some(cfg) => format!("{label}{SEP}{}", cfg.module_of(rest)),
            None => file.to_string(),
        }
    }

    /// `project▸target` → prefixed symbol ids. The target is resolved by the
    /// resolver every single-project view uses, so it accepts the same forms.
    pub fn resolve(&self, target: &str) -> Result<BTreeSet<String>, String> {
        let end = target
            .split_once(SEP)
            .and_then(|(label, rest)| Some((label, rest, self.cfgs.get(label)?)));
        let Some((label, rest, cfg)) = end else {
            let names: Vec<&str> = self.cfgs.keys().map(String::as_str).collect();
            return Err(format!(
                "«{target}» must be «project{SEP}target». Projects: {}",
                names.join(", ")
            ));
        };
        let prefix = format!("{label}{SEP}");
        // The resolver reads only the symbols: the project's, unprefixed.
        let project = Graph {
            symbols: self
                .graph
                .symbols
                .iter()
                .filter_map(|s| {
                    Some(Symbol {
                        id: s.id.strip_prefix(&prefix)?.to_owned(),
                        file: s.file.strip_prefix(&prefix)?.to_owned(),
                        ..s.clone()
                    })
                })
                .collect(),
            ..Graph::default()
        };
        let ids = crate::locks::resolve_target(&project, cfg, rest)?;
        Ok(ids.iter().map(|id| format!("{prefix}{id}")).collect())
    }

    /// The route between two `project▸target` ends, with the seams it crosses.
    pub fn route(&self, src: &str, dst: &str) -> RouteOutcome {
        let ends = self
            .resolve(src)
            .and_then(|origin| Ok((origin, self.resolve(dst)?)));
        match ends {
            Ok((origin, sink)) => crate::route::trace(
                &self.graph,
                (src, &origin),
                (dst, &sink),
                &self.applied_seams,
            ),
            Err(e) => RouteOutcome::Error(e),
        }
    }

    /// The graph-crate view carrying only what markov reads.
    fn markov_graph(&self) -> mcview_graph::Graph {
        let mut g = mcview_graph::Graph::default();
        for s in &self.graph.symbols {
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
        for w in &self.graph.weights {
            *g.weights
                .entry((w.origin.clone(), w.target.clone()))
                .or_insert(0.0) += w.weight;
        }
        for (o, calls) in &self.graph.call_order {
            g.call_order.insert(
                o.clone(),
                calls
                    .iter()
                    .map(|(ln, d)| (*ln as i64, d.clone()))
                    .collect(),
            );
        }
        g.branches = self.graph.branches.clone();
        g.seams = self
            .applied_seams
            .iter()
            .map(|c| (c.from.clone(), c.to.clone()))
            .collect();
        g
    }
}

/// One node of the decision model. Optional keys appear exactly where
/// Python sets them: `entry`/`bifurca`/`decide`/`ejecutado` on the
/// pre-collapse node (inherited by the block head after condensing),
/// `members`/`steps`/`collapsed` (and `cycle` on pure cycles) only on
/// condensed blocks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionNode {
    pub id: String,
    pub name: String,
    pub loc: String,
    pub parent: Option<String>,
    pub level: String,
    pub pct: f64,
    pub visitas: f64,
    pub status: String,
    pub project: String,
    pub lane: String,
    pub layer: i64,
    pub symbols: usize,
    pub statuses: BTreeMap<String, usize>,
    pub sueltos: usize,
    pub depth: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bifurca: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decide: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ejecutado: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub members: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapsed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cycle: Option<bool>,
    pub col: usize,
}

/// One edge: `seam` is present on drawn seams, absent on plain calls
/// before condensing, and always present after it (Python's condense
/// writes it unconditionally). `p` is the reference-split percentage,
/// labelled only at deciding nodes at or above `MINIMO_ROTULO`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionEdge {
    #[serde(rename = "from")]
    pub origin: String,
    #[serde(rename = "to")]
    pub target: String,
    pub weight: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seam: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p: Option<i64>,
}

/// The module level of the decision model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionLevel {
    pub nodes: Vec<DecisionNode>,
    pub edges: Vec<DecisionEdge>,
    pub layers: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionLevels {
    #[serde(rename = "module")]
    pub module_: DecisionLevel,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionForkOption {
    pub branch: String,
    pub targets: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionFork {
    pub name: String,
    pub conditional: String,
    /// Always present, as Python's `b.get("runtime")`: null when the
    /// forks were never annotated with runtime observations.
    pub runtime: Option<String>,
    pub options: Vec<DecisionForkOption>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionBranch {
    pub to: String,
    pub p: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionEntry {
    pub name: String,
    pub loc: String,
    pub largest: i64,
    pub branches: Vec<DecisionBranch>,
}

/// The complete decision model (`decisions.build` on success).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionsModel {
    pub project: String,
    pub levels: DecisionLevels,
    pub symbols: usize,
    pub blocks: usize,
    pub forks: Vec<DecisionFork>,
    pub decisions: Vec<DecisionEntry>,
}

/// `build`'s result: what Python returns as one dict, split by outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum DecisionsOutcome {
    Error(String),
    Model(DecisionsModel),
}

/// Python `round(x)` without ndigits: round-half-even to an integer.
fn round_int(x: f64) -> i64 {
    x.round_ties_even() as i64
}

fn symbol_of<'a>(idx: &crate::graph::SymbolIndex<'a>, sid: &str) -> &'a crate::graph::Symbol {
    idx.get(sid)
        .unwrap_or_else(|| panic!("decisions: unknown symbol id {sid:?} (Python raises KeyError)"))
}

/// `decisions.build`: route + Markov over the route's subgraph, proven
/// forks, block condensation, and the layout the renderer draws.
pub fn build(
    weave: &WeaveInput,
    src: &str,
    dst: &str,
    statuses: &BTreeMap<String, String>,
    obs: Option<&BTreeMap<String, i64>>,
    collapse: bool,
) -> DecisionsOutcome {
    let r = match weave.route(src, dst) {
        RouteOutcome::Error(e) => return DecisionsOutcome::Error(e),
        RouteOutcome::Trace(r) => r,
    };
    let inside: BTreeSet<String> = r.inside.iter().cloned().collect();
    let origin: BTreeSet<String> = r.origin.iter().cloned().collect();
    let sym_idx = weave.graph.index();

    let g = weave.markov_graph();
    let p = mcview_graph::markov::transitions(&g, Some(&inside), None);
    let visitas = mcview_graph::markov::expected_visits(&p, &origin, 0.85);
    let decide_list = mcview_graph::markov::decisions(&p, &visitas, 0.98, 2);
    let decide: BTreeMap<String, mcview_graph::markov::Decision> = decide_list
        .iter()
        .map(|d| (d.id.clone(), d.clone()))
        .collect();
    let mut bifurca = mcview_graph::markov::forks(&g, Some(&inside));
    if let Some(obs) = obs {
        mcview_graph::markov::annotate_with_runtime(&mut bifurca, obs);
    }
    let ids_bifurca: BTreeSet<String> = bifurca.iter().map(|b| b.id.clone()).collect();

    let profundidad = depths(&weave.graph, &origin);
    let mas_honda = inside
        .iter()
        .map(|s| profundidad.get(s).copied().unwrap_or(0))
        .max()
        .unwrap_or(0);

    let mut nodes: Vec<DecisionNode> = Vec::new();
    let total: f64 = visitas.values().sum::<f64>();
    let total = if total == 0.0 { 1.0 } else { total };
    for sid in &inside {
        let s = symbol_of(&sym_idx, sid);
        let lane = weave.module_of(&s.file);
        let v = visitas.get(sid).copied().unwrap_or(0.0);
        let mut n = DecisionNode {
            id: sid.clone(),
            name: s.name.clone(),
            loc: s.loc(),
            parent: None,
            level: "symbol".to_string(),
            pct: py_round(v / total * 100.0, 3),
            visitas: py_round(v, 4),
            status: statuses.get(sid).cloned().unwrap_or_default(),
            project: if lane.contains(SEP) {
                lane.split(SEP).next().unwrap_or("").to_string()
            } else {
                String::new()
            },
            lane,
            layer: (mas_honda - profundidad.get(sid).copied().unwrap_or(mas_honda)).max(0),
            symbols: 1,
            statuses: BTreeMap::new(),
            sueltos: 0,
            depth: profundidad.get(sid).copied().unwrap_or(-1),
            entry: None,
            bifurca: None,
            decide: None,
            ejecutado: None,
            members: None,
            steps: None,
            collapsed: None,
            cycle: None,
            col: 0,
        };
        if origin.contains(sid) {
            n.entry = Some(true);
        }
        if ids_bifurca.contains(sid) {
            n.bifurca = Some(true);
        } else if let Some(d) = decide.get(sid) {
            n.decide = Some(py_round(1.0 - d.largest, 3));
        }
        if obs.is_some() {
            n.ejecutado = Some(obs.is_some_and(|o| o.contains_key(sid)));
        }
        nodes.push(n);
    }

    // Seams are drawn but carry no probability: excluded from `p`
    // above by the graph crate, listed here off the applied pairs.
    let mut edges: Vec<DecisionEdge> = Vec::new();
    for (a, b) in mcview_graph::markov::seam_pairs(&g) {
        if inside.contains(&a) && inside.contains(&b) {
            edges.push(DecisionEdge {
                origin: a,
                target: b,
                weight: 3,
                seam: Some(true),
                p: None,
            });
        }
    }
    for (i, branches) in &p {
        for (j, prob) in branches {
            let mut a = DecisionEdge {
                origin: i.clone(),
                target: j.clone(),
                weight: round_int(prob * 10.0).max(1),
                seam: None,
                p: None,
            };
            if decide.contains_key(i) && *prob >= MINIMO_ROTULO {
                a.p = Some(round_int(prob * 100.0));
            }
            edges.push(a);
        }
    }

    // Wide layers split into sub-rows (depth still rules; the nodes
    // are only stacked inside their layer, ordered by pct then id).
    let ancho = (((nodes.len() as f64).sqrt()).round_ties_even() as usize).max(4);
    let mut por_capa: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for (idx, n) in nodes.iter().enumerate() {
        por_capa.entry(n.layer).or_default().push(idx);
    }
    let mut nueva: i64 = 0;
    for (_c, idxs) in &por_capa {
        let mut row = idxs.clone();
        row.sort_by(|&a, &b| {
            nodes[b]
                .pct
                .partial_cmp(&nodes[a].pct)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| nodes[a].id.cmp(&nodes[b].id))
        });
        for (k, &idx) in row.iter().enumerate() {
            nodes[idx].layer = nueva + (k / ancho) as i64;
        }
        nueva += row.len().div_ceil(ancho) as i64;
    }
    let mut depth = nueva - 1;

    let ids: BTreeSet<String> = nodes.iter().map(|n| n.id.clone()).collect();
    edges.retain(|a| ids.contains(&a.origin) && ids.contains(&a.target));

    let crudos = nodes.len();
    if collapse {
        let lane_of: BTreeMap<String, String> = nodes
            .iter()
            .map(|n| (n.id.clone(), n.lane.clone()))
            .collect();
        let bnodes: Vec<mcview_graph::blocks::Node> = nodes
            .iter()
            .map(|n| mcview_graph::blocks::Node {
                id: n.id.clone(),
                name: n.name.clone(),
                pct: n.pct,
            })
            .collect();
        let bedges: Vec<mcview_graph::blocks::Edge> = edges
            .iter()
            .map(|a| mcview_graph::blocks::Edge {
                from: a.origin.clone(),
                to: a.target.clone(),
                weight: a.weight as f64,
                seam: a.seam.unwrap_or(false),
                p: a.p.map(|v| v as f64),
            })
            .collect();
        let (blocks, block_edges) =
            mcview_graph::blocks::condense(&bnodes, &bedges, &lane_of, &ids_bifurca);
        let head_of: BTreeMap<String, DecisionNode> =
            nodes.iter().map(|n| (n.id.clone(), n.clone())).collect();
        let mut out_nodes: Vec<DecisionNode> = Vec::new();
        for b in &blocks {
            let head = &head_of[&b.members[0]];
            let mut n = head.clone();
            n.id = b.id.clone();
            n.name = b.name.clone();
            n.members = Some(b.members.clone());
            n.steps = Some(b.steps);
            n.pct = b.pct;
            n.lane = b.lane.clone();
            n.collapsed = Some(b.collapsed);
            n.cycle = if b.cycle { Some(true) } else { None };
            out_nodes.push(n);
        }
        nodes = out_nodes;
        edges = block_edges
            .iter()
            .map(|a| DecisionEdge {
                origin: a.from.clone(),
                target: a.to.clone(),
                weight: a.weight as i64,
                seam: Some(a.seam),
                p: a.p.map(|v| v as i64),
            })
            .collect();
        // Layers recomputed over the blocks: the head's layer was
        // the sub-row one; gaps close by remapping the survivors.
        let vistos: Vec<i64> = {
            let mut v: Vec<i64> = nodes.iter().map(|n| n.layer).collect();
            v.sort();
            v.dedup();
            v
        };
        let remap: BTreeMap<i64, i64> = vistos
            .iter()
            .enumerate()
            .map(|(k, c)| (*c, k as i64))
            .collect();
        for n in &mut nodes {
            n.layer = remap[&n.layer];
        }
        depth = vistos.len() as i64 - 1;
    }

    let pct: BTreeMap<String, f64> = nodes.iter().map(|n| (n.id.clone(), n.pct)).collect();
    let levels_of: BTreeMap<String, i64> = nodes.iter().map(|n| (n.id.clone(), n.layer)).collect();
    let atlas_edges: Vec<AtlasEdge> = edges
        .iter()
        .map(|a| AtlasEdge {
            origin: a.origin.clone(),
            target: a.target.clone(),
            weight: a.weight.max(0) as usize,
            seam: None,
        })
        .collect();
    let col = sort_rows(&levels_of, &atlas_edges, &pct, 4);
    for n in &mut nodes {
        n.col = col[&n.id];
    }

    let blocks_count = nodes.len();
    DecisionsOutcome::Model(DecisionsModel {
        project: format!("decisions: {src} → {dst}"),
        levels: DecisionLevels {
            module_: DecisionLevel {
                nodes,
                edges,
                layers: depth + 1,
            },
        },
        symbols: crudos,
        blocks: blocks_count,
        forks: bifurca
            .iter()
            .map(|b| DecisionFork {
                name: symbol_of(&sym_idx, &b.id).name.clone(),
                conditional: b.conditional.clone(),
                runtime: b.runtime.clone(),
                options: b
                    .options
                    .iter()
                    .map(|o| DecisionForkOption {
                        branch: o.branch.clone(),
                        targets: o
                            .targets
                            .iter()
                            .map(|d| symbol_of(&sym_idx, d).name.clone())
                            .collect(),
                    })
                    .collect(),
            })
            .collect(),
        decisions: decide_list
            .iter()
            .take(12)
            .map(|d| DecisionEntry {
                name: symbol_of(&sym_idx, &d.id).name.clone(),
                loc: symbol_of(&sym_idx, &d.id).loc(),
                largest: round_int(d.largest * 100.0),
                branches: d
                    .branches
                    .iter()
                    .take(4)
                    .map(|(j, prob)| DecisionBranch {
                        to: symbol_of(&sym_idx, j).name.clone(),
                        p: round_int(prob * 100.0),
                    })
                    .collect(),
            })
            .collect(),
    })
}

/// Python `f"{s:<width}"` (pads by code points).
fn pad_right(s: &str, width: usize) -> String {
    let n = s.chars().count();
    if n < width {
        format!("{s}{}", " ".repeat(width - n))
    } else {
        s.to_string()
    }
}

/// `decisions.report`: the model as text, byte for byte.
pub fn report(outcome: &DecisionsOutcome) -> String {
    let m = match outcome {
        DecisionsOutcome::Error(e) => return format!("\n  {}\n", crate::display_message(e)),
        DecisionsOutcome::Model(m) => m,
    };
    let mut f: Vec<String> = vec![
        format!("\n  {}", display(&m.project.to_uppercase())),
        format!(
            "  {} symbols → {} blocks (cadenas lineales colapsadas) · {} nodes where the flow splits\n",
            m.symbols,
            m.blocks,
            m.decisions.len()
        ),
        "  ⚠️ the number is the REFERENCE SPLIT, not a branch probability: the AST cannot"
            .to_string(),
        "  tell a call inside an `if` from the one on the next line. Two consecutive".to_string(),
        "  calls give 50/50 and there is no choice at all. It ranks candidates; it does"
            .to_string(),
        "  not rule. SEAMS are left out of the computation — they are mentions of a".to_string(),
        "  name, and with equal weight they manufactured a 50/50 that did not exist.\n".to_string(),
    ];
    f.push(format!(
        "  ── PROVEN FORKS ── calls in different branches of the SAME condicional: {} ──",
        m.forks.len()
    ));
    if m.forks.is_empty() {
        f.push("     none. In this route static analysis cannot prove".to_string());
        f.push(
            "     a single choice: the ones that exist are made by the LLM or by the data."
                .to_string(),
        );
    }
    for b in &m.forks {
        f.push(format!(
            "     {}  —  {}",
            display(&b.name),
            display(&b.conditional)
        ));
        if let Some(runtime) = &b.runtime {
            f.push(format!("        runtime: {}", display(runtime)));
        }
        for o in &b.options {
            let targets: Vec<String> = o.targets.iter().take(4).map(|x| display(x)).collect();
            f.push(format!(
                "        {} → {}",
                pad_right(&display(&o.branch), 6),
                targets.join(", ")
            ));
        }
    }
    f.push("\n  ── candidates by reference split (NOT proven) ──".to_string());
    for d in &m.decisions {
        f.push(format!(
            "    {} {}",
            pad_right(&display(&d.name), 32),
            display(&d.loc)
        ));
        for r in &d.branches {
            f.push(format!("       {:3}%  → {}", r.p, display(&r.to)));
        }
    }
    f.join("\n") + "\n"
}
