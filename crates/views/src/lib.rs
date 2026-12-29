//! `mcview-views`: view computations over the exported graph.
//!
//! `mcview-index` builds the graph and hands it over as [`Graph`]: this crate
//! never reads the project to rebuild it. The parity tests feed the same
//! shape from `crates/facts/tests/golden/graph.json`. Logic that belongs to
//! the graph crate (`paths`, `contracts`, `markov`, `blocks`) is used by its
//! API, not copied.
//!
//! Determinism: every map that crosses the border is a `BTreeMap` and every
//! accumulation follows the order the export already carries (symbols and
//! weights sorted), so two runs over the same graph produce bit-identical
//! output — no `HashMap` is iterated into a result.

pub mod atlas;
pub mod blueprint;
pub mod calls;
pub mod canvas;
pub mod decisions;
pub mod communities;
pub mod diagram;
pub mod diagram_layout;
pub mod diagram_svg;
pub mod config;
pub mod consumption;
pub mod diff;
pub mod display;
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
pub mod product;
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
    build as atlas_build, build_excluding_tests as atlas_build_excluding_tests, depths,
    from_surface, layers, sort_rows, AtlasEdge, AtlasLevels,
    AtlasModel, AtlasNode, LevelData, Seam, SurfaceResult, ARCHIVO, DESPACHO, MODULO, PESO_MINIMO,
    SIMBOLO, SUELTO,
};
pub use blueprint::{
    build as blueprint_build, report as blueprint_report, Blueprint, BlueprintCut,
    BlueprintEdge, BlueprintNode, Door, CAVEATS,
};
pub use calls::{calls_for, CallRow, CallsReport, CAVEAT as CALLS_CAVEAT, MAX_TARGETS as CALLS_MAX_TARGETS};
pub use canvas::page as canvas_page;
pub use decisions::{
    build as decisions_build, report as decisions_report, DecisionBranch, DecisionEdge,
    DecisionEntry, DecisionFork, DecisionForkOption, DecisionLevel, DecisionLevels, DecisionNode,
    DecisionsModel, DecisionsOutcome, WeaveInput, MINIMO_ROTULO as DECISIONS_MINIMO_ROTULO,
};
pub use config::ProjectConfig;
pub use diagram::{
    build as diagram_build, build_unthresholded as diagram_build_unthresholded,
    compare as diagram_compare, ChangeState, Diagram, DiagramDiff, DiagramEdge, DiagramNode,
    EdgeChange, EdgeKind, OmitReason, OmittedEdge, SinceInfo, DEFAULT_MAX_OUTGOING, MAX_EVIDENCE,
};
pub use diagram_layout::{
    layout as diagram_layout, layout_diff as diagram_layout_diff,
    LegendKind as DiagramLegendKind, LegendLine as DiagramLegendLine, PlacedDiagram, PlacedEdge,
    PlacedNode,
};
pub use diagram_svg::{
    page as diagram_page, page_diff as diagram_page_diff, svg as diagram_svg,
    svg_diff as diagram_svg_diff,
};
pub use consumption::{classify, no_consumer, readers_by_symbol, NoConsumerFinding};
pub use diff::{
    best_twins, compare, compare_with_fan_in, new_edges_section, verdict, DiffConcentration,
    DiffReport, DupIntroducida, GramEntry, HuerfanoNuevo, LostProductUse, NewEdge,
    ProductUse, Snapshot, SnapshotEdge, SnapshotSymbol, SymKey, TwinComponents, Verdict,
    ALTA_CONFIANZA, DEFAULT_FAN_IN,
};
pub use display::{display, display_json_value, display_message, DISPLAY_MAX};
// `duplicates::DupSymbol` queda accesible por módulo: `orient::DupSymbol` ya ocupa el nombre en la raíz.
pub use duplicates::{
    analyze, blake2b, blake2b_hex, effective_min_statements, effective_min_statements_block,
    grupo_es_espejo, ngrams, statement_count, DuplicatesReport, SkeletonBlock, SkeletonEntry,
    Type12Group, Type3Pair, MIN_STATEMENTS_BLOCK, MIN_STATEMENTS_FN, N_GRAMA,
};
pub use exists::{
    jaccard as exists_jaccard, query as exists_query, signature_of, ExistsResult, IndexEntry,
    NameMatch, ShapeMatch, DEFAULT_THRESHOLD, SIGNATURE_K,
};
pub use figure::{escape as figure_escape, node_title, open_svg, TITLE_MAX};
// `flow::trace`/`flow::mermaid` quedan accesibles por módulo:
// `sequence::mermaid` ya ocupa ese nombre en la raíz.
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
    CROSS_TYPE_MIN_SIMILARITY,
};
pub use journey::{
    draw as journey_draw, flatten as journey_flatten, project as journey_project, JourneyTree,
    ALTO_CARRIL, ANCHO_PASO, MARGEN_IZQ, MARGEN_SUP, RADIO,
};
pub use latency::{
    analyze as latency_analyze, callee_head as latency_callee_head,
    matcher_covers_opt as latency_matcher_covers_opt,
    patron_match as latency_patron_match,
    report as latency_report, AwaitRef as LatencyAwait, BlockingWait as LatencyBlocking,
    ChainLink as LatencyLink, ClientWait as LatencyClient, HitRef as LatencyHitRef, LatencyReport, LatencySink,
    LinkKind as LatencyLinkKind, RepeatedSeam as LatencyRepeated, SerialPair as LatencySerial,
    SeamHit as LatencyHit, CAVEAT as LATENCY_CAVEAT,
};
pub use locks::{propose, read_rows, resolve_target, verify as locks_verify, KINDS as LOCK_KINDS};
pub use orient::{
    cohesion, duplicates_of_target, neighbors, orient, resolve, resolve_with_seams, seam_search,
    use_tally,
    Caliente, DupSymbol, DupType12, DupType3, DuplicateRow, Duplicates, NeighborRow, Neighbors,
    OrientBrief, OrientError, ResolveError, ResolveOutcome, ResolvedTarget, SeamCatalog, SeamHit,
    ImportOnlyUse, SymbolTarget, SymbolUse, UseTally,
    COHESION_MINIMA, DEFAULT_TOP, FRIO,
};
// `route::trace` lleva alias: `sequence::report` ocupa la raíz.
pub use route::{
    report_weave, trace as route_trace, RouteOutcome, RouteSeam, RouteTrace, SEP as ROUTE_SEP,
};
pub use seams::{
    crossings, detect, detect_ts, join, reachability, scan_mentions,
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
    report_reach, signature, trace_with, ReachLine, ReachOutcome, ReachResult,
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
