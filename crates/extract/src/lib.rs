//! `mcview-extract`: source text → [`mcview_facts::FileFacts`], one file at
//! a time, behind the contract of `crates/facts`.
//!
//! Languages are *data*, not a dispatch tree: [`LANGUAGES`] is a table of
//! `{id, extensions, extractor}` rows and the dispatch hooks
//! ([`extract_file`], [`extract_for_path`]) resolve a path's extension
//! through it. Adding a language is one new entry plus its extractor
//! function — it touches neither the facts contract nor the dispatch hook
//! nor any other extractor. This crate ships the Python entry
//! (tree-sitter-python), the TypeScript entry (tree-sitter-typescript)
//! and the Rust entry (tree-sitter-rust); other lanes add theirs as
//! further rows. The Astro row (`.astro`, T-RUST-18A) has no grammar of its
//! own: it slices frontmatter + `<script>` blocks and reuses the TypeScript
//! extractor island by island (see `typescript::extract_astro`).
//!
//! Dispatch contract: an unregistered extension returns `None`; a registered
//! file that does not parse yields empty facts (the oracle's `None` facts),
//! except on the TypeScript hook which itself returns `None` for an
//! unparseable text, mirroring the Python build skipping such files.
//! Neither case panics.
//!
//! One tree-sitter core (0.23) serves every row: cargo allows a single
//! `links = "tree-sitter"` package, and the published TypeScript grammar
//! targets 0.23, so the Python grammar pins 0.23 too (see `Cargo.toml`).

use std::path::Path;

pub mod builtins;
pub mod cache;
pub mod py_ast;
pub mod serialize;
pub mod py_skeleton;
pub mod python_extract;
pub mod rust_extract;
pub mod typescript;

pub use mcview_facts::{FileFacts, LocaleScope, RefSite, SymbolFact};
pub use serialize::facts_json;
pub use python_extract::extract_python;
pub use rust_extract::{extract_rust, extract_rust_for_path};
pub use typescript::{extract_astro, extract_typescript};

/// One language entry in the registry table. Extensions carry their dot
/// (`".py"`, `".ts"`); the per-language extractors are the hooks.
pub struct LanguageEntry {
    pub id: &'static str,
    pub extensions: &'static [&'static str],
    pub extract: fn(&str) -> Option<FileFacts>,
}

/// Extensions of the Python row.
pub const PYTHON_EXTENSIONS: &[&str] = &[".py"];

/// Extensions of the TypeScript row, mirroring `extraction/ts.py:EXTENSIONS`.
pub const TYPESCRIPT_EXTENSIONS: &[&str] = &[".ts", ".tsx", ".mts", ".cts"];

/// Extensions of the Astro row: no grammar of its own, frontmatter +
/// `<script>` blocks go through the TypeScript extractor (T-RUST-18A).
pub const ASTRO_EXTENSIONS: &[&str] = &[".astro"];

/// Extensions of the Rust row.
pub const RUST_EXTENSIONS: &[&str] = &[".rs"];

fn extract_python_entry(src: &str) -> Option<FileFacts> {
    // The Python extractor already maps an unparseable file to empty
    // facts; the registry hook only ever sees that `Some`.
    Some(extract_python(src))
}

/// The language table. Order is the dispatch priority; the registered
/// extensions do not overlap, so priority never decides between rows.
pub const LANGUAGES: &[LanguageEntry] = &[
    LanguageEntry {
        id: "python",
        extensions: PYTHON_EXTENSIONS,
        extract: extract_python_entry,
    },
    LanguageEntry {
        id: "typescript",
        extensions: TYPESCRIPT_EXTENSIONS,
        extract: extract_typescript,
    },
    LanguageEntry {
        id: "astro",
        extensions: ASTRO_EXTENSIONS,
        extract: extract_astro,
    },
    LanguageEntry {
        id: "rust",
        extensions: RUST_EXTENSIONS,
        extract: extract_rust,
    },
];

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

/// The registered language for a path's extension, if any.
pub fn language_for_path(path: &Path) -> Option<&'static LanguageEntry> {
    let ext = path.extension()?.to_str()?;
    language_for_extension(ext)
}

/// The registered language for an extension (`"py"` or `".py"`), if any.
pub fn language_for_extension(ext: &str) -> Option<&'static LanguageEntry> {
    let ext = ext.strip_prefix('.').unwrap_or(ext);
    LANGUAGES
        .iter()
        .find(|lang| lang.extensions.iter().any(|e| e.strip_prefix('.') == Some(ext)))
}

/// Extract `src` with the row claiming `path`; `None` when no row claims the
/// path or the extractor produced no facts. Same Rust special-case as
/// [`extract_file`]: the path travels into the extractor. The TypeScript
/// row is path-aware too (T-RUST-18B): Astro endpoint verbs under a
/// `pages/` directory are emitted as `astro_route` decorators, and
/// (T-RUST-18Z) React Router framework exports in `app/root.tsx` as
/// `react_router_root` decorators.
pub fn extract_for_path(path: &str, src: &str) -> Option<FileFacts> {
    let entry = entry_for_path(path)?;
    if entry.id == "rust" {
        return extract_rust_for_path(path, src);
    }
    if entry.id == "typescript" {
        return typescript::extract_typescript_for_path(path, src);
    }
    (entry.extract)(src)
}

/// Extract `src` by language id; `None` when no row has that id or the
/// extractor produced no facts.
pub fn extract_for_language(id: &str, src: &str) -> Option<FileFacts> {
    entry_for_language(id).and_then(|e| (e.extract)(src))
}

/// The single dispatch hook: path extension → entry → `FileFacts`.
///
/// `None` when the extension is not registered; `Some(facts)` otherwise,
/// with empty facts for a Python file that does not parse.
///
/// The Rust row resolves module paths against `path` (T-RUST-04Q:
/// `super::`/`self::`/`crate::`, the file's `use` map and child modules),
/// so it goes through the path-aware entry; every other row is
/// path-agnostic and keeps its old call.
pub fn extract_file(path: &Path, src: &str) -> Option<FileFacts> {
    let lang = language_for_path(path)?;
    if lang.id == "rust" {
        let rel = path.to_string_lossy().replace('\\', "/");
        return extract_rust_for_path(&rel, src);
    }
    (lang.extract)(src)
}

/// Dispatch by extension directly (same contract as [`extract_file`]).
pub fn extract_by_extension(ext: &str, src: &str) -> Option<FileFacts> {
    let lang = language_for_extension(ext)?;
    (lang.extract)(src)
}
