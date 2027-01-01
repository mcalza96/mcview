//! `mcview-extract`: source text → [`mcview_facts::FileFacts`], one file at
//! a time, behind the contract of `crates/facts`.
//!
//! Languages are *data*, not a dispatch tree: [`LANGUAGES`] is a table of
//! `{id, extensions, extractor}` rows and the dispatch hook
//! ([`extract_for_path`]) resolves a path's extension through it. Adding a
//! language is one new entry plus its extractor
//! function — it touches neither the facts contract nor the dispatch hook
//! nor any other extractor. This crate ships the Python entry
//! (tree-sitter-python), the TypeScript entry (tree-sitter-typescript),
//! the Rust entry (tree-sitter-rust) and the Go entry (tree-sitter-go);
//! other lanes add theirs as further rows. The Astro row (`.astro`, T-RUST-18A) has no grammar of its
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
//! targets 0.23, so the Python, Rust and Go grammars pin 0.23 too (see `Cargo.toml`).

use mcview_facts::BranchMark;
use std::collections::BTreeMap;
use std::path::Path;
use tree_sitter::Node;

pub mod builtins;
pub mod cache;
pub mod go_extract;
mod go_receptores;
pub mod invocaciones;
pub mod loops;
pub mod py_ast;
pub mod serialize;
pub mod py_skeleton;
pub mod python_extract;
mod receptor;
mod py_receptores;
mod rust_receptores;
mod ts_receptores;
pub mod rust_extract;
pub mod rust_loops;
pub mod seams;
pub mod typescript;

#[cfg(test)]
mod tmp_test;

pub use mcview_facts::{FileFacts, LocaleScope, RefSite, SymbolFact};
pub use invocaciones::{lanzamientos_for_path, Lanzamiento, Lanzamientos, Literal};
pub use serialize::facts_json;
pub use python_extract::extract_python;
pub use go_extract::extract_go;
pub use go_extract::extract_go_for_path;
pub use rust_extract::{extract_rust, extract_rust_for_path, untouched_arms, UntouchedArm};
pub use loops::loop_marks_for_path;
/// For the musl binary of the CLI, which gives the parser its own memory.
pub use tree_sitter::set_allocator as set_parser_allocator;
pub use rust_loops::{loop_marks, loop_marks_range, LoopMarks, LoopSite};
pub use typescript::{extract_astro, extract_typescript};

/// One language entry in the registry table. Extensions carry their dot
/// (`".py"`, `".ts"`); the per-language extractors are the hooks.
pub struct LanguageEntry {
    pub id: &'static str,
    pub extensions: &'static [&'static str],
    pub extract: fn(&str) -> Option<FileFacts>,
    /// Process-launch scanner for T-RUST-19CV, when this language has one:
    /// `None` is "this language is not seen", never an empty answer.
    pub invocations: Option<fn(&str) -> invocaciones::Lanzamientos>,
}

/// Extensions of the Python row.
pub const PYTHON_EXTENSIONS: &[&str] = &[".py"];

/// Extensions of the TypeScript row, mirroring `extraction/ts.py:EXTENSIONS`.
/// T-RUST-19FS: the row also reads JavaScript (`.js`, `.jsx`, `.mjs`, `.cjs`)
/// so uses written in JS files are followed; they come after the TypeScript
/// extensions, matching the import probe order.
pub const TYPESCRIPT_EXTENSIONS: &[&str] = &[
    ".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs",
];

/// JavaScript extensions read by the TypeScript row (T-RUST-19FS).
pub const JAVASCRIPT_EXTENSIONS: &[&str] = &[".js", ".jsx", ".mjs", ".cjs"];

/// Whether `path` names a JavaScript file of the TypeScript row
/// (T-RUST-19FS): the single place that decides it from the extension.
pub fn is_javascript_path(path: &str) -> bool {
    JAVASCRIPT_EXTENSIONS.iter().any(|e| path.ends_with(e))
}

/// Extensions of the Astro row: no grammar of its own, frontmatter +
/// `<script>` blocks go through the TypeScript extractor (T-RUST-18A).
pub const ASTRO_EXTENSIONS: &[&str] = &[".astro"];

