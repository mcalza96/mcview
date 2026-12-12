//! `mcview-views`: view computations over the graph exported by the oracle.
//!
//! The input is the JSON shape `selfcheck/oracle_dump.py` writes
//! (`crates/facts/tests/golden/graph.json`, T-RUST-01): this crate consumes
//! that export and never the Python tree, and it does not depend on the
//! graph-building crate. First view here is the heatmap (`heatmap`), whose
//! PageRank ranking feeds the later views.
//!
//! Determinism: every map that crosses the border is a `BTreeMap` and every
//! accumulation follows the order the export already carries (symbols and
//! weights sorted), so two runs over the same graph produce bit-identical
//! output — no `HashMap` is iterated into a result.

pub mod communities;
pub mod config;
pub mod graph;
pub mod heatmap;
pub mod views;

pub use config::ProjectConfig;
pub use graph::{Graph, PageRankEntry, Symbol, Weight};
pub use heatmap::{
    by_file, by_module, concentration, deletion_risk, pagerank, pagerank_with, FileMass,
    ModuleMass, DeletionRisk, Concentration, AMORTIGUACION, ITERACIONES, TOLERANCIA,
};
pub use views::CsrMatrix;
