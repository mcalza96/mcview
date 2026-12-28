//! Per-call-site listing for `--calls` / `mcview_calls` (T-RUST-19BE):
//! where each call of a function goes and how the graph resolved it.
//! The rows are the ones `mcview-graph` recorded at the decision point
//! (`Graph::call_sites`); this module only resolves the target, caps a
//! split call to the top destinations by weight and counts. It never
//! re-derives a resolution: a row's `resolution` is the graph's own.

use crate::config::ProjectConfig;
use crate::graph::Graph;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};

/// "several" bound (plan fase 2): a split call lists at most this many
/// destinations, heaviest first, and reports how many were omitted.
pub const MAX_TARGETS: usize = 10;

pub const CAVEAT: &str = "resolution is read from the written code at the decision point in the graph, not from the compiler: a strong resolution still deserves a look at the call site before you trust it.";

/// One listed call: destination capped at `MAX_TARGETS`, with the full
/// count and the omitted remainder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallRow {
    pub line: u32,
    pub name: String,
    pub resolution: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receiver_type: Option<String>,
    pub strong: bool,
    /// Destinations shown (ids), heaviest first, at most `MAX_TARGETS`.
    pub targets: Vec<String>,
    /// Every destination of the site before the cap.
    pub target_count: usize,
    /// Destinations past the cap, never listed in full.
    pub omitted_target_count: usize,
    /// The inner function the call is written in, when it is not the body of
    /// the target itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within: Option<String>,
}

/// The target and the functions written inside it, each with its name if it
/// is an inner one: what an inner function calls is code of the outer one.
/// Only a function has them here, not a class with its methods. Two symbols
/// with the same lines do not tell which one is inside, so neither is.
fn with_inner<'a>(graph: &'a Graph, id: &'a str) -> Vec<(&'a str, Option<&'a str>)> {
    let mut out = vec![(id, None)];
    if let Some(t) = graph.symbol(id).filter(|t| t.kind == "function") {
        out.extend(
            graph
                .symbols
                .iter()
                .filter(|s| s.kind == "function" && s.file == t.file && s.id != t.id)
                .filter(|s| s.line >= t.line && s.end <= t.end && (s.line, s.end) != (t.line, t.end))
                .map(|s| (s.id.as_str(), Some(s.name.as_str()))),
        );
    }
    out
}

/// The `--calls` answer for one target symbol.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallsReport {
    pub target: String,
    pub caveat: String,
    pub calls: Vec<CallRow>,
    /// Calls whose resolution is `by-name-only`.
    pub by_name_only_count: usize,
}

/// Resolves `target` through the shared resolver of `--orient`
/// (`crate::orient::resolve`, T-RUST-19EW): every accepted form names
/// the same symbol here as everywhere else, and a name that still
/// resolves to several symbols is an error listing their ids, never a
/// guess. Lists its recorded call sites in appearance order.
pub fn calls_for(
    graph: &Graph,
    cfg: &ProjectConfig,
    target: &str,
) -> Result<CallsReport, String> {
    let id = resolve_target(graph, cfg, target)?;
    let weights: HashMap<(&str, &str), f64> = graph
        .weights
        .iter()
        .map(|w| ((w.origin.as_str(), w.target.as_str()), w.weight))
        .collect();
    let mut calls: Vec<CallRow> = Vec::new();
    let owners = with_inner(graph, &id);
    let has_inner = owners.len() > 1;
    for (owner, within) in owners {
        for s in graph.call_sites.get(owner).into_iter().flatten() {
            // T-RUST-19GB enmienda 2: las filas marcadas (referencias
            // que no son llamada, nivel de módulo, construcción a
            // `__init__`) son solo prueba para `--orient`.
            if s.not_call {
                continue;
            }
            let mut destinos: Vec<&String> = s.targets.iter().chain(s.weak_targets.iter()).collect();
            destinos.sort_by(|a, b| {
                let wa = weights.get(&(owner, a.as_str())).copied().unwrap_or(0.0);
                let wb = weights.get(&(owner, b.as_str())).copied().unwrap_or(0.0);
                wb.partial_cmp(&wa)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.cmp(b))
            });
            let target_count = destinos.len();
            let shown: Vec<String> = destinos
                .into_iter()
                .take(MAX_TARGETS)
                .cloned()
                .collect();
            calls.push(CallRow {
                line: s.line,
                name: s.name.clone(),
                resolution: s.resolution.clone(),
                receiver_type: s.receiver_type.clone(),
                strong: s.strong,
                omitted_target_count: target_count - shown.len(),
                targets: shown,
                target_count,
                within: within.map(str::to_owned),
            });
        }
    }
    // Without inner functions the rows keep the graph's own order.
    if has_inner {
        calls.sort_by_key(|c| c.line);
    }
    let by_name_only_count = calls
        .iter()
        .filter(|c| c.resolution == "by-name-only")
        .count();
    Ok(CallsReport {
        target: id,
        caveat: CAVEAT.to_owned(),
        calls,
        by_name_only_count,
    })
}

