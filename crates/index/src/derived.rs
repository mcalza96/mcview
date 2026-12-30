//! Derived state: resolved graph → views graph, PageRank, duplicates,
//! runtime census. The conversions are the ones that used to live in
//! `crates/cli/src/main.rs` (`to_project_config`, `to_views_graph`,
//! `read_runtime`), moved verbatim; the caching around them is the new
//! part (see `Index::ensure_derived` in `lib.rs`).

use mcview_facts::{is_git_tree, Config as FactsConfig, FileFacts};
use mcview_views::config::ProjectConfig;
use mcview_views::duplicates::statement_count;
use mcview_views::graph::Graph as ViewsGraph;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// `ProjectConfig` (lo que leen las vistas) desde el `Config` de hechos.
/// Solo cableado: las reglas (`module_of`, `is_product_dir`, ...) viven en
/// los crates, no aquí. (Verbatim from the old CLI.)
pub(crate) fn to_project_config(cfg: &FactsConfig) -> ProjectConfig {
    let string_values = |value: &toml::Value| -> BTreeMap<String, String> {
        match value {
            toml::Value::Table(t) => t
                .iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                .collect(),
            _ => BTreeMap::new(),
        }
    };
    let string_lists = |value: &toml::Value| -> BTreeMap<String, Vec<String>> {
        match value {
            toml::Value::Table(t) => t
                .iter()
                .map(|(k, v)| {
                    let items = match v {
                        toml::Value::Array(items) => items
                            .iter()
                            .filter_map(|i| i.as_str().map(str::to_owned))
                            .collect(),
                        toml::Value::String(s) => vec![s.clone()],
                        _ => Vec::new(),
                    };
                    (k.clone(), items)
                })
                .collect(),
            _ => BTreeMap::new(),
        }
    };
    ProjectConfig {
        name: cfg.name.clone(),
        index_root: cfg.root.clone(),
        project_root: PathBuf::new(),
        root_dirs: cfg.root_dirs.clone(),
        product_dirs: cfg.product_dirs.clone(),
        external_dirs: cfg.external_dirs.clone(),
        // T-RUST-19FD: the [exclude] rules travel to the views so an
        // unresolved target naming an existing excluded file can say so.
        excluded_patterns: cfg.excluded_patterns.clone(),
        ignored_dirs: cfg.ignored_dirs.iter().cloned().collect(),
        declared_exclude_dirs: cfg.declared_exclude_dirs.clone(),
        modules: cfg.modules.clone(),
        areas: cfg.areas.clone(),
        surfaces: cfg.surfaces.clone(),
        crosscutting_modules: cfg.crosscutting_modules.clone(),
        observability: cfg.observability.clone(),
        transport: cfg.transport.clone(),
        dispatch: string_values(&cfg.dispatch),
        seams: string_lists(&cfg.seams),
        services: string_values(&cfg.services),
        locks: cfg
            .locks
            .iter()
            .map(|v| serde_json::to_value(v).unwrap_or_default())
            .collect(),
    }
}

/// Declared primitives for the views, from the facts config
/// (`[primitives.<nombre>]`). Only wiring: the match rules live in
/// `views::primitives`, not here.
pub(crate) fn primitive_decls(
    cfg: &FactsConfig,
) -> BTreeMap<String, mcview_views::primitives::PrimitiveDecl> {
    cfg.primitives
        .iter()
        .map(|(k, v)| {
            (
                k.clone(),
                mcview_views::primitives::PrimitiveDecl {
                    canonical: v.canonical.clone(),
                    raw: v.raw.clone(),
                },
            )
        })
        .collect()
}

/// Reference sites in the range of `sym` that belong to it: the innermost
/// enclosing function wins, so those of a nested function are its own.
/// T-RUST-19FS (punto 5): the ranges of the strictly-smaller functions are
/// merged once per call and a site is covered (or not) by binary search,
/// instead of rescanning every function for every site of every function.
fn own_sites<'a>(
    ff: &'a FileFacts,
    sym: &mcview_facts::SymbolFact,
) -> Vec<&'a mcview_facts::RefSite> {
    let span_sym = sym.end.saturating_sub(sym.line);
    let mut internos: Vec<(u32, u32)> = ff
        .symbols
        .iter()
        .filter(|o| {
            o.kind == "function"
                && (o.line, &o.name) != (sym.line, &sym.name)
                && o.end.saturating_sub(o.line) < span_sym
        })
        .map(|o| (o.line, o.end))
        .collect();
    internos.sort_unstable();
    let mut fundidos: Vec<(u32, u32)> = Vec::with_capacity(internos.len());
    for (a, b) in internos {
        match fundidos.last_mut() {
            Some(last) if a <= last.1 => {
                if b > last.1 {
                    last.1 = b;
                }
            }
            _ => fundidos.push((a, b)),
        }
    }
    let cubierto = |line: u32| {
        let i = fundidos.partition_point(|&(a, _)| a <= line);
        i > 0 && line <= fundidos[i - 1].1
    };
    ff.ref_sites
        .iter()
        .filter(|s| sym.line <= s.line && s.line <= sym.end && !cubierto(s.line))
        .collect()
}

/// T-RUST-19FS (punto 5): the own sites of every function of a file,
/// computed once per file (one scan of the functions per site, instead of
/// one scan per site per function). Slot `i` (parallel to `ff.symbols`)
/// holds the sites whose innermost enclosing function is symbol `i`, with
/// the same rule as [`own_sites`]: a candidate owns a site when no function
/// of another `(line, name)` with a strictly smaller span also covers it.
fn sitios_por_funcion<'a>(ff: &'a FileFacts) -> Vec<Vec<&'a mcview_facts::RefSite>> {
    let mut out: Vec<Vec<&mcview_facts::RefSite>> = vec![Vec::new(); ff.symbols.len()];
    let funciones: Vec<usize> = (0..ff.symbols.len())
        .filter(|&i| ff.symbols[i].kind == "function")
        .collect();
    if funciones.is_empty() {
        return out;
    }
    let span = |i: usize| ff.symbols[i].end.saturating_sub(ff.symbols[i].line);
    for site in &ff.ref_sites {
        let cand: Vec<usize> = funciones
            .iter()
            .copied()
            .filter(|&i| {
                let o = &ff.symbols[i];
                o.line <= site.line && site.line <= o.end
            })
            .collect();
        if cand.is_empty() {
            continue;
        }
        // Smallest span per distinct `(line, name)` among the candidates,
        // best first: the winner supplies the threshold for the others.
        let mut por_clave: Vec<(u32, &str, u32)> = Vec::new();
        for &i in &cand {
            let o = &ff.symbols[i];
            let sp = span(i);
            match por_clave
                .iter_mut()
                .find(|(l, n, _)| *l == o.line && *n == o.name)
            {
                Some(e) => {
                    if sp < e.2 {
                        e.2 = sp;
                    }
                }
                None => por_clave.push((o.line, o.name.as_str(), sp)),
            }
        }
        por_clave.sort_by_key(|e| e.2);
        let (b1_line, b1_name, b1_span) = por_clave[0];
        let b2_span = por_clave.get(1).map(|e| e.2);
        for &i in &cand {
            let o = &ff.symbols[i];
            let umbral = if (o.line, o.name.as_str()) == (b1_line, b1_name) {
                b2_span
            } else {
                Some(b1_span)
            };
            if umbral.is_none_or(|u| span(i) <= u) {
                out[i].push(site);
            }
        }
    }
    out
}

/// Per-function match inputs for `views::primitives::analyze` over the
/// indexed facts: one entry per function symbol, its called paths
/// (resolved; a pathless site travels as its bare name) and its string
/// literals. A site belongs to the innermost enclosing function range.
pub(crate) fn primitive_entries(
    facts: &BTreeMap<String, FileFacts>,
) -> Vec<mcview_views::primitives::PrimitiveEntry> {
    use mcview_views::primitives::PrimitiveEntry;
    let mut out = Vec::new();
    for (rel, ff) in facts {
        // T-RUST-19FS (punto 5): the own sites of the file, marked once.
        let propios = sitios_por_funcion(ff);
        for (idx_sym, sym) in ff.symbols.iter().enumerate() {
            if sym.kind != "function" {
                continue;
            }
            let mut calls: Vec<String> = propios[idx_sym]
                .iter()
                .copied()
                .map(|s| {
                    if !s.path.is_empty() {
                        s.path.clone()
                    } else if !s.lexico {
                        // Method/attribute call on a receiver (`x.kill()`):
                        // no static path and non-lexical. The leading dot
                        // keeps it apart from a free name, so a marker with
                        // a path never names it (T-RUST-19BS).
                        format!(".{}", s.name)
                    } else {
                        s.name.clone()
                    }
                })
                .collect();
            calls.sort();
            calls.dedup();
            let mut literals: Vec<String> = ff
                .strings
                .iter()
                .filter(|l| l.line == sym.line && l.name == sym.name)
                .map(|l| l.value.clone())
                .collect();
            literals.sort();
            literals.dedup();
            let qualified = if sym.module.is_empty() {
                sym.name.clone()
            } else {
                format!("{}::{}", sym.module, sym.name)
            };
            out.push(PrimitiveEntry {
                file: rel.clone(),
                line: sym.line,
                name: sym.name.clone(),
                qualified,
                calls,
                literals,
            });
        }
    }
    out.sort_by(|a, b| (&a.file, a.line, &a.name).cmp(&(&b.file, b.line, &b.name)));
    out
}

/// El grafo resuelto (`mcview-graph`, espejo de `core.Project`) al grafo
/// exportado que consumen las vistas (`views::graph`, espejo del JSON del
/// oráculo). Conversión ordenada (BTreeMap/vectores ordenados): el mismo
/// árbol da la misma salida. (Verbatim from the old CLI.)
pub(crate) fn to_views_graph(g: mcview_graph::Graph) -> ViewsGraph {
    use mcview_views::graph::{Symbol, Weight};
    // `levels` lee el grafo entero: se calcula antes de consumirlo.
    let levels = g.levels();
    let mut symbols: Vec<Symbol> = g
        .symbols
        .into_iter()
        .map(|(id, s)| Symbol {
            id,
            name: s.name,
            kind: s.kind,
            file: s.file,
            line: s.line as u32,
            end: s.end as u32,
        })
        .collect();
    symbols.sort_by(|a, b| a.id.cmp(&b.id));
    let set_to_sorted = |set: BTreeSet<String>| -> Vec<String> { set.into_iter().collect() };
    // T-RUST-19GB enmienda 2: la entrada aparte de la vista fusiona
    // las llamadas reales con los sitios marcados del grafo (con su
    // `not_call`); `--calls` los salta y `--orient` los lee.
    let a_vistas = |c: mcview_graph::CallSite| mcview_views::graph::CallSite {
        line: c.line as u32,
        name: c.name,
        resolution: c.resolution,
        receiver_type: c.receiver_type,
        proof: c.proof,
        strong: c.strong,
        not_call: c.not_call,
        exact_construction: c.exact_construction,
        targets: c.targets,
        weak_targets: c.weak_targets,
    };
    let mut call_sites: BTreeMap<String, Vec<mcview_views::graph::CallSite>> = g
        .call_sites
        .into_iter()
        .map(|(k, v)| (k, v.into_iter().map(&a_vistas).collect()))
        .collect();
    for (k, filas) in g.marked_sites {
        call_sites
            .entry(k)
            .or_default()
            .extend(filas.into_iter().map(&a_vistas));
    }
    ViewsGraph {
        symbols,
        edges: g
            .edges
            .into_iter()
            .map(|(k, v)| (k, set_to_sorted(v)))
            .collect(),
        strong_edges: g
            .strong_edges
            .into_iter()
            .map(|(k, v)| (k, set_to_sorted(v)))
            .collect(),
        weights: g
            .weights
            .into_iter()
            .map(|((o, t), w)| Weight {
                origin: o,
                target: t,
                weight: w,
            })
            .collect(),
        call_order: g
            .call_order
            .into_iter()
            .map(|(k, v)| (k, v.into_iter().map(|(l, s)| (l as u32, s)).collect()))
            .collect(),
        synthetic_call_order: g
            .synthetic_call_order
            .into_iter()
            .map(|(k, v)| (k, v.into_iter().map(|(l, s)| (l as u32, s)).collect()))
            .collect(),
        call_sites,
        // T-RUST-19GT: los sitios de import locales viajan tal cual.
        import_sites: g.import_sites,
        branches: g.branches,
        module_refs: g
            .module_refs
            .into_iter()
            .map(|(k, v)| (k, set_to_sorted(v)))
            .collect(),
        strong_module_refs: g
            .strong_module_refs
            .into_iter()
            .map(|(k, v)| (k, set_to_sorted(v)))
            .collect(),
        // T-RUST-19EY: los usos indirectos y las líneas de miembro se
        // acarrean tal cual (ya vienen ordenados y sin duplicados del
        // grafo); la ficha los consume sin tocar conteos.
        via_uses: g
            .via_uses
            .into_iter()
            .map(|(k, filas)| {
                (
                    k,
                    filas
                        .into_iter()
                        .map(|f| mcview_views::graph::ViaUse {
                            origin: f.origin,
                            symbol: f.symbol,
                            file: f.file,
                            line: f.line,
                            via: f.via,
                        })
                        .collect(),
                )
            })
            .collect(),
        const_member_lines: g.const_member_lines,
        // T-RUST-19GO rework: el dueño real de cada método, sus traits
        // de impl, el módulo definidor y los crates del workspace se
        // acarrean tal cual para las consultas calificadas de `--orient`.
        dueno: g.dueno,
        impl_traits: g
            .impl_traits
            .into_iter()
            .map(|(k, v)| (k, set_to_sorted(v)))
            .collect(),
        // T-RUST-19GY devolución 1 (v13 del blob): la herencia real de
        // cada tipo a ids de sus bases directas, tal cual.
        bases_directas: g
            .bases_directas
            .into_iter()
            .map(|(k, v)| (k, set_to_sorted(v)))
            .collect(),
        symmod: g.symmod,
        crate_names: g.crate_names,
        // v9: tal cual.
        analyzed_files: g.analyzed_files.into_iter().collect(),
        file_refs: g
            .file_refs
            .into_iter()
            .map(|(k, v)| (k, v.into_iter().collect()))
            .collect(),
        file_reexports: g
            .file_reexports
            .into_iter()
            .map(|(k, v)| (k, v.into_iter().collect()))
            .collect(),
        roots: g.roots.into_iter().collect(),
        product_roots: g.product_roots.into_iter().collect(),
        reasons: g.reasons,
        roots_by_reason: g
            .roots_by_reason
            .into_iter()
            .map(|(k, v)| (k, set_to_sorted(v)))
            .collect(),
        levels: levels
            .into_iter()
            .map(|(k, v)| (k, set_to_sorted(v)))
            .collect(),
        pagerank: Vec::new(),
    }
}

