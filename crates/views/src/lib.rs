//! `mcview-views`: view computations over the graph exported by the oracle.
//!
//! The input is the JSON shape `selfcheck/oracle_dump.py` writes
//! (`crates/facts/tests/golden/graph.json`, T-RUST-01): this crate consumes
//! that export and never the Python tree. The one exception is `flow`,
//! which consumes the graph crate's `paths` helpers by their API instead
//! of copying them (T-RUST-05C, M-2). First view here is the heatmap
//! (`heatmap`), whose PageRank ranking feeds the later views.
//!
//! Determinism: every map that crosses the border is a `BTreeMap` and every
//! accumulation follows the order the export already carries (symbols and
//! weights sorted), so two runs over the same graph produce bit-identical
//! output — no `HashMap` is iterated into a result.

pub mod atlas;
pub mod blueprint;
pub mod canvas;
pub mod decisions;
pub mod communities;
pub mod config;
pub mod consumption;
pub mod diff;
pub mod duplicates;
pub mod exists;
pub mod figure;
pub mod flow;
pub mod graph;
pub mod heatmap;
pub mod homonyms;
pub mod journey;
pub mod latency;
pub mod locks;
pub mod orient;
pub mod page;
pub mod primitives;
pub mod route;
pub mod seams;
pub mod services;
pub mod sequence;
pub mod signals;
pub mod tokens;
pub mod views;
pub mod walkthrough;
pub mod workshop;

