//! Per-call-site listing for `--calls` / `mcview_calls` (T-RUST-19BE):
//! where each call of a function goes and how the graph resolved it.
//! The rows are the ones `mcview-graph` recorded at the decision point
//! (`Graph::call_sites`); this module only resolves the target, caps a
//! split call to the top destinations by weight and counts. It never
//! re-derives a resolution: a row's `resolution` is the graph's own.

use crate::graph::Graph;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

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

/// Resolves `target` (exact id, or a bare name defined exactly once)
/// and lists its recorded call sites in appearance order.
pub fn calls_for(graph: &Graph, target: &str) -> Result<CallsReport, String> {
    let id = resolve_target(graph, target)?;
    let weights: HashMap<(&str, &str), f64> = graph
        .weights
        .iter()
        .map(|w| ((w.origin.as_str(), w.target.as_str()), w.weight))
        .collect();
    let mut calls: Vec<CallRow> = Vec::new();
    if let Some(sites) = graph.call_sites.get(&id) {
        for s in sites {
            let mut destinos: Vec<&String> = s.targets.iter().chain(s.weak_targets.iter()).collect();
            destinos.sort_by(|a, b| {
                let wa = weights.get(&(id.as_str(), a.as_str())).copied().unwrap_or(0.0);
                let wb = weights.get(&(id.as_str(), b.as_str())).copied().unwrap_or(0.0);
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
            });
        }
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

fn resolve_target(graph: &Graph, target: &str) -> Result<String, String> {
    if graph.symbol(target).is_some() {
        return Ok(target.to_owned());
    }
    let hits: Vec<&str> = graph
        .symbols
        .iter()
        .filter(|s| s.name == target)
        .map(|s| s.id.as_str())
        .collect();
    match hits.as_slice() {
        [one] => Ok((*one).to_owned()),
        [] => Err(format!("no symbol named '{target}'")),
        muchos => Err(format!(
            "'{target}' names {} symbols; pass an exact id: {}",
            muchos.len(),
            muchos.join(", ")
        )),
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
        let report = calls_for(&graph, "caller").unwrap();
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
        let err = calls_for(&graph, "m").unwrap_err();
        assert!(err.contains("a.rs:1:m") && err.contains("b.rs:1:m"), "{err}");
    }
}