/// Censo de ejecución (`graph/runtime.py:observed` + `summary`). Sin
/// `.mcview/*liveness*.jsonl` ni `.salud/*liveness*.jsonl` vuelve vacío,
/// igual que Python. (Ported from the old CLI `read_runtime`, over the
/// views symbols — same rows, same ±3-line matching, same output map.)
pub(crate) fn read_runtime(
    root: &Path,
    symbols: &[mcview_views::graph::Symbol],
) -> BTreeMap<String, i64> {
    let mut rows: BTreeMap<String, BTreeMap<String, (i64, i64)>> = BTreeMap::new();
    for dir in [".mcview", ".salud"] {
        let dir_path = root.join(dir);
        // T-SEG-04: el estado bajo `.mcview/` alcanzado por un enlace no
        // sirve ni para leer (`state_path_ok` no mira `.salud/`).
        if !mcview_facts::state_path_ok(&dir_path) {
            continue;
        }
        let entries = match std::fs::read_dir(&dir_path) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let mut files: Vec<std::path::PathBuf> = entries.flatten().map(|e| e.path()).collect();
        files.sort();
        for path in files {
            let fname = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !fname.contains("liveness") || !fname.ends_with(".jsonl") {
                continue;
            }
            if !mcview_facts::state_path_ok(&path) {
                continue;
            }
            let text = match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(_) => continue,
            };
            for line in text.lines() {
                let v: serde_json::Value = match serde_json::from_str(line) {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                let f = v.get("f").and_then(|x| x.as_str()).unwrap_or("");
                let q = v.get("q").and_then(|x| x.as_str()).unwrap_or("");
                if f.is_empty() || q.is_empty() {
                    continue;
                }
                let name = q.rsplit('.').next().unwrap_or(q).to_owned();
                let l = v.get("l").and_then(|x| x.as_i64()).unwrap_or(0);
                let t = v.get("t").and_then(|x| x.as_i64()).unwrap_or(0);
                let entry = rows
                    .entry(f.to_owned())
                    .or_default()
                    .entry(name)
                    .or_insert((l, t));
                if t < entry.1 {
                    *entry = (l, t);
                }
            }
        }
    }
    if rows.is_empty() {
        return BTreeMap::new();
    }
    let known: BTreeSet<&str> = symbols.iter().map(|s| s.file.as_str()).collect();
    let mut by_suffix: BTreeMap<String, String> = BTreeMap::new();
    for f in rows.keys() {
        let parts: Vec<&str> = f.trim_matches('/').split('/').collect();
        for i in 0..parts.len() {
            let cand = parts[i..].join("/");
            if known.contains(cand.as_str()) {
                by_suffix.insert(f.clone(), cand);
                break;
            }
        }
    }
    let mut out: BTreeMap<String, i64> = BTreeMap::new();
    for (f, names) in &rows {
        let rel = match by_suffix.get(f) {
            Some(r) => r,
            None => continue,
        };
        for s in symbols.iter().filter(|s| &s.file == rel) {
            if let Some((line, t)) = names.get(&s.name) {
                if (*line - s.line as i64).abs() <= 3 {
                    out.insert(s.id.clone(), *t);
                }
            }
        }
    }
    out
}

/// Aplica el mínimo de statements de Python (`_fingerprint(body, min)`):
/// el extract transporta la huella sin filtrar y el conteo se lee de la
/// propia huella (`statement_count`). Con mínimo ≤ 0 una función python
/// sin cuerpo rinde `"Module([])"`, como el oráculo. Es el `fingerprinted`
/// que el CLI de T-RUST-07B tenía inline, movido con el resto de la
/// unión (T-RUST-07B retorno 1).
fn fingerprinted(skeleton: Option<String>, min: usize, python_row: bool) -> Option<String> {
    match skeleton {
        Some(s) if !s.is_empty() && statement_count(&s) >= min => Some(s),
        _ if min == 0 && python_row => Some("Module([])".to_owned()),
        _ => None,
    }
}

/// Whether a homonym copy counts as exported (T-RUST-18T; since the
/// M-482 retorno both exported and local copies count, and the flag
/// only feeds the local-PascalCase rule). TypeScript trusts both
/// export rows: `default_exports` and `named_exports` (`export function
/// save` was the documented gap — the facts carried no named-export
/// signal — closed by recording it). Python treats a public name as
/// exported (no `export` keyword there; a leading underscore is the privacy
/// mark). Other languages carry no signal in facts and are not punished.
fn homonym_exported(
    rel: &str,
    name: &str,
    default_exports: &[String],
    named_exports: &[String],
) -> bool {
    if default_exports.iter().any(|n| n == name) || named_exports.iter().any(|n| n == name) {
        return true;
    }
    let lower = rel.to_ascii_lowercase();
    if lower.ends_with(".py") || lower.ends_with(".pyi") {
        return !name.starts_with('_');
    }
    let is_ts = [
        ".ts", ".tsx", ".js", ".jsx", ".mts", ".cts", ".mjs", ".cjs",
    ]
    .iter()
    .any(|e| lower.ends_with(e));
    if is_ts {
        return false;
    }
    true
}

/// Whether a call site was written with a Rust path qualifier
/// (T-RUST-19T): `crate::m::f`, `super::f`, `self::f` and `Tipo::f`
/// all resolve to a `::`-joined path ending in the called name,
/// while a bare call (`f()`, recursion) resolves to nothing (`""`).
/// TypeScript type refs carry a module specifier in `path`
/// (`./x`, `express` — never `::`), so they stay out; only the
/// Rust row resolves paths (T-RUST-04Q), so other languages keep
/// `qualified_calls` empty and never change behavior.
fn is_qualified_path(path: &str, name: &str) -> bool {
    path.contains("::") && path.rsplit("::").next() == Some(name)
}

/// Build the `homonyms::HomonymEntry` list from per-file facts
/// (T-RUST-18N, noise rules T-RUST-18T): every function with a body
/// skeleton, WITHOUT the duplicates minimum-statements filter — the
/// trivial-name rule (`analyze` drops identical 1-statement groups,
/// keeps diverged ones) needs the 1-statement bodies to see the
/// divergence. Files out of the census (`excluded_from_duplicates`),
/// the `test` area and symbols under `#[test]`/`#[cfg(test)]`
/// never enter; entries without a body skeleton are not comparable
/// and are skipped by `analyze`. `top_level` dies on containment: a
/// function strictly inside another function/class range is a
/// closure, a handler or a method — never module level (rule 2;
/// one-line nests with identical ranges are the known blind spot).
/// Order is by path (deterministic; variant order is first-seen).
pub(crate) fn homonym_entries(
    facts: &BTreeMap<String, FileFacts>,
    cfg: &FactsConfig,
) -> Vec<mcview_views::homonyms::HomonymEntry> {
    facts
        .iter()
        .flat_map(|(rel, ff)| homonym_entries_of(rel, ff, cfg))
        .collect()
}

