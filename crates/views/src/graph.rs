//! Input types for the exported graph — the serde mirror of the JSON shape
//! `selfcheck/oracle_dump.py:_graph_json` writes (the golden T-RUST-01 left
//! under `crates/facts/tests/golden/graph.json`).
//!
//! Field names and shapes follow the export exactly, so the golden
//! deserializes without renaming: `symbols`/`weights`/`pagerank` are lists
//! (already in sorted order), the rest are maps and land in `BTreeMap` so no
//! iteration order can leak from a hash table. `call_order` keeps its
//! per-source insertion order: that order is the call sequence, information
//! and not noise (the oracle dump says the same).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One resolved symbol. Mirror of the oracle's per-symbol entry
/// (`id`, `name`, `kind`, `file`, `line`, `end`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Symbol {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub file: String,
    pub line: u32,
    pub end: u32,
}

impl Symbol {
    /// `"file:line"` — the `loc` property of `extraction/core.py:Symbol`.
    pub fn loc(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }
}

/// One weighted edge (`{"from": …, "to": …, "weight": …}` in the export).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Weight {
    #[serde(rename = "from")]
    pub origin: String,
    #[serde(rename = "to")]
    pub target: String,
    pub weight: f64,
}

/// One entry of the exported PageRank ranking (`{"id": …, "mass": …}`),
/// in the oracle's descending-mass order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageRankEntry {
    pub id: String,
    pub mass: f64,
}

/// The resolved graph as exported. `reasons` counts roots per reason
/// (the oracle's `dict[str, int]`). `levels` maps a liveness level name to
/// the sorted symbol ids in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    pub symbols: Vec<Symbol>,
    pub edges: BTreeMap<String, Vec<String>>,
    pub strong_edges: BTreeMap<String, Vec<String>>,
    pub weights: Vec<Weight>,
    pub call_order: BTreeMap<String, Vec<(u32, String)>>,
    /// Mirror of `mcview_graph::Graph::synthetic_call_order` (T-RUST-19DI):
    /// links the graph adds for liveness (trait→impl dispatch, owner→item,
    /// impl star, embedded promotion), not calls. Same `(line, target)`
    /// pairs as their `call_order` entry; caller-counting views drop them.
    /// Default keeps the oracle goldens and old snapshots readable.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub synthetic_call_order: BTreeMap<String, Vec<(u32, String)>>,
    pub branches: BTreeMap<String, String>,
    pub module_refs: BTreeMap<String, Vec<String>>,
    pub strong_module_refs: BTreeMap<String, Vec<String>>,
    pub roots: Vec<String>,
    pub product_roots: Vec<String>,
    pub reasons: BTreeMap<String, i64>,
    pub roots_by_reason: BTreeMap<String, Vec<String>>,
    pub levels: BTreeMap<String, Vec<String>>,
    pub pagerank: Vec<PageRankEntry>,
}

impl Graph {
    /// Symbol by id, or `None`. Lookup only; iteration goes through
    /// `symbols` so the export's order is the one accumulation follows.
    pub fn symbol(&self, id: &str) -> Option<&Symbol> {
        self.symbols.iter().find(|s| s.id == id)
    }
}