/// Extensions of the Rust row.
pub const RUST_EXTENSIONS: &[&str] = &[".rs"];

/// Extensions of the Go row (T-RUST-19AL).
pub const GO_EXTENSIONS: &[&str] = &[".go"];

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
        invocations: Some(python_extract::invocaciones),
    },
    LanguageEntry {
        id: "typescript",
        extensions: TYPESCRIPT_EXTENSIONS,
        extract: extract_typescript,
        invocations: None,
    },
    LanguageEntry {
        id: "astro",
        extensions: ASTRO_EXTENSIONS,
        extract: extract_astro,
        invocations: None,
    },
    LanguageEntry {
        id: "rust",
        extensions: RUST_EXTENSIONS,
        extract: extract_rust,
        invocations: Some(rust_extract::invocaciones),
    },
    LanguageEntry {
        id: "go",
        extensions: GO_EXTENSIONS,
        extract: extract_go,
        invocations: None,
    },
];

/// Panic barrier (T-RUST-19L): one file's extractor must never abort
/// the whole run. A failing file warns on stderr naming its path and
/// yields `None` (the omission the collector already understands), so
/// the run continues with the rest.
fn isolated(rel: &str, f: impl FnOnce() -> Option<FileFacts> + std::panic::UnwindSafe) -> Option<FileFacts> {
    match std::panic::catch_unwind(f) {
        Ok(v) => v,
        Err(_) => {
            eprintln!(
                "mcview-extract: warning: could not extract {}, skipped",
                mcview_facts::display(&rel)
            );
            None
        }
    }
}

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

/// The language *family* of a path: the registry id claiming it, with
/// the Astro row folded into TypeScript (`.astro` files extract through
/// the TypeScript extractor, so they resolve with its rules). This is
/// the single place that decides a file's language from its path — callers
/// never keep their own extension lists for that question.
pub fn language_family_for_path(path: &str) -> Option<&'static str> {
    let entry = entry_for_path(path)?;
    Some(if entry.id == "astro" {
        "typescript"
    } else {
        entry.id
    })
}

/// The registered language for an extension (`"py"` or `".py"`), if any.
pub fn language_for_extension(ext: &str) -> Option<&'static LanguageEntry> {
    let ext = ext.strip_prefix('.').unwrap_or(ext);
    LANGUAGES
        .iter()
        .find(|lang| lang.extensions.iter().any(|e| e.strip_prefix('.') == Some(ext)))
}

/// Children of `node`, left to right, in one cursor pass. `Node::child(i)`
/// restarts the sibling scan from the first child on every index, so
/// collecting all children that way is quadratic on wide nodes; the cursor
/// visits each child once. Shared by every extractor: the fix lives here.
pub(crate) fn children_of<'a>(node: Node<'a>) -> Vec<Node<'a>> {
    let count = node.child_count();
    if count == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(count);
    let mut cursor = node.walk();
    if cursor.goto_first_child() {
        loop {
            out.push(cursor.node());
            if !cursor.goto_next_sibling() {
                break;
            }
        }
    }
    out
}

/// Todos los nodos del árbol en preorden, con un solo cursor por nodo (ver
/// [`children_of`]). El recorrido que comparten los lectores que necesitan el
/// árbol entero.
pub(crate) fn walk_nodes<'a>(root: Node<'a>) -> Vec<Node<'a>> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        out.push(n);
        stack.extend(children_of(n).into_iter().rev());
    }
    out
}