/// The entries of one file (see [`homonym_entries`]).
pub(crate) fn homonym_entries_of(
    rel: &str,
    ff: &FileFacts,
    cfg: &FactsConfig,
) -> Vec<mcview_views::homonyms::HomonymEntry> {
    use mcview_views::homonyms::HomonymEntry;
    let mut out = Vec::new();
    if cfg.excluded_from_duplicates(rel) || cfg.area_of(rel) == "test" {
        return out;
    }
    // T-RUST-19AS: el código externo no produce homónimos ni copias
    // entre tipos (ambos salen de estas entradas): se lee para
    // resolver, pero sus copias no forman grupo.
    if cfg.is_external(rel) {
        return out;
    }
    // T-RUST-19FS (punto 4): JavaScript se lee para seguir usos; no forma
    // homónimos (copias compiladas o scripts copiados no son grupos).
    if mcview_extract::is_javascript_path(rel) {
        return out;
    }
    // T-RUST-18Y: delegation evidence rides on the entries so the
    // chokepoint (`analyze`) can tell a layered call apart from a
    // real divergence. `file_refs` is per file: the names it
    // references outside every symbol range — exactly what the
    // graph files under `module_refs` (a static `import { f }`
    // surfaces as ordinary identifier sites, so the import itself
    // is the evidence; no import table needed). `calls` below is
    // per function. Both travel as bare names (the graph's
    // by-name pass).
    let mut file_refs: Vec<String> = ff
        .ref_sites
        .iter()
        .filter(|s| !s.name.is_empty())
        .filter(|s| {
            !ff.symbols
                .iter()
                .any(|o| o.line <= s.line && s.line <= o.end)
        })
        // Issue #163: a reference whose resolved path is a symbol of
        // this same file (`use super::{f}` in a test module, `use
        // self::f`) is the file naming itself, never another layer.
        // Only the Rust row resolves paths; elsewhere `path` is empty
        // and nothing changes.
        .filter(|s| {
            s.path.is_empty()
                || !ff.symbols.iter().any(|o| {
                    o.name == s.name
                        && (if o.module.is_empty() {
                            s.path == o.name
                        } else {
                            s.path == format!("{}::{}", o.module, o.name)
                        })
                })
        })
        .map(|s| s.name.clone())
        .collect();
    file_refs.sort();
    file_refs.dedup();
    // T-RUST-19FS (punto 5): the own sites of the file, marked once.
    let propios = sitios_por_funcion(ff);
    for (idx_sym, sym) in ff.symbols.iter().enumerate() {
        if sym.kind != "function" {
            continue;
        }
        if crate::has_test_decorator(Some(&ff.decorators), sym.line, &sym.name) {
            continue;
        }
        let skel = ff
            .skeletons
            .iter()
            .find(|e| e.line == sym.line && e.name == sym.name)
            .and_then(|e| e.skeleton.clone())
            .unwrap_or_default();
        if skel.is_empty() {
            continue;
        }
        let top_level = !ff.symbols.iter().any(|o| {
            (o.kind == "function" || o.kind == "class")
                && o.line <= sym.line
                && sym.end <= o.end
                && (o.line < sym.line || sym.end < o.end)
        });
        // T-RUST-18Y retorno 1: delegation evidence rides on the
        // entries so the chokepoint (`analyze`) can tell a layered
        // call apart from a real divergence. `calls` is bare
        // identifier uses in this copy's range (lexical sites:
        // recursion and `every(f)` live here — the copy calling
        // itself, never delegation); `member_calls` is member uses
        // (`mod.f`, `m["f"]` — non-lexical sites, the outward
        // edge). Both use the innermost-function rule
        // (`own_sites`): what the graph resolves into call edges.
        // Only TypeScript emits non-lexical sites, so
        // other languages keep `member_calls` empty (no behavior
        // change there).
        let own = &propios[idx_sym];
        let mut calls: Vec<String> = own
            .iter()
            .filter(|s| !s.name.is_empty() && s.lexico)
            .map(|s| s.name.clone())
            .collect();
        calls.sort();
        calls.dedup();
        let mut member_calls: Vec<String> = own
            .iter()
            .filter(|s| !s.name.is_empty() && !s.lexico)
            .map(|s| s.name.clone())
            .collect();
        member_calls.sort();
        member_calls.dedup();
        // T-RUST-19T: the same innermost-function evidence, but
        // only for calls written with a Rust path qualifier
        // (`crate::m::f`, `super::f`, `self::f`, `Tipo::f`): a
        // bare call is the copy calling itself (recursion), a
        // path call is delegation through another layer. Rule 7
        // reads these as delegation; `calls` stays untouched.
        let mut qualified_calls: Vec<String> = own
            .iter()
            .filter(|s| !s.name.is_empty() && s.lexico)
            .filter(|s| is_qualified_path(&s.path, &s.name))
            .map(|s| s.name.clone())
            .collect();
        qualified_calls.sort();
        qualified_calls.dedup();
        // T-RUST-19P rule 8: the same evidence over the copy's
        // WHOLE range, nested closures included (factories return
        // an arrow and the shared call lives inside it) — no
        // innermost-function filter here; rule 7 keeps `calls`.
        let mut subtree_calls: Vec<String> = ff
            .ref_sites
            .iter()
            .filter(|s| !s.name.is_empty() && s.lexico)
            .filter(|s| sym.line <= s.line && s.line <= sym.end)
            .map(|s| s.name.clone())
            .collect();
        subtree_calls.sort();
        subtree_calls.dedup();
        let mut subtree_member_calls: Vec<String> = ff
            .ref_sites
            .iter()
            .filter(|s| !s.name.is_empty() && !s.lexico)
            .filter(|s| sym.line <= s.line && s.line <= sym.end)
            .map(|s| s.name.clone())
            .collect();
        subtree_member_calls.sort();
        subtree_member_calls.dedup();
        out.push(HomonymEntry {
            name: sym.name.clone(),
            file: rel.to_owned(),
            line: sym.line,
            top_level,
            exported: homonym_exported(rel, &sym.name, &ff.default_exports, &ff.named_exports),
            default_export: ff.default_exports.iter().any(|n| n == &sym.name),
            skeleton: skel,
            calls,
            member_calls,
            qualified_calls,
            file_refs: file_refs.clone(),
            // T-RUST-19AH: el tipo dueño decide qué pares se comparan
            // (libres con libres; métodos con el mismo dueño) y el
            // `impl Trait` nunca forma grupo por nombre.
            owner: ff
                .method_owners
                .iter()
                .find(|m| m.line == sym.line && m.name == sym.name)
                .map(|m| m.owner.clone())
                .unwrap_or_default(),
            trait_impl: ff
                .impl_methods
                .iter()
                .any(|m| m.line == sym.line && m.name == sym.name),
            cfgs: ff
                .cfg_conds
                .iter()
                .filter(|c| c.line == sym.line && c.name == sym.name)
                .map(|c| c.cfg.clone())
                .collect(),
            // T-RUST-19P rule 8: a bare call to a function defined
            // in the same file reaches another project function
            // even though it was never imported.
            file_defs: {
                let mut ds: Vec<String> = ff
                    .symbols
                    .iter()
                    .filter(|s| s.kind == "function")
                    .map(|s| s.name.clone())
                    .collect();
                ds.sort();
                ds.dedup();
                ds
            },
            subtree_calls,
            subtree_member_calls,
            // T-RUST-19P rule 8: local name → raw specifier, to
            // tell project calls (relative specs) apart from
            // framework/platform glue (bare specs).
            import_specs: ff
                .imports
                .iter()
                .map(|(local, b)| (local.clone(), b.spec.clone()))
                .collect(),
        });
    }
    out
}

/// Build the `duplicates::SkeletonEntry` list from per-file facts — the
/// facts-world twin of `views/duplicates.py:analyze`'s input walk
/// (`project.symbols` filtered by kind + `excluded_from_duplicates`;
/// blocks under the minimum-statements rule; function skeletons travel
/// whole — the floor-or-bypass decision is `analyze`'s, T-RUST-18D), over the wiring
/// the T-RUST-07B CLI had inline (`duplicates_report`): entries in
/// `os.walk` order (`order`, from `collect::walk_order`) because
/// `analyze`'s stable sorts break ties by first appearance — file-sorted
/// order would re-order same-size groups and equal-volume pairs against
/// Python. A file without a walk position falls last, tie-broken by path.
pub(crate) fn duplicate_entries(
    facts: &BTreeMap<String, FileFacts>,
    cfg: &FactsConfig,
    order: &BTreeMap<String, usize>,
) -> Vec<mcview_views::duplicates::SkeletonEntry> {
    use mcview_views::duplicates::{SkeletonBlock, SkeletonEntry};
    let min_fn = cfg.min_statements.max(0) as usize;
    let min_blk = cfg.min_statements_block.max(0) as usize;
    let python_row = cfg.language == "python";
    let mut ordered: Vec<(&String, &FileFacts)> = facts.iter().collect();
    ordered.sort_by(|a, b| {
        let pa = order.get(a.0).copied().unwrap_or(usize::MAX);
        let pb = order.get(b.0).copied().unwrap_or(usize::MAX);
        pa.cmp(&pb).then_with(|| a.0.cmp(b.0))
    });
    let mut out: Vec<SkeletonEntry> = Vec::new();
    for (rel, ff) in ordered {
        if cfg.excluded_from_duplicates(rel) {
            continue;
        }
        // T-RUST-19FS (punto 4): JavaScript se lee para seguir usos; no
        // forma duplicados (las copias compiladas quedan fuera).
        if mcview_extract::is_javascript_path(rel) {
            continue;
        }
        for sym in &ff.symbols {
            if sym.kind != "function" {
                continue;
            }
            let raw = ff
                .skeletons
                .iter()
                .find(|e| e.line == sym.line && e.name == sym.name)
                .and_then(|e| e.skeleton.clone());
            let blocks: Vec<SkeletonBlock> = ff
                .blocks
                .iter()
                .filter(|b| b.line == sym.line && b.name == sym.name)
                .filter(|b| !b.skeleton.is_empty() && statement_count(&b.skeleton) >= min_blk)
                .map(|b| SkeletonBlock {
                    line: b.start,
                    label: b.label.clone(),
                    skeleton: b.skeleton.clone(),
                })
                .collect();
            out.push(SkeletonEntry {
                name: sym.name.clone(),
                file: rel.clone(),
                line: sym.line,
                kind: sym.kind.clone(),
                // T-RUST-18D: the floor-or-bypass decision lives in
                // `analyze` (the one chokepoint CLI and MCP share), so
                // small functions travel with their skeleton instead of
                // being nulled here — the same function copied in 3+
                // files still reports. Blocks keep their floor here
                // (no bypass).
                skeleton: match raw {
                    Some(s) if !s.is_empty() => Some(s),
                    _ if min_fn == 0 && python_row => Some("Module([])".to_owned()),
                    _ => None,
                },
                blocks,
            });
        }
    }
    out
}

/// `DuplicatesReport` a la forma que `orient` consume (sin fingerprint ni
/// tokens: `_duplicates_of_target` no los lee). El `orient_duplicates`
/// que el CLI de T-RUST-07B tenía inline, junto a los demás derivados.
pub(crate) fn orient_duplicates(
    r: &mcview_views::duplicates::DuplicatesReport,
) -> mcview_views::orient::Duplicates {
    use mcview_views::orient::{DupSymbol, DupType12, DupType3, Duplicates};
    let conv = |s: &mcview_views::duplicates::DupSymbol| DupSymbol {
        name: s.name.clone(),
        file: s.file.clone(),
        line: s.line,
    };
    Duplicates {
        type12: r
            .type12
            .iter()
            .map(|g| DupType12 {
                symbols: g.symbols.iter().map(conv).collect(),
            })
            .collect(),
        type3: r
            .type3
            .iter()
            .map(|p| DupType3 {
                a: conv(&p.a),
                b: conv(&p.b),
                jaccard: p.jaccard,
            })
            .collect(),
    }
}

/// `[services]` en orden de declaración (el orden del `.toml`, como el
/// dict de Python; `services::reach` lo preserva). El `services_declared`
/// que el CLI de T-RUST-07B tenía inline.
pub(crate) fn services_declared(cfg: &FactsConfig) -> Vec<(String, String)> {
    match &cfg.services {
        toml::Value::Table(t) => t
            .iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
            .collect(),
        _ => Vec::new(),
    }
}

/// Nombres que el cuerpo de UN símbolo referencia (llamadas, accesos a
/// métodos/campos, usos de tipos), ordenados y sin repetir: la segunda
/// señal de `--exists` (T-RUST-19DH). El rango es el del símbolo
/// (`line..=end`) con la regla de la función más interna que ya usan los
/// homónimos: las referencias de un closure quedan en la función que lo
/// contiene y las de una `fn` anidada no se filtran al padre. Los nombres
/// que el propio símbolo liga (parámetros y locales) se descartan: una
/// lectura de variable no es una llamada ni un acceso a campo o tipo.
fn symbol_refs(
    facts: &FileFacts,
    sym: &mcview_facts::SymbolFact,
    lines: &[&str],
    own: &[&mcview_facts::RefSite],
) -> Vec<String> {
    let mut out: BTreeSet<String> = own
        .iter()
        .copied()
        .filter(|s| !s.name.is_empty())
        .map(|s| s.name.clone())
        .collect();
    if let Some(scope) = facts
        .locales
        .iter()
        .find(|l| l.line == sym.line && l.name == sym.name)
    {
        for bound in &scope.names {
            out.remove(bound);
        }
    }
    out.extend(field_names(facts, sym, lines));
    out.into_iter().collect()
}

/// Nombres de campo/método que el TEXTO del símbolo accede con `.nombre`
/// (T-RUST-19DH retorno): `graph.symbols` y `graph.strong_edges` son los
/// distintivos de un cuerpo y no viajan en `ref_sites`, que solo registra
/// llamadas y tipos. Se derivan de los bytes que `build_exists_index` ya
/// leyó, así que el contrato de hechos no cambia. Las líneas de una
/// función anidada se saltan con la misma regla que `ref_sites`: sus
/// accesos pertenecen a la función interna, no al padre.
fn field_names(
    facts: &FileFacts,
    sym: &mcview_facts::SymbolFact,
    lines: &[&str],
) -> BTreeSet<String> {
    let mut nested: Vec<(u32, u32)> = facts
        .symbols
        .iter()
        .filter(|o| {
            o.kind == "function"
                && (o.line, &o.name) != (sym.line, &sym.name)
                && (o.end - o.line) < (sym.end - sym.line)
        })
        .map(|o| (o.line, o.end))
        .collect();
    nested.sort_unstable();
    let mut out: BTreeSet<&str> = BTreeSet::new();
    if sym.end < sym.line {
        return BTreeSet::new();
    }
    let first = sym.line.saturating_sub(1) as usize;
    let count = (sym.end.saturating_sub(sym.line) + 1) as usize;
    let mut next_nested = 0;
    for (i, line) in lines.iter().enumerate().skip(first).take(count) {
        let n = i as u32 + 1;
        while next_nested < nested.len() && nested[next_nested].1 < n {
            next_nested += 1;
        }
        if next_nested < nested.len() && nested[next_nested].0 <= n {
            continue;
        }
        let bytes = line.as_bytes();
        let mut j = 0;
        while let Some(off) = line[j..].find('.') {
            let dot = j + off;
            if (dot == 0 || bytes[dot - 1] != b'.')
                && dot + 1 < bytes.len()
                && (bytes[dot + 1].is_ascii_alphabetic() || bytes[dot + 1] == b'_')
            {
                let mut k = dot + 1;
                while k < bytes.len() && (bytes[k].is_ascii_alphanumeric() || bytes[k] == b'_') {
                    k += 1;
                }
                out.insert(&line[dot + 1..k]);
                j = k;
            } else {
                j = dot + 1;
            }
        }
    }
    out.into_iter().map(str::to_owned).collect()
}

