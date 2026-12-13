//! Which process each thing runs in — `views/services.py` minus
//! `print_rows` (CLI presentation, like every view here).
//!
//! A service is not declared by directory: each process declares its
//! entrypoint file in `[services]`, and the reach is the forward closure
//! over the unambiguous graph, closed to a fixed point over the roots
//! whose files the closure already touches (a tool or route the framework
//! invokes runs because its module was imported). `reach` preserves the
//! declaration order of `services` (the `[services]` table order, as
//! Python's dict does); the consumers sort by count where order matters.

use crate::graph::Graph;
use std::collections::{BTreeMap, BTreeSet};

/// service -> files that process can execute, in declaration order.
pub fn reach(
    graph: &Graph,
    services: &[(String, String)],
) -> Vec<(String, BTreeSet<String>)> {
    reach_with(graph, services, true)
}

/// `reach` with the graph choice explicit (T-RUST-07C): `--services`
/// prints the strong-graph reach plus the conservative bound over the
/// complete graph, exactly as Python's `reach(project, strong=False)`.
pub fn reach_with(
    graph: &Graph,
    services: &[(String, String)],
    strong: bool,
) -> Vec<(String, BTreeSet<String>)> {
    if services.is_empty() {
        return Vec::new();
    }
    let by_id: BTreeMap<&str, &crate::graph::Symbol> =
        graph.symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    let close = |seed: &BTreeSet<String>| -> BTreeSet<String> {
        let mut seen: BTreeSet<String> = seed.clone();
        let mut stack: Vec<String> = seed.iter().cloned().collect();
        let edges = if strong { &graph.strong_edges } else { &graph.edges };
        while let Some(cur) = stack.pop() {
            if let Some(ds) = edges.get(&cur) {
                for d in ds {
                    if seen.insert(d.clone()) {
                        stack.push(d.clone());
                    }
                }
            }
        }
        seen
    };
    let mut out: Vec<(String, BTreeSet<String>)> = Vec::new();
    for (service, entry) in services {
        let mut seed: BTreeSet<String> = graph
            .symbols
            .iter()
            .filter(|s| &s.file == entry)
            .map(|s| s.id.clone())
            .collect();
        if let Some(refs) = graph.module_refs.get(entry) {
            seed.extend(refs.iter().cloned());
        }
        let mut seen = close(&seed);
        loop {
            let files_seen: BTreeSet<&str> = seen
                .iter()
                .filter_map(|sid| by_id.get(sid.as_str()))
                .map(|s| s.file.as_str())
                .collect();
            let nuevas: BTreeSet<String> = graph
                .roots
                .iter()
                .filter(|r| {
                    !seen.contains(*r)
                        && by_id
                            .get(r.as_str())
                            .map(|s| files_seen.contains(s.file.as_str()))
                            .unwrap_or(false)
                })
                .cloned()
                .collect();
            if nuevas.is_empty() {
                break;
            }
            seen = close(&seen.union(&nuevas).cloned().collect());
        }
        let files: BTreeSet<String> = seen
            .iter()
            .filter_map(|sid| by_id.get(sid.as_str()))
            .map(|s| s.file.clone())
            .collect();
        out.push((service.clone(), files));
    }
    out
}

/// How many of these files each service runs (declaration order, services
/// that run none of them omitted, as Python keeps the dict comprehension).
pub fn from_files(
    mapping: &[(String, BTreeSet<String>)],
    files: &BTreeSet<String>,
) -> Vec<(String, usize)> {
    mapping
        .iter()
        .filter_map(|(s, owned)| {
            let n = files.intersection(owned).count();
            (n > 0).then(|| (s.clone(), n))
        })
        .collect()
}

/// The files that run in more than one process.
pub fn shared(mapping: &[(String, BTreeSet<String>)]) -> BTreeSet<String> {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, owned) in mapping {
        for f in owned {
            *count.entry(f.as_str()).or_insert(0) += 1;
        }
    }
    count
        .into_iter()
        .filter(|(_, n)| *n > 1)
        .map(|(f, _)| f.to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Symbol;

    fn graph() -> Graph {
        let sym = |id: &str, file: &str| Symbol {
            id: id.to_owned(),
            name: id.rsplit(':').next().unwrap_or(id).to_owned(),
            kind: "function".to_owned(),
            file: file.to_owned(),
            line: 1,
            end: 2,
        };
        let mut g = Graph::default();
        g.symbols = vec![
            sym("main.py:1:main", "main.py"),
            sym("lib.py:1:work", "lib.py"),
            sym("lib.py:5:helper", "lib.py"),
            sym("tool.py:1:tool", "tool.py"),
            sym("other.py:1:other", "other.py"),
        ];
        g.strong_edges.insert(
            "main.py:1:main".to_owned(),
            vec!["lib.py:1:work".to_owned()],
        );
        g.strong_edges.insert(
            "lib.py:1:work".to_owned(),
            vec!["lib.py:5:helper".to_owned()],
        );
        // Module-level imports of the entrypoint file seed the closure
        // (`module_refs[entry]` is keyed by file, per `core._refer`).
        g.module_refs.insert(
            "main.py".to_owned(),
            vec!["tool.py:1:tool".to_owned()],
        );
        // A framework-invoked root in a touched file (lib.py) joins by the
        // fixed point and pulls its own edges (other.py) with it.
        g.symbols.push(sym("lib.py:9:route", "lib.py"));
        g.strong_edges.insert(
            "lib.py:9:route".to_owned(),
            vec!["other.py:1:other".to_owned()],
        );
        g.roots = vec!["tool.py:1:tool".to_owned(), "lib.py:9:route".to_owned()];
        g
    }

    #[test]
    fn reach_closes_over_edges_and_roots_in_touched_files() {
        let g = graph();
        let services = vec![
            ("api".to_owned(), "main.py".to_owned()),
            ("empty".to_owned(), "missing.py".to_owned()),
        ];
        let m = reach(&g, &services);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].0, "api");
        let expect: BTreeSet<String> = ["main.py", "lib.py", "tool.py", "other.py"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(m[0].1, expect, "entrypoint + imports + root fixed point");
        assert!(m[1].1.is_empty());
        let files: BTreeSet<String> = ["lib.py", "other.py"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(from_files(&m, &files), vec![("api".to_owned(), 2)]);
    }

    #[test]
    fn no_services_declared_no_reach() {
        let g = graph();
        assert!(reach(&g, &[]).is_empty());
    }

    #[test]
    fn shared_counts_files_in_more_than_one_service() {
        let m: Vec<(String, BTreeSet<String>)> = vec![
            (
                "a".to_owned(),
                ["x.py", "y.py"].iter().map(|s| s.to_string()).collect(),
            ),
            (
                "b".to_owned(),
                ["x.py", "z.py"].iter().map(|s| s.to_string()).collect(),
            ),
        ];
        assert_eq!(
            shared(&m),
            ["x.py".to_owned()].into_iter().collect::<BTreeSet<_>>()
        );
    }
}