/// Branch marks of the `if`s among `nodes` (preorder), one per line: every
/// line of a statement inside an arm says `<if line>#si` or `<if line>#no`,
/// the Python row's shape, and the innermost `if` wins. An `else if` is a
/// statement of the `no` arm above it. A statement that starts on a line of
/// the condition gets no mark: the mark is per line, so it would also claim
/// the calls of the condition or of the other arm. Shared by Rust and Go,
/// whose grammars name the fields alike.
pub(crate) fn if_branches(nodes: &[Node], if_kind: &str) -> Vec<BranchMark> {
    let row = |n: Node| (n.start_position().row + 1) as u32;
    let mut marks: BTreeMap<u32, String> = BTreeMap::new();
    for &n in nodes.iter().filter(|n| n.kind() == if_kind) {
        let Some(condition) = n.child_by_field_name("condition") else {
            continue;
        };
        let condition_end = (condition.end_position().row + 1) as u32;
        for (field, side) in [("consequence", "si"), ("alternative", "no")] {
            let Some(mut arm) = n.child_by_field_name(field) else {
                continue;
            };
            if arm.kind() == "else_clause" {
                let inner = children_of(arm)
                    .into_iter()
                    .find(|c| c.kind() == "block" || c.kind() == if_kind);
                let Some(inner) = inner else { continue };
                arm = inner;
            }
            let statements = if arm.kind() == "block" {
                children_of(arm).into_iter().filter(|c| c.is_named()).collect()
            } else {
                vec![arm]
            };
            for s in statements.into_iter().filter(|s| row(*s) > condition_end) {
                for line in row(s)..=(s.end_position().row + 1) as u32 {
                    marks.insert(line, format!("{}#{side}", row(n)));
                }
            }
        }
    }
    marks
        .into_iter()
        .map(|(line, mark)| BranchMark { line, mark })
        .collect()
}

/// Extract `src` with the row claiming `path`; `None` when no row claims the
/// path or the extractor produced no facts. For Rust and Go the path travels
/// into the extractor (module paths in Rust, platform suffix in Go). The
/// TypeScript row is path-aware too (T-RUST-18B): Astro endpoint verbs under a
/// `pages/` directory are emitted as `astro_route` decorators, and
/// (T-RUST-18Z) React Router framework exports in `app/root.tsx` as
/// `react_router_root` decorators.
pub fn extract_for_path(path: &str, src: &str) -> Option<FileFacts> {
    let entry = entry_for_path(path)?;
    isolated(path, || {
        if entry.id == "rust" {
            return extract_rust_for_path(path, src);
        }
        if entry.id == "go" {
            return go_extract::extract_go_for_path(path, src);
        }
        if entry.id == "typescript" {
            return typescript::extract_typescript_for_path(path, src);
        }
        (entry.extract)(src)
    })
}

/// The first line of `src` its grammar could not read, if any. The rest of
/// the file is still extracted: only what surrounds that line may be missing.
pub fn unread_line(path: &str, src: &str) -> Option<usize> {
    let tree = match entry_for_path(path)?.id {
        "typescript" => typescript::parse_para_rel(path, src)?,
        "python" => parse_with(tree_sitter_python::LANGUAGE.into(), src)?,
        "rust" => parse_with(tree_sitter_rust::LANGUAGE.into(), src)?,
        "go" => parse_with(tree_sitter_go::LANGUAGE.into(), src)?,
        _ => return None,
    };
    let mut node = tree.root_node();
    if !node.has_error() {
        return None;
    }
    while let Some(inner) = children_of(node).into_iter().find(|c| c.has_error()) {
        node = inner;
    }
    Some(node.start_position().row + 1)
}

/// The outcome of [`first_identifier_line`]: the first line where the
/// name is written as an identifier, no such line, or no tree could be
/// built for the path (no grammar claims it, Astro included, or the
/// parser failed) — the caller counts the last as not checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentifierLine {
    Found(u32),
    Absent,
    Unreadable,
}

/// The outcome of [`identifier_lines`]: every line where the name is
/// written as an identifier (one entry per occurrence, in order), no
/// such line, or no tree could be built (see [`IdentifierLine`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdentifierLines {
    Found(Vec<u32>),
    Absent,
    Unreadable,
}