pub use atlas::{
    build as atlas_build, depths, from_surface, layers, sort_rows, AtlasEdge, AtlasLevels,
    AtlasModel, AtlasNode, LevelData, Seam, SurfaceResult, ARCHIVO, DESPACHO, MODULO, PESO_MINIMO,
    SIMBOLO, SUELTO,
};
pub use blueprint::{
    build as blueprint_build, door_candidates, report as blueprint_report, Blueprint, BlueprintCut,
    BlueprintEdge, BlueprintNode, Door, CAVEATS,
};
pub use canvas::{colores_js, nombres_canvas, page as canvas_page, tonos_js};
pub use decisions::{
    build as decisions_build, report as decisions_report, DecisionBranch, DecisionEdge,
    DecisionEntry, DecisionFork, DecisionForkOption, DecisionLevel, DecisionLevels, DecisionNode,
    DecisionsModel, DecisionsOutcome, WeaveInput, MINIMO_ROTULO as DECISIONS_MINIMO_ROTULO,
};
pub use config::ProjectConfig;
pub use consumption::{classify, no_consumer, readers_by_symbol, NoConsumerFinding};
pub use diff::{
    compare, compare_with_fan_in, new_edges_section, verdict, DiffConcentration, DiffReport,
    DupIntroducida, EsqueletoEntry, GramEntry, HuerfanoNuevo, NewEdge, Snapshot, SnapshotEdge,
    SnapshotSymbol, SymKey, Verdict, DEFAULT_FAN_IN,
};
// `duplicates::DupSymbol` queda accesible por módulo: `orient::DupSymbol` ya ocupa el nombre en la raíz.
pub use duplicates::{
    analyze, blake2b, blake2b_hex, es_espejo, grupo_es_espejo, ngrams, statement_count,
    DuplicatesReport, SkeletonBlock, SkeletonEntry, Type12Group, Type3Pair, MIN_STATEMENTS_BLOCK,
    MIN_STATEMENTS_FN, N_GRAMA,
};
pub use exists::{
    jaccard as exists_jaccard, query as exists_query, signature_of, ExistsResult, IndexEntry,
    NameMatch, ShapeMatch, DEFAULT_THRESHOLD, SIGNATURE_K,
};
pub use figure::{escape as figure_escape, node_title, open_svg, TITLE_MAX};
// `flow::trace`/`flow::mermaid` quedan accesibles por módulo:
// `sequence::trace`/`sequence::mermaid` ya ocupan esos nombres en la raíz.
pub use flow::{
    branchings, common_steps, for_sequence, gates, internal_parts, mermaid_sequence,
    neighbors_by_module, targets, Branching, CommonStep, FlowCrossing, FlowCrossings, FlowGate,
    FlowGuard, FlowOutcome, FlowResult, FlowTarget, InternalPart, NeighborModule, PATH_CAP,
    STEP_THRESHOLD,
};
pub use graph::{Graph, PageRankEntry, Symbol, Weight};
pub use heatmap::{
    by_file, by_module, concentration, deletion_risk, pagerank, pagerank_with, Concentration,
    DeletionRisk, FileMass, ModuleMass, AMORTIGUACION, ITERACIONES, TOLERANCIA,
};
pub use homonyms::{
    analyze as homonyms_analyze, cross_type_copies, homonyms_of_target, ClosestPair,
    CrossTypeCopy, HomonymEntry, HomonymGroup, HomonymSymbol, HomonymVariant,
    CROSS_TYPE_MIN_SIMILARITY, HIGH_SIMILARITY,
};
pub use journey::{
    draw as journey_draw, flatten as journey_flatten, project as journey_project, JourneyTree,
    ALTO_CARRIL, ANCHO_PASO, MARGEN_IZQ, MARGEN_SUP, RADIO,
};
pub use latency::{
    analyze as latency_analyze, callee_head as latency_callee_head,
    matcher_covers as latency_matcher_covers, matcher_covers_opt as latency_matcher_covers_opt,
    patron_match as latency_patron_match,
    report as latency_report, AwaitRef as LatencyAwait, BlockingWait as LatencyBlocking,
    ChainLink as LatencyLink, ClientWait as LatencyClient, HitRef as LatencyHitRef, LatencyReport, LatencySink,
    LinkKind as LatencyLinkKind, RepeatedSeam as LatencyRepeated, SerialPair as LatencySerial,
    SeamHit as LatencyHit, CAVEAT as LATENCY_CAVEAT,
};
pub use locks::{propose, read_rows, resolve_target, verify as locks_verify, KINDS as LOCK_KINDS};
pub use orient::{
    cohesion, duplicates_of_target, neighbors, orient, resolve, resolve_with_seams, seam_search,
    Caliente, DupSymbol, DupType12, DupType3, DuplicateRow, Duplicates, NeighborRow, Neighbors,
    OrientBrief, OrientError, ResolveError, ResolveOutcome, ResolvedTarget, SeamCatalog, SeamHit,
    COHESION_MINIMA, DEFAULT_TOP, FRIO,
};
// `route::trace`/`report` llevan alias: `sequence::trace`/`report` ocupan la raíz.
pub use route::{
    report as route_report, report_weave, trace as route_trace, trace_weave, RouteOutcome,
    RouteSeam, RouteTrace, SEP as ROUTE_SEP,
};
pub use seams::{
    crossings, detect, detect_ts, join, reachability, scan_mentions, search, workspace_catalogs,
    Bridge, Catalog, Crossing, Crossings, ProjectInput, ReachRow, SeamsConfig, DEFAULT_TOPE_BYTES,
    REACH_STATUSES,
};
pub use primitives::{
    analyze as primitives_analyze, PrimitiveDecl, PrimitiveDeviation, PrimitiveEntry,
    PrimitivesReport,
};
pub use services::{from_files as services_from_files, reach as services_reach, shared as services_shared};
// `sequence::resolve` queda accesible por módulo: `orient::resolve` ya ocupa el nombre en la raíz.
pub use sequence::{
    collapse, collect_ids, count, count_leaves, lane, mermaid, mermaid_id, reach_all, report,
    report_reach, signature, trace, trace_with, ReachLine, ReachOutcome, ReachResult,
    ReachSymbol, Signature, StepNode, TraceOptions, TraceOutcome, TraceResult, HONDO, PISO_VISITAS,
    TOPE_POR_NIVEL,
};
pub use tokens::{css_vars, DARK, LIGHT, STATUS, TONES};
pub use views::CsrMatrix;
pub use workshop::{
    combine as workshop_combine, SharedResource, WorkshopLevels, WorkshopModel, WorkshopProject,
    CALL_KINDS as WORKSHOP_CALL_KINDS,
};
pub use walkthrough::{
    draw as walkthrough_draw, find_converter as walkthrough_converter,
    load as walkthrough_load, to_png as walkthrough_to_png,
    to_png_with as walkthrough_to_png_with, verify as walkthrough_verify, Lane as WalkthroughLane,
    SpecCut as WalkthroughCut, Stage as WalkthroughStage, WalkthroughSpec,
};