/// The facts `--exists` reads: the symbols, their skeletons, the reference
/// sites and the local bindings. It is a `FileFacts` so the index builders
/// stay unchanged; the projection only limits what the stored value
/// inflates (T-OPT-08).
pub(crate) struct ExistsSubset;

/// The fields of [`FileFacts`] that `--exists` reads, with a default for
/// each so a partial stored object parses: the required fields the command
/// does not use (`alias`, `branches`, `decorators`) are never inflated.
#[derive(serde::Deserialize)]
struct ExistsFileFacts {
    #[serde(default)]
    symbols: Vec<mcview_facts::SymbolFact>,
    #[serde(default)]
    locales: Vec<mcview_facts::LocaleScope>,
    #[serde(default)]
    ref_sites: Vec<mcview_facts::RefSite>,
    #[serde(default)]
    skeletons: Vec<mcview_facts::SkeletonEntry>,
}

impl crate::FactsSubset for ExistsSubset {
    type Out = FileFacts;
    const FIELDS: &'static [&'static str] = &["symbols", "skeletons", "ref_sites", "locales"];

    fn from_facts(f: &FileFacts) -> Self::Out {
        f.clone()
    }

    fn from_json(text: &str) -> Option<Self::Out> {
        let p: ExistsFileFacts = serde_json::from_str(text).ok()?;
        Some(FileFacts {
            symbols: p.symbols,
            locales: p.locales,
            ref_sites: p.ref_sites,
            skeletons: p.skeletons,
            ..FileFacts::default()
        })
    }
}

/// Entradas del índice para un archivo (`graph/index.py:_analyze_source`):
/// funciones y clases en orden de hechos (walk BFS, como `ast.walk`), con
/// la huella solo si alcanza `MIN_STATEMENTS_FN`. Un mínimo mayor en la
/// config lo aplica `exists_query`: estas entradas van al memo, que no
/// depende de la config.
fn index_entries(facts: &FileFacts, rel: &str, src: &str) -> Vec<mcview_views::exists::IndexEntry> {
    use mcview_views::exists::IndexEntry;
    let lines: Vec<&str> = src.lines().collect();
    let mut out = Vec::new();
    // T-RUST-19FS (punto 5): the own sites of the file, marked once;
    // classes keep the per-symbol merged-range rule (`own_sites`).
    let propios = sitios_por_funcion(facts);
    for (idx_sym, sym) in facts.symbols.iter().enumerate() {
        if sym.kind != "function" && sym.kind != "class" {
            continue;
        }
        let skeleton = if sym.kind == "function" {
            let raw = facts
                .skeletons
                .iter()
                .find(|e| e.line == sym.line && e.name == sym.name)
                .and_then(|e| e.skeleton.clone());
            fingerprinted(raw, mcview_views::duplicates::MIN_STATEMENTS_FN, true)
        } else {
            None
        };
        let mut e = IndexEntry {
            name: sym.name.clone(),
            file: rel.to_owned(),
            line: sym.line,
            kind: sym.kind.clone(),
            skeleton,
            refs: {
                let propios_sym;
                let own: &[&mcview_facts::RefSite] = if sym.kind == "function" {
                    &propios[idx_sym]
                } else {
                    propios_sym = own_sites(facts, sym);
                    &propios_sym
                };
                symbol_refs(facts, sym, &lines, own)
            },
            ..IndexEntry::default()
        };
        // T-OPT-07: huella y firma una sola vez, aquí; la consulta las lee
        // del memo en vez de recalcularlas por cada símbolo del repo.
        e.prepare();
        // Under the floor the shape alone says nothing, so only the whole
        // skeleton is kept: `query` asks for it together with the same refs.
        if e.kind == "function" && e.skeleton.is_none() {
            e.fingerprint = facts
                .skeletons
                .iter()
                .find(|k| k.line == sym.line && k.name == sym.name)
                .and_then(|k| k.skeleton.as_deref())
                .and_then(|k| mcview_views::duplicates::small_fingerprint(k, e.refs.len()));
        }
        out.push(e);
    }
    out
}

/// Versión del memo de `--exists`: súbela cuando cambie su formato o el
/// significado de lo guardado.
const EXISTS_MEMO_VERSION: &str = "exists3";
/// Magia de un archivo del memo de `--exists`.
const EXISTS_MEMO_MAGIC: &[u8; 8] = b"MCVEXM2\0";

/// Una fila del sello del árbol (T-RUST-19CS) de un camino: si la fila es
/// del destino de un symlink y `(largo, mtime, ctime, inodo, device)`.
/// `collect` los hashea para la huella de todo el árbol; aquí se guardan por
/// archivo para no releer uno que no cambió. En unix `ctime` no lo puede
/// fijar el usuario, así que una edición con el mtime forzado igual cambia.
type MetaRow = (bool, (u64, i128, i128, u64, u64));

#[cfg(unix)]
fn meta_rows(path: &Path) -> Option<Vec<MetaRow>> {
    use std::os::unix::fs::MetadataExt;
    let row = |m: &std::fs::Metadata| {
        (
            m.len(),
            m.mtime() as i128 * 1_000_000_000 + m.mtime_nsec() as i128,
            m.ctime() as i128 * 1_000_000_000 + m.ctime_nsec() as i128,
            m.ino(),
            m.dev(),
        )
    };
    let link = std::fs::symlink_metadata(path).ok()?;
    let mut rows = vec![(false, row(&link))];
    if link.file_type().is_symlink() {
        rows.push((true, row(&std::fs::metadata(path).ok()?)));
    }
    Some(rows)
}

#[cfg(not(unix))]
fn meta_rows(_path: &Path) -> Option<Vec<MetaRow>> {
    // Sin ctime confiable no hay sello que valga: siempre se lee el archivo.
    None
}

/// Un memo por archivo fuente: la ruta que lo nombra, la clave de la que
/// salió, el sello de su fuente (`None` fuera de unix: nunca se confía) y
/// las entradas ya listas para la consulta.
#[derive(Debug, PartialEq)]
struct ExistsMemo {
    rel: String,
    key: String,
    meta: Option<Vec<MetaRow>>,
    entries: Vec<mcview_views::exists::IndexEntry>,
}

/// Sello del código que deriva el memo: formato, código de las vistas y del
/// índice, y código del extractor. Se guarda en cada archivo y se compara al
/// leer, así un binario nuevo nunca sirve entradas de uno viejo (la ruta
/// rápida por sello no recalcula la clave de contenido, pero esto sí lo
/// valida). `INDEX_CODE_HASH` no cubre `crates/extract`: sin su hash, un
/// binario con otro extractor seguiría sirviendo los símbolos del anterior.
fn exists_memo_stamp() -> String {
    format!(
        "{}|{}|{}|{}",
        EXISTS_MEMO_VERSION,
        crate::INDEX_CODE_HASH,
        crate::INDEX_CACHE_VERSION,
        mcview_extract::cache::EXTRACTOR_CODE_HASH
    )
}

