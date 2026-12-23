//! Atlas — the territory as a drawable model over the exported graph.
//!
//! Rust mirror of `views/atlas.py`. Depth from the roots, PageRank mass,
//! census status and unambiguous edges, aggregated module → file →
//! symbol with a computed layer/column layout (the renderer draws, it
//! does not decide). Parity notes, mirroring the Python on purpose:
//!
//! * group/edge accumulation follows the export's symbol order, and edge
//!   lists tie-break by that insertion order (Python's `sorted` is
//!   stable), so the model is byte-for-byte the oracle's;
//! * `layers` keeps the Python cycle rule exactly (re-entering a node in
//!   progress cuts at 0, and the memo is filled in sorted-id order);
//! * Python's `round(x, n)` is round-half-even on the decimal value, as
//!   in the heatmap's `deletion_risk`;
//! * `eje == "depth"`: the Python oracle reassigns its `depth` **variable**
//!   to an int inside the position loop and crashes (`'int' object has no
//!   attribute 'values'`) when building `max_depth`. This mirror keeps the
//!   depth map separate and computes the intended inversion — the only
//!   deliberate divergence, and only where the oracle cannot run at all.

use crate::config::ProjectConfig;
use crate::graph::{Graph, SymbolIndex};
use crate::heatmap::py_sum;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

pub const MODULO: &str = "module";
pub const ARCHIVO: &str = "file";
pub const SIMBOLO: &str = "symbol";

/// One or two references between modules is an accident, not a dependency.
pub const PESO_MINIMO: usize = 3;
/// What hangs from no root: the ABSENCE of a path, not a large depth.
pub const SUELTO: i64 = -1;
/// The node where the system stops resolving by call.
pub const DESPACHO: &str = "· dispatch ·";

/// Python `round(x, ndigits)`: round-half-even.
pub(crate) fn py_round(x: f64, ndigits: i32) -> f64 {
    let f = 10f64.powi(ndigits);
    (x * f).round_ties_even() / f
}

