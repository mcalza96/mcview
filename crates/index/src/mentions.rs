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
use mcview_views::graph::{Graph, Symbol, SymbolIndex};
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

/// One analyzed file under one name: every identifier line where it
/// writes the name when it does, or a failure (counted, never scanned).
enum Lectura {
    Menciona(Vec<u32>),
    SinMencion,
    NoLeida,
}

fn leer_archivo(root: &Path, file: &str, nombre: &str) -> Lectura {
    let Ok(bytes) = std::fs::read(root.join(file)) else {
        return Lectura::NoLeida;
    };
    // Cheap discard first: the standard search.
    let src = String::from_utf8_lossy(&bytes);
    if !src.contains(nombre) {
        return Lectura::SinMencion;
    }
    match mcview_extract::identifier_lines(file, &src, nombre) {
        mcview_extract::IdentifierLines::Found(lineas) => Lectura::Menciona(lineas),
        mcview_extract::IdentifierLines::Absent => Lectura::SinMencion,
        mcview_extract::IdentifierLines::Unreadable => Lectura::NoLeida,
    }
}

/// T-RUST-19GR: the analyzed files that write `name` as an identifier,
/// one line each (`file`, `line`, text). A line that assigns the name
/// is preferred within a file and between files: a constant the index
/// does not keep (Python and TypeScript module values) shows up by it.
pub(crate) fn donde_se_escribe(
    root: &Path,
    analyzed: &[String],
    name: &str,
) -> Vec<(String, u32, String)> {
    let Some(nombre) = nombre_escrito(name) else {
        return Vec::new();
    };
    let asigna = |t: &str| {
        t.split_once(nombre.as_str()).is_some_and(|(_, resto)| {
            let r = resto.trim_start();
            (r.starts_with('=') && !r.starts_with("==") && !r.starts_with("=>"))
                || (r.starts_with(':') && r.contains(" = "))
        })
    };
    let mut filas: Vec<(bool, String, u32, String)> = analyzed
        .par_iter()
        .filter(|f| mcview_extract::entry_for_path(f).is_some())
        .filter_map(|f| {
            let Lectura::Menciona(lineas) = leer_archivo(root, f, &nombre) else {
                return None;
            };
            let src = String::from_utf8_lossy(&std::fs::read(root.join(f)).ok()?).into_owned();
            let textos: Vec<&str> = src.lines().collect();
            let texto = |l: u32| textos.get((l as usize).saturating_sub(1)).map_or("", |t| t.trim());
            let def = lineas.iter().copied().find(|l| asigna(texto(*l)));
            let l = def.or_else(|| lineas.first().copied())?;
            Some((def.is_none(), f.clone(), l, texto(l).to_owned()))
        })
        .collect();
    filas.sort();
    filas.into_iter().map(|(_, f, l, t)| (f, l, t)).collect()
}

