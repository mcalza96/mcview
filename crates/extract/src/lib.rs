//! `mcview-extract`: per-file extraction behind the `mcview-facts` contract.
//!
//! Languages enter as data: [`LANGUAGES`] is a table of rows, each row an id,
//! the extensions it claims and its extractor hook. Dispatch
//! ([`entry_for_path`], [`extract_for_path`]) knows nothing about any
//! particular language — adding a language is adding a row (plus its
//! extractor module), never touching another language's code. The TypeScript
//! row is the one this crate ships; other rows land with their own tickets
//! and plug into the same table.

pub mod typescript;

pub use mcview_facts::{FileFacts, LocaleScope, RefSite, SymbolFact};
pub use typescript::extract_typescript;

use mcview_facts::FileFacts as Facts;

/// One registry row: how a language is recognised and how it extracts.
pub struct LanguageEntry {
    pub id: &'static str,
    pub extensions: &'static [&'static str],
    /// `None` means "no facts for this text" (e.g. a file that does not
    /// parse), mirroring the Python build skipping such files.
    pub extract: fn(&str) -> Option<Facts>,
}

/// Extensions of the TypeScript row, mirroring `extraction/ts.py:EXTENSIONS`.
pub const TYPESCRIPT_EXTENSIONS: &[&str] = &[".ts", ".tsx", ".mts", ".cts"];

/// The language table. Order is the dispatch priority.
pub const LANGUAGES: &[LanguageEntry] = &[LanguageEntry {
    id: "typescript",
    extensions: TYPESCRIPT_EXTENSIONS,
    extract: extract_typescript,
}];

/// The row claiming `path` by extension suffix, if any.
pub fn entry_for_path(path: &str) -> Option<&'static LanguageEntry> {
    LANGUAGES
        .iter()
        .find(|e| e.extensions.iter().any(|ext| path.ends_with(ext)))
}

/// The row with this language id, if any.
pub fn entry_for_language(id: &str) -> Option<&'static LanguageEntry> {
    LANGUAGES.iter().find(|e| e.id == id)
}

/// Extract `src` with the row claiming `path`; `None` when no row claims the
/// path or the extractor produced no facts.
pub fn extract_for_path(path: &str, src: &str) -> Option<Facts> {
    entry_for_path(path).and_then(|e| (e.extract)(src))
}

/// Extract `src` by language id; `None` when the id is not in the table or
/// the extractor produced no facts.
pub fn extract_for_language(id: &str, src: &str) -> Option<Facts> {
    entry_for_language(id).and_then(|e| (e.extract)(src))
}
