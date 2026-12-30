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
use std::collections::{BTreeMap, HashMap};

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

/// One call site with its resolution (T-RUST-19BE): mirror of
/// `mcview_graph::CallSite`. `resolution` is the English label recorded
/// where the graph decided (`qualified-path`, `trait`, `self`,
/// `annotation`, `constructor`, `return`, `field`, `same-file`,
/// `by-name-only`, `unresolved`); `same-file` is a single firm
/// destination in the caller's file and `by-name-only` the weak split
/// among homonyms (never strong); `targets` are the chosen destinations and
/// `weak_targets` the extra weak evidence of the same site.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CallSite {
    pub line: u32,
    pub name: String,
    pub resolution: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receiver_type: Option<String>,
    /// T-RUST-19GB enmienda 1: mirror of `mcview_graph::CallSite::proof`
    /// (the link proof recorded where the graph decided). Only the
    /// symbol `--orient` reads it, for `why`; `--calls` never shows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<String>,
    pub strong: bool,
    /// T-RUST-19GB enmienda 2: mirror of `mcview_graph::CallSite::not_call`.
    /// Only `--orient` reads these rows (for `why`); `--calls` skips them.
    #[serde(default, skip_serializing_if = "es_falso")]
    pub not_call: bool,
    /// T-RUST-19GY devolución 2: mirror of
    /// `mcview_graph::CallSite::exact_construction`. Only `--orient`
    /// reads it (to keep exact constructions out of `reached_via`);
    /// `--calls` never shows it.
    #[serde(default, skip_serializing_if = "es_falso")]
    pub exact_construction: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weak_targets: Vec<String>,
}

fn es_falso(b: &bool) -> bool {
    !*b
}

/// One entry of the exported PageRank ranking (`{"id": …, "mass": …}`),
/// in the oracle's descending-mass order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageRankEntry {
    pub id: String,
    pub mass: f64,
}

/// One indirect use through a module-level constant (T-RUST-19EY):
/// mirror of `mcview_graph::ViaUse`. `origin` is the using symbol's id
/// (`""` for a module-level use in `file`); `via` is the constant name
/// as written by the user. The target is the `via_uses` key.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ViaUse {
    pub origin: String,
    pub symbol: String,
    pub file: String,
    pub line: u32,
    pub via: String,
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
    /// Mirror of `mcview_graph::Graph::call_sites` (T-RUST-19BE): per-site
    /// resolution rows for `--calls`. In-memory only since the round-1
    /// rework: never serialized into the exported graph, so a cold
    /// (freshly built) graph and a warm (disk-loaded) one print byte-
    /// identical JSON, and ordinary commands never carry these rows.
    /// `Index::call_sites` fills it on demand for `--calls` alone.
    #[serde(skip)]
    pub call_sites: BTreeMap<String, Vec<CallSite>>,
    /// Mirror of `mcview_graph::Graph::import_sites` (T-RUST-19GT):
    /// import statements inside a function (Python/Rust), by owner. The row
    /// type is the graph crate's own (`ImportSite`), as with the
    /// graph helpers this crate consumes. In-memory like
    /// `call_sites`, but carried in the derived blob (v12) unlike it,
    /// so `--impact` answers the same cold and warm without loading
    /// `call_sites`.
    #[serde(skip)]
    pub import_sites: BTreeMap<String, Vec<mcview_graph::ImportSite>>,
    pub branches: BTreeMap<String, String>,
    pub module_refs: BTreeMap<String, Vec<String>>,
    pub strong_module_refs: BTreeMap<String, Vec<String>>,
    /// Mirror of `mcview_graph::Graph::via_uses` (T-RUST-19EY): indirect
    /// uses through a module-level constant, by target symbol id. Brief
    /// information only (never an edge), in-memory like `call_sites`:
    /// never serialized into the exported graph, so a cold graph and a
    /// warm one print byte-identical JSON; the derived blob carries it
    /// in its own section since its version 7.
    #[serde(skip)]
    pub via_uses: BTreeMap<String, Vec<ViaUse>>,
    /// Mirror of `mcview_graph::Graph::const_member_lines`
    /// (T-RUST-19EY): file → target id → real line where a table of
    /// that file names the target. Same in-memory-only rule as above.
    #[serde(skip)]
    pub const_member_lines: BTreeMap<String, BTreeMap<String, u32>>,
    /// Mirror of `mcview_graph::Graph::dueno` (T-RUST-19GO rework):
    /// id de método → nombre del tipo dueño que el extractor ya calculó
    /// (`method_owners`). In-memory like `via_uses`: never serialized
    /// into the exported graph; the derived blob carries it since v8.
    #[serde(skip)]
    pub dueno: BTreeMap<String, String>,
    /// Mirror of `mcview_graph::Graph::impl_traits` (T-RUST-19GO
    /// rework): id de método → traits de los `impl Trait for _` que lo
    /// envuelven (`impl_methods`). Same in-memory rule as `dueno`.
    #[serde(skip)]
    pub impl_traits: BTreeMap<String, Vec<String>>,
    /// Mirror of `mcview_graph::Graph::bases_directas` (T-RUST-19GY
    /// devolución 1): id de tipo → ids de sus bases directas del
    /// proyecto (la herencia real de la cabecera, nunca una mención).
    /// Same in-memory rule as `impl_traits`; the derived blob carries
    /// it since v13 and `--orient` is its only reader.
    #[serde(skip)]
    pub bases_directas: BTreeMap<String, Vec<String>>,
    /// Mirror of `mcview_graph::Graph::symmod` (T-RUST-19GO rework):
    /// id de símbolo → ruta calificada de su módulo definidor. Same
    /// in-memory rule as `dueno`.
    #[serde(skip)]
    pub symmod: BTreeMap<String, String>,
    /// Mirror of `mcview_graph::Graph::crate_names` (T-RUST-19GO
    /// rework): nombre escrito de crate normalizado → directorio del
    /// paquete normalizado (`""` = raíz). Same in-memory rule.
    #[serde(skip)]
    pub crate_names: BTreeMap<String, String>,
    /// Mirror of `mcview_graph::Graph::analyzed_files`; derived blob v9.
    #[serde(skip)]
    pub analyzed_files: Vec<String>,
    /// Mirror of `mcview_graph::Graph::file_refs`; derived blob v9.
    #[serde(skip)]
    pub file_refs: BTreeMap<String, Vec<String>>,
    /// Mirror of `mcview_graph::Graph::file_reexports`; derived blob v10.
    #[serde(skip)]
    pub file_reexports: BTreeMap<String, Vec<String>>,
    pub roots: Vec<String>,
    pub product_roots: Vec<String>,
    pub reasons: BTreeMap<String, i64>,
    pub roots_by_reason: BTreeMap<String, Vec<String>>,
    pub levels: BTreeMap<String, Vec<String>>,
    pub pagerank: Vec<PageRankEntry>,
}