/// Minimum hops from a product root over the unambiguous graph (BFS).
/// Roots are seeded even when they name no symbol, as Python does.
pub fn depths(graph: &Graph, roots: &BTreeSet<String>) -> BTreeMap<String, i64> {
    let mut depth: BTreeMap<String, i64> = roots.iter().map(|r| (r.clone(), 0)).collect();
    let mut queue: VecDeque<String> = roots.iter().cloned().collect();
    while let Some(n) = queue.pop_front() {
        let d = depth[&n];
        if let Some(nexts) = graph.strong_edges.get(&n) {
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

/// One aggregated edge of the map. `seam` is present only on dispatch edges.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AtlasEdge {
    #[serde(rename = "from")]
    pub origin: String,
    #[serde(rename = "to")]
    pub target: String,
    pub weight: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seam: Option<bool>,
}

/// Dependency level: 0 is the plumbing, above it sits whoever uses it.
pub fn layers(ids: &[String], edges: &[AtlasEdge], min_weight: usize) -> BTreeMap<String, i64> {
    let mut output: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for e in edges {
        if e.weight >= min_weight {
            output
                .entry(e.origin.clone())
                .or_default()
                .insert(e.target.clone());
        }
    }
    fn level(
        x: &str,
        output: &BTreeMap<String, BTreeSet<String>>,
        memo: &mut BTreeMap<String, i64>,
        en_curso: &BTreeSet<String>,
    ) -> i64 {
        if let Some(&v) = memo.get(x) {
            return v;
        }
        if en_curso.contains(x) {
            return 0;
        }
        let mut inner = en_curso.clone();
        inner.insert(x.to_owned());
        let mut best = -1i64;
        if let Some(ys) = output.get(x) {
            for y in ys {
                let v = level(y, output, memo, &inner);
                if v > best {
                    best = v;
                }
            }
        }
        let v = best + 1;
        memo.insert(x.to_owned(), v);
        v
    }
    let mut memo: BTreeMap<String, i64> = BTreeMap::new();
    let mut sorted_ids: Vec<String> = ids.to_vec();
    sorted_ids.sort();
    for i in &sorted_ids {
        level(i, &output, &mut memo, &BTreeSet::new());
    }
    let crudo: BTreeMap<String, i64> = sorted_ids
        .iter()
        .filter_map(|i| memo.get(i).map(|v| (i.clone(), *v)))
        .collect();
    compact(&crudo, &output)
}

/// Same ordering, bounded width (Coffman-Graham idea): each node goes to
/// the lowest layer that respects its successors and still has room.
fn compact(
    crudo: &BTreeMap<String, i64>,
    output: &BTreeMap<String, BTreeSet<String>>,
) -> BTreeMap<String, i64> {
    if crudo.is_empty() {
        return BTreeMap::new();
    }
    // Python round() is banker's rounding.
    let ancho_max = ((crudo.len() as f64).sqrt().round_ties_even() as usize).max(3);
    let mut ocupacion: BTreeMap<usize, usize> = BTreeMap::new();
    let mut out: BTreeMap<String, i64> = BTreeMap::new();
    let mut order: Vec<&String> = crudo.keys().collect();
    order.sort_by(|a, b| crudo[*a].cmp(&crudo[*b]).then_with(|| a.cmp(b)));
    for i in order {
        let mut piso: i64 = output
            .get(i.as_str())
            .and_then(|succ| succ.iter().filter_map(|s| out.get(s).map(|v| *v + 1)).max())
            .unwrap_or(0);
        while ocupacion.get(&(piso as usize)).copied().unwrap_or(0) >= ancho_max {
            piso += 1;
        }
        out.insert(i.clone(), piso);
        *ocupacion.entry(piso as usize).or_default() += 1;
    }
    out
}

/// Horizontal position within each layer, by barycenter (4 passes).
pub fn sort_rows(
    levels_of: &BTreeMap<String, i64>,
    edges: &[AtlasEdge],
    pct: &BTreeMap<String, f64>,
    pasadas: usize,
) -> BTreeMap<String, usize> {
    let mut por_capa: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    for (i, n) in levels_of {
        por_capa.entry(*n).or_default().push(i.clone());
    }
    // Lookup-only maps: nothing here is ever iterated into the result.
    let pct_of: HashMap<&str, f64> = pct.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    let by_pct = |a: &String, b: &String| {
        pct_of
            .get(b.as_str())
            .copied()
            .unwrap_or(0.0)
            .partial_cmp(&pct_of.get(a.as_str()).copied().unwrap_or(0.0))
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.cmp(b))
    };
    for layer in por_capa.values_mut() {
        layer.sort_by(|a, b| by_pct(a, b));
    }

    // Borrowed ids: the adjacency never copies a symbol id.
    let mut neighbors: HashMap<&str, Vec<&str>> = HashMap::new();
    for e in edges {
        neighbors
            .entry(e.origin.as_str())
            .or_default()
            .push(e.target.as_str());
        neighbors
            .entry(e.target.as_str())
            .or_default()
            .push(e.origin.as_str());
    }

    let mut pos: HashMap<String, f64> = HashMap::new();
    for layer in por_capa.values() {
        for (k, i) in layer.iter().enumerate() {
            pos.insert(i.clone(), k as f64);
        }
    }
    for _ in 0..pasadas {
        for (n, layer) in por_capa.iter_mut() {
            let mut bari: HashMap<String, f64> = HashMap::new();
            for i in layer.iter() {
                // Same sequence as collecting a Vec and summing it, without
                // the per-node allocation and the double `pos` lookup.
                let (suma, cuenta) = match neighbors.get(i.as_str()) {
                    Some(ns) => {
                        let mut cuenta = 0usize;
                        let suma = py_sum(ns.iter().filter_map(|v| {
                            let p = pos.get(*v)?;
                            if levels_of.get(*v) == Some(n) {
                                return None;
                            }
                            cuenta += 1;
                            Some(*p)
                        }));
                        (suma, cuenta)
                    }
                    None => (0.0, 0),
                };
                let value = if cuenta == 0 {
                    pos[i.as_str()]
                } else {
                    // Small integral floats: compensation never changes the result,
                    // but sum() is sum() — mirrored for principle.
                    suma / cuenta as f64
                };
                bari.insert(i.clone(), value);
            }
            layer.sort_by(|a, b| {
                bari[a]
                    .partial_cmp(&bari[b])
                    .unwrap_or(Ordering::Equal)
                    .then_with(|| by_pct(a, b))
            });
            for (k, i) in layer.iter().enumerate() {
                pos.insert(i.clone(), k as f64);
            }
        }
    }
    pos.into_iter().map(|(i, p)| (i, p as usize)).collect()
}

// ------------------------------------------------------------------- model

/// The dispatch seam crossed by `from_surface`: door symbols reached by
/// call, and symbols reachable only because the agent chooses by name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Seam {
    pub puerta: BTreeSet<String>,
    pub via: BTreeSet<String>,
}

