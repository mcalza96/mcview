//! The whole workspace (`views/workshop.py`, T-RUST-07C): every
//! project's module level and the seams joining them, as one model.
//!
//! Pure over per-project inputs (the same pattern as
//! `seams::workspace_catalogs`): building a project from disk stays
//! with the caller (the index), this module only combines.
//! Deduplication by root — the label declaring the most seams wins —
//! so two configs over the same tree never draw the same code twice.

use crate::atlas::{self, AtlasEdge};
use crate::config::ProjectConfig;
use crate::graph::Graph;
use crate::seams::Catalog;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const CALL_KINDS: [&str; 2] = ["path", "tool"];

/// One project ready to combine.
pub struct WorkshopProject {
    /// Physical root (dedup key; two labels over one tree are one code).
    pub root: String,
    /// Declared `[seams]` table size (dedup criterion).
    pub seams_len: usize,
    pub graph: Graph,
    pub cfg: ProjectConfig,
    pub rank: BTreeMap<String, f64>,
    pub statuses: BTreeMap<String, String>,
    pub roots: BTreeSet<String>,
    pub catalog: Catalog,
}

fn is_product_loc(cfg: &ProjectConfig, loc: &str) -> bool {
    let rel = loc.split(':').next().unwrap_or(loc);
    cfg.area_of(rel) == "core"
        && !rel.starts_with("tests/")
        && !rel.starts_with("test/")
        && !rel.starts_with("scripts/")
}

fn module_of_loc(cfg: &ProjectConfig, loc: &str) -> String {
    cfg.module_of(loc.split(':').next().unwrap_or(loc))
}

