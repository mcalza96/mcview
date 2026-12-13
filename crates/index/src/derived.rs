//! Derived state: resolved graph → views graph, PageRank, duplicates,
//! runtime census. The conversions are the ones that used to live in
//! `crates/cli/src/main.rs` (`to_project_config`, `to_views_graph`,
//! `read_runtime`), moved verbatim; the caching around them is the new
//! part (see `Index::ensure_derived` in `lib.rs`).

use mcview_facts::{Config as FactsConfig, FileFacts};
use mcview_views::config::ProjectConfig;
use mcview_views::graph::Graph as ViewsGraph;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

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
        root_dirs: cfg.root_dirs.clone(),
        product_dirs: cfg.product_dirs.clone(),
        modules: cfg.modules.clone(),
        areas: cfg.areas.clone(),
        surfaces: cfg.surfaces.clone(),
        crosscutting_modules: cfg.crosscutting_modules.clone(),
        observability: cfg.observability.clone(),
        transport: cfg.transport.clone(),
        dispatch: string_values(&cfg.dispatch),
        seams: string_lists(&cfg.seams),
    }
}

/// El grafo resuelto (`mcview-graph`, espejo de `core.Project`) al grafo
/// exportado que consumen las vistas (`views::graph`, espejo del JSON del
/// oráculo). Conversión ordenada (BTreeMap/vectores ordenados): el mismo
/// árbol da la misma salida. (Verbatim from the old CLI.)
pub(crate) fn to_views_graph(g: &mcview_graph::Graph) -> ViewsGraph {
    use mcview_views::graph::{Symbol, Weight};
    let mut symbols: Vec<Symbol> = g
        .symbols
        .values()
        .map(|s| Symbol {
            id: s.id(),
            name: s.name.clone(),
            kind: s.kind.clone(),
            file: s.file.clone(),
            line: s.line as u32,
            end: s.end as u32,
        })
        .collect();
    symbols.sort_by(|a, b| a.id.cmp(&b.id));
    let set_to_sorted = |set: &BTreeSet<String>| -> Vec<String> { set.iter().cloned().collect() };
    ViewsGraph {
        symbols,
        edges: g
            .edges
            .iter()
            .map(|(k, v)| (k.clone(), set_to_sorted(v)))
            .collect(),
        strong_edges: g
            .strong_edges
            .iter()
            .map(|(k, v)| (k.clone(), set_to_sorted(v)))
            .collect(),
        weights: g
            .weights
            .iter()
            .map(|((o, t), w)| Weight {
                origin: o.clone(),
                target: t.clone(),
                weight: *w,
            })
            .collect(),
        call_order: g
            .call_order
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    v.iter().map(|(l, s)| (*l as u32, s.clone())).collect(),
                )
            })
            .collect(),
        branches: g.branches.clone(),
        module_refs: g
            .module_refs
            .iter()
            .map(|(k, v)| (k.clone(), set_to_sorted(v)))
            .collect(),
        strong_module_refs: g
            .strong_module_refs
            .iter()
            .map(|(k, v)| (k.clone(), set_to_sorted(v)))
            .collect(),
        roots: set_to_sorted(&g.roots),
        product_roots: set_to_sorted(&g.product_roots),
        reasons: g.reasons.clone(),
        roots_by_reason: g
            .roots_by_reason
            .iter()
            .map(|(k, v)| (k.clone(), set_to_sorted(v)))
            .collect(),
        levels: g
            .levels()
            .into_iter()
            .map(|(k, v)| (k, set_to_sorted(&v)))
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
    for dir in ["mcview", "salud"] {
        let dir_path = root.join(dir);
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

/// Statements carried by one transported skeleton — the consumer-side
/// minimum-statements rule (`python_extract`/`rust_extract` both leave
/// it to the consumer; Python `RSProject._piezas` reads it off the
/// transport the same way):
///
/// - Python row (`Module([s1, s2, …])`): separators are the commas at
///   depth 2 (inside `Module( [ … ] )`, outside every nested dump).
/// - Rust/TS rows: one shape per statement joined with `|`; shapes are
///   node-kind trees (`kind(child,child)`), so `|` separators sit at
///   paren depth 0 and kinds never contain one.
pub(crate) fn statement_count(skeleton: &str) -> usize {
    if skeleton.is_empty() {
        return 0;
    }
    if let Some(rest) = skeleton.strip_prefix("Module([") {
        if rest == "])" || rest.is_empty() {
            return 0;
        }
        let mut depth = 0usize;
        let mut commas = 0usize;
        for c in skeleton.chars() {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' => depth = depth.saturating_sub(1),
                ',' if depth == 2 => commas += 1,
                _ => {}
            }
        }
        return commas + 1;
    }
    let mut depth = 0i64;
    let mut pipes = 0usize;
    for c in skeleton.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '|' if depth == 0 => pipes += 1,
            _ => {}
        }
    }
    pipes + 1
}

