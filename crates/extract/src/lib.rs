//! `mcview-extract`: source text → [`mcview_facts::FileFacts`], one file at a
//! time, behind the contract of `crates/facts`.
//!
//! Languages are *data*, not a dispatch tree: [`LANGUAGES`] is a table of
//! `{id, extensions, grammar, extractor}` entries and [`extract_file`] is the
//! single hook that resolves a path's extension through it. Adding a language
//! is one new entry plus its extractor function — it touches neither the
//! facts contract nor the dispatch hook nor any other extractor. This crate
//! ships the Python entry (tree-sitter-python); other lanes add theirs.
//!
//! Dispatch contract: an unregistered extension returns `None`; a registered
//! file that does not parse returns `Some(empty facts)` (the oracle's
//! `None` facts). Neither case panics.

use mcview_facts::FileFacts;
use std::path::Path;

pub mod builtins;
pub mod py_ast;
pub mod python_extract;

pub use python_extract::extract_python;

/// One language entry in the registry table.
pub struct LanguageDef {
    pub id: &'static str,
    pub extensions: &'static [&'static str],
    pub grammar: fn() -> tree_sitter::Language,
    pub extract: fn(&str) -> FileFacts,
}

fn python_grammar() -> tree_sitter::Language {
    tree_sitter_python::LANGUAGE.into()
}

/// The language table. Python is the entry this crate provides.
pub static LANGUAGES: &[LanguageDef] = &[LanguageDef {
    id: "python",
    extensions: &["py"],
    grammar: python_grammar,
    extract: extract_python,
}];

/// The registered language for a path's extension, if any.
pub fn language_for_path(path: &Path) -> Option<&'static LanguageDef> {
    let ext = path.extension()?.to_str()?;
    language_for_extension(ext)
}

/// The registered language for an extension (`"py"` or `".py"`), if any.
pub fn language_for_extension(ext: &str) -> Option<&'static LanguageDef> {
    let ext = ext.strip_prefix('.').unwrap_or(ext);
    LANGUAGES.iter().find(|lang| lang.extensions.contains(&ext))
}

/// The single dispatch hook: extension → entry → `FileFacts`.
///
/// `None` when the extension is not registered; `Some(facts)` otherwise,
/// with empty facts for a file that does not parse.
pub fn extract_file(path: &Path, src: &str) -> Option<FileFacts> {
    let lang = language_for_path(path)?;
    Some((lang.extract)(src))
}

/// Dispatch by extension directly (same contract as [`extract_file`]).
pub fn extract_by_extension(ext: &str, src: &str) -> Option<FileFacts> {
    let lang = language_for_extension(ext)?;
    Some((lang.extract)(src))
}
