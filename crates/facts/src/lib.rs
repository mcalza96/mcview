//! `mcview-facts`: the language-agnostic border of the Rust port.
//!
//! Two things live here and only two: the per-file facts contract
//! ([`facts`], mirror of `extraction/core.py:FileFacts` without `src`/tree)
//! and the `mcview.toml` reader + discovery ([`config`], mirror of
//! `extraction/config.py`). Extraction, graph resolution and views are later
//! crates; they consume these types, never the other way round.

mod compact_receivers;
pub mod config;
pub mod display;
pub mod exclude;
pub mod facts;
pub mod generated;
pub mod jsonc;
pub mod macro_calls;
pub mod seams;
pub mod worktree;

#[cfg(test)]
mod tmp_test;

pub use config::{absolute, archivo_es_producto, avisar_enlaces_omitidos, create_state_dir, discover, enlace_archivo_dentro, is_git_tree, latency_sinks_of, split_surface_target, state_path_ok, take_state_link_seen, Config, LatencySink, PrimitiveDecl, DEFAULT_IGNORED};
pub use exclude::{relative_dir, DirExcludes, DirRule, CONDITIONAL_IGNORED};
pub use worktree::{git_in, tracked_files};
pub use facts::{AwaitStep, BlockEntry, BranchMark, CfgCond, ConstMember, ConstTable, ConstUse, DeclField, DecoratorEntry, DeferredReceiver, FileFacts, FnReturn, FunctionWaits, ImplHeader, ImplMethod, ImportBinding, KNOWN_RECEIVER_PATH_PREFIX, LocaleScope, MacroUse, MEMBER_OF_ORIGIN_PREFIX, NS_TYPE_PATH_PREFIX, MethodOwner, PatternReceiver, PY_GLOBALS_REF_PATH, PY_IMPORT_PATH_PREFIX, PY_IMPORT_STMT_ORIGIN, PY_MODULE_PATH_PREFIX, PyImport, ReceiverStep, Reexport, RefSite, SkeletonEntry, StringLit, SuspenseBoundary, SymbolFact, TS_SPEC_PATH_PREFIX, TypeAlias, TypeFacts, UNKNOWN_RECEIVER_PATH_PREFIX};
pub use display::{display, display_json_value, display_message, is_forbidden, DISPLAY_MAX};
pub use jsonc::sin_comentarios_jsonc;
pub use macro_calls::{blank_strings_and_comments, is_macro_noise, macro_bare_calls};

/// Levenshtein distance over chars, for the "did you mean" suggestions.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = if ca == cb { 0 } else { 1 };
            cur[j + 1] = std::cmp::min(
                std::cmp::min(prev[j + 1] + 1, cur[j] + 1),
                prev[j] + cost,
            );
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}