/// The one resolver (T-RUST-19EW): an exact id wins first, then a bare
/// function name, as it did here before: `--calls` asks for a function,
/// so neither a module with a similar name nor the preference for product
/// code over external copies may choose for it. Every other form goes through `crate::orient::resolve`,
/// the same place `--orient`, `--sequence` and `--duplicates` read.
/// `--calls` needs the resolver to pin symbols (ids or choices): an
/// area (file, module, seam) never picks one — its symbols are listed
/// in the error as the exact ids to pass instead.
fn resolve_target(graph: &Graph, cfg: &ProjectConfig, target: &str) -> Result<String, String> {
    if let Some(s) = graph.symbol(target) {
        return Ok(s.id.clone());
    }
    let named: Vec<&str> = graph
        .symbols
        .iter()
        .filter(|s| s.name == target)
        .map(|s| s.id.as_str())
        .collect();
    match named.as_slice() {
        [] => {}
        [one] => return Ok((*one).to_owned()),
        many => {
            return Err(format!(
                "'{target}' names {} symbols; pass an exact id: {}",
                many.len(),
                many.join(", ")
            ))
        }
    }
    let d = match crate::orient::resolve(graph, cfg, target) {
        crate::orient::ResolveOutcome::Target(d) => d,
        crate::orient::ResolveOutcome::Error(e) => return Err(e.error),
    };
    let pinned = d.symbol_ids.is_some() || !d.choices.is_empty();
    let ids: BTreeSet<String> = if let Some(ids) = d.symbol_ids.filter(|v| !v.is_empty()) {
        ids.into_iter().collect()
    } else if !d.choices.is_empty() {
        crate::orient::ids_of_choices(graph, &d.choices)
    } else {
        let wanted: BTreeSet<&str> = d.files.iter().map(String::as_str).collect();
        graph
            .symbols
            .iter()
            .filter(|s| wanted.contains(s.file.as_str()))
            .map(|s| s.id.clone())
            .collect()
    };
    if pinned && ids.len() == 1 {
        return Ok(ids.into_iter().next().unwrap());
    }
    if ids.is_empty() {
        return Err(format!(
            "'{target}' does not name a symbol; pass an exact id\n{}",
            crate::orient::VALID_FORMS_LINE
        ));
    }
    let n = ids.len();
    let shown: Vec<&str> = ids.iter().take(20).map(String::as_str).collect();
    let mut texto = shown.join(", ");
    if n > 20 {
        texto.push_str(&format!(" (+{} more)", n - 20));
    }
    if pinned {
        Err(format!(
            "'{target}' names {n} symbols; pass an exact id: {texto}"
        ))
    } else {
        Err(format!(
            "'{target}' does not name one symbol; pass an exact id: {texto}\n\
             \n  --calls needs one function; the ids above are its symbols"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{CallSite, Symbol};

    fn sym(id: &str, name: &str) -> Symbol {
        Symbol {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: "function".to_owned(),
            file: "a.rs".to_owned(),
            line: 1,
            end: 9,
        }
    }

    #[test]
    fn varios_se_acota_a_diez_con_conteo_de_omitidos() {
        let caller = "a.rs:1:caller";
        let mut sites_map = std::collections::BTreeMap::new();
        let mut targets = Vec::new();
        for i in 0..12 {
            targets.push(format!("b.rs:{}:m{i}", i + 2));
        }
        sites_map.insert(
            caller.to_owned(),
            vec![CallSite {
                line: 3,
                name: "m".to_owned(),
                resolution: "by-name-only".to_owned(),
                receiver_type: None,
                strong: false,
                weak_targets: targets.clone(),
                ..CallSite::default()
            }],
        );
        let mut graph = Graph {
            symbols: vec![sym(caller, "caller")],
            call_sites: sites_map,
            ..Graph::default()
        };
        // Heaviest last: the cap must keep it by weight, not by order.
        graph.weights = targets
            .iter()
            .enumerate()
            .map(|(i, t)| crate::graph::Weight {
                origin: caller.to_owned(),
                target: t.clone(),
                weight: (i + 1) as f64,
            })
            .collect();
        let report = calls_for(&graph, &ProjectConfig::default(), "caller").unwrap();
        assert_eq!(report.calls.len(), 1);
        let row = &report.calls[0];
        assert_eq!(row.target_count, 12);
        assert_eq!(row.targets.len(), MAX_TARGETS);
        assert_eq!(row.omitted_target_count, 2);
        assert_eq!(row.targets[0], "b.rs:13:m11");
        assert_eq!(report.by_name_only_count, 1);
    }

    #[test]
    fn nombre_ambiguo_pide_id_exacto() {
        let graph = Graph {
            symbols: vec![sym("a.rs:1:m", "m"), sym("b.rs:1:m", "m")],
            ..Graph::default()
        };
        let err = calls_for(&graph, &ProjectConfig::default(), "m").unwrap_err();
        assert!(err.contains("a.rs:1:m") && err.contains("b.rs:1:m"), "{err}");
    }

    #[test]
    fn las_seis_formas_resuelven_al_mismo_id() {
        let graph = Graph {
            symbols: vec![Symbol {
                id: "src/a.rs:1:objetivo".to_owned(),
                name: "objetivo".to_owned(),
                kind: "function".to_owned(),
                file: "src/a.rs".to_owned(),
                line: 1,
                end: 5,
            }],
            ..Graph::default()
        };
        let cfg = ProjectConfig::default();
        for forma in [
            "objetivo",
            "src/a.rs::objetivo",
            "src/a.rs:objetivo",
            "src/a.rs:1",
            "src/a.rs:1:objetivo",
            "src/a.rs#objetivo",
            "src/a.rs:999:objetivo",
        ] {
            let report = calls_for(&graph, &cfg, forma).unwrap();
            assert_eq!(report.target, "src/a.rs:1:objetivo", "{forma}");
        }
        let err = calls_for(&graph, &cfg, "src/a.rs::objetvo").unwrap_err();
        assert!(err.starts_with("did not resolve: src/a.rs::objetvo"), "{err}");
        assert!(err.contains("in src/a.rs:"), "{err}");
        assert!(err.contains("objetivo"), "{err}");
    }

    /// A bare name is a function here: a declared module that contains the
    /// name does not take it, and an external copy keeps it ambiguous.
    #[test]
    fn a_bare_name_is_never_a_module_nor_a_silent_choice() {
        let mut graph = Graph {
            symbols: vec![sym("a.rs:1:run", "run")],
            ..Graph::default()
        };
        let cfg = ProjectConfig {
            modules: [("runner".to_owned(), vec!["a.rs".to_owned()])]
                .into_iter()
                .collect(),
            external_dirs: vec!["vendor/".to_owned()],
            ..Default::default()
        };
        assert_eq!(calls_for(&graph, &cfg, "run").unwrap().target, "a.rs:1:run");
        let mut copy = sym("vendor/b.rs:1:run", "run");
        copy.file = "vendor/b.rs".to_owned();
        graph.symbols.push(copy);
        let err = calls_for(&graph, &cfg, "run").unwrap_err();
        assert!(err.contains("a.rs:1:run") && err.contains("vendor/b.rs:1:run"), "{err}");
    }
}