/// T-RUST-19GK: the other symbol of a mentioning file, when the graph
/// explains every written occurrence in it. `explicaciones` are
/// `(line, dest-id)` pairs already gathered for the file (definition
/// of another symbol of this name on its line, a firm use of another
/// symbol on that line, a firm module-level site); `importes` are the
/// other symbols this file's resolved import names (one written
/// occurrence each, its line unknown to the graph). An occurrence
/// covered by neither — ambiguous, by-name or unresolved ones never
/// reach `explicaciones` — leaves the file to be checked, as does
/// any surplus the counts cannot assign. `destino` renders a dest id
/// as `archivo::nombre`.
fn otro_de_archivo(
    target_id: Option<&str>,
    file: &str,
    ocurrencias: &[u32],
    explicaciones: &[(u32, String)],
    importes: &[String],
    destino: &BTreeMap<String, String>,
) -> Option<String> {
    let mut por_linea: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
    for linea in ocurrencias {
        por_linea.entry(*linea).or_default().0 += 1;
    }
    let mut total_explicadas = 0usize;
    let mut candidatos: Vec<&str> = Vec::new();
    for (linea, dest) in explicaciones {
        if Some(dest.as_str()) == target_id {
            continue;
        }
        total_explicadas += 1;
        por_linea.entry(*linea).or_default().1 += 1;
        if let Some(q) = destino.get(dest) {
            candidatos.push(q.as_str());
        }
    }
    let creditos = importes
        .iter()
        .filter(|d| Some(d.as_str()) != target_id)
        .count();
    for d in importes {
        if Some(d.as_str()) == target_id {
            continue;
        }
        if let Some(q) = destino.get(d) {
            candidatos.push(q.as_str());
        }
    }
    if total_explicadas == 0 && creditos == 0 {
        return None;
    }
    let deficit: usize = por_linea
        .values()
        .map(|(ocurridas, explicadas)| ocurridas.saturating_sub(*explicadas))
        .sum();
    if deficit > creditos || ocurrencias.len() > total_explicadas + creditos {
        return None;
    }
    candidatos.sort_unstable();
    candidatos.dedup();
    // A definition in this same file names the other symbol when there
    // is one; otherwise the smallest `archivo::nombre`, deterministically.
    let propio = format!("{file}::");
    candidatos
        .iter()
        .find(|q| q.starts_with(propio.as_str()))
        .or_else(|| candidatos.first())
        .map(|q| (*q).to_owned())
}

/// `ids` plus every symbol written with the name of one of their
/// functions or methods.
pub(crate) fn con_homonimos(graph: &Graph, mut ids: BTreeSet<String>) -> BTreeSet<String> {
    let nombres: BTreeSet<String> = graph
        .symbols
        .iter()
        .filter(|s| ids.contains(&s.id) && matches!(s.kind.as_str(), "function" | "method"))
        .filter_map(|s| nombre_escrito(&s.name))
        .collect();
    if !nombres.is_empty() {
        let homonimos = graph
            .symbols
            .iter()
            .filter(|s| nombre_escrito(&s.name).is_some_and(|n| nombres.contains(&n)));
        ids.extend(homonimos.map(|s| s.id.clone()));
    }
    ids
}

/// T-RUST-19GK: the types a call can go through and still reach
/// `target`: the class that contains it and the classes that class
/// names (its bases among them, transitively), plus whatever the graph
/// links to it without a call (a Rust trait to its impls). Naming a
/// class without inheriting from it is kept too: the graph does not
/// tell them apart, and the cost is one more file to check.
fn tipos_que_llegan<'g>(
    target: &Symbol,
    graph: &'g Graph,
    indice: &SymbolIndex<'g>,
    enlazan: &BTreeMap<&str, Vec<&'g str>>,
) -> Vec<&'g Symbol> {
    let es_tipo = |s: &Symbol| matches!(s.kind.as_str(), "class" | "type" | "interface");
    let mut pendientes: Vec<&Symbol> = graph
        .symbols
        .iter()
        .filter(|s| {
            es_tipo(s) && s.file == target.file && s.line <= target.line && target.end <= s.end
        })
        .collect();
    let mut vistos: BTreeSet<&str> = pendientes.iter().map(|s| s.id.as_str()).collect();
    let mut tipos: Vec<&Symbol> = Vec::new();
    while let Some(tipo) = pendientes.pop() {
        tipos.push(tipo);
        for d in graph.strong_edges.get(tipo.id.as_str()).into_iter().flatten() {
            if let Some(s) = indice.get(d).filter(|s| es_tipo(s)) {
                if vistos.insert(s.id.as_str()) {
                    pendientes.push(s);
                }
            }
        }
    }
    let directos = enlazan.get(target.id.as_str()).into_iter().flatten();
    tipos.extend(
        directos
            .filter_map(|id| indice.get(id))
            .filter(|s| es_tipo(s) && !vistos.contains(s.id.as_str())),
    );
    tipos
}