/// `atlas.from_surface` result: `(entries, reachable, error, seam)`.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceResult {
    pub entries: BTreeSet<String>,
    pub reachable: BTreeSet<String>,
    pub error: Option<String>,
    pub seam: Option<Seam>,
}

/// Where a user enters, and what opens up when the agent chooses by name.
pub fn from_surface(graph: &Graph, cfg: &ProjectConfig, surface: &str) -> SurfaceResult {
    let failure = |error: String| SurfaceResult {
        entries: BTreeSet::new(),
        reachable: BTreeSet::new(),
        error: Some(error),
        seam: None,
    };
    let targets = match cfg.surfaces.get(surface) {
        Some(t) if !t.is_empty() => t,
        _ => {
            let declared: Vec<&String> = cfg.surfaces.keys().collect();
            let list = if declared.is_empty() {
                "(none declared)".to_owned()
            } else {
                declared
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            return failure(format!("«{surface}» is not declared. Surfaces: {list}"));
        }
    };

    let mut entries: BTreeSet<String> = BTreeSet::new();
    for o in targets {
        match crate::sequence::resolve(graph, cfg, o) {
            Ok(ids) => entries.extend(ids),
            Err(err) => return failure(err),
        }
    }

    let mut reachable: BTreeSet<String> = depths(graph, &entries).into_keys().collect();
    let by_call = reachable.clone();

    // The seam is crossed only if it is DECLARED and the user REACHES the door.
    let mut puerta_ids: BTreeSet<String> = BTreeSet::new();
    let puerta = cfg.dispatch.get("at").filter(|s| !s.is_empty());
    let abre = cfg.dispatch.get("opens").cloned().unwrap_or_default();
    if puerta.is_some() && abre.starts_with("decorator:") {
        if let Ok(ids) = crate::sequence::resolve(graph, cfg, puerta.unwrap()) {
            let reached: BTreeSet<String> = ids.intersection(&reachable).cloned().collect();
            if !reached.is_empty() {
                puerta_ids = reached;
                let reason = abre.splitn(2, ':').nth(1).unwrap_or("");
                let tools: BTreeSet<String> = graph
                    .roots_by_reason
                    .get(reason)
                    .map(|v| v.iter().cloned().collect())
                    .unwrap_or_default();
                reachable.extend(depths(graph, &tools).into_keys());
                reachable.extend(tools);
            }
        }
    }

    let via: BTreeSet<String> = reachable.difference(&by_call).cloned().collect();
    SurfaceResult {
        entries,
        reachable,
        error: None,
        seam: Some(Seam {
            puerta: puerta_ids,
            via,
        }),
    }
}

/// One node of the map. Level-specific fields are absent (not zeroed)
/// exactly where Python pops them: symbol nodes carry no `symbols`,
/// `statuses`, `sueltos`, `level` or `loc`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AtlasNode {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbols: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub statuses: Option<BTreeMap<String, usize>>,
    /// Minimum member depth; `SUELTO` when no member hangs from a root.
    pub depth: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sueltos: Option<usize>,
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_despacho: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispatch: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<Vec<String>>,
    pub pct: f64,
    pub layer: i64,
    pub col: usize,
}

/// The nodes/edges of one level plus its layer count.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LevelData {
    pub nodes: Vec<AtlasNode>,
    pub edges: Vec<AtlasEdge>,
    pub layers: usize,
}

/// The three levels, in the Python build's insertion order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AtlasLevels {
    #[serde(rename = "module")]
    pub module_: LevelData,
    pub file: LevelData,
    pub symbol: LevelData,
}

/// The complete atlas model. The renderer computes nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AtlasModel {
    pub project: String,
    pub levels: AtlasLevels,
    pub max_depth: i64,
    pub sueltos: usize,
    pub symbols: usize,
}

struct LevelAcc {
    nodes: Vec<AtlasNode>,
    edges: Vec<AtlasEdge>,
    /// Mass aligned with `nodes` until `pct` replaces it (Python deletes it).
    masses: Vec<f64>,
}

fn key_of(
    level: &str,
    sid: &str,
    file: &str,
    cfg: &ProjectConfig,
    only: Option<&BTreeSet<String>>,
) -> Option<String> {
    match only {
        Some(only) if !only.contains(sid) => None,
        _ => Some(match level {
            MODULO => cfg.module_of(file),
            ARCHIVO => file.to_owned(),
            _ => sid.to_owned(),
        }),
    }
}

