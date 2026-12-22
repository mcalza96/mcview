//! Computed and governing nothing — who reads a symbol, and what for.
//!
//! Rust mirror of `views/consumption.py` minus `print_rows` (CLI
//! presentation, T-RUST-07). `DEAD_CANDIDATE` answers "does anybody
//! reference this?"; this view answers the neighbouring question: a
//! value can be referenced, carry mass, and still govern nothing when
//! every external reader only watches it (observability) or relays it
//! (transport). What counts as each layer is declared in `[consumption]`
//! of the config — without the declaration the view invents no default
//! and returns nothing, exactly as Python.
//!
//! The complete graph is used rather than the unambiguous one, on
//! purpose: the expensive error here is the false "nobody consumes it".

use crate::config::ProjectConfig;
use crate::graph::Graph;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The layer a reader file belongs to: `"observa"` (only watches),
/// `"transporta"` (only relays) or `"decide"` (everything else).
/// Observability wins over transport, as in Python's `_classify`.
pub fn classify(rel: &str, obs: &[String], trans: &[String]) -> &'static str {
    for p in obs {
        if rel.contains(p.as_str()) {
            return "observa";
        }
    }
    for p in trans {
        if rel.contains(p.as_str()) {
            return "transporta";
        }
    }
    "decide"
}

/// Symbol → FILES that reference it: the inverse of the graph, plus
/// module level (an `X.get()` in a file's body belongs to no symbol and
/// is still a real reader).
pub fn readers_by_symbol(graph: &Graph) -> BTreeMap<String, BTreeSet<String>> {
    let idx = graph.index();
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (origin, targets) in &graph.edges {
        let Some(sim_o) = idx.get(origin) else {
            continue;
        };
        for d in targets {
            out.entry(d.clone()).or_default().insert(sim_o.file.clone());
        }
    }
    for (rel, targets) in &graph.module_refs {
        for d in targets {
            out.entry(d.clone()).or_default().insert(rel.clone());
        }
    }
    out
}

/// One finding: a symbol whose external readers ALL watch or relay it.
/// A candidate, not a verdict — it may be a deliberate metric, a
/// capability whose consumer was never wired, or a value consumed by
/// another repository through an accessor this view cannot see.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoConsumerFinding {
    pub symbol: String,
    #[serde(rename = "where")]
    pub where_: String,
    pub layers: Vec<String>,
    pub readers: Vec<String>,
}

/// Symbols whose external readers are ALL observability or transport.
/// What defines a reader is the LAYER it lives in, not which symbol
/// makes the reference. External only: a reference from the file that
/// defines the symbol is its own internal plumbing.
pub fn no_consumer(graph: &Graph, cfg: &ProjectConfig) -> Vec<NoConsumerFinding> {
    let obs = &cfg.observability;
    let trans = &cfg.transport;
    if obs.is_empty() && trans.is_empty() {
        return Vec::new();
    }

    let readers = readers_by_symbol(graph);
    let mut out: Vec<NoConsumerFinding> = Vec::new();
    for sim in &graph.symbols {
        let Some(all) = readers.get(&sim.id) else {
            continue;
        };
        let externos: BTreeSet<&String> = all.iter().filter(|a| *a != &sim.file).collect();
        if externos.is_empty() {
            continue; // no external readers: temperature already says that
        }
        let layers: BTreeSet<&str> = externos.iter().map(|a| classify(a, obs, trans)).collect();
        if layers.contains(&"decide") {
            continue;
        }
        out.push(NoConsumerFinding {
            // Python iterates `project.symbols.items()`: its `name` is the
            // dict key — the symbol id (`file:line:name`), not `sim.name`.
            symbol: sim.id.clone(),
            where_: sim.loc(),
            layers: layers.iter().map(|l| l.to_string()).collect(),
            readers: externos.iter().map(|a| a.to_string()).collect(),
        });
    }
    out.sort_by(|a, b| a.symbol.cmp(&b.symbol));
    out
}