/// The files the answer about `st` already shows: its own, and those
/// of its firm and listed ambiguous uses.
fn archivos_mostrados(st: &SymbolTarget) -> BTreeSet<&str> {
    // T-RUST-19GT: los archivos de los import-only ya se muestran
    // aparte, así que no vuelven como menciones por revisar.
    // T-RUST-19GY: lo mismo con los archivos de `reached_via`: una
    // línea que ya sale ahí no se repite como «different function»,
    // y los totales descuentan el archivo mostrado.
    st.uses
        .iter()
        .chain(&st.ambiguous_uses)
        .map(|u| u.file.as_str())
        .chain(st.import_only.iter().map(|u| u.file.as_str()))
        .chain(
            st.reached_via
                .iter()
                .flat_map(|v| v.uses.iter().map(|u| u.file.as_str())),
        )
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
    let mut ids_destino: BTreeMap<(&str, u32, &str), &str> = BTreeMap::new();
    for s in &graph.symbols {
        let clave = (s.file.as_str(), s.line, s.name.as_str());
        if let Some(clase) = clases.get_mut(&clave) {
            *clase = Some(s.kind.as_str());
            ids_destino.insert(clave, s.id.as_str());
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
        let mut por_archivo: BTreeMap<&str, Vec<u32>> = BTreeMap::new();
        let mut no_leidos = 0usize;
        let resultados: Vec<(&str, Lectura)> = escaneables
            .par_iter()
            .filter(|file| !vistos.iter().all(|v| v.contains(file.as_str())))
            .map(|file| {
                let lectura = leer_archivo(root, file, nombre);
                (file.as_str(), lectura)
            })
            .collect();
        for (file, lectura) in resultados {
            match lectura {
                Lectura::Menciona(lineas) => {
                    por_archivo.insert(file, lineas);
                }
                Lectura::NoLeida => no_leidos += 1,
                Lectura::SinMencion => {}
            }
        }
        // T-RUST-19GK: por archivo candidato, las explicaciones del
        // grafo para este nombre — definiciones de otro símbolo en su
        // línea, usos firmes de otro símbolo en su línea (`call_order`
        // no sintético dentro del origen, como `call_site_with`) y
        // sitios firmes de nivel de módulo — más los importes ya
        // resueltos a otro símbolo. Ambiguo, por nombre o sin resolver
        // nunca entra aquí; sin el dato, el archivo queda por revisar.
        let candidatos: BTreeSet<&str> = por_archivo.keys().copied().collect();
        let indice = graph.index();
        let mut explicaciones: BTreeMap<&str, Vec<(u32, String)>> = BTreeMap::new();
        let mut importes: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        let mut destino: BTreeMap<String, String> = BTreeMap::new();
        let registra = |dest: &str, destino: &mut BTreeMap<String, String>| {
            if let Some(s) = indice.get(dest) {
                destino
                    .entry(dest.to_owned())
                    .or_insert_with(|| format!("{}::{}", s.file, s.name));
            }
        };
        for s in &graph.symbols {
            if !candidatos.contains(s.file.as_str()) {
                continue;
            }
            if nombre_escrito(&s.name).as_deref() == Some(nombre.as_str()) {
                explicaciones
                    .entry(s.file.as_str())
                    .or_default()
                    .push((s.line, s.id.clone()));
                registra(&s.id, &mut destino);
            }
        }
        for s in &graph.symbols {
            if !candidatos.contains(s.file.as_str()) {
                continue;
            }
            let file = s.file.as_str();
            let Some(dests) = graph.strong_edges.get(s.id.as_str()) else {
                continue;
            };
            let sinteticos = graph.synthetic_call_order.get(s.id.as_str());
            for d in dests {
                let Some(dest) = indice.get(d.as_str()) else {
                    continue;
                };
                if nombre_escrito(&dest.name).as_deref() != Some(nombre.as_str()) {
                    continue;
                }
                let Some(orden) = graph.call_order.get(s.id.as_str()) else {
                    continue;
                };
                for (linea, t) in orden {
                    if t != d
                        || *linea < s.line
                        || (s.end != 0 && *linea > s.end)
                        || sinteticos
                            .is_some_and(|ss| ss.iter().any(|(sl, st)| sl == linea && st == t))
                    {
                        continue;
                    }
                    explicaciones
                        .entry(file)
                        .or_default()
                        .push((*linea, d.clone()));
                    registra(d, &mut destino);
                }
            }
        }
        for (owner, filas) in &graph.call_sites {
            if !candidatos.contains(owner.as_str()) {
                continue;
            }
            for fila in filas {
                if !fila.strong || fila.line == 0 || fila.name != *nombre {
                    continue;
                }
                for d in &fila.targets {
                    let Some(dest) = indice.get(d.as_str()) else {
                        continue;
                    };
                    if nombre_escrito(&dest.name).as_deref() != Some(nombre.as_str()) {
                        continue;
                    }
                    explicaciones
                        .entry(owner.as_str())
                        .or_default()
                        .push((fila.line, d.clone()));
                    registra(d, &mut destino);
                }
            }
        }
        for file in &candidatos {
            let Some(dests) = graph.strong_module_refs.get(*file) else {
                continue;
            };
            let mut vistos: BTreeSet<&str> = BTreeSet::new();
            for d in dests {
                let Some(dest) = indice.get(d.as_str()) else {
                    continue;
                };
                if dest.file.as_str() == *file
                    || nombre_escrito(&dest.name).as_deref() != Some(nombre.as_str())
                    || !vistos.insert(d.as_str())
                {
                    continue;
                }
                importes.entry(file).or_default().push(d.clone());
                registra(d, &mut destino);
            }
        }
        let mut enlazan: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (origen, filas) in &graph.synthetic_call_order {
            for (_, d) in filas {
                enlazan.entry(d.as_str()).or_default().push(origen.as_str());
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
            let target_id = ids_destino
                .get(&(st.file.as_str(), st.line, st.symbol.as_str()))
                .copied();
            let tipos = target_id
                .and_then(|id| indice.get(id))
                .map_or_else(Vec::new, |t| tipos_que_llegan(t, graph, &indice, &enlazan));
            // A use (not a definition) of the same name in one of those
            // types may be a call that ends in the target.
            let puede_llegar = |file: &str| {
                explicaciones.get(file).into_iter().flatten().any(|(linea, d)| {
                    indice.get(d).is_some_and(|s| {
                        (s.file != file || s.line != *linea)
                            && tipos
                                .iter()
                                .any(|t| t.file == s.file && t.line <= s.line && s.end <= t.end)
                    })
                })
            };
            let mut por_revisar: Vec<NameMentionFile> = Vec::new();
            let mut de_otra: Vec<NameMentionFile> = Vec::new();
            let mut total_producto = 0usize;
            let mut total_pruebas = 0usize;
            let mut total_otra = 0usize;
            for (file, lineas) in &por_archivo {
                if excluidos.contains(file) {
                    continue;
                }
                if cfg.is_product(file) {
                    total_producto += 1;
                    let otro = otro_de_archivo(
                        target_id,
                        file,
                        lineas,
                        explicaciones.get(*file).map_or(&[], Vec::as_slice),
                        importes.get(*file).map_or(&[], Vec::as_slice),
                        &destino,
                    )
                    .filter(|_| !puede_llegar(file));
                    let entrada = NameMentionFile {
                        file: file.to_string(),
                        line: lineas.first().copied().unwrap_or(0),
                        other_symbol: otro.clone().unwrap_or_default(),
                    };
                    if otro.is_some() {
                        total_otra += 1;
                        de_otra.push(entrada);
                    } else {
                        por_revisar.push(entrada);
                    }
                } else {
                    total_pruebas += 1;
                }
            }
            // T-RUST-19GK: to be checked first, then other-symbol
            // files; `por_archivo` already walks paths in order, so
            // each group is sorted. The cap still applies to the list.
            por_revisar.extend(de_otra);
            por_revisar.truncate(MAX_NAME_MENTION_FILES);
            let st = &mut brief.symbol_targets[idx];
            st.name_mentions = Some(NameMentions {
                name: nombre.clone(),
                product_total: total_producto,
                test_total: total_pruebas,
                other_symbol_total: total_otra,
                files: por_revisar,
                unread_files: no_leidos + omitidos,
            });
        }
    }
}