fn parent_of(level: &str, k: &str, cfg: &ProjectConfig, idx: &SymbolIndex) -> Option<String> {
    match level {
        MODULO => None,
        ARCHIVO => Some(cfg.module_of(k)),
        _ => idx.get(k).map(|s| s.file.clone()),
    }
}

fn aggregated_edges(
    graph: &Graph,
    idx: &SymbolIndex,
    cfg: &ProjectConfig,
    level: &str,
    only: Option<&BTreeSet<String>>,
    node_ids: &BTreeSet<String>,
) -> Vec<AtlasEdge> {
    let mut insertion: Vec<(String, String)> = Vec::new();
    let mut weight: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (o, ds) in &graph.strong_edges {
        let Some(so) = idx.get(o) else { continue };
        let Some(ko) = key_of(level, o, &so.file, cfg, only) else {
            continue;
        };
        for d in ds {
            let Some(sd) = idx.get(d) else { continue };
            let Some(kd) = key_of(level, d, &sd.file, cfg, only) else {
                continue;
            };
            if ko == kd || !node_ids.contains(&ko) || !node_ids.contains(&kd) {
                continue;
            }
            let pair = (ko.clone(), kd.clone());
            if !weight.contains_key(&pair) {
                insertion.push(pair.clone());
            }
            *weight.entry(pair).or_default() += 1;
        }
    }
    let mut edges: Vec<AtlasEdge> = insertion
        .into_iter()
        .map(|(a, b)| AtlasEdge {
            weight: weight[&(a.clone(), b.clone())],
            origin: a,
            target: b,
            seam: None,
        })
        .collect();
    // Python: sorted by -weight, stable (ties keep insertion order).
    edges.sort_by(|a, b| b.weight.cmp(&a.weight));
    edges
}

/// The complete model at all three levels: `atlas.build`.
///
/// `rank` is the heatmap ranking, `statuses` the census level per symbol,
/// `roots` the entries the depth is measured from, `only` an optional
/// surface slice, `seam` the dispatch seam from `from_surface`, and
/// `eje` the axis (`"layer"` default, `"depth"` for a route).
#[allow(clippy::too_many_arguments)]
pub fn build(
    graph: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    statuses: &BTreeMap<String, String>,
    roots: &BTreeSet<String>,
    only: Option<&BTreeSet<String>>,
    seam: Option<&Seam>,
    eje: &str,
) -> AtlasModel {
    build_inner(graph, cfg, rank, statuses, roots, only, seam, eje, None)
}

/// [`build`] with the module level's life colour taken from the module's
/// non-test symbols only (T-DIA-03): a product module whose tests are the
/// majority must not come out `ALIVE_NOT_PRODUCT` for its tests. Test
/// symbols still count in `symbols` and in the file level; the page reads
/// the excluded count as `symbols` minus the counted statuses. `None` in
/// the shared inner build is exactly [`build`], so existing models are
/// byte-identical.
#[allow(clippy::too_many_arguments)]
pub fn build_excluding_tests(
    graph: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    statuses: &BTreeMap<String, String>,
    roots: &BTreeSet<String>,
    only: Option<&BTreeSet<String>>,
    seam: Option<&Seam>,
    eje: &str,
    is_test: &dyn Fn(&str, u32, &str) -> bool,
) -> AtlasModel {
    build_inner(
        graph,
        cfg,
        rank,
        statuses,
        roots,
        only,
        seam,
        eje,
        Some(is_test),
    )
}

