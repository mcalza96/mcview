//! The whole workspace: every project's modules and the seams joining
//! them.
//!
//! Rust mirror of `views/workshop.py:combine`, over exported inputs:
//! per label, the atlas module level (`crate::atlas` model) and the
//! seam catalog (`crate::seams::detect` output) arrive as data, with
//! the project's config and its root token. Loading configs,
//! building projects (`factory.make_project`), ranking, building the
//! atlas and detecting seams are the caller's half (the extraction /
//! factory line); what stays here is `combine` itself — deduplicate
//! configs over one root, prefix ids, cross the catalogs into seam
//! edges, collect shared resources, and lay the rows out.
//!
//! Order notes, mirroring Python where the exported inputs carry an
//! order: labels iterate in sorted order (`BTreeMap`), seam literals
//! in sorted order, and seam edges order by `-weight` with the
//! crossings' insertion order as the tiebreak (Rust's sort is stable,
//! Python's `sorted` is too) — the insertion order being consumer →
//! kind (`CALL_KINDS`) → literal → producer → locs as exported.

use crate::atlas::{layers, sort_rows, AtlasEdge, AtlasNode, LevelData, PESO_MINIMO};
use crate::config::ProjectConfig;
use crate::seams::Catalog;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Kinds that join as a call edge (`workshop.CALL_KINDS`).
pub const CALL_KINDS: [&str; 2] = ["path", "tool"];

/// One project's contribution, as exported: its config, the root it
/// was built from (the dedup key), its atlas module level and its
/// seam catalog.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkshopProject {
    pub root: String,
    pub cfg: ProjectConfig,
    pub module: LevelData,
    pub catalog: Catalog,
}

/// State two projects write at once: not an edge, a fact about both.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedResource {
    pub kind: String,
    pub literal: String,
    pub projects: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkshopLevels {
    #[serde(rename = "module")]
    pub module_: LevelData,
}

/// The composed workspace model (`workshop.combine`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkshopModel {
    pub project: String,
    pub workspace: Vec<String>,
    pub levels: WorkshopLevels,
    pub seams: usize,
    pub shared_resources: Vec<SharedResource>,
    pub symbols: usize,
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

/// `workshop.combine` over the exported per-project inputs.
pub fn combine(projects: &BTreeMap<String, WorkshopProject>) -> WorkshopModel {
    // Two configs over the SAME root are the same code: the one that
    // declares the most seams wins (len of its [seams] table), ties
    // by label — Python's `sorted(loaded, key=(-len(seams), label))`.
    let mut by_preference: Vec<&String> = projects.keys().collect();
    by_preference.sort_by(|a, b| {
        projects[*b]
            .cfg
            .seams
            .len()
            .cmp(&projects[*a].cfg.seams.len())
            .then_with(|| a.cmp(b))
    });
    let mut chosen_roots: BTreeSet<&str> = BTreeSet::new();
    let mut kept: BTreeSet<String> = BTreeSet::new();
    for label in by_preference {
        if chosen_roots.insert(projects[label].root.as_str()) {
            kept.insert(label.clone());
        }
    }

    let mut nodes: Vec<AtlasNode> = Vec::new();
    let mut edges: Vec<AtlasEdge> = Vec::new();
    let mut catalogs: BTreeMap<String, Catalog> = BTreeMap::new();
    let mut cfgs: BTreeMap<String, ProjectConfig> = BTreeMap::new();

    for (label, input) in projects {
        if !kept.contains(label) {
            continue;
        }
        for n in &input.module.nodes {
            let mut n = n.clone();
            n.id = format!("{label}▸{}", n.id);
            n.project = Some(label.clone());
            nodes.push(n);
        }
        for a in &input.module.edges {
            edges.push(AtlasEdge {
                origin: format!("{label}▸{}", a.origin),
                target: format!("{label}▸{}", a.target),
                weight: a.weight,
                seam: None,
            });
        }
        catalogs.insert(label.clone(), input.catalog.clone());
        cfgs.insert(label.clone(), input.cfg.clone());
    }

    // The seams: who consumes a literal another one exports. Test
    // locs are not a production seam (filtered per project config).
    let mut crossings: Vec<((String, String), usize)> = Vec::new();
    for (consumer, cat) in &catalogs {
        for kind in CALL_KINDS {
            let Some(consumed) = cat.consumes.get(kind) else {
                continue;
            };
            for (literal, locs) in consumed {
                for (producer, other) in &catalogs {
                    if producer == consumer {
                        continue;
                    }
                    let Some(target_node) = other.exports.get(kind).and_then(|m| m.get(literal))
                    else {
                        continue;
                    };
                    for lc in locs.iter().filter(|x| is_product_loc(&cfgs[consumer], x)) {
                        for ld in target_node
                            .iter()
                            .filter(|y| is_product_loc(&cfgs[producer], y))
                        {
                            let a = format!("{consumer}▸{}", module_of_loc(&cfgs[consumer], lc));
                            let b = format!("{producer}▸{}", module_of_loc(&cfgs[producer], ld));
                            match crossings
                                .iter_mut()
                                .find(|(k, _)| *k == (a.clone(), b.clone()))
                            {
                                Some((_, w)) => *w += 1,
                                None => crossings.push(((a, b), 1)),
                            }
                        }
                    }
                }
            }
        }
    }

    let ids: BTreeSet<String> = nodes.iter().map(|n| n.id.clone()).collect();
    crossings.sort_by(|a, b| b.1.cmp(&a.1));
    for ((a, b), weight) in &crossings {
        if ids.contains(a) && ids.contains(b) {
            edges.push(AtlasEdge {
                origin: a.clone(),
                target: b.clone(),
                weight: *weight,
                seam: Some(true),
            });
        }
    }

    // Shared state: counted separately, never an edge.
    let mut shared_resources: Vec<SharedResource> = Vec::new();
    for kind in ["table", "rpc"] {
        let mut por_literal: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (label, cat) in &catalogs {
            if let Some(mapping) = cat.touches.get(kind) {
                for literal in mapping.keys() {
                    por_literal
                        .entry(literal.clone())
                        .or_default()
                        .insert(label.clone());
                }
            }
        }
        for (literal, quienes) in por_literal {
            if quienes.len() > 1 {
                shared_resources.push(SharedResource {
                    kind: kind.to_string(),
                    literal,
                    projects: quienes.into_iter().collect(),
                });
            }
        }
    }

    let pct: BTreeMap<String, f64> = nodes.iter().map(|n| (n.id.clone(), n.pct)).collect();
    let node_ids: Vec<String> = nodes.iter().map(|n| n.id.clone()).collect();
    let layer = layers(&node_ids, &edges, PESO_MINIMO);
    let col = sort_rows(&layer, &edges, &pct, 4);
    for n in &mut nodes {
        n.layer = layer[&n.id];
        n.col = col[&n.id];
    }

    let layers_count = layer.values().max().copied().unwrap_or(0) + 1;
    let seams_count = edges.iter().filter(|a| a.seam == Some(true)).count();
    let symbols_count: usize = nodes.iter().map(|n| n.symbols.unwrap_or(0)).sum();
    WorkshopModel {
        project: kept.iter().cloned().collect::<Vec<_>>().join(" + "),
        workspace: kept.iter().cloned().collect(),
        levels: WorkshopLevels {
            module_: LevelData {
                nodes,
                edges,
                layers: layers_count as usize,
            },
        },
        seams: seams_count,
        shared_resources,
        symbols: symbols_count,
    }
}