/// Clave de una entrada del memo: la del pack de hechos (contenido, código
/// del extractor y ruta) más el código que deriva las firmas y la versión
/// del memo. Misma invalidación que los hechos: si cambia el archivo, el
/// extractor o las vistas, la clave cambia y la entrada es un fallo.
fn exists_memo_key(file_key: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for part in [file_key, &exists_memo_stamp()] {
        h.update(part.as_bytes());
        h.update([0u8]);
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// El tag de ruta de la clave del pack: `sha256(rel)` en hex, 16 caracteres.
fn path_tag(rel: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(rel.as_bytes());
    h.finalize()[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// Un memo por archivo fuente, nombrado por el tag de ruta del pack: un
/// archivo que cambia reescribe el suyo y uno borrado deja a lo sumo un memo
/// viejo, nunca uno servido de más porque la clave guardada dentro se
/// compara antes de usar.
fn exists_memo_path(root: &Path, rel: &str) -> PathBuf {
    root.join(".mcview")
        .join("exists")
        .join(format!("{}.ent", path_tag(rel)))
}

/// `magic + sello + ruta + texto clave + sello de la fuente (flag, filas) + entradas`.
fn encode_exists_memo(memo: &ExistsMemo) -> Vec<u8> {
    fn u32v(out: &mut Vec<u8>, v: u32) {
        out.extend_from_slice(&v.to_le_bytes());
    }
    fn text(out: &mut Vec<u8>, s: &str) {
        u32v(out, s.len() as u32);
        out.extend_from_slice(s.as_bytes());
    }
    let mut out = Vec::new();
    out.extend_from_slice(EXISTS_MEMO_MAGIC);
    text(&mut out, &exists_memo_stamp());
    text(&mut out, &memo.rel);
    text(&mut out, &memo.key);
    match &memo.meta {
        Some(rows) => {
            out.push(1);
            u32v(&mut out, rows.len() as u32);
            for (target, (len, mtime, ctime, ino, dev)) in rows {
                out.push(*target as u8);
                out.extend_from_slice(&len.to_le_bytes());
                out.extend_from_slice(&mtime.to_le_bytes());
                out.extend_from_slice(&ctime.to_le_bytes());
                out.extend_from_slice(&ino.to_le_bytes());
                out.extend_from_slice(&dev.to_le_bytes());
            }
        }
        None => out.push(0),
    }
    u32v(&mut out, memo.entries.len() as u32);
    for e in &memo.entries {
        text(&mut out, &e.name);
        u32v(&mut out, e.line);
        text(&mut out, &e.kind);
        u32v(&mut out, e.refs.len() as u32);
        for r in &e.refs {
            text(&mut out, r);
        }
        match &e.skeleton {
            Some(s) => {
                out.push(1);
                text(&mut out, s);
            }
            None => out.push(0),
        }
        match &e.fingerprint {
            Some(f) => {
                out.push(1);
                text(&mut out, f);
            }
            None => out.push(0),
        }
        match &e.signature {
            Some(sig) => {
                out.push(1);
                u32v(&mut out, sig.len() as u32);
                for h in sig {
                    out.extend_from_slice(&h.to_le_bytes());
                }
            }
            None => out.push(0),
        }
    }
    out
}

/// Lector acotado: cada campo se valida contra los bytes restantes, así un
/// memo truncado o ajeno es un fallo, nunca un pánico ni una respuesta
/// dudosa.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Cursor { bytes, at: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len() - self.at
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let out = self.bytes.get(self.at..self.at + n)?;
        self.at += n;
        Some(out)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn u128(&mut self) -> Option<u128> {
        Some(u128::from_le_bytes(self.take(16)?.try_into().ok()?))
    }

    fn text(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        Some(std::str::from_utf8(self.take(n)?).ok()?.to_owned())
    }
}

/// Inverso estricto de [`encode_exists_memo`]: magia, sello del código,
/// ruta exacta y nada colgando. Cualquier desajuste es un fallo.
fn decode_exists_memo(bytes: &[u8], rel: &str) -> Option<ExistsMemo> {
    let mut c = Cursor::new(bytes);
    if c.take(8)? != EXISTS_MEMO_MAGIC {
        return None;
    }
    if c.text()? != exists_memo_stamp() {
        return None;
    }
    if c.text()? != rel {
        return None;
    }
    let key = c.text()?;
    let meta = match c.u8()? {
        0 => None,
        _ => {
            let n = c.u32()? as usize;
            if n > 2 {
                return None;
            }
            let mut rows = Vec::with_capacity(n);
            for _ in 0..n {
                let target = c.u8()? != 0;
                let len = c.u64()?;
                let mtime = c.u128()? as i128;
                let ctime = c.u128()? as i128;
                let ino = c.u64()?;
                let dev = c.u64()?;
                rows.push((target, (len, mtime, ctime, ino, dev)));
            }
            Some(rows)
        }
    };
    let n = c.u32()? as usize;
    // Cada entrada ocupa al menos 4 bytes de nombre + 4 de línea + 4 de
    // tipo + 4 de refs + 3 flags: un conteo mayor que lo que queda es basura.
    if n > c.remaining() / 19 {
        return None;
    }
    let mut entries = Vec::with_capacity(n);
    for _ in 0..n {
        let name = c.text()?;
        let line = c.u32()?;
        let kind = c.text()?;
        let nrefs = c.u32()? as usize;
        if nrefs > c.remaining() / 4 {
            return None;
        }
        let mut refs = Vec::with_capacity(nrefs);
        for _ in 0..nrefs {
            refs.push(c.text()?);
        }
        let skeleton = match c.u8()? {
            0 => None,
            _ => Some(c.text()?),
        };
        let fingerprint = match c.u8()? {
            0 => None,
            _ => Some(c.text()?),
        };
        let signature = match c.u8()? {
            0 => None,
            _ => {
                let k = c.u32()? as usize;
                if k > c.remaining() / 8 {
                    return None;
                }
                let mut sig = Vec::with_capacity(k);
                for _ in 0..k {
                    sig.push(c.u64()?);
                }
                Some(sig)
            }
        };
        entries.push(mcview_views::exists::IndexEntry {
            name,
            file: rel.to_owned(),
            line,
            kind,
            skeleton,
            refs,
            fingerprint,
            signature,
            excluded: false,
        });
    }
    if c.remaining() != 0 {
        return None;
    }
    Some(ExistsMemo {
        rel: rel.to_owned(),
        key,
        meta,
        entries,
    })
}

fn read_exists_memo(path: &Path, rel: &str) -> Option<ExistsMemo> {
    if !mcview_facts::state_path_ok(path) {
        return None;
    }
    decode_exists_memo(&std::fs::read(path).ok()?, rel)
}

/// Mejor esfuerzo y escritura atómica: un fallo solo cuesta recalcular la
/// próxima vez.
fn write_exists_memo(
    path: &Path,
    rel: &str,
    key: &str,
    meta: Option<Vec<MetaRow>>,
    entries: &[mcview_views::exists::IndexEntry],
) {
    use std::sync::atomic::{AtomicU64, Ordering};
    let bytes = encode_exists_memo(&ExistsMemo {
        rel: rel.to_owned(),
        key: key.to_owned(),
        meta,
        entries: entries.to_vec(),
    });
    let Some(dir) = path.parent() else { return };
    if mcview_facts::create_state_dir(dir).is_err() {
        return;
    }
    if !mcview_facts::state_path_ok(path) {
        return;
    }
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let tmp = dir.join(format!(
        ".tmp-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    if !mcview_facts::state_path_ok(&tmp) {
        return;
    }
    if std::fs::write(&tmp, bytes).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    if std::fs::rename(&tmp, path).is_err() {
        // Windows no reemplaza el destino al renombrar.
        let _ = std::fs::remove_file(path);
        let _ = std::fs::rename(&tmp, path);
    }
    let _ = std::fs::remove_file(&tmp);
}

/// Guarda el memo solo si la fuente sigue igual que cuando se leyó su
/// contenido: si cambió entremedio, las entradas no le corresponden y la
/// próxima consulta las recalcula, en vez de dejar un sello nuevo sobre
/// datos viejos que se serviría hasta la próxima edición.
fn store_exists_memo(
    memo: &Path,
    src: &Path,
    rel: &str,
    key: &str,
    seen: Option<Vec<MetaRow>>,
    entries: &[mcview_views::exists::IndexEntry],
) {
    if meta_rows(src) != seen {
        return;
    }
    write_exists_memo(memo, rel, key, seen, entries);
}

/// La ruta que nombra un memo, leída de su cabecera sin decodificar las
/// entradas: alcanza para saber si su fuente sigue existiendo. Un memo con
/// magia o sello viejo no se puede servir nunca más: también es basura.
fn memo_rel(bytes: &[u8]) -> Option<String> {
    let mut c = Cursor::new(bytes);
    if c.take(8)? != EXISTS_MEMO_MAGIC || c.text()? != exists_memo_stamp() {
        return None;
    }
    c.text()
}

/// Barre los memos que ya no pueden servirse: los de un archivo borrado o
/// renombrado y los de un sello viejo. Corre en la mantención (`--reindex`),
/// no en la consulta: el listado del directorio no se paga en cada
/// `--exists`, y como cada memo guarda su ruta no importa el lenguaje del
/// proyecto ni el del candidato.
pub(crate) fn exists_memo_gc(root: &Path) -> usize {
    let dir = root.join(".mcview").join("exists");
    if !mcview_facts::state_path_ok(&dir) {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        if entry.file_type().is_ok_and(|t| t.is_symlink()) {
            continue;
        }
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "ent") {
            continue;
        }
        let live = std::fs::read(&path)
            .ok()
            .and_then(|bytes| memo_rel(&bytes))
            .is_some_and(|rel| std::fs::symlink_metadata(root.join(rel)).is_ok());
        if !live && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// El índice de `--exists`, en el orden de `os.walk`
/// (`graph/index.py:build`): archivos en el orden del directorio, luego
/// subdirectorios en el mismo orden, solo los del lenguaje del candidato,
/// fuera los excluidos por patrón. Las entradas de cada archivo salen de un
/// memo propio (T-OPT-07) con la misma clave que los hechos: si nada cambió
/// no se decodifica el pack, y si cambió un archivo solo ese se recalcula.
fn build_exists_index(
    root: &Path,
    cfg: &FactsConfig,
    excluded: &[regex::Regex],
    lang: &str,
) -> Vec<(String, Vec<mcview_views::exists::IndexEntry>)> {
    use rayon::prelude::*;
    // Same walk and order as always: a directory's files, then its subdirs.
    fn walk(
        dir: &Path,
        root: &Path,
        root_canon: Option<&Path>,
        cfg: &FactsConfig,
        excluded: &[regex::Regex],
        excludes: &mut mcview_facts::DirExcludes,
        lang: &str,
        out: &mut Vec<(String, PathBuf)>,
        omitted_outside_links: &mut usize,
    ) {
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        let mut files: Vec<(PathBuf, bool)> = Vec::new();
        let mut dirs: Vec<PathBuf> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                let rel = mcview_facts::relative_dir(root, &path);
                if !excludes.is_excluded(&rel) && !is_git_tree(&path) {
                    dirs.push(path);
                }
            } else {
                let es_enlace = entry.file_type().is_ok_and(|t| t.is_symlink());
                files.push((path, es_enlace));
            }
        }
        for (path, es_enlace) in files {
            // T-RUST-19CJ: only files of the candidate's language; shapes of
            // two languages are not comparable.
            if mcview_extract::language_for_path(&path).map(|l| l.id) != Some(lang) {
                continue;
            }
            let rel = match path.strip_prefix(root) {
                Ok(r) => r.to_string_lossy().replace('\\', "/"),
                Err(_) => continue,
            };
            if excluded.iter().any(|rx| rx.is_match(&rel)) {
                continue;
            }
            // T-RUST-19FP: la misma regla de archivo que `collect::walk`.
            if !excludes.allows_file(&rel) {
                continue;
            }
            // T-SEG-05: la misma regla que `collect::walk`.
            if es_enlace && !mcview_facts::enlace_archivo_dentro(root_canon, &path, true) {
                *omitted_outside_links += 1;
                continue;
            }
            // T-RUST-19FS (punto 3): la misma regla que `collect::walk` —
            // un `.js` de más de 256 KB no se lee.
            let es_grande = std::fs::metadata(&path)
                .map(|m| crate::collect::js_grande(&rel, m.len()))
                .unwrap_or(false);
            if es_grande {
                continue;
            }
            out.push((rel, path));
        }
        for d in dirs {
            walk(
                &d,
                root,
                root_canon,
                cfg,
                excluded,
                excludes,
                lang,
                out,
                omitted_outside_links,
            );
        }
    }
    let mut files = Vec::new();
    let mut omitted_outside_links = 0usize;
    let root_canon = mcview_facts::worktree::canon(root);
    let mut excludes = cfg.dir_excludes();
    walk(
        root,
        root,
        root_canon.as_deref(),
        cfg,
        excluded,
        &mut excludes,
        lang,
        &mut files,
        &mut omitted_outside_links,
    );
    excludes.warn_unmatched();
    mcview_facts::avisar_enlaces_omitidos(omitted_outside_links);
    let use_cache = !mcview_extract::cache::cache_disabled();
    // Una ranura por archivo: el memo, si lo hay, y las entradas listas. El
    // memo se invalida con la misma clave que los hechos (más el código que
    // deriva las firmas); el sello de la fuente solo evita releerla cuando
    // nada la tocó, como la huella del árbol.
    struct FileSlot {
        rel: String,
        path: PathBuf,
        memo: Option<PathBuf>,
        entries: Option<Vec<mcview_views::exists::IndexEntry>>,
    }
    let mut slots: Vec<FileSlot> = files
        .par_iter()
        .filter_map(|(rel, path)| {
            let memo = use_cache.then(|| exists_memo_path(root, rel));
            let now = meta_rows(path);
            if let Some(m) = memo.as_deref().and_then(|p| read_exists_memo(p, rel)) {
                // Nada tocó el archivo desde que se guardó (en unix el ctime no
                // se puede fijar): sus entradas valen sin releer el contenido.
                if now.is_some() && m.meta == now {
                    return Some(FileSlot {
                        rel: rel.clone(),
                        path: path.clone(),
                        memo,
                        entries: Some(m.entries),
                    });
                }
                let bytes = std::fs::read(path).ok()?;
                std::str::from_utf8(&bytes).ok()?;
                let key = exists_memo_key(&mcview_extract::cache::cache_key(&bytes, rel));
                if m.key == key {
                    // El contenido es el mismo aunque el sello haya cambiado
                    // (touch): se refresca el sello para la próxima, solo si
                    // la fuente no se movió desde que se leyó.
                    if let (Some(p), Some(now)) = (&memo, now) {
                        store_exists_memo(p, path, rel, &key, Some(now), &m.entries);
                    }
                    return Some(FileSlot {
                        rel: rel.clone(),
                        path: path.clone(),
                        memo,
                        entries: Some(m.entries),
                    });
                }
            }
            let bytes = std::fs::read(path).ok()?;
            std::str::from_utf8(&bytes).ok()?;
            Some(FileSlot {
                rel: rel.clone(),
                path: path.clone(),
                memo,
                entries: None,
            })
        })
        .collect();
    // Solo lo que falló el memo paga hechos (o extracción): con el memo
    // caliente no se decodifica el pack. Lectura solamente (snapshot sin
    // put ni flush): la consulta nunca barre ni reescribe la caché del
    // proyecto; el memo es su propio archivo.
    if slots.iter().any(|s| s.entries.is_none()) {
        let snap = if use_cache {
            mcview_extract::cache::DiskCache::new(root).snapshot()
        } else {
            BTreeMap::new()
        };
        slots.par_iter_mut().for_each(|slot| {
            if slot.entries.is_some() {
                return;
            }
            // El sello se toma ANTES de leer: si el archivo cambia entremedio
            // el memo no se guarda (abajo se verifica), nunca un sello nuevo
            // sobre entradas del contenido viejo.
            let seen = meta_rows(&slot.path);
            let Ok(bytes) = std::fs::read(&slot.path) else {
                slot.entries = Some(Vec::new());
                return;
            };
            let Ok(src) = std::str::from_utf8(&bytes) else {
                slot.entries = Some(Vec::new());
                return;
            };
            let file_key = mcview_extract::cache::cache_key(&bytes, &slot.rel);
            let cached = snap.get(&file_key).map(|v| v.as_bytes()).and_then(|hit| {
                if hit.is_empty() {
                    return Some(None); // cached omission
                }
                // T-OPT-08: only the fields `index_entries` reads are
                // inflated, never the whole stored value.
                crate::subset_from_stored::<ExistsSubset>(hit).map(Some)
            });
            let facts = match cached {
                Some(f) => f,
                None => extract_candidate(lang, &slot.rel, src),
            };
            let entries = facts.map(|f| index_entries(&f, &slot.rel, src)).unwrap_or_default();
            if let Some(p) = &slot.memo {
                let key = exists_memo_key(&file_key);
                store_exists_memo(p, &slot.path, &slot.rel, &key, seen, &entries);
            }
            slot.entries = Some(entries);
        });
    }
    slots
        .into_iter()
        .map(|s| (s.rel, s.entries.unwrap_or_default()))
        .collect()
}

/// Facts of one file for `--exists` (T-RUST-19CJ). Python keeps the
/// path-agnostic call it always had; the other rows go through the
/// path-aware entry (Rust module paths, Go platform suffix, TS routes) when
/// `rel` carries the language's extension, else by language id (stdin).
fn extract_candidate(lang: &str, rel: &str, src: &str) -> Option<FileFacts> {
    if lang == "python" {
        return mcview_extract::extract_for_language("python", src);
    }
    match mcview_extract::entry_for_path(rel) {
        Some(e) if e.id == lang => mcview_extract::extract_for_path(rel, src),
        _ => mcview_extract::extract_for_language(lang, src),
    }
}

/// `ProjectConfig` compuesta para el weave (T-RUST-07C): cada
/// declaración viaja prefijada por el rótulo (`backend▸svc/`), así
/// `module_of`/`area_of`/`is_product_dir` despachan por prefijo con
/// la misma semántica que `WeaveConfig` de Python — módulo
/// perteneciente gana por prefijo más largo y el fallback de dos
/// niveles coincide (`<label>▸a/b` en ambos).
pub(crate) fn weave_project_config(
    weave: &mcview_graph::weave::Weave,
) -> ProjectConfig {
    let pre = mcview_graph::weave::SEP;
    let mut pcfg = ProjectConfig {
        name: weave.cfg.name.clone(),
        surfaces: weave.cfg.surfaces.clone(),
        ..ProjectConfig::default()
    };
    for (label, proj) in weave.projects() {
        let cfg = &proj.cfg;
        let pfx = |s: &str| format!("{label}{pre}{s}");
        for (m, prefixes) in &cfg.modules {
            pcfg.modules
                .entry(pfx(m))
                .or_default()
                .extend(prefixes.iter().map(|p| pfx(p)));
        }
        for (a, prefixes) in &cfg.areas {
            pcfg.areas
                .entry(a.clone())
                .or_default()
                .extend(prefixes.iter().map(|p| pfx(p)));
        }
        pcfg.root_dirs.extend(cfg.root_dirs.iter().map(|p| pfx(p)));
        pcfg.product_dirs
            .extend(cfg.product_dirs.iter().map(|p| pfx(p)));
        pcfg.external_dirs
            .extend(cfg.external_dirs.iter().map(|p| pfx(p)));
        pcfg.crosscutting_modules
            .extend(cfg.crosscutting_modules.iter().map(|m| pfx(m)));
        pcfg.observability
            .extend(cfg.observability.iter().map(|p| pfx(p)));
        pcfg.transport.extend(cfg.transport.iter().map(|p| pfx(p)));
        // dispatch: Python's WeaveConfig carries none (blueprint over
        // the weave sees no dispatch cut), so the composite leaves it
        // empty on purpose.
    }
    pcfg
}

/// Symbols under `#[test]`/`#[cfg(test)]`, from the `test` decorator the
/// extractor marks them with, for `--diff`. `--orient` reads the same
/// decorator one file at a time (`TestScope`).
fn test_symbols<'a>(
    decorators: impl IntoIterator<Item = (&'a String, &'a mcview_facts::DecoratorEntry)>,
) -> mcview_views::product::TestSymbols {
    let mut out = mcview_views::product::TestSymbols::new();
    for (rel, d) in decorators {
        if d.decorators.iter().any(|x| x == "test") {
            out.insert(rel.clone(), d.line, d.name.clone());
        }
    }
    out
}

/// Direct firm uses from product code, one per call site (T-RUST-19DM), for
/// the diff snapshot: a real call (a `call_order` site that is not one of the
/// synthetic links), from a product symbol (product file, not the `test`
/// area, not `#[cfg(test)]`/`#[test]`), to a different symbol, skipping the
/// calls inside the impl of the target's own type. `use`/`pub use` never
/// produce a call site, so they never count.
fn product_uses(
    views: &ViewsGraph,
    facts: &BTreeMap<String, DiffFileFacts>,
    cfg: &FactsConfig,
) -> Vec<mcview_views::diff::ProductUse> {
    use mcview_views::diff::ProductUse;
    let by_id: BTreeMap<&str, &mcview_views::graph::Symbol> =
        views.symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    // Owner type of each method, and the symbols under `#[cfg(test)]` /
    // `#[test]` (the `test` decorator the extractor marks them with).
    let mut owner: BTreeMap<(&str, u32, &str), &str> = BTreeMap::new();
    for (rel, ff) in facts {
        for m in &ff.method_owners {
            owner.insert((rel.as_str(), m.line, m.name.as_str()), m.owner.as_str());
        }
    }
    let owner_of = |s: &mcview_views::graph::Symbol| -> &str {
        owner
            .get(&(s.file.as_str(), s.line, s.name.as_str()))
            .copied()
            .unwrap_or("")
    };
    let pcfg = to_project_config(cfg);
    let test_sym = test_symbols(
        facts
            .iter()
            .flat_map(|(rel, ff)| ff.decorators.iter().map(move |d| (rel, d))),
    );
    let mut out: BTreeSet<ProductUse> = BTreeSet::new();
    for (origin, targets) in &views.strong_edges {
        let Some(so) = by_id.get(origin.as_str()) else {
            continue;
        };
        if !mcview_views::product::es_producto(&pcfg, so, |file, line, name| {
            test_sym.contains(file, line, name)
        }) {
            continue;
        }
        let sinteticos = views.synthetic_call_order.get(origin);
        let Some(llamadas) = views.call_order.get(origin) else {
            continue;
        };
        for target in targets {
            let Some(st) = by_id.get(target.as_str()) else {
                continue;
            };
            if so.id == st.id {
                continue;
            }
            let (oo, ot) = (owner_of(so), owner_of(st));
            if !oo.is_empty() && oo == ot {
                continue;
            }
            if !oo.is_empty()
                && matches!(st.kind.as_str(), "type" | "class")
                && oo == st.name
            {
                continue;
            }
            for (line, t) in llamadas {
                if t != target || *line < so.line || (so.end != 0 && *line > so.end) {
                    continue;
                }
                if sinteticos.is_some_and(|ss| ss.iter().any(|(sl, sd)| sl == line && sd == t)) {
                    continue;
                }
                out.insert(ProductUse {
                    target_file: st.file.clone(),
                    target_name: st.name.clone(),
                    origin_file: so.file.clone(),
                    origin_name: so.name.clone(),
                    line: *line,
                });
            }
        }
    }
    out.into_iter().collect()
}

/// The facts `--diff` reads (T-OPT-08): attribute ref sites, function
/// skeletons, decorators and the owner type of each method. Everything else
/// in `FileFacts` is skipped by the projection, not built and dropped.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub(crate) struct DiffFileFacts {
    #[serde(default)]
    pub(crate) ref_sites: Vec<DiffRefSite>,
    #[serde(default)]
    pub(crate) skeletons: Vec<mcview_facts::SkeletonEntry>,
    #[serde(default)]
    pub(crate) decorators: Vec<mcview_facts::DecoratorEntry>,
    #[serde(default)]
    pub(crate) method_owners: Vec<mcview_facts::MethodOwner>,
    /// Line and name of every ref site, for the functions under the
    /// minimum statements: they are only twins when all their names match.
    #[serde(skip)]
    pub(crate) names: Vec<(u32, String)>,
    #[serde(default)]
    pub(crate) locales: Vec<mcview_facts::LocaleScope>,
}

/// A ref site without its `path`: the snapshot only reads line, name,
/// weight and lexical flag.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub(crate) struct DiffRefSite {
    pub(crate) line: u32,
    pub(crate) name: String,
    pub(crate) fuerza: f64,
    pub(crate) lexico: bool,
}

