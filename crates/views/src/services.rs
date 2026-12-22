//! Which process each thing runs in — mirror of `views/services.py`; the
//! text output lives in the CLI, like every view here.
//!
//! A service is not declared by directory: each process declares its
//! entrypoint file in `[services]`, and the reach is the forward closure
//! over the unambiguous graph, closed to a fixed point over the roots
//! whose files the closure already touches (a tool or route the framework
//! invokes runs because its module was imported). `reach` preserves the
//! declaration order of `services` (the `[services]` table order, as
//! Python's dict does); the consumers sort by count where order matters.

use crate::graph::Graph;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// service -> files that process can execute, in declaration order.
pub type Reach = Vec<(String, BTreeSet<String>)>;

/// Compact adjacency list (CSR): the neighbors of `v` are
/// `targets[start[v]..start[v + 1]]`.
struct Adjacency {
    start: Vec<u32>,
    targets: Vec<u32>,
}

impl Adjacency {
    fn build(edges: &BTreeMap<String, Vec<String>>, id: &HashMap<&str, u32>, n: usize) -> Self {
        let mut start = vec![0u32; n + 1];
        for (from, to) in edges {
            start[id[from.as_str()] as usize + 1] += to.len() as u32;
        }
        let mut acc = 0u32;
        for slot in &mut start {
            acc += *slot;
            *slot = acc;
        }
        let mut targets = vec![0u32; start[n] as usize];
        let mut cursor = start.clone();
        for (from, to) in edges {
            let i = id[from.as_str()] as usize;
            for t in to {
                targets[cursor[i] as usize] = id[t.as_str()];
                cursor[i] += 1;
            }
        }
        Self { start, targets }
    }

    fn neighbors(&self, v: u32) -> &[u32] {
        let i = v as usize;
        &self.targets[self.start[i] as usize..self.start[i + 1] as usize]
    }
}

/// The graph numbered once (T-OPT-05): a `u32` per id, symbols grouped by
/// file, roots and module refs by file. The two closures of `--services`
/// (strong reach and conservative bound) share it; only their adjacency
/// differs. The maps are lookup-only (never iterated), so a hash map cannot
/// leak an order into the answer.
struct ReachIndex<'a> {
    id: HashMap<&'a str, u32>,
    /// File of each id, `NO_FILE` when the id is not a symbol: those ids
    /// still walk their edges, exactly as the string version did.
    file_of: Vec<u32>,
    files: Vec<&'a str>,
    symbols_by_file: BTreeMap<&'a str, Vec<u32>>,
    refs_by_file: BTreeMap<&'a str, Vec<u32>>,
    roots_by_file: Vec<Vec<u32>>,
}

const NO_FILE: u32 = u32::MAX;

fn number<'a>(id: &mut HashMap<&'a str, u32>, s: &'a str) -> u32 {
    if let Some(&n) = id.get(s) {
        return n;
    }
    let n = id.len() as u32;
    id.insert(s, n);
    n
}

impl<'a> ReachIndex<'a> {
    fn new(graph: &'a Graph) -> Self {
        // Every id a closure can see: symbols, both edge ends, module refs
        // and roots. Non-symbol ids are numbered too because the closure
        // follows them through `edges`.
        let mut id: HashMap<&'a str, u32> = HashMap::new();
        for s in &graph.symbols {
            number(&mut id, s.id.as_str());
        }
        for edges in [&graph.edges, &graph.strong_edges] {
            for (from, to) in edges {
                number(&mut id, from.as_str());
                for t in to {
                    number(&mut id, t.as_str());
                }
            }
        }
        for refs in graph.module_refs.values() {
            for r in refs {
                number(&mut id, r.as_str());
            }
        }
        for r in &graph.roots {
            number(&mut id, r.as_str());
        }

        // Symbols by id: the same map the string version built (a repeated
        // id keeps the last one). Files are numbered in name order, so the
        // final set is already sorted.
        let by_id: BTreeMap<&str, &crate::graph::Symbol> =
            graph.symbols.iter().map(|s| (s.id.as_str(), s)).collect();
        let files: Vec<&str> = by_id
            .values()
            .map(|s| s.file.as_str())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let file_id: HashMap<&str, u32> = files
            .iter()
            .enumerate()
            .map(|(i, f)| (*f, i as u32))
            .collect();
        let mut file_of = vec![NO_FILE; id.len()];
        let mut symbols_by_file: BTreeMap<&str, Vec<u32>> = BTreeMap::new();
        for (&sid, s) in &by_id {
            file_of[id[sid] as usize] = file_id[s.file.as_str()];
            symbols_by_file
                .entry(s.file.as_str())
                .or_default()
                .push(id[sid]);
        }
        // Roots indexed by file ONCE, outside the per-service fixed point: a
        // framework-invoked root joins only when its file is already reached.
        let mut roots_by_file = vec![Vec::new(); files.len()];
        for r in &graph.roots {
            if let Some(s) = by_id.get(r.as_str()) {
                roots_by_file[file_id[s.file.as_str()] as usize].push(id[r.as_str()]);
            }
        }
        let refs_by_file: BTreeMap<&str, Vec<u32>> = graph
            .module_refs
            .iter()
            .map(|(f, rs)| (f.as_str(), rs.iter().map(|r| id[r.as_str()]).collect()))
            .collect();
        Self {
            id,
            file_of,
            files,
            symbols_by_file,
            refs_by_file,
            roots_by_file,
        }
    }
}

