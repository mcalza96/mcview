//! T-RUST-19GI: files that write a function's name as an identifier
//! without being confirmed as users. The index owns the disk and the
//! analyzed file list, so the scan lives here: the standard byte
//! search for the name discards almost every file, and only the
//! candidates are parsed — with the tree-sitter grammars of
//! `mcview-extract` ([`mcview_extract::first_identifier_line`]), whose
//! node kinds decide what is an identifier and what is a comment,
//! a string or JSX text. Files are read in parallel with rayon, as
//! elsewhere in this crate. Files the walk left out for size
//! (`js_omitted`, counted by the caller) join the unread total of
//! JavaScript and TypeScript targets, the only ones they could use.

use mcview_views::config::ProjectConfig;
use mcview_views::graph::Graph;
use mcview_views::orient::{
    NameMentionFile, NameMentions, OrientBrief, SymbolTarget, MAX_NAME_MENTION_FILES,
};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The name as written in code: the last segment of a graph symbol
/// name (`Type::method`), if what remains is a plain identifier.
fn nombre_escrito(symbol: &str) -> Option<String> {
    let nombre = symbol
        .rsplit("::")
        .next()
        .unwrap_or(symbol)
        .rsplit('.')
        .next()
        .unwrap_or(symbol);
    let mut chars = nombre.chars();
    let primero = chars.next()?;
    if !(primero.is_alphabetic() || primero == '_' || primero == '$')
        || !chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$')
    {
        return None;
    }
    Some(nombre.to_owned())
}

/// One analyzed file under one name: its first identifier line when
/// it writes the name, or a failure (counted, never scanned).
enum Lectura {
    Menciona(u32),
    SinMencion,
    NoLeida,
}

/// The files the answer about `st` already shows: its own, and those
/// of its firm and listed ambiguous uses.
fn archivos_mostrados(st: &SymbolTarget) -> BTreeSet<&str> {
    st.uses
        .iter()
        .chain(&st.ambiguous_uses)
        .map(|u| u.file.as_str())
        .chain([st.file.as_str()])
        .collect()
}

/// Fill `name_mentions` of every function/method target of `brief`
/// (T-RUST-19GI): one scan per distinct written name over the
/// analyzed files, then each target discounts its own file and the
/// files of its firm and listed ambiguous uses. `js_omitted` counts
/// the JavaScript files the walk did not read for size: without them
/// checked, no answer about a JS/TS function claims to be complete.
pub(crate) fn rellenar_menciones(
    brief: &mut OrientBrief,
    graph: &Graph,
    cfg: &ProjectConfig,
    root: &Path,
    analyzed: &[String],
    js_omitted: usize,
) {
    if brief.symbol_targets.is_empty() {
        return;
    }
    // Only the targets' own symbols matter: the graph is never copied.
    let mut clases: BTreeMap<(&str, u32, &str), Option<&str>> = brief
        .symbol_targets
        .iter()
        .map(|st| ((st.file.as_str(), st.line, st.symbol.as_str()), None))
        .collect();
    for s in &graph.symbols {
        if let Some(clase) = clases.get_mut(&(s.file.as_str(), s.line, s.name.as_str())) {
            *clase = Some(s.kind.as_str());
        }
    }
    let mut por_nombre: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (idx, st) in brief.symbol_targets.iter().enumerate() {
        let kind = clases.get(&(st.file.as_str(), st.line, st.symbol.as_str()));
        if !matches!(kind, Some(Some("function" | "method"))) {
            continue;
        }
        if let Some(nombre) = nombre_escrito(&st.symbol) {
            por_nombre.entry(nombre).or_default().push(idx);
        }
    }
    if por_nombre.is_empty() {
        return;
    }
    let escaneables: Vec<&String> = analyzed
        .iter()
        .filter(|f| mcview_extract::entry_for_path(f).is_some())
        .collect();
    for (nombre, indices) in &por_nombre {
        // A file every target of this name already shows needs no parse.
        let vistos: Vec<BTreeSet<&str>> = indices
            .iter()
            .map(|&idx| archivos_mostrados(&brief.symbol_targets[idx]))
            .collect();
        let mut por_archivo: BTreeMap<&str, u32> = BTreeMap::new();
        let mut no_leidos = 0usize;
        let resultados: Vec<(&str, Lectura)> = escaneables
            .par_iter()
            .filter(|file| !vistos.iter().all(|v| v.contains(file.as_str())))
            .map(|file| {
                let lectura = match std::fs::read(root.join(file.as_str())) {
                    Err(_) => Lectura::NoLeida,
                    Ok(bytes) => {
                        // Cheap discard first: the standard search.
                        let src = String::from_utf8_lossy(&bytes);
                        if !src.contains(nombre.as_str()) {
                            Lectura::SinMencion
                        } else {
                            match mcview_extract::first_identifier_line(
                                file, &src, nombre,
                            ) {
                                mcview_extract::IdentifierLine::Found(linea) => {
                                    Lectura::Menciona(linea)
                                }
                                mcview_extract::IdentifierLine::Absent => {
                                    Lectura::SinMencion
                                }
                                mcview_extract::IdentifierLine::Unreadable => {
                                    Lectura::NoLeida
                                }
                            }
                        }
                    }
                };
                (file.as_str(), lectura)
            })
            .collect();
        for (file, lectura) in resultados {
            match lectura {
                Lectura::Menciona(linea) => {
                    por_archivo.insert(file, linea);
                }
                Lectura::NoLeida => no_leidos += 1,
                Lectura::SinMencion => {}
            }
        }
        for &idx in indices {
            let st = &brief.symbol_targets[idx];
            let excluidos = archivos_mostrados(st);
            // An omitted `.js` can only hide users of a JS/TS function.
            let omitidos = if mcview_extract::language_family_for_path(&st.file)
                == mcview_extract::language_family_for_path("a.js")
            {
                js_omitted
            } else {
                0
            };
            let mut producto: Vec<NameMentionFile> = Vec::new();
            let mut total_producto = 0usize;
            let mut total_pruebas = 0usize;
            for (file, linea) in &por_archivo {
                if excluidos.contains(file) {
                    continue;
                }
                if cfg.is_product(file) {
                    total_producto += 1;
                    if producto.len() < MAX_NAME_MENTION_FILES {
                        producto.push(NameMentionFile {
                            file: file.to_string(),
                            line: *linea,
                        });
                    }
                } else {
                    total_pruebas += 1;
                }
            }
            let st = &mut brief.symbol_targets[idx];
            st.name_mentions = Some(NameMentions {
                name: nombre.clone(),
                product_total: total_producto,
                test_total: total_pruebas,
                files: producto,
                unread_files: no_leidos + omitidos,
            });
        }
    }
}