/// Projection of `FileFacts` for [`snapshot_from`].
pub(crate) struct DiffSubset;

impl crate::FactsSubset for DiffSubset {
    type Out = DiffFileFacts;
    const FIELDS: &'static [&'static str] =
        &["ref_sites", "skeletons", "decorators", "method_owners", "locales"];

    fn from_facts(f: &FileFacts) -> Self::Out {
        let mut out = DiffFileFacts {
            ref_sites: f
                .ref_sites
                .iter()
                .map(|r| DiffRefSite {
                    line: r.line,
                    name: r.name.clone(),
                    fuerza: r.fuerza,
                    lexico: r.lexico,
                })
                .collect(),
            skeletons: f.skeletons.clone(),
            decorators: f.decorators.clone(),
            method_owners: f.method_owners.clone(),
            names: Vec::new(),
            locales: f.locales.clone(),
        };
        out.names = out.ref_sites.iter().map(|r| (r.line, r.name.clone())).collect();
        // The snapshot only reads attribute reads: keep them and release
        // the rest (most of the sites are plain lexical calls). The same
        // filter as the stored-JSON path, so both routes agree.
        out.ref_sites.retain(|r| !r.lexico && r.fuerza < 1.0);
        out
    }

    fn from_json(text: &str) -> Option<Self::Out> {
        let mut out: DiffFileFacts = serde_json::from_str(text).ok()?;
        out.names = out.ref_sites.iter().map(|r| (r.line, r.name.clone())).collect();
        out.ref_sites.retain(|r| !r.lexico && r.fuerza < 1.0);
        Some(out)
    }
}

