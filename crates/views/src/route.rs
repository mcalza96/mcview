//! A route — everything traversable between two points of the weave.
//!
//! Rust mirror of `views/route.py` (T-RUST-07C): the DAG of every path
//! (`reachable(src) ∩ reaches(dst)` over the strong graph), exact
//! chokepoints by removal (the same primitive the locks use), the seams
//! crossed and one concrete path. `resolve` is the weave's own
//! (`project▸target` dispatch), never reimplemented here.

use mcview_graph::contracts;
use mcview_graph::weave::{AppliedSeam, Weave, SEP};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// `route.trace` success.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RouteResult {
    pub src: String,
    pub dst: String,
    pub inside: BTreeSet<String>,
    pub origin: BTreeSet<String>,
    pub sink: BTreeSet<String>,
    pub symbols: usize,
    pub projects: Vec<String>,
    pub chokepoints: Vec<String>,
    pub seams: Vec<AppliedSeam>,
    pub shortest_path: Option<Vec<String>>,
}

/// `route.trace` outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum RouteOutcome {
    Error(String),
    Traced(Box<RouteResult>),
}

fn reachable(
    edges: &BTreeMap<String, BTreeSet<String>>,
    src: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut seen: BTreeSet<String> = src.clone();
    let mut stack: Vec<String> = src.iter().cloned().collect();
    while let Some(n) = stack.pop() {
        if let Some(ds) = edges.get(&n) {
            for d in ds {
                if seen.insert(d.clone()) {
                    stack.push(d.clone());
                }
            }
        }
    }
    seen
}

fn invert(edges: &BTreeMap<String, BTreeSet<String>>) -> BTreeMap<String, BTreeSet<String>> {
    let mut inv: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (o, ds) in edges {
        for d in ds {
            inv.entry(d.clone()).or_default().insert(o.clone());
        }
    }
    inv
}

/// `views/route.py:trace` over the weave.
pub fn trace(weave: &Weave, src: &str, dst: &str) -> RouteOutcome {
    let (origin, e1) = weave.resolve(src);
    if let Some(e) = e1 {
        return RouteOutcome::Error(e);
    }
    let (sink, e2) = weave.resolve(dst);
    if let Some(e) = e2 {
        return RouteOutcome::Error(e);
    }
    let edges = &weave.graph.strong_edges;
    let empty: BTreeSet<String> = BTreeSet::new();
    if contracts::reaches(edges, &origin, &sink, &empty).is_none() {
        return RouteOutcome::Error(format!(
            "there is no unambiguous path from «{src}» to «{dst}». \
             If there has to be one, the junction is probably a seam that is \
             not declared in the `.toml` of the project that uses it."
        ));
    }
    let forward = reachable(edges, &origin);
    let backward = reachable(&invert(edges), &sink);
    let inside: BTreeSet<String> = forward.intersection(&backward).cloned().collect();

    let mut chokes: Vec<String> = inside
        .iter()
        .filter(|s| !origin.contains(*s) && !sink.contains(*s))
        .filter(|s| {
            let without: BTreeSet<String> = BTreeSet::from([(*s).clone()]);
            contracts::reaches(edges, &origin, &sink, &without).is_none()
        })
        .cloned()
        .collect();
    let loc_of = |sid: &str| {
        weave
            .graph
            .symbols
            .get(sid)
            .map(|s| s.loc())
            .unwrap_or_else(|| sid.to_owned())
    };
    chokes.sort_by(|a, b| loc_of(a).cmp(&loc_of(b)));

    let seams: Vec<AppliedSeam> = weave
        .applied_seams
        .iter()
        .filter(|c| inside.contains(&c.from) && inside.contains(&c.to))
        .cloned()
        .collect();
    let mut projects: Vec<String> = inside
        .iter()
        .map(|s| s.split(SEP).next().unwrap_or(s.as_str()).to_owned())
        .collect();
    projects.sort();
    projects.dedup();
    RouteOutcome::Traced(Box::new(RouteResult {
        src: src.to_owned(),
        dst: dst.to_owned(),
        symbols: inside.len(),
        shortest_path: contracts::reaches(edges, &origin, &sink, &empty),
        inside,
        origin,
        sink,
        projects,
        chokepoints: chokes,
        seams,
    }))
}

/// `views/route.py:report`.
pub fn report(weave: &Weave, outcome: &RouteOutcome) -> String {
    let r = match outcome {
        RouteOutcome::Error(e) => return format!("\n  {e}\n"),
        RouteOutcome::Traced(r) => r,
    };
    let name_of = |sid: &str| {
        weave
            .graph
            .symbols
            .get(sid)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| sid.to_owned())
    };
    let loc_of = |sid: &str| {
        weave
            .graph
            .symbols
            .get(sid)
            .map(|s| s.loc())
            .unwrap_or_else(|| sid.to_owned())
    };
    let mut f: Vec<String> = vec![
        format!("\n  ROUTE — {}  →  {}\n", r.src, r.dst),
        format!(
            "  {} symbols on some path · {} projects ({}) · {} seams crossed\n",
            r.symbols,
            r.projects.len(),
            r.projects.join(", "),
            r.seams.len()
        ),
    ];
    if !r.chokepoints.is_empty() {
        f.push(format!(
            "  ── EVERYTHING GOES THROUGH HERE ── {} nodes: without them you do not get there ──",
            r.chokepoints.len()
        ));
        for s in r.chokepoints.iter().take(12) {
            f.push(format!("     {:34} {}", name_of(s), loc_of(s)));
        }
    } else {
        f.push(
            "  ── no chokepoints: there is no single mandatory step, so today there is \
             nowhere to put an interposition lock ──"
                .to_owned(),
        );
    }
    if !r.seams.is_empty() {
        f.push("\n  ── CROSSES REPOSITORY ── through a string, not through a call ──".to_owned());
        for c in r.seams.iter().take(8) {
            f.push(format!(
                "     {:5} {:40} {} → {}",
                c.kind,
                truncate_chars(&c.literal, 40),
                loc_of(&c.from),
                loc_of(&c.to)
            ));
        }
    }
    f.push("\n  ── ONE CONCRETE PATH ── to verify by reading ──".to_owned());
    if let Some(path) = &r.shortest_path {
        for s in path.iter().take(14) {
            f.push(format!("     {}", loc_of(s)));
        }
    }
    f.join("\n") + "\n"
}

fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}
