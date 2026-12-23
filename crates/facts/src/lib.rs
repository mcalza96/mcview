//! `mcview-facts`: the language-agnostic border of the Rust port.
//!
//! Two things live here and only two: the per-file facts contract
//! ([`facts`], mirror of `extraction/core.py:FileFacts` without `src`/tree)
//! and the `mcview.toml` reader + discovery ([`config`], mirror of
//! `extraction/config.py`). Extraction, graph resolution and views are later
//! crates; they consume these types, never the other way round.

pub mod config;
pub mod exclude;
pub mod facts;
pub mod generated;
pub mod macro_calls;
pub mod seams;
pub mod worktree;

pub use config::{absolute, archivo_es_producto, discover, is_git_tree, latency_sinks_of, split_surface_target, Config, LatencySink, PrimitiveDecl, DEFAULT_IGNORED};
pub use exclude::{relative_dir, DirExcludes, DirRule};
pub use facts::{AwaitStep, BlockEntry, BranchMark, CfgCond, DeclField, DecoratorEntry, DeferredReceiver, FileFacts, FnReturn, FunctionWaits, ImplMethod, ImportBinding, LocaleScope, MacroUse, MethodOwner, PatternReceiver, PY_GLOBALS_REF_PATH, ReceiverStep, Reexport, RefSite, SkeletonEntry, StringLit, SuspenseBoundary, SymbolFact};
pub use macro_calls::{blank_strings_and_comments, is_macro_noise, macro_bare_calls};