/// Snapshot para `--diff` desde los hechos ya recogidos: símbolos por
/// (file, name) con su área, niveles sin línea, filas de calor, gramas de
/// esqueleto de las funciones no excluidas, aristas y usos de producto.
pub(crate) fn snapshot_from(
    facts: &BTreeMap<String, DiffFileFacts>,
    cfg: &FactsConfig,
    views: &ViewsGraph,
    rank: &BTreeMap<String, f64>,
) -> mcview_views::diff::Snapshot {
    use mcview_views::diff::{
        GramEntry, SmallEntry, Snapshot, SnapshotEdge, SnapshotSymbol, SymKey,
    };
    let mut symbols: Vec<SnapshotSymbol> = Vec::new();
    let mut pos: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut id_key: BTreeMap<String, SymKey> = BTreeMap::new();
    for s in &views.symbols {
        let key = (s.file.clone(), s.name.clone());
        id_key.insert(
            s.id.clone(),
            SymKey {
                file: s.file.clone(),
                name: s.name.clone(),
            },
        );
        let entry = SnapshotSymbol {
            file: s.file.clone(),
            name: s.name.clone(),
            area: cfg.area_of(&s.file).to_owned(),
        };
        match pos.get(&key) {
            Some(&i) => symbols[i] = entry,
            None => {
                pos.insert(key, symbols.len());
                symbols.push(entry);
            }
        }
    }
    let keys_of = |level: &str| -> Vec<SymKey> {
        views
            .levels
            .get(level)
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| id_key.get(id).cloned())
                    .collect()
            })
            .unwrap_or_default()
    };
    let rows = mcview_views::heatmap::by_file(views, rank);
    let conc = mcview_views::heatmap::concentration(&rows);

    let min_fn = cfg.min_statements.max(0) as usize;
    let python_row = cfg.language == "python";
    let by_id: BTreeMap<&str, &mcview_views::graph::Symbol> =
        views.symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    // T-RUST-19DG: the evidence the twin confidence reads.
    //
    // Fields/attributes per (file, name): attribute reads (the 0.25 weight
    // channel, non-lexical) inside the innermost function containing them.
    // Rust records no plain field reads, so its list is usually empty.
    let mut funcs_by_file: BTreeMap<&str, Vec<&mcview_views::graph::Symbol>> = BTreeMap::new();
    for s in views.symbols.iter().filter(|s| s.kind == "function") {
        funcs_by_file.entry(s.file.as_str()).or_default().push(s);
    }
    for funcs in funcs_by_file.values_mut() {
        // Innermost first: the smallest span wins when ranges nest.
        funcs.sort_by_key(|s| (s.end.saturating_sub(s.line), s.line));
    }
    let mut fields: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    // T-RUST-19DG: the symbols in test scope. The area says it for `tests/`
    // trees, and the extractor adds the `test` decorator for `#[test]` and
    // everything under `#[cfg(test)]`; the diff still checks callers, since
    // a helper in test scope is not a test.
    let test_scope: BTreeSet<(String, String)> = facts
        .iter()
        .flat_map(|(file, ff)| {
            ff.decorators
                .iter()
                .filter(|d| d.decorators.iter().any(|a| a == "test"))
                .map(move |d| (file.clone(), d.name.clone()))
        })
        .collect();
    // (file, line, name) of each attribute read: a call-order row at the
    // same line and name is that attribute, not a call.
    let mut attr_sites: BTreeSet<(String, u32, String)> = BTreeSet::new();
    for (file, ff) in facts {
        let Some(funcs) = funcs_by_file.get(file.as_str()) else {
            continue;
        };
        for site in ff.ref_sites.iter().filter(|r| !r.lexico && r.fuerza < 1.0) {
            if let Some(sym) = funcs
                .iter()
                .find(|s| s.line <= site.line && site.line <= s.end)
            {
                attr_sites.insert((file.clone(), site.line, site.name.clone()));
                fields
                    .entry((sym.file.clone(), sym.name.clone()))
                    .or_default()
                    .insert(site.name.clone());
            }
        }
    }
    // Calls per (file, name) from the graph's call order, minus the links
    // it adds for liveness (trait dispatch, owner→item, impl star, embedded
    // promotion) and minus the attribute reads above: those are not calls.
    let mut calls: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    for (origin, rows) in &views.call_order {
        let Some(so) = by_id.get(origin.as_str()) else {
            continue;
        };
        let synthetic = views.synthetic_call_order.get(origin);
        for (line, target) in rows {
            if synthetic.is_some_and(|s| s.contains(&(*line, target.clone()))) {
                continue;
            }
            let Some(st) = by_id.get(target.as_str()) else {
                continue;
            };
            if attr_sites.contains(&(so.file.clone(), *line, st.name.clone())) {
                continue;
            }
            calls
                .entry((so.file.clone(), so.name.clone()))
                .or_default()
                .insert(st.name.clone());
        }
    }
    use mcview_views::duplicates::{small_fingerprint, MIN_STATEMENTS_FN};
    let mut small: Vec<SmallEntry> = Vec::new();
    let mut grams: Vec<GramEntry> = Vec::new();
    let mut epos: BTreeMap<(String, String), usize> = BTreeMap::new();
    for s in &views.symbols {
        if s.kind != "function" || cfg.excluded_from_duplicates(&s.file) {
            continue;
        }
        let raw = facts
            .get(&s.file)
            .and_then(|ff| {
                ff.skeletons
                    .iter()
                    .find(|e| e.line as u32 == s.line && e.name == s.name)
                    .and_then(|e| e.skeleton.clone())
            });
        let key = (s.file.clone(), s.name.clone());
        let test = cfg.area_of(&s.file) == "test" || test_scope.contains(&key);
        // The names the body uses. A local or a parameter is not one: nobody
        // else shares it, and renaming it changes nothing.
        let mut refs: BTreeSet<&str> = BTreeSet::new();
        if let Some(ff) = facts.get(&s.file) {
            let own = |line: u32| s.line <= line && line <= s.end;
            refs.extend(ff.names.iter().filter(|(l, _)| own(*l)).map(|(_, n)| n.as_str()));
            for l in ff.locales.iter().filter(|l| l.line == s.line && l.name == s.name) {
                for bound in &l.names {
                    refs.remove(bound.as_str());
                }
            }
        }
        let Some(esq) = fingerprinted(raw.clone(), min_fn, python_row) else {
            let whole = raw.unwrap_or_default();
            small.push(SmallEntry {
                file: key.0,
                name: key.1,
                // A project that raised the minimum asked not to hear of them.
                fingerprint: small_fingerprint(&whole, refs.len())
                    .filter(|_| min_fn <= MIN_STATEMENTS_FN),
                statements: statement_count(&whole),
                refs: refs.into_iter().map(str::to_owned).collect(),
                test,
            });
            continue;
        };
        let gr: Vec<String> = mcview_views::duplicates::ngrams(&esq)
            .into_iter()
            .collect();
        let statements = statement_count(&esq);
        let cs: Vec<String> = calls
            .get(&key)
            .map(|c| c.iter().cloned().collect())
            .unwrap_or_default();
        let fs: Vec<String> = fields
            .get(&key)
            .map(|f| f.iter().filter(|x| !cs.contains(x)).cloned().collect())
            .unwrap_or_default();
        let names: Vec<String> = refs.into_iter().map(str::to_owned).collect();
        match epos.get(&key) {
            Some(&i) => {
                grams[i].names = names;
                grams[i].grams = gr;
                grams[i].statements = statements;
                grams[i].calls = cs;
                grams[i].fields = fs;
                grams[i].test = test;
            }
            None => {
                epos.insert(key.clone(), grams.len());
                grams.push(GramEntry {
                    file: key.0,
                    name: key.1,
                    grams: gr,
                    statements,
                    calls: cs,
                    fields: fs,
                    names,
                    test,
                });
            }
        }
    }
    // Firm edges between resolved symbols, deduplicated by symbol pair and
    // carrying the smallest line of each end (a line shift is not a new edge).
    // The third value: every origin merged into the edge is test code, read
    // by line, so a production function named like a test is not one.
    let test_defs: BTreeSet<(&str, u32, &str)> = facts
        .iter()
        .flat_map(|(file, ff)| {
            ff.decorators
                .iter()
                .filter(|d| d.decorators.iter().any(|a| a == "test"))
                .map(move |d| (file.as_str(), d.line, d.name.as_str()))
        })
        .collect();
    let mut edge_map: BTreeMap<(String, String, String, String), (u32, u32, bool)> =
        BTreeMap::new();
    for (origin, targets) in &views.strong_edges {
        let Some(so) = by_id.get(origin.as_str()) else {
            continue;
        };
        let en_prueba = cfg.area_of(&so.file) == "test"
            || test_defs.contains(&(so.file.as_str(), so.line, so.name.as_str()));
        for target in targets {
            let Some(st) = by_id.get(target.as_str()) else {
                continue;
            };
            let key = (
                so.file.clone(),
                so.name.clone(),
                st.file.clone(),
                st.name.clone(),
            );
            let entry = edge_map.entry(key).or_insert((so.line, st.line, true));
            entry.0 = entry.0.min(so.line);
            entry.1 = entry.1.min(st.line);
            entry.2 &= en_prueba;
        }
    }
    let edges: Vec<SnapshotEdge> = edge_map
        .into_iter()
        .map(|((of, on, tf, tn), (ol, tl, origin_test))| SnapshotEdge {
            origin_file: of,
            origin_name: on,
            origin_line: ol,
            target_file: tf,
            target_name: tn,
            target_line: tl,
            origin_test,
        })
        .collect();
    Snapshot {
        symbols,
        dead: keys_of("DEAD_CANDIDATE"),
        weak: keys_of("ALIVE_PRODUCT_WEAK"),
        alive_not_product: keys_of("ALIVE_NOT_PRODUCT"),
        rows,
        conc,
        grams,
        small,
        jaccard_threshold: cfg.jaccard_threshold,
        edges,
        product_uses: product_uses(views, facts, cfg),
    }
}

/// La consulta de `--exists`: extrae el candidato en su lenguaje (`lang`)
/// y la delega en `mcview_views::exists::query` sobre los archivos de ese
/// mismo lenguaje.
pub(crate) fn exists_query(
    root: &Path,
    cfg: &FactsConfig,
    excluded: &[regex::Regex],
    src: &str,
    rel: &str,
    lang: &str,
) -> mcview_views::exists::ExistsResult {
    use mcview_views::duplicates::MIN_STATEMENTS_FN;
    let mut index = build_exists_index(root, cfg, excluded, lang);
    let mut new_entries = extract_candidate(lang, rel, src)
        .map(|f| index_entries(&f, rel, src))
        .unwrap_or_default();
    // `[duplicates] exclude`: lo que el censo no compara tampoco se ofrece
    // aquí. Sus nombres siguen contando para saber cuáles son raros.
    for (file, entries) in &mut index {
        if cfg.excluded_from_duplicates(file) {
            entries.iter_mut().for_each(|e| e.excluded = true);
        }
    }
    // Bajo el `min_statements` de la config una función no se compara por
    // forma; sigue comparándose por nombre y por referencias. Quien sube el
    // mínimo tampoco quiere las copias enteras de funciones más chicas.
    let min = cfg.min_statements.max(0) as usize;
    if min > MIN_STATEMENTS_FN {
        let old = index.iter_mut().flat_map(|(_, entries)| entries);
        for e in old.chain(&mut new_entries) {
            if e.skeleton.as_deref().is_none_or(|s| statement_count(s) < min) {
                e.skeleton = None;
                e.prepare();
            }
        }
    }
    mcview_views::exists::query(
        &index,
        &new_entries,
        rel,
        mcview_views::exists::DEFAULT_THRESHOLD,
    )
}

#[cfg(test)]
mod tests {
    use super::{build_exists_index, field_names};