/// `id -> symbol`, built once from a [`Graph`] and borrowed for as long as
/// it: queries inside loops over edges or weights take this instead of
/// scanning `symbols` per id. Being a borrow, it cannot outlive the graph
/// or go stale behind a mutation the compiler would have to see.
pub struct SymbolIndex<'a> {
    by_id: HashMap<&'a str, &'a Symbol>,
}

impl<'a> SymbolIndex<'a> {
    /// Indexes every symbol. A repeated id keeps the FIRST one, exactly
    /// what `Graph::symbol`'s `find` returns.
    pub fn new(graph: &'a Graph) -> Self {
        let mut by_id = HashMap::with_capacity(graph.symbols.len());
        for s in &graph.symbols {
            by_id.entry(s.id.as_str()).or_insert(s);
        }
        Self { by_id }
    }

    /// Symbol by id, or `None`.
    pub fn get(&self, id: &str) -> Option<&'a Symbol> {
        self.by_id.get(id).copied()
    }
}

impl Graph {
    /// Symbol by id, or `None`. Lookup only; iteration goes through
    /// `symbols` so the export's order is the one accumulation follows.
    pub fn symbol(&self, id: &str) -> Option<&Symbol> {
        self.symbols.iter().find(|s| s.id == id)
    }

    /// The `id -> symbol` index for repeated queries: build it once and
    /// pass it to whoever looks ids up in a loop.
    pub fn index(&self) -> SymbolIndex<'_> {
        SymbolIndex::new(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbol(id: &str) -> Symbol {
        Symbol {
            id: id.to_owned(),
            name: id.to_owned(),
            kind: "function".to_owned(),
            file: "a.rs".to_owned(),
            line: 1,
            end: 2,
        }
    }

    /// A repeated id resolves to the first entry, as the linear `find` did;
    /// an id that is not there is `None`.
    #[test]
    fn index_keeps_first_of_repeated_ids_and_misses_none() {
        let graph = Graph {
            symbols: vec![symbol("x"), symbol("y"), symbol("x")],
            ..Graph::default()
        };
        let idx = graph.index();
        assert_eq!(idx.get("x").map(|s| s.id.as_str()), Some("x"));
        assert!(std::ptr::eq(idx.get("x").unwrap(), &graph.symbols[0]));
        assert_eq!(idx.get("y").map(|s| s.id.as_str()), Some("y"));
        assert!(idx.get("z").is_none());
        // Same answer as the linear lookup for every id.
        for id in ["x", "y", "z"] {
            assert_eq!(idx.get(id), graph.symbol(id));
        }
    }
}