/// The first line of `src` where `name` is written as an identifier
/// (T-RUST-19GI): a leaf node whose kind names an identifier — plain,
/// property, type, field, shorthand, nested or statement alike, in
/// interpolations and in Rust macro token trees too — whose text is
/// exactly `name`. Comments, strings and JSX text never count, by
/// their node kind. Occurrences are visited in order straight from
/// the byte positions of `name` in `src` (the caller has already
/// discarded the files that do not contain it at all), asking the
/// tree for the smallest node covering each one and stopping at the
/// first that serves: the tree is never walked whole. A position
/// inside an `ERROR` node counts as a mention — when in doubt, list
/// it, never hide it.
pub fn first_identifier_line(path: &str, src: &str, name: &str) -> IdentifierLine {
    match identifier_lines(path, src, name) {
        IdentifierLines::Found(mut lineas) => IdentifierLine::Found(lineas.remove(0)),
        IdentifierLines::Absent => IdentifierLine::Absent,
        IdentifierLines::Unreadable => IdentifierLine::Unreadable,
    }
}

/// Every line of `src` where `name` is written as an identifier, one
/// entry per occurrence (T-RUST-19GK): the same visit as
/// [`first_identifier_line`], collecting instead of stopping at the
/// first — the tree is built once either way, so a caller that needs
/// all the occurrences never parses the file twice. A position inside
/// an `ERROR` node counts as an occurrence, as there.
pub fn identifier_lines(path: &str, src: &str, name: &str) -> IdentifierLines {
    if name.is_empty() {
        return IdentifierLines::Absent;
    }
    let Some(entry) = entry_for_path(path) else {
        return IdentifierLines::Unreadable;
    };
    // Only inside longer words: no parse can find it as an identifier.
    let sigue = |c: char| c.is_alphanumeric() || c == '_';
    if !src.match_indices(name).any(|(i, _)| {
        !src[..i].chars().next_back().is_some_and(sigue)
            && !src[i + name.len()..].chars().next().is_some_and(sigue)
    }) {
        return IdentifierLines::Absent;
    }
    let tree = match entry.id {
        "typescript" => typescript::parse_para_rel(path, src),
        "python" => parse_with(tree_sitter_python::LANGUAGE.into(), src),
        "rust" => parse_with(tree_sitter_rust::LANGUAGE.into(), src),
        "go" => parse_with(tree_sitter_go::LANGUAGE.into(), src),
        _ => return IdentifierLines::Unreadable,
    };
    let Some(tree) = tree else {
        return IdentifierLines::Unreadable;
    };
    let root = tree.root_node();
    let mut lineas: Vec<u32> = Vec::new();
    let mut linea = 1u32;
    let mut hasta = 0usize;
    for (inicio, _) in src.match_indices(name) {
        let fin = inicio + name.len();
        linea += src[hasta..inicio].bytes().filter(|b| *b == b'\n').count() as u32;
        hasta = fin;
        let Some(nodo) = root.descendant_for_byte_range(inicio, fin) else {
            lineas.push(linea);
            continue;
        };
        let mut ancestro = nodo;
        let en_error = loop {
            if ancestro.is_error() {
                break true;
            }
            match ancestro.parent() {
                Some(padre) => ancestro = padre,
                None => break false,
            }
        };
        if en_error {
            lineas.push(linea);
            continue;
        }
        if nodo.child_count() == 0
            && nodo.kind().contains("identifier")
            && nodo.utf8_text(src.as_bytes()).ok() == Some(name)
        {
            lineas.push(linea);
        }
    }
    if lineas.is_empty() {
        IdentifierLines::Absent
    } else {
        IdentifierLines::Found(lineas)
    }
}

pub(crate) fn parse_with(language: tree_sitter::Language, src: &str) -> Option<tree_sitter::Tree> {
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&language).ok()?;
    parser.parse(src, None)
}

/// Extract `src` by language id; `None` when no row has that id or the
/// extractor produced no facts.
pub fn extract_for_language(id: &str, src: &str) -> Option<FileFacts> {
    let entry = entry_for_language(id)?;
    isolated(id, || (entry.extract)(src))
}

#[cfg(test)]
mod aislamiento {
    use super::isolated;