#[allow(clippy::too_many_arguments)]
fn build_inner(
    graph: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    statuses: &BTreeMap<String, String>,
    roots: &BTreeSet<String>,
    only: Option<&BTreeSet<String>>,
    seam: Option<&Seam>,
    eje: &str,
    es_test_modulo: Option<&dyn Fn(&str, u32, &str) -> bool>,
) -> AtlasModel {
    let sym_idx = graph.index();
    let mut depth_map = depths(graph, roots);
    if let Some(only) = only {
        depth_map.retain(|k, _| only.contains(k));
    }

    let level_names = [MODULO, ARCHIVO, SIMBOLO];
    let mut accs: Vec<LevelAcc> = Vec::new();
    for level in level_names {
        // _group + _close, in export symbol order (first-seen group order).
        let mut order: Vec<String> = Vec::new();
        let mut groups: BTreeMap<String, (f64, usize, Vec<i64>)> = BTreeMap::new();
        for s in &graph.symbols {
            let Some(k) = key_of(level, &s.id, &s.file, cfg, only) else {
                continue;
            };
            let e = groups.entry(k.clone()).or_insert_with(|| {
                order.push(k.clone());
                (0.0, 0, Vec::new())
            });
            e.0 += rank.get(&s.id).copied().unwrap_or(0.0);
            e.1 += 1;
            if let Some(&d) = depth_map.get(&s.id) {
                e.2.push(d);
            }
        }
        let mut nodes: Vec<AtlasNode> = Vec::new();
        let mut masses: Vec<f64> = Vec::new();
        for k in &order {
            let (mass, count, depths_list) = &groups[k];
            let is_symbol = level == SIMBOLO;
            nodes.push(AtlasNode {
                id: k.clone(),
                symbols: Some(*count),
                statuses: Some(BTreeMap::new()),
                depth: depths_list.iter().min().copied().unwrap_or(SUELTO),
                sueltos: Some(count - depths_list.len()),
                parent: parent_of(level, k, cfg, &sym_idx),
                level: Some(level.to_owned()),
                project: if k.contains('▸') {
                    Some(k.split('▸').next().unwrap_or("").to_owned())
                } else {
                    None
                },
                name: if is_symbol {
                    sym_idx.get(k).map(|s| s.name.clone()).unwrap_or_default()
                } else {
                    k.clone()
                },
                status: if is_symbol {
                    Some(statuses.get(k).cloned().unwrap_or_default())
                } else {
                    None
                },
                via_despacho: None,
                dispatch: None,
                hidden: None,
                pct: 0.0,
                layer: 0,
                col: 0,
            });
            masses.push(*mass);
        }
        let node_ids: BTreeSet<String> = order.iter().cloned().collect();
        let edges = aggregated_edges(graph, &sym_idx, cfg, level, only, &node_ids);
        accs.push(LevelAcc {
            nodes,
            edges,
            masses,
        });
    }

    // Status is aggregated upward from the symbols (file, then module).
    for (idx, level) in [(1usize, ARCHIVO), (0usize, MODULO)] {
        let mut count: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
        for s in &graph.symbols {
            if let Some(only) = only {
                if !only.contains(&s.id) {
                    continue;
                }
            }
            // T-DIA-03: only the module level's colour leaves tests out;
            // the file level above keeps every symbol counted.
            if level == MODULO {
                if let Some(es_test) = es_test_modulo {
                    if es_test(&s.file, s.line, &s.name) {
                        continue;
                    }
                }
            }
            let group = if level == ARCHIVO {
                s.file.clone()
            } else {
                cfg.module_of(&s.file)
            };
            let status = statuses.get(&s.id).cloned().unwrap_or_default();
            *count.entry(group).or_default().entry(status).or_default() += 1;
        }
        for node in &mut accs[idx].nodes {
            node.statuses = Some(count.get(&node.id).cloned().unwrap_or_default());
        }
    }

    // The DISPATCH node: a group reached only via the seam.
    if let Some(seam) = seam {
        if !seam.via.is_empty() {
            for (idx, level) in level_names.iter().enumerate() {
                let level = *level;
                let node_ids: BTreeSet<String> =
                    accs[idx].nodes.iter().map(|n| n.id.clone()).collect();
                let groups_of = |set: &BTreeSet<String>| -> BTreeSet<String> {
                    let mut out = BTreeSet::new();
                    for sid in set {
                        if let Some(s) = sym_idx.get(sid) {
                            if let Some(k) = key_of(level, sid, &s.file, cfg, only) {
                                if node_ids.contains(&k) {
                                    out.insert(k);
                                }
                            }
                        }
                    }
                    out
                };
                let puerta_groups = groups_of(&seam.puerta);
                let via_groups = groups_of(&seam.via);
                // A group also reached by call is NOT "via dispatch" (T-RUST-19CT):
                // one pass over the surface slice per level, then a set query per
                // group, instead of walking every symbol for every group.
                let reached_by_call: BTreeSet<String> = match only {
                    Some(only) => only
                        .iter()
                        .filter(|sid| !seam.via.contains(*sid))
                        .filter_map(|sid| {
                            sym_idx
                                .get(sid)
                                .and_then(|s| key_of(level, sid, &s.file, cfg, Some(only)))
                        })
                        .collect(),
                    None => BTreeSet::new(),
                };
                let mut solo_via: BTreeSet<String> = BTreeSet::new();
                for k in via_groups.difference(&puerta_groups) {
                    if !reached_by_call.contains(k) {
                        solo_via.insert(k.clone());
                    }
                }
                for node in &mut accs[idx].nodes {
                    if solo_via.contains(&node.id) {
                        node.via_despacho = Some(true);
                    }
                }
                if solo_via.is_empty() {
                    continue;
                }
                accs[idx].nodes.push(AtlasNode {
                    id: DESPACHO.to_owned(),
                    symbols: Some(seam.via.len()),
                    statuses: Some(BTreeMap::new()),
                    depth: SUELTO,
                    sueltos: Some(0),
                    parent: None,
                    level: Some(level.to_owned()),
                    project: None,
                    name: DESPACHO.to_owned(),
                    status: None,
                    via_despacho: None,
                    dispatch: Some(true),
                    hidden: Some(solo_via.iter().cloned().collect()),
                    pct: 0.0,
                    layer: 0,
                    col: 0,
                });
                accs[idx].masses.push(0.0);
                for k in &puerta_groups {
                    accs[idx].edges.push(AtlasEdge {
                        origin: k.clone(),
                        target: DESPACHO.to_owned(),
                        weight: 3,
                        seam: Some(true),
                    });
                }
                for k in &solo_via {
                    accs[idx].edges.push(AtlasEdge {
                        origin: DESPACHO.to_owned(),
                        target: k.clone(),
                        weight: 3,
                        seam: Some(true),
                    });
                }
            }
        }
    }

    // Mass → pct over the module level (the dispatch node carries 0.0).
    let total = {
        let t = py_sum(accs[0].masses.iter().copied());
        if t == 0.0 {
            1.0
        } else {
            t
        }
    };
    for acc in &mut accs {
        for (node, mass) in acc.nodes.iter_mut().zip(acc.masses.iter()) {
            node.pct = py_round(mass / total * 100.0, 3);
        }
    }

    // Position, computed here: the renderer draws and does not decide.
    let mut layers_count = [0usize; 3];
    for (idx, level) in level_names.iter().enumerate() {
        let level = *level;
        let ids: Vec<String> = accs[idx].nodes.iter().map(|n| n.id.clone()).collect();
        let pct_map: BTreeMap<String, f64> = accs[idx]
            .nodes
            .iter()
            .map(|n| (n.id.clone(), n.pct))
            .collect();
        let layer_map: BTreeMap<String, i64> = if eje == "depth" {
            // Kept separate from `depth_map` on purpose (module note).
            let top = accs[idx].nodes.iter().map(|n| n.depth).max().unwrap_or(0);
            accs[idx]
                .nodes
                .iter()
                .map(|n| (n.id.clone(), (top - n.depth.max(0)).max(0)))
                .collect()
        } else {
            let min_weight = if level == SIMBOLO { 1 } else { PESO_MINIMO };
            layers(&ids, &accs[idx].edges, min_weight)
        };
        let col_map = sort_rows(&layer_map, &accs[idx].edges, &pct_map, 4);
        for node in &mut accs[idx].nodes {
            node.layer = layer_map[&node.id];
            node.col = col_map[&node.id];
        }
        layers_count[idx] = (layer_map.values().max().copied().unwrap_or(0) as usize) + 1;
    }

    // A symbol is not an aggregate: drop the aggregate fields from symbols.
    for node in &mut accs[2].nodes {
        node.symbols = None;
        node.statuses = None;
        node.sueltos = None;
        node.level = None;
    }

    let into_level = |idx: usize, accs: &mut Vec<LevelAcc>| {
        let acc = std::mem::replace(
            &mut accs[idx],
            LevelAcc {
                nodes: Vec::new(),
                edges: Vec::new(),
                masses: Vec::new(),
            },
        );
        LevelData {
            nodes: acc.nodes,
            edges: acc.edges,
            layers: layers_count[idx],
        }
    };
    AtlasModel {
        project: cfg.name.clone(),
        levels: AtlasLevels {
            module_: into_level(0, &mut accs),
            file: into_level(1, &mut accs),
            symbol: into_level(2, &mut accs),
        },
        max_depth: depth_map.values().max().copied().unwrap_or(0),
        sueltos: graph
            .symbols
            .iter()
            .filter(|s| !depth_map.contains_key(&s.id))
            .count(),
        symbols: only.map(|o| o.len()).unwrap_or(graph.symbols.len()),
    }
}
