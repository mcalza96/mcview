//! Which process each file runs in — derived from the declared entrypoints.
//!
//! Mirror of `views/services.py`: the service is not declared by directory,
//! it is computed as the forward closure from each `[services]` entrypoint
//! over the graph, with the fixed point over roots (what the framework
//! invokes runs in the process that imports its module). A file can belong
//! to several services, which is the truth the restart decision needs.

use crate::config::ProjectConfig;
use crate::graph::Graph;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// service → files that process can execute. `strong` selects the
/// unambiguous-edge graph (the default reading); `false` is the complete
/// graph, the conservative bound. Empty when nothing is declared.
pub fn reach(
    graph: &Graph,
    cfg: &ProjectConfig,
    strong: bool,
) -> BTreeMap<String, BTreeSet<String>> {
    if cfg.services.is_empty() {
        return BTreeMap::new();
    }
    let known: BTreeSet<&str> = graph.symbols.iter().map(|s| s.id.as_str()).collect();
    let file_of: BTreeMap<&str, &str> = graph
        .symbols
        .iter()
        .map(|s| (s.id.as_str(), s.file.as_str()))
        .collect();
    let grafo: &BTreeMap<String, Vec<String>> = if strong {
        &graph.strong_edges
    } else {
        &graph.edges
    };

    let close = |seed: &BTreeSet<String>| -> BTreeSet<String> {
        let mut seen: BTreeSet<String> = seed.clone();
        let mut queue: VecDeque<String> = seed.iter().cloned().collect();
        while let Some(cur) = queue.pop_front() {
            // Python pops from the end of a list; the closure SET is the
            // same either way, and every output here is a set.
            if let Some(nexts) = grafo.get(&cur) {
                for d in nexts {
                    if seen.insert(d.clone()) {
                        queue.push_back(d.clone());
                    }
                }
            }
        }
        seen
    };

    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (service, entry) in &cfg.services {
        let mut seed: BTreeSet<String> = graph
            .symbols
            .iter()
            .filter(|s| &s.file == entry)
            .map(|s| s.id.clone())
            .collect();
        // The entrypoint's module-level code also starts the process.
        if let Some(refs) = graph.module_refs.get(entry) {
            seed.extend(refs.iter().cloned());
        }

        // Fixed point over the roots: a root whose file is already seen
        // runs in this process too.
        let mut seen = close(&seed);
        loop {
            let files_seen: BTreeSet<&str> = seen
                .iter()
                .filter(|s| known.contains(s.as_str()))
                .map(|s| file_of[s.as_str()])
                .collect();
            let nuevas: BTreeSet<String> = graph
                .roots
                .iter()
                .filter(|r| {
                    known.contains(r.as_str())
                        && files_seen.contains(file_of[r.as_str()])
                        && !seen.contains(*r)
                })
                .cloned()
                .collect();
            if nuevas.is_empty() {
                break;
            }
            let mut grown = seen.clone();
            grown.extend(nuevas);
            seen = close(&grown);
        }
        out.insert(
            service.clone(),
            seen.iter()
                .filter(|s| known.contains(s.as_str()))
                .map(|s| file_of[s.as_str()].to_owned())
                .collect(),
        );
    }
    out
}

/// How many of these files each service runs. A target can live in several;
/// services touching none of the files are left out, as Python does.
pub fn from_files(
    mapping: &BTreeMap<String, BTreeSet<String>>,
    files: &BTreeSet<String>,
) -> BTreeMap<String, usize> {
    mapping
        .iter()
        .map(|(s, a)| (s.clone(), files.intersection(a).count()))
        .filter(|(_, n)| *n > 0)
        .collect()
}

/// The files that run in MORE THAN ONE process: the ones that force
/// several restarts.
pub fn shared(mapping: &BTreeMap<String, BTreeSet<String>>) -> BTreeSet<String> {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for files in mapping.values() {
        for a in files {
            *count.entry(a.as_str()).or_default() += 1;
        }
    }
    count
        .into_iter()
        .filter(|(_, n)| *n > 1)
        .map(|(a, _)| a.to_owned())
        .collect()
}