    #[test]
    fn el_panico_de_un_archivo_da_none_y_el_resto_pasa() {
        // T-RUST-19L: la barrera convierte el pánico en omisión con aviso;
        // la corrida nunca se interrumpe a mitad.
        let cae: Option<super::FileFacts> = isolated("roto.py", || panic!("boom"));
        assert!(cae.is_none(), "un archivo fallido se omite, no tumba la corrida");
        let pasa = isolated("bien.py", || Some(super::FileFacts::default()));
        assert!(pasa.is_some(), "el resto de los archivos sigue saliendo");
    }

    #[test]
    fn la_familia_pliega_astro_en_typescript() {
        use super::language_family_for_path;
        assert_eq!(language_family_for_path("src/a.ts"), Some("typescript"));
        assert_eq!(language_family_for_path("src/a.tsx"), Some("typescript"));
        assert_eq!(language_family_for_path("src/a.astro"), Some("typescript"));
        assert_eq!(language_family_for_path("src/a.rs"), Some("rust"));
        assert_eq!(language_family_for_path("main.go"), Some("go"));
        assert_eq!(language_family_for_path("a.py"), Some("python"));
        assert_eq!(language_family_for_path("tsconfig.json"), None);
    }

    #[test]
    fn la_familia_javascript_es_typescript_19fs() {
        // T-RUST-19FS (Acceptance): with `go` or `rust` declared, `.js`
        // files resolve with the TypeScript rules: the family is
        // typescript for every JavaScript extension of the row.
        use super::language_family_for_path;
        for rel in ["src/a.js", "src/a.jsx", "src/a.mjs", "src/a.cjs"] {
            assert_eq!(
                language_family_for_path(rel),
                Some("typescript"),
                "{rel} es familia typescript"
            );
            assert!(super::is_javascript_path(rel), "{rel} es JavaScript");
        }
        assert!(!super::is_javascript_path("src/a.ts"));
        assert!(!super::is_javascript_path("src/a.mts"));
    }

    #[test]
    fn la_primera_mencion_es_un_identificador_exacto() {
        // T-RUST-19GI retorno A: por clase de nodo, sin recorrer el árbol.
        use super::{first_identifier_line, IdentifierLine};
        let busca = |rel: &str, src: &str, nombre: &str| {
            first_identifier_line(rel, src, nombre)
        };
        // Propiedad tras una regex con backtick; la regex no esconde.
        assert_eq!(
            busca("src/a.ts", "const r = /`/g;\nexport const z = { envia: 1 };\n", "envia"),
            IdentifierLine::Found(2)
        );
        // Solo en cadena, comentario, texto JSX o palabra más larga: nada.
        assert_eq!(
            busca("src/a.ts", "const s = \"envia\"; // envia\nconst t = enviaExtra;\n", "envia"),
            IdentifierLine::Absent
        );
        assert_eq!(
            busca("src/a.tsx", "export const u = <p>envia</p>;\n", "envia"),
            IdentifierLine::Absent
        );
        // Interpolados: plantilla TS y f-string de Python.
        assert_eq!(
            busca("src/a.ts", "const s = `x ${f({ envia: 1 })}`;\n", "envia"),
            IdentifierLine::Found(1)
        );
        assert_eq!(
            busca("src/a.py", "x = f\"valor {envia}\"\n", "envia"),
            IdentifierLine::Found(1)
        );
        // Campo en Go y dentro de una macro de Rust.
        assert_eq!(
            busca("src/a.go", "package a\n\nvar _ = c.envia\n", "envia"),
            IdentifierLine::Found(3)
        );
        assert_eq!(
            busca(
                "src/a.rs",
                "macro_rules! marca { ($e:expr) => {}; }\nfn f() { marca!(envia); }\n",
                "envia"
            ),
            IdentifierLine::Found(2)
        );
        // Zona de error: ante la duda cuenta como mención.
        assert_eq!(
            busca("src/a.ts", "@@@ envia @@@\n", "envia"),
            IdentifierLine::Found(1)
        );
        // Sin analizador para la ruta: no leído, nunca «ausente».
        assert_eq!(
            busca("src/a.astro", "envia\n", "envia"),
            IdentifierLine::Unreadable
        );
    }
}