    /// T-RUST-19DT: el recorrido de `--exists` poda con la misma regla.
    #[test]
    fn exists_index_prunes_exclude_dirs() {
        let root = crate::tmp_test::fixture("derived-exclude");
        std::fs::create_dir_all(root.join("src")).expect("src");
        std::fs::create_dir_all(root.join("target/debug")).expect("target");
        std::fs::write(root.join("src/a.py"), "def alfa():\n    return 1\n").expect("a");
        std::fs::write(root.join("target/debug/gen.py"), "def basura():\n    return 0\n")
            .expect("gen");
        let mut cfg = mcview_facts::Config {
            root: root.to_path_buf(),
            language: "python".to_owned(),
            ..mcview_facts::Config::default()
        };
        cfg.ignored_dirs.insert("target/".to_owned());
        let files = build_exists_index(&root, &cfg, &[], "python");
        let rels: Vec<&str> = files.iter().map(|(rel, _)| rel.as_str()).collect();
        assert_eq!(rels, vec!["src/a.py"], "target/ queda fuera del índice de --exists");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn field_names_come_from_the_symbol_text_not_the_facts() {
        use mcview_facts::{FileFacts, SymbolFact};
        let sym = |name: &str, line, end| SymbolFact {
            name: name.to_owned(),
            kind: "function".to_owned(),
            line,
            end,
            module: String::new(),
        };
        let facts = FileFacts {
            symbols: vec![sym("outer", 1, 6), sym("inner", 4, 5)],
            ..Default::default()
        };
        let src = "fn outer() {\n    let a = graph.symbols;\n    fn inner() {\n        x.private_field;\n    }\n    let b = graph.strong_edges;\n}\n";
        let lines: Vec<&str> = src.lines().collect();
        let fields = field_names(&facts, &facts.symbols[0], &lines);
        assert!(fields.contains("symbols"), "{fields:?}");
        assert!(fields.contains("strong_edges"), "{fields:?}");
        assert!(!fields.contains("private_field"), "nested fn leaks: {fields:?}");

        let src2 = "fn f() {\n    let t = pair.0;\n    let r = a..b;\n    let q = self.name;\n}\n";
        let facts2 = FileFacts {
            symbols: vec![sym("f", 1, 5)],
            ..Default::default()
        };
        let lines2: Vec<&str> = src2.lines().collect();
        let fields2 = field_names(&facts2, &facts2.symbols[0], &lines2);
        assert!(fields2.contains("name"), "{fields2:?}");
        assert!(!fields2.contains("0"), "{fields2:?}");
        assert!(!fields2.contains("b"), "{fields2:?}");
    }

    #[test]
    fn diff_subset_projects_the_same_fields_from_facts_and_from_json() {
        // T-OPT-08: the stored-JSON route and the in-memory route must
        // apply the same ref-site filter and carry the same fields; the
        // method owners feed `product_uses`, the decorators mark tests.
        use super::DiffSubset;
        use crate::FactsSubset;
        use mcview_facts::{DecoratorEntry, FileFacts, MethodOwner, RefSite, SkeletonEntry};
        let site = |name: &str, fuerza: f64, lexico: bool| RefSite {
            is_call: false,
            line: 7,
            name: name.to_owned(),
            fuerza,
            lexico,
            path: "p".to_owned(),
            origin: String::new(),
        };
        let f = FileFacts {
            ref_sites: vec![
                site("llamada", 1.0, true),
                site("macro", 0.25, true),
                site("campo", 0.25, false),
                site("metodo", 1.0, false),
            ],
            skeletons: vec![SkeletonEntry {
                line: 1,
                name: "f".to_owned(),
                skeleton: Some("x".to_owned()),
            }],
            decorators: vec![DecoratorEntry {
                line: 2,
                name: "t".to_owned(),
                decorators: vec!["test".to_owned()],
            }],
            method_owners: vec![MethodOwner {
                line: 3,
                name: "m".to_owned(),
                owner: "T".to_owned(),
            }],
            ..FileFacts::default()
        };
        let from_facts = DiffSubset::from_facts(&f);
        let from_json =
            DiffSubset::from_json(&serde_json::to_string(&f).expect("facts json")).expect("parse");
        assert_eq!(from_json, from_facts);
        assert_eq!(
            from_facts.ref_sites.len(),
            1,
            "solo la lectura de atributo sobrevive"
        );
        assert_eq!(from_facts.method_owners, f.method_owners);
        assert_eq!(from_facts.decorators, f.decorators);
        assert_eq!(from_facts.skeletons, f.skeletons);
    }

    #[test]
    fn exists_subset_parses_a_partial_stored_object() {
        // T-OPT-08: the stored projection carries only `FIELDS`; the
        // required `FileFacts` fields the command does not read are absent
        // and must not turn every hit into a re-extraction.
        use super::ExistsSubset;
        use crate::FactsSubset;
        use mcview_facts::{DecoratorEntry, FileFacts, RefSite, SkeletonEntry};
        let f = FileFacts {
            ref_sites: vec![RefSite {
                is_call: false,
                line: 3,
                name: "campo".to_owned(),
                fuerza: 0.25,
                lexico: false,
                path: String::new(),
                origin: String::new(),
            }],
            skeletons: vec![SkeletonEntry {
                line: 1,
                name: "f".to_owned(),
                skeleton: Some("x".to_owned()),
            }],
            decorators: vec![DecoratorEntry {
                line: 2,
                name: "t".to_owned(),
                decorators: vec!["test".to_owned()],
            }],
            ..FileFacts::default()
        };
        let parcial = format!(
            "{{\"symbols\":{},\"skeletons\":{},\"ref_sites\":{},\"locales\":{}}}",
            serde_json::to_string(&f.symbols).expect("symbols"),
            serde_json::to_string(&f.skeletons).expect("skeletons"),
            serde_json::to_string(&f.ref_sites).expect("ref sites"),
            serde_json::to_string(&f.locales).expect("locales"),
        );
        let got = ExistsSubset::from_json(&parcial).expect("el objeto parcial parsea");
        let full = ExistsSubset::from_facts(&f);
        assert_eq!(got.symbols, full.symbols);
        assert_eq!(got.skeletons, full.skeletons);
        assert_eq!(got.ref_sites, full.ref_sites);
        assert_eq!(got.locales, full.locales);
        assert!(
            got.decorators.is_empty() && got.alias.is_empty() && got.branches.is_empty(),
            "los campos no pedidos quedan vacíos"
        );
    }

    #[test]
    fn exists_memo_roundtrip_and_strict_decode() {
        use super::{
            decode_exists_memo, encode_exists_memo, exists_memo_key, exists_memo_path,
            ExistsMemo, MetaRow,
        };
        use mcview_views::exists::IndexEntry;
        let mut e = IndexEntry {
            name: "f".to_owned(),
            file: "src/a.rs".to_owned(),
            line: 7,
            kind: "function".to_owned(),
            skeleton: Some("Module([Assign(), Return(value=Name(id='_'))])".to_owned()),
            refs: vec!["graph".to_owned(), "symbols".to_owned()],
            ..IndexEntry::default()
        };
        e.prepare();
        let meta: Vec<MetaRow> = vec![(false, (10, 11, 12, 13, 14))];
        let memo = ExistsMemo {
            rel: "src/a.rs".to_owned(),
            key: exists_memo_key("contenido-codigo-tag"),
            meta: Some(meta.clone()),
            entries: vec![e.clone()],
        };
        let bytes = encode_exists_memo(&memo);
        let back = decode_exists_memo(&bytes, "src/a.rs").expect("decode");
        assert_eq!(back, memo);
        // Otra ruta con el mismo tag: fallo.
        assert_eq!(decode_exists_memo(&bytes, "src/b.rs"), None);
        // Truncado o basura: fallo, nunca pánico.
        assert_eq!(decode_exists_memo(&bytes[..bytes.len() - 1], "src/a.rs"), None);
        assert_eq!(decode_exists_memo(b"basura", "src/a.rs"), None);
        // El memo se nombra con el tag de ruta de la clave del pack.
        let tag = super::path_tag("src/a.rs");
        assert_eq!(tag.len(), 16);
        assert_eq!(
            exists_memo_path(std::path::Path::new("/r"), "src/a.rs"),
            std::path::Path::new(&format!("/r/.mcview/exists/{tag}.ent"))
        );
    }

    #[test]
    fn memo_stamp_covers_the_extractor_code() {
        // La ruta rápida del memo (sello de la fuente intacto) no recalcula
        // la clave de contenido: si el sello no lleva el código del
        // extractor, un binario nuevo sigue sirviendo los símbolos del
        // anterior hasta que algún archivo cambie.
        assert!(
            super::exists_memo_stamp().contains(mcview_extract::cache::EXTRACTOR_CODE_HASH),
            "el sello del memo no cubre crates/extract"
        );
    }

    #[cfg(unix)]
    #[test]
    fn memo_is_not_stored_when_the_source_moved_after_it_was_read() {
        use super::{exists_memo_key, meta_rows, store_exists_memo};
        let root = crate::tmp_test::fixture("memo-movido");
        std::fs::create_dir_all(&root).unwrap();
        let src = root.join("a.rs");
        let memo = root.join("a.ent");
        std::fs::write(&src, "fn a() {}\n").unwrap();
        // Lo que el lector vio antes de leer el contenido.
        let seen = meta_rows(&src);
        // Edición mientras corre la consulta (otro largo: el sello cambia
        // sí o sí, sin depender del reloj).
        std::fs::write(&src, "fn b() { let x = 1; }\n").unwrap();
        store_exists_memo(&memo, &src, "a.rs", &exists_memo_key("k"), seen, &[]);
        assert!(
            !memo.exists(),
            "no se guarda un sello que no corresponde al contenido leído"
        );
        // Con la fuente quieta, el mismo camino sí guarda.
        let seen = meta_rows(&src);
        store_exists_memo(&memo, &src, "a.rs", &exists_memo_key("k"), seen, &[]);
        assert!(memo.exists(), "sin cambios el memo se guarda");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn exists_memo_gc_removes_gone_sources_and_unreadable_memos() {
        use super::{exists_memo_gc, exists_memo_path, write_exists_memo};
        let root = crate::tmp_test::fixture("memo-gc");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/vivo.rs"), "fn a() {}\n").unwrap();
        let vivo = exists_memo_path(&root, "src/vivo.rs");
        write_exists_memo(&vivo, "src/vivo.rs", "k", None, &[]);
        let ido = exists_memo_path(&root, "src/ido.rs");
        write_exists_memo(&ido, "src/ido.rs", "k", None, &[]);
        // Un memo con sello viejo (o roto) no se puede servir nunca más.
        let viejo = root.join(".mcview/exists/viejo.ent");
        std::fs::write(&viejo, b"MCVEXM2\0\0\0\0\x02v0").unwrap();
        assert_eq!(exists_memo_gc(&root), 2);
        assert!(vivo.exists());
        assert!(!ido.exists());
        assert!(!viejo.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sitios_por_funcion_da_las_mismas_entradas_que_own_sites_19fs() {
        // T-RUST-19FS (punto 5): en un archivo con funciones anidadas, el
        // marcado por archivo da exactamente las entradas de la regla
        // anterior (la función más interna gana cada sitio).
        use super::{own_sites, sitios_por_funcion};
        use mcview_facts::{FileFacts, RefSite, SymbolFact};
        let sym = |name: &str, kind: &str, line: u32, end: u32| SymbolFact {
            name: name.to_owned(),
            kind: kind.to_owned(),
            line,
            end,
            module: String::new(),
        };
        let site = |name: &str, line: u32| RefSite {
            is_call: true,
            line,
            name: name.to_owned(),
            fuerza: 1.0,
            lexico: true,
            path: String::new(),
            origin: String::new(),
        };
        let facts = FileFacts {
            symbols: vec![
                sym("outer", "function", 1, 10),
                sym("inner", "function", 3, 5),
                sym("deep", "function", 4, 4),
                sym("sibling", "function", 7, 9),
                sym("Kls", "class", 12, 14),
                sym("method", "function", 13, 13),
            ],
            ref_sites: vec![
                site("en_outer", 2),
                site("en_inner", 3),
                site("en_deep", 4),
                site("en_inner2", 5),
                site("en_sibling", 8),
                site("en_outer2", 10),
                site("fuera", 11),
                site("en_clase", 12),
                site("en_metodo", 13),
            ],
            ..Default::default()
        };
        let propios = sitios_por_funcion(&facts);
        let nombres = |idx: usize| -> Vec<&str> {
            propios[idx].iter().map(|s| s.name.as_str()).collect()
        };
        assert_eq!(nombres(0), vec!["en_outer", "en_outer2"], "outer");
        assert_eq!(nombres(1), vec!["en_inner", "en_inner2"], "inner");
        assert_eq!(nombres(2), vec!["en_deep"], "deep");
        assert_eq!(nombres(3), vec!["en_sibling"], "sibling");
        assert!(nombres(4).is_empty(), "la clase no es función: sin sitios agrupados");
        assert_eq!(nombres(5), vec!["en_metodo"], "method");
        // Equivalence with the per-symbol rule on every function, and the
        // class range keeps its module-level site through `own_sites`.
        for (i, sym) in facts.symbols.iter().enumerate() {
            if sym.kind != "function" {
                continue;
            }
            let por_sym: Vec<&str> = own_sites(&facts, sym)
                .iter()
                .map(|s| s.name.as_str())
                .collect();
            assert_eq!(nombres(i), por_sym, "equivalencia en {}", sym.name);
        }
        let de_clase: Vec<&str> = own_sites(&facts, &facts.symbols[4])
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(de_clase, vec!["en_clase"], "el sitio suelto de la clase");
    }

    #[test]
    fn sitios_por_funcion_acota_el_trabajo_sin_reloj_19fs() {
        // T-RUST-19FS (punto 5): un archivo con cientos de funciones y un
        // sitio por función se marca completo en una pasada por archivo;
        // la aserción exacta por slot es la prueba (sin reloj): el camino
        // anterior rescaneaba todas las funciones por sitio y por función.
        use super::sitios_por_funcion;
        use mcview_facts::{FileFacts, RefSite, SymbolFact};
        let n: u32 = 600;
        let mut symbols = Vec::new();
        let mut ref_sites = Vec::new();
        for i in 0..n {
            symbols.push(SymbolFact {
                name: format!("f{i}"),
                kind: "function".to_owned(),
                line: 3 * i + 1,
                end: 3 * i + 3,
                module: String::new(),
            });
            ref_sites.push(RefSite {
                is_call: true,
                line: 3 * i + 2,
                name: format!("s{i}"),
                fuerza: 1.0,
                lexico: true,
                path: String::new(),
                origin: String::new(),
            });
        }
        let facts = FileFacts {
            symbols,
            ref_sites,
            ..Default::default()
        };
        let propios = sitios_por_funcion(&facts);
        assert_eq!(propios.len(), n as usize);
        for i in 0..n as usize {
            let got: Vec<&str> = propios[i].iter().map(|s| s.name.as_str()).collect();
            assert_eq!(got, vec![format!("s{i}").as_str()], "slot {i}");
        }
    }
}