fn passes(count: usize, minimum: i64) -> bool {
    minimum <= 0 || (count as i64) >= minimum
}

/// Build the `duplicates::SkeletonEntry` list from per-file facts — the
/// facts-world twin of `views/duplicates.py:analyze`'s input walk
/// (`project.symbols` filtered by kind + `excluded_from_duplicates`,
/// skeleton/blocks under the minimum-statements rule). Iteration is
/// file-sorted (the facts map), symbols in walk order; `analyze`'s
/// groups/pairs are order-independent as sets, and its first-seen
/// emission order follows this walk deterministically.
pub(crate) fn duplicate_entries(
    facts: &BTreeMap<String, FileFacts>,
    cfg: &FactsConfig,
) -> Vec<mcview_views::duplicates::SkeletonEntry> {
    use mcview_views::duplicates::{SkeletonBlock, SkeletonEntry};
    let mut out: Vec<SkeletonEntry> = Vec::new();
    for (rel, ff) in facts {
        if cfg.excluded_from_duplicates(rel) {
            continue;
        }
        let mut skel: BTreeMap<(u32, &str), Option<&str>> = BTreeMap::new();
        for s in &ff.skeletons {
            skel.insert((s.line, s.name.as_str()), s.skeleton.as_deref());
        }
        let mut blocks: BTreeMap<(u32, &str), Vec<&mcview_facts::BlockEntry>> = BTreeMap::new();
        for b in &ff.blocks {
            blocks.entry((b.line, b.name.as_str())).or_default().push(b);
        }
        for sym in &ff.symbols {
            if sym.kind != "function" {
                continue;
            }
            let skeleton = skel
                .get(&(sym.line, sym.name.as_str()))
                .copied()
                .flatten()
                .filter(|s| passes(statement_count(s), cfg.min_statements))
                .map(str::to_owned);
            let blks: Vec<SkeletonBlock> = blocks
                .get(&(sym.line, sym.name.as_str()))
                .map(|list| {
                    list.iter()
                        .filter(|b| passes(statement_count(&b.skeleton), cfg.min_statements_block))
                        .map(|b| SkeletonBlock {
                            line: b.start,
                            label: b.label.clone(),
                            skeleton: b.skeleton.clone(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            out.push(SkeletonEntry {
                name: sym.name.clone(),
                file: rel.clone(),
                line: sym.line,
                kind: sym.kind.clone(),
                skeleton,
                blocks: blks,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::statement_count;

    #[test]
    fn statement_count_reads_both_transports() {
        // Rust/TS row: `|`-joined shapes, kinds carry no pipe.
        assert_eq!(statement_count(""), 0);
        assert_eq!(statement_count("expression_statement"), 1);
        assert_eq!(
            statement_count("let_declaration|expression_statement(call_expression(a,b))"),
            2
        );
        // Python row: Module([dump, dump]) — nested commas are deeper.
        assert_eq!(statement_count("Module([])"), 0);
        assert_eq!(statement_count("Module([Assign()])"), 1);
        assert_eq!(
            statement_count("Module([Assign(Call(Name(), Load()), BinOp()), Return(Name())])"),
            2
        );
    }
}
