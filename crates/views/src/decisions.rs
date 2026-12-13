//! The turn as a DECISION TREE (`views/decisions.py`, T-RUST-07C).
//!
//! Restricted to the route's subgraph before normalizing, over the
//! weave: node size is expected visits from the entry, the branch
//! label is the reference split at nodes that decide (never claimed
//! as a branch probability), proven forks come from
//! `markov::forks`, and linear chains collapse through the same
//! four cuts as `graph/blocks.py` (implemented here over the full
//! node dicts, because the block node keeps its head's fields).

use crate::atlas::{AtlasEdge, sort_rows};
use crate::route::{self, RouteOutcome};
use mcview_graph::markov;
use mcview_graph::weave::{Weave, SEP};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const MINIMO_ROTULO: f64 = 0.08;
const DECISIONS_THRESHOLD: f64 = 0.98;
const DAMPING: f64 = 0.85;

use crate::views::round_ndigits;

fn round_int(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// One node of the decision model (the Python dict, field for field).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    pub col: Option<usize>,
}

/// One edge of the decision model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ForkOptionOut {
    pub branch: String,
    pub targets: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ForkOut {
    pub name: String,
    pub conditional: String,
    pub runtime: Option<String>,
    pub options: Vec<ForkOptionOut>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BranchOut {
    pub to: String,
    pub p: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DecisionOut {
    pub name: String,
    pub loc: String,
    pub largest: i64,
    pub branches: Vec<BranchOut>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LevelModel {
    pub nodes: Vec<DecisionNode>,
    pub edges: Vec<DecisionEdge>,
    pub layers: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LevelsModel {
    pub module_: LevelModel,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DecisionsModel {
    pub project: String,
    #[serde(rename = "levels")]
    pub levels_: LevelsModel,
    pub symbols: usize,
    pub blocks: usize,
    pub forks: Vec<ForkOut>,
    pub decisions: Vec<DecisionOut>,
}

/// `decisions.build` outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum DecisionsOutcome {
    Error(String),
    Built(Box<DecisionsModel>),
}

// The `levels` wrapper serializes as {"module": {...}}: a struct with a
// renamed single field would put the key at the top level; Python's
// shape is {"module": {"nodes":…}}. Serialize manually via a helper
// type used only for output.
impl Serialize for LevelsModel {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(1))?;
        map.serialize_entry("module", &self.module_)?;
        map.end()
    }
}

impl<'de> Deserialize<'de> for LevelsModel {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let v = serde_json::Value::deserialize(deserializer)?;
        let m = v.get("module").ok_or_else(|| {
            serde::de::Error::custom("levels.module missing")
        })?;
        Ok(LevelsModel {
            module_: serde_json::from_value(m.clone()).map_err(serde::de::Error::custom)?,
        })
    }
}

fn depths(weave: &Weave, roots: &BTreeSet<String>) -> BTreeMap<String, i64> {
    let mut depth: BTreeMap<String, i64> =
        roots.iter().map(|r| (r.clone(), 0)).collect();
    let mut queue: VecDeque<String> = roots.iter().cloned().collect();
    while let Some(n) = queue.pop_front() {
        let d = depth[&n];
        if let Some(nexts) = weave.graph.strong_edges.get(&n) {
            for nxt in nexts {
                if !depth.contains_key(nxt) {
                    depth.insert(nxt.clone(), d + 1);
                    queue.push_back(nxt.clone());
                }
            }
        }
    }
    depth
}

/// `markov.annotate_with_runtime` over the ported forks: the runtime
/// string per fork (None when no observation was given).
fn annotate_runtime(
    forks: &[markov::Fork],
    obs: Option<&BTreeMap<String, i64>>,
) -> Vec<Option<String>> {
    let Some(obs) = obs else {
        return forks.iter().map(|_| None).collect();
    };
    forks
        .iter()
        .map(|b| {
            let mut with_: Vec<&str> = Vec::new();
            let mut without: Vec<&str> = Vec::new();
            for o in &b.options {
                let seen = o.targets.iter().filter(|t| obs.contains_key(*t)).count();
                if seen > 0 {
                    with_.push(&o.branch);
                } else {
                    without.push(&o.branch);
                }
            }
            let s = if !with_.is_empty() && without.is_empty() {
                format!("every branch happens ({})", with_.join(", "))
            } else if with_.len() == 1 && !without.is_empty() {
                format!(
                    "compatible with «{}»: its targets were seen running \
                     and those of {} were not",
                    with_[0],
                    without.join(", ")
                )
            } else if with_.is_empty() {
                "no branch observed — outside the measured window".to_owned()
            } else {
                format!(
                    "{} happen; no evidence for {}",
                    with_.join(", "),
                    without.join(", ")
                )
            };
            Some(s)
        })
        .collect()
}

/// `graph/blocks.py:condense` over decision nodes/edges.
fn condense(
    nodes: &[DecisionNode],
    edges: &[DecisionEdge],
    lane_of: &BTreeMap<String, String>,
    forking: &BTreeSet<String>,
) -> (Vec<DecisionNode>, Vec<DecisionEdge>) {
    let by_id: BTreeMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let lane = |id: &str| lane_of.get(id).cloned().unwrap_or_default();
    let mut out_edges: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut in_edges: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (ei, a) in edges.iter().enumerate() {
        if by_id.contains_key(a.origin.as_str()) && by_id.contains_key(a.target.as_str()) {
            out_edges.entry(a.origin.clone()).or_default().push(ei);
            in_edges.entry(a.target.clone()).or_default().push(ei);
        }
    }
    let cuts = |prev: &str, nxt: &str, edge: &DecisionEdge| -> bool {
        in_edges.get(nxt).map(|v| v.len()).unwrap_or(0) != 1
            || out_edges.get(prev).map(|v| v.len()).unwrap_or(0) != 1
            || forking.contains(prev)
            || edge.seam.unwrap_or(false)
            || lane(prev) != lane(nxt)
    };
    let mut heads: Vec<String> = Vec::new();
    for n in nodes {
        let inbound = in_edges.get(&n.id).cloned().unwrap_or_default();
        if inbound.len() != 1 || cuts(&edges[inbound[0]].origin, &n.id, &edges[inbound[0]]) {
            heads.push(n.id.clone());
        }
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut blocks: Vec<Vec<String>> = Vec::new();
    let mut of_block: BTreeMap<String, usize> = BTreeMap::new();
    for head in &heads {
        if seen.contains(head) {
            continue;
        }
        let mut chain: Vec<String> = vec![head.clone()];
        seen.insert(head.clone());
        let mut current = head.clone();
        while out_edges.get(&current).map(|v| v.len()).unwrap_or(0) == 1 {
            let a = &edges[out_edges[&current][0]];
            let nxt = a.target.clone();
            if seen.contains(&nxt) || cuts(&current, &nxt, a) {
                break;
            }
            seen.insert(nxt.clone());
            chain.push(nxt.clone());
            current = nxt;
        }
        let k = blocks.len();
        for i in &chain {
            of_block.insert(i.clone(), k);
        }
        blocks.push(chain);
    }
    for n in nodes {
        if !seen.contains(&n.id) {
            of_block.insert(n.id.clone(), blocks.len());
            blocks.push(vec![n.id.clone()]);
            seen.insert(n.id.clone());
        }
    }
    let mut out_nodes: Vec<DecisionNode> = Vec::new();
    for (k, members) in blocks.iter().enumerate() {
        let head = &nodes[by_id[members[0].as_str()]];
        let tail = &nodes[by_id[members[members.len() - 1].as_str()]];
        let mut n = head.clone();
        n.id = format!("block{k}");
        n.members = Some(members.clone());
        n.steps = Some(members.len());
        n.name = if members.len() == 1 {
            head.name.clone()
        } else {
            format!("{} → {}", head.name, tail.name)
        };
        n.pct = head.pct;
        n.lane = lane(&head.id.clone());
        n.collapsed = Some(members.len() > 1);
        out_nodes.push(n);
    }
    let mut weight: BTreeMap<(usize, usize), DecisionEdge> = BTreeMap::new();
    let mut weight_order: Vec<(usize, usize)> = Vec::new();
    for a in edges {
        let (Some(&i), Some(&j)) = (of_block.get(&a.origin), of_block.get(&a.target)) else {
            continue;
        };
        if i == j {
            continue;
        }
        let key = (i, j);
        match weight.get_mut(&key) {
            None => {
                weight_order.push(key);
                weight.insert(
                    key,
                    DecisionEdge {
                        origin: format!("block{i}"),
                        target: format!("block{j}"),
                        weight: a.weight,
                        seam: Some(a.seam.unwrap_or(false)),
                        p: a.p,
                    },
                );
            }
            Some(prev) => {
                prev.weight = prev.weight.max(a.weight);
                prev.seam = Some(prev.seam.unwrap_or(false) || a.seam.unwrap_or(false));
            }
        }
    }
    let out_edges_list: Vec<DecisionEdge> =
        weight_order.into_iter().map(|k| weight.remove(&k).expect("inserted")).collect();
    (out_nodes, out_edges_list)
}

/// `views/decisions.py:build` over the weave.
pub fn build(
    weave: &Weave,
    src: &str,
    dst: &str,
    statuses: &BTreeMap<String, String>,
    obs: Option<&BTreeMap<String, i64>>,
    collapse: bool,
) -> DecisionsOutcome {
    let r = match route::trace_weave(weave, src, dst) {
        RouteOutcome::Error(e) => return DecisionsOutcome::Error(e),
        RouteOutcome::Trace(r) => r,
    };
    let inside_set: BTreeSet<String> = r.inside.iter().cloned().collect();
    let origin_set: BTreeSet<String> = r.origin.iter().cloned().collect();
    let inside = &inside_set;
    let p = markov::transitions(&weave.graph, Some(inside), None);
    let visitas = markov::expected_visits(&p, &origin_set, DAMPING);
    let decide_list = markov::decisions(&p, &visitas, DECISIONS_THRESHOLD, 2);
    let decide: BTreeMap<String, markov::Decision> = decide_list
        .iter()
        .map(|d| (d.id.clone(), d.clone()))
        .collect();
    let bifurca = markov::forks(&weave.graph, Some(inside));
    let runtime_notes = annotate_runtime(&bifurca, obs);
    let ids_bifurca: BTreeSet<String> = bifurca.iter().map(|b| b.id.clone()).collect();

    let profundidad = depths(weave, &origin_set);
    let mas_honda = inside
        .iter()
        .map(|s| profundidad.get(s).copied().unwrap_or(0))
        .max()
        .unwrap_or(0);

    let sym_of = |sid: &str| weave.graph.symbols.get(sid);
    let total: f64 = visitas.values().sum();
    let total = if total == 0.0 { 1.0 } else { total };
    let mut nodes: Vec<DecisionNode> = Vec::new();
    for sid in inside.iter() {
        let Some(s) = sym_of(sid) else { continue };
        let lane = weave.cfg.module_of(&s.file);
        let vis = visitas.get(sid).copied().unwrap_or(0.0);
        let mut n = DecisionNode {
            id: sid.clone(),
            name: s.name.clone(),
            loc: s.loc(),
            parent: None,
            level: "symbol".to_owned(),
            pct: round_ndigits(vis / total * 100.0, 3),
            visitas: round_ndigits(vis, 4),
            status: statuses.get(sid).cloned().unwrap_or_default(),
            project: lane.split(SEP).next().unwrap_or("").to_owned(),
            lane: lane.clone(),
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
            col: None,
        };
        if lane.split(SEP).count() < 2 {
            n.project = String::new();
        }
        if origin_set.contains(sid) {
            n.entry = Some(true);
        }
        if ids_bifurca.contains(sid) {
            n.bifurca = Some(true);
        } else if let Some(d) = decide.get(sid) {
            n.decide = Some(round_ndigits(1.0 - d.largest, 3));
        }
        if let Some(obs) = obs {
            n.ejecutado = Some(obs.contains_key(sid));
        }
        nodes.push(n);
    }

    let mut edges: Vec<DecisionEdge> = Vec::new();
    for (a, b) in markov::seam_pairs(&weave.graph) {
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
            let mut e = DecisionEdge {
                origin: i.clone(),
                target: j.clone(),
                weight: round_int(prob * 10.0).max(1),
                seam: None,
                p: None,
            };
            if decide.contains_key(i) && *prob >= MINIMO_ROTULO {
                e.p = Some(round_int(prob * 100.0));
            }
            edges.push(e);
        }
    }

    // Wide layers split into sub-rows, order preserved.
    let ancho = ((nodes.len() as f64).sqrt().round_ties_even() as i64).max(4) as usize;
    let mut por_capa: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for (idx, n) in nodes.iter().enumerate() {
        por_capa.entry(n.layer).or_default().push(idx);
    }
    let mut nueva: i64 = 0;
    for (_c, idxs) in por_capa.iter_mut() {
        idxs.sort_by(|&a, &b| {
            nodes[b]
                .pct
                .partial_cmp(&nodes[a].pct)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| nodes[a].id.cmp(&nodes[b].id))
        });
        for (k, &idx) in idxs.iter().enumerate() {
            nodes[idx].layer = nueva + (k / ancho) as i64;
        }
        nueva += ((idxs.len() + ancho - 1) / ancho).max(1) as i64;
    }
    let mut depth_out: i64 = nueva - 1;

    let ids: BTreeSet<String> = nodes.iter().map(|n| n.id.clone()).collect();
    edges.retain(|a| ids.contains(&a.origin) && ids.contains(&a.target));

    let crudos = nodes.len();
    if collapse {
        let lane_map: BTreeMap<String, String> = nodes
            .iter()
            .map(|n| (n.id.clone(), n.lane.clone()))
            .collect();
        let (new_nodes, new_edges) = condense(&nodes, &edges, &lane_map, &ids_bifurca);
        nodes = new_nodes;
        edges = new_edges;
        let mut seen_layers: Vec<i64> = nodes.iter().map(|n| n.layer).collect();
        seen_layers.sort();
        seen_layers.dedup();
        let remap: BTreeMap<i64, i64> = seen_layers
            .iter()
            .enumerate()
            .map(|(k, c)| (*c, k as i64))
            .collect();
        for n in &mut nodes {
            n.layer = remap[&n.layer];
        }
        depth_out = seen_layers.len() as i64 - 1;
    }
    let pct: BTreeMap<String, f64> = nodes.iter().map(|n| (n.id.clone(), n.pct)).collect();
    let layers_of: BTreeMap<String, i64> =
        nodes.iter().map(|n| (n.id.clone(), n.layer)).collect();
    let atlas_edges: Vec<AtlasEdge> = edges
        .iter()
        .map(|e| AtlasEdge {
            origin: e.origin.clone(),
            target: e.target.clone(),
            weight: e.weight.max(0) as usize,
            seam: e.seam,
        })
        .collect();
    let col = sort_rows(&layers_of, &atlas_edges, &pct, 4);
    for n in &mut nodes {
        n.col = col.get(&n.id).copied();
    }

    let name_of = |sid: &str| {
        weave
            .graph
            .symbols
            .get(sid)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| sid.to_owned())
    };
    let forks_out: Vec<ForkOut> = bifurca
        .iter()
        .zip(runtime_notes.iter())
        .map(|(b, runtime)| ForkOut {
            name: name_of(&b.id),
            conditional: b.conditional.clone(),
            runtime: runtime.clone(),
            options: b
                .options
                .iter()
                .map(|o| ForkOptionOut {
                    branch: o.branch.clone(),
                    targets: o.targets.iter().map(|t| name_of(t)).collect(),
                })
                .collect(),
        })
        .collect();
    let mut decide_sorted: Vec<markov::Decision> = decide_list.clone();
    decide_sorted.sort_by(|a, b| {
        b.weight
            .partial_cmp(&a.weight)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let decisions_out: Vec<DecisionOut> = decide_sorted
        .iter()
        .take(12)
        .map(|d| DecisionOut {
            name: name_of(&d.id),
            loc: sym_of(&d.id).map(|s| s.loc()).unwrap_or_default(),
            largest: round_int(d.largest * 100.0),
            branches: d
                .branches
                .iter()
                .take(4)
                .map(|(j, prob)| BranchOut {
                    to: name_of(j),
                    p: round_int(prob * 100.0),
                })
                .collect(),
        })
        .collect();

    let layers = if depth_out < 0 { 0 } else { (depth_out + 1) as usize };
    let blocks_n = nodes.len();
    DecisionsOutcome::Built(Box::new(DecisionsModel {
        project: format!("decisions: {src} → {dst}"),
        levels_: LevelsModel {
            module_: LevelModel {
                nodes,
                edges,
                layers,
            },
        },
        symbols: crudos,
        blocks: blocks_n,
        forks: forks_out,
        decisions: decisions_out,
    }))
}

/// `views/decisions.py:report`.
pub fn report(m: &DecisionsOutcome) -> String {
    let m = match m {
        DecisionsOutcome::Error(e) => return format!("\n  {e}\n"),
        DecisionsOutcome::Built(m) => m,
    };
    let mut f: Vec<String> = vec![
        format!("\n  {}", m.project.to_uppercase()),
        format!(
            "  {} symbols → {} blocks (cadenas lineales colapsadas) · {} nodes where the flow splits\n",
            m.symbols,
            m.blocks,
            m.decisions.len()
        ),
        "  ⚠️ the number is the REFERENCE SPLIT, not a branch probability: the AST cannot".to_owned(),
        "  tell a call inside an `if` from the one on the next line. Two consecutive".to_owned(),
        "  calls give 50/50 and there is no choice at all. It ranks candidates; it does".to_owned(),
        "  not rule. SEAMS are left out of the computation — they are mentions of a".to_owned(),
        "  name, and with equal weight they manufactured a 50/50 that did not exist.\n".to_owned(),
    ];
    f.push(format!(
        "  ── PROVEN FORKS ── calls in different branches of the SAME condicional: {} ──",
        m.forks.len()
    ));
    if m.forks.is_empty() {
        f.push("     none. In this route static analysis cannot prove".to_owned());
        f.push("     a single choice: the ones that exist are made by the LLM or by the data.".to_owned());
    }
    for b in &m.forks {
        f.push(format!("     {}  —  {}", b.name, b.conditional));
        if let Some(rt) = &b.runtime {
            f.push(format!("        runtime: {rt}"));
        }
        for o in &b.options {
            let targets: Vec<&str> = o.targets.iter().map(String::as_str).take(4).collect();
            f.push(format!("        {:6} → {}", o.branch, targets.join(", ")));
        }
    }
    f.push("\n  ── candidates by reference split (NOT proven) ──".to_owned());
    for d in &m.decisions {
        f.push(format!("    {:32} {}", d.name, d.loc));
        for r in &d.branches {
            f.push(format!("       {:3}%  → {}", r.p, r.to));
        }
    }
    f.join("\n") + "\n"
}