/// `workshop.combine` over `{label: project}` inputs; returns the
/// model as a JSON value in Python's key order (project, workspace,
/// levels, seams, shared_resources, symbols).
pub fn combine(projects: &BTreeMap<String, WorkshopProject>) -> Value {
    // Dedup by root: most seams declared wins, label breaks the tie.
    let mut by_winner: Vec<&String> = projects.keys().collect();
    by_winner.sort_by(|a, b| {
        projects[*b]
            .seams_len
            .cmp(&projects[*a].seams_len)
            .then_with(|| a.cmp(b))
    });
    let mut seen_roots: BTreeSet<&str> = BTreeSet::new();
    let mut kept: Vec<String> = Vec::new();
    for label in by_winner {
        if seen_roots.insert(projects[label].root.as_str()) {
            kept.push(label.clone());
        }
    }
    kept.sort();
    let kept_set: BTreeSet<&str> = kept.iter().map(String::as_str).collect();

    let mut nodes: Vec<Value> = Vec::new();
    let mut edges: Vec<AtlasEdge> = Vec::new();
    let mut catalogs: BTreeMap<String, Catalog> = BTreeMap::new();
    for (label, p) in projects {
        if !kept_set.contains(label.as_str()) {
            continue;
        }
        let model = atlas::build(
            &p.graph,
            &p.cfg,
            &p.rank,
            &p.statuses,
            &p.roots,
            None,
            None,
            "layer",
        );
        let level = &model.levels.module_;
        for n in &level.nodes {
            let mut v = serde_json::to_value(n).expect("atlas node serializes");
            if let Value::Object(obj) = &mut v {
                obj.insert(
                    "id".to_owned(),
                    Value::String(format!("{label}▸{}", n.id)),
                );
                obj.insert("project".to_owned(), Value::String(label.clone()));
            }
            nodes.push(v);
        }
        for a in &level.edges {
            edges.push(AtlasEdge {
                origin: format!("{label}▸{}", a.origin),
                target: format!("{label}▸{}", a.target),
                weight: a.weight,
                seam: None,
            });
        }
        catalogs.insert(label.clone(), p.catalog.clone());
    }

    // Seams: a consumer literal another project exports.
    let mut crossings: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (consumer, cat) in &catalogs {
        let Some(cfg_c) = projects.get(consumer).map(|p| &p.cfg) else {
            continue;
        };
        for kind in CALL_KINDS {
            let Some(consumes) = cat.consumes.get(kind) else {
                continue;
            };
            for (literal, locs) in consumes {
                for (producer, other) in &catalogs {
                    if producer == consumer {
                        continue;
                    }
                    let Some(target_node) = other
                        .exports
                        .get(kind)
                        .and_then(|m| m.get(literal))
                    else {
                        continue;
                    };
                    let Some(cfg_p) = projects.get(producer).map(|p| &p.cfg) else {
                        continue;
                    };
                    for lc in locs.iter().filter(|x| is_product_loc(cfg_c, x)) {
                        for ld in target_node.iter().filter(|y| is_product_loc(cfg_p, y)) {
                            let a = format!("{consumer}▸{}", module_of_loc(cfg_c, lc));
                            let b = format!("{producer}▸{}", module_of_loc(cfg_p, ld));
                            *crossings.entry((a, b)).or_insert(0) += 1;
                        }
                    }
                }
            }
        }
    }

    let ids: BTreeSet<String> = nodes
        .iter()
        .filter_map(|n| n.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect();
    let mut edge_values: Vec<Value> = Vec::new();
    let mut seam_edges: Vec<AtlasEdge> = Vec::new();
    for e in &edges {
        let mut obj = Map::new();
        obj.insert("from".to_owned(), Value::String(e.origin.clone()));
        obj.insert("to".to_owned(), Value::String(e.target.clone()));
        obj.insert("weight".to_owned(), serde_json::json!(e.weight));
        edge_values.push(Value::Object(obj));
    }
    let mut ordered_crossings: Vec<((String, String), usize)> =
        crossings.iter().map(|(k, v)| (k.clone(), *v)).collect();
    // Python: sorted by -weight (stable over dict insertion = the
    // loop order consumer→kind→literal→producer→locs). The BTreeMap
    // above already lost that order; ties here break by (from,to),
    // declared. Seams are rare and the weights usually separate.
    ordered_crossings.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for ((a, b), weight) in &ordered_crossings {
        if ids.contains(a) && ids.contains(b) {
            let mut obj = Map::new();
            obj.insert("from".to_owned(), Value::String(a.clone()));
            obj.insert("to".to_owned(), Value::String(b.clone()));
            obj.insert("weight".to_owned(), serde_json::json!(weight));
            obj.insert("seam".to_owned(), Value::Bool(true));
            edge_values.push(Value::Object(obj));
            seam_edges.push(AtlasEdge {
                origin: a.clone(),
                target: b.clone(),
                weight: *weight,
                seam: Some(true),
            });
        }
    }
    let seams_count = seam_edges.len();

    // Shared state: not an edge, a fact about two projects at once.
    let mut recursos: Vec<Value> = Vec::new();
    for kind in ["table", "rpc"] {
        let mut por_literal: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (label, cat) in &catalogs {
            if let Some(mapping) = cat.touches.get(kind) {
                for literal in mapping.keys() {
                    por_literal.entry(literal.clone()).or_default().insert(label.clone());
                }
            }
        }
        for (literal, quienes) in &por_literal {
            if quienes.len() > 1 {
                let mut obj = Map::new();
                obj.insert("kind".to_owned(), Value::String(kind.to_owned()));
                obj.insert("literal".to_owned(), Value::String(literal.clone()));
                obj.insert(
                    "projects".to_owned(),
                    Value::Array(
                        quienes.iter().cloned().map(Value::String).collect(),
                    ),
                );
                recursos.push(Value::Object(obj));
            }
        }
    }

    let pct: BTreeMap<String, f64> = nodes
        .iter()
        .filter_map(|n| {
            let id = n.get("id")?.as_str()?.to_owned();
            let p = n.get("pct")?.as_f64().unwrap_or(0.0);
            Some((id, p))
        })
        .collect();
    let node_ids: Vec<String> = nodes
        .iter()
        .filter_map(|n| n.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect();
    let mut all_edges: Vec<AtlasEdge> = edges.clone();
    all_edges.extend(seam_edges);
    let layer_map = atlas::layers(&node_ids, &all_edges, atlas::PESO_MINIMO);
    let col = atlas::sort_rows(&layer_map, &all_edges, &pct, 4);
    for n in &mut nodes {
        if let Value::Object(obj) = n {
            if let Some(id) = obj.get("id").and_then(Value::as_str).map(str::to_owned) {
                obj.insert(
                    "layer".to_owned(),
                    serde_json::json!(layer_map.get(&id).copied().unwrap_or(0)),
                );
                obj.insert(
                    "col".to_owned(),
                    serde_json::json!(col.get(&id).copied().unwrap_or(0)),
                );
            }
        }
    }
    let layers_n = layer_map.values().max().copied().unwrap_or(0) as usize + 1;
    let symbols_total: usize = nodes
        .iter()
        .filter_map(|n| n.get("symbols").and_then(Value::as_u64))
        .sum::<u64>() as usize;

    let mut level_obj = Map::new();
    level_obj.insert("nodes".to_owned(), Value::Array(nodes));
    level_obj.insert("edges".to_owned(), Value::Array(edge_values));
    level_obj.insert("layers".to_owned(), serde_json::json!(layers_n));
    let mut levels_obj = Map::new();
    levels_obj.insert("module".to_owned(), Value::Object(level_obj));

    let mut out = Map::new();
    out.insert("project".to_owned(), Value::String(kept.join(" + ")));
    out.insert(
        "workspace".to_owned(),
        Value::Array(kept.iter().map(|k| Value::String(k.clone())).collect()),
    );
    out.insert("levels".to_owned(), Value::Object(levels_obj));
    out.insert("seams".to_owned(), serde_json::json!(seams_count));
    out.insert("shared_resources".to_owned(), Value::Array(recursos));
    out.insert("symbols".to_owned(), serde_json::json!(symbols_total));
    Value::Object(out)
}
