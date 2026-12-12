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

pub mod config;
pub mod consumption;
pub mod graph;
pub mod heatmap;
pub mod orient;
pub mod sequence;

pub use config::ProjectConfig;
pub use consumption::{classify, no_consumer, readers_by_symbol, NoConsumerFinding};
pub use graph::{Graph, PageRankEntry, Symbol, Weight};
pub use heatmap::{
    by_file, by_module, concentration, deletion_risk, pagerank, pagerank_with, FileMass,
    ModuleMass, DeletionRisk, Concentration, AMORTIGUACION, ITERACIONES, TOLERANCIA,
};
pub use orient::{
    cohesion, duplicates_of_target, neighbors, orient, resolve, resolve_with_seams, seam_search,
    Caliente, DuplicateRow, Duplicates, DupSymbol, DupType12, DupType3, NeighborRow, Neighbors,
    OrientBrief, OrientError, ResolveError, ResolveOutcome, ResolvedTarget, SeamCatalog, SeamHit,
    COHESION_MINIMA, DEFAULT_TOP, FRIO,
};
// `sequence::resolve` queda accesible por módulo: `orient::resolve` ya ocupa el nombre en la raíz.
pub use sequence::{
    collapse, collect_ids, count, count_leaves, lane, mermaid, mermaid_id, reach_all, report,
    report_reach, signature, trace, trace_with, ReachLine, ReachOutcome, ReachResult,
    ReachSymbol, Signature, StepNode, TraceOptions, TraceOutcome, TraceResult, HONDO, PISO_VISITAS,
    TOPE_POR_NIVEL,
};