/// Reusable marks for the closures: a generation stamp means neither the
/// per-id marks nor the per-file marks are cleared between services (or
/// between the two closures).
struct Walk {
    seen: Vec<u32>,
    files_seen: Vec<u32>,
    generation: u32,
    stack: Vec<u32>,
    pending: Vec<u32>,
}

impl Walk {
    fn new(ids: usize, files: usize) -> Self {
        Self {
            seen: vec![0; ids],
            files_seen: vec![0; files],
            generation: 0,
            stack: Vec::new(),
            pending: Vec::new(),
        }
    }

    /// The files one service executes: the forward closure of its entry
    /// file, plus the roots whose files it already reaches, to a fixed
    /// point.
    fn run(
        &mut self,
        index: &ReachIndex<'_>,
        adjacency: &Adjacency,
        entry: &str,
    ) -> BTreeSet<String> {
        self.generation += 1;
        let generation = self.generation;
        self.stack.clear();
        self.pending.clear();
        if let Some(seeds) = index.symbols_by_file.get(entry) {
            for &s in seeds {
                self.visit(index, s, generation);
            }
        }
        if let Some(seeds) = index.refs_by_file.get(entry) {
            for &s in seeds {
                self.visit(index, s, generation);
            }
        }
        let mut next = 0;
        loop {
            while let Some(cur) = self.stack.pop() {
                for &to in adjacency.neighbors(cur) {
                    self.visit(index, to, generation);
                }
            }
            if next == self.pending.len() {
                break;
            }
            let file = self.pending[next];
            next += 1;
            for &root in &index.roots_by_file[file as usize] {
                self.visit(index, root, generation);
            }
        }
        self.pending.sort_unstable();
        self.pending
            .iter()
            .map(|&f| index.files[f as usize].to_owned())
            .collect()
    }

    fn visit(&mut self, index: &ReachIndex<'_>, id: u32, generation: u32) {
        if self.seen[id as usize] == generation {
            return;
        }
        self.seen[id as usize] = generation;
        let file = index.file_of[id as usize];
        if file != NO_FILE && self.files_seen[file as usize] != generation {
            self.files_seen[file as usize] = generation;
            self.pending.push(file);
        }
        self.stack.push(id);
    }
}

/// `reach` with the graph choice explicit (T-RUST-07C): `--services`
/// prints the strong-graph reach plus the conservative bound over the
/// complete graph, exactly as Python's `reach(project, strong=False)`.
pub fn reach(graph: &Graph, services: &[(String, String)]) -> Reach {
    reach_with(graph, services, true)
}

/// `reach` with the graph choice explicit (T-RUST-07C).
pub fn reach_with(graph: &Graph, services: &[(String, String)], strong: bool) -> Reach {
    if services.is_empty() {
        return Vec::new();
    }
    let index = ReachIndex::new(graph);
    let edges = if strong {
        &graph.strong_edges
    } else {
        &graph.edges
    };
    let adjacency = Adjacency::build(edges, &index.id, index.file_of.len());
    let mut walk = Walk::new(index.file_of.len(), index.files.len());
    services
        .iter()
        .map(|(service, entry)| (service.clone(), walk.run(&index, &adjacency, entry)))
        .collect()
}

/// Both closures `--services` prints (strong reach and the conservative
/// bound over the complete graph) over ONE index (T-OPT-05): everything
/// that does not depend on `strong` is built once.
pub fn reach_pair(graph: &Graph, services: &[(String, String)]) -> (Reach, Reach) {
    if services.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let index = ReachIndex::new(graph);
    let strong = Adjacency::build(&graph.strong_edges, &index.id, index.file_of.len());
    let complete = Adjacency::build(&graph.edges, &index.id, index.file_of.len());
    let mut walk = Walk::new(index.file_of.len(), index.files.len());
    let one = |walk: &mut Walk, adjacency: &Adjacency| -> Reach {
        services
            .iter()
            .map(|(service, entry)| (service.clone(), walk.run(&index, adjacency, entry)))
            .collect()
    };
    (one(&mut walk, &strong), one(&mut walk, &complete))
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

    fn symbol(id: &str, file: &str) -> Symbol {
        Symbol {
            id: id.to_owned(),
            name: id.rsplit(':').next().unwrap_or(id).to_owned(),
            kind: "function".to_owned(),
            file: file.to_owned(),
            line: 1,
            end: 2,
        }
    }

    fn graph() -> Graph {
        let mut g = Graph::default();
        g.symbols = vec![
            symbol("main.py:1:main", "main.py"),
            symbol("lib.py:1:work", "lib.py"),
            symbol("lib.py:5:helper", "lib.py"),
            symbol("tool.py:1:tool", "tool.py"),
            symbol("other.py:1:other", "other.py"),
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
        g.symbols.push(symbol("lib.py:9:route", "lib.py"));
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
    fn non_symbol_destination_is_followed_without_adding_a_file() {
        let mut g = Graph::default();
        g.symbols = vec![symbol("a.py:1:a", "a.py"), symbol("b.py:1:b", "b.py")];
        // `ghost` is not a symbol: it has no file, but its edges are walked.
        g.strong_edges
            .insert("a.py:1:a".to_owned(), vec!["ghost.py:1:ghost".to_owned()]);
        g.strong_edges
            .insert("ghost.py:1:ghost".to_owned(), vec!["b.py:1:b".to_owned()]);
        let m = reach(&g, &[("api".to_owned(), "a.py".to_owned())]);
        let expect: BTreeSet<String> = ["a.py", "b.py"].iter().map(|s| s.to_string()).collect();
        assert_eq!(m[0].1, expect, "ghost is walked, only symbols give files");
    }

    #[test]
    fn root_joins_only_through_a_file_the_closure_already_reaches() {
        let mut g = Graph::default();
        g.symbols = vec![
            symbol("a.py:1:a", "a.py"),
            symbol("r.py:1:lib", "r.py"),
            symbol("r.py:9:route", "r.py"),
            symbol("z.py:1:z", "z.py"),
            symbol("q.py:1:q", "q.py"),
        ];
        g.strong_edges
            .insert("a.py:1:a".to_owned(), vec!["r.py:1:lib".to_owned()]);
        g.strong_edges
            .insert("r.py:9:route".to_owned(), vec!["z.py:1:z".to_owned()]);
        // `route` joins because r.py is reached, and pulls z.py with it;
        // `q` lives in a file the closure never touches.
        g.roots = vec!["r.py:9:route".to_owned(), "q.py:1:q".to_owned()];
        let m = reach(&g, &[("api".to_owned(), "a.py".to_owned())]);
        let expect: BTreeSet<String> = ["a.py", "r.py", "z.py"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(m[0].1, expect);
    }

    #[test]
    fn pair_shares_one_index_and_matches_the_two_single_closures() {
        let g = graph();
        let services = vec![
            ("api".to_owned(), "main.py".to_owned()),
            ("empty".to_owned(), "missing.py".to_owned()),
        ];
        let (strong, complete) = reach_pair(&g, &services);
        assert_eq!(strong, reach(&g, &services));
        assert_eq!(complete, reach_with(&g, &services, false));
        // The fixture declares no complete edges, so the two closures
        // differ: this notices if reach_pair reused one result for both.
        assert_ne!(strong, complete);
        assert_eq!(reach_pair(&g, &[]), (Vec::new(), Vec::new()));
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
