//! A route: everything a message can traverse between two points.
//!
//! Mirror of `views/route.py`. It does not enumerate paths; it returns the
//! DAG that contains them (`reachable_from(origin) ∩ reaches_(sink)` over
//! the strong graph), with its exact chokepoints (tested by removal, the
//! same primitive the contracts use) and one concrete shortest path.
//!
//! The ends arrive resolved: what a name means is the resolver's business
//! (`crate::locks::resolve_target` for one project,
//! `WeaveInput::resolve` for a weave), and there is one body for both.

use crate::display::display;
use crate::graph::Graph;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The project/target separator in weave symbol ids.
pub use mcview_graph::weave::SEP;

/// One applied seam (`weave.applied_seams` entry): a string that matched
/// across two projects, in place of a call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteSeam {
    pub kind: String,
    pub literal: String,
    pub from: String,
    pub to: String,
}

/// The DAG between two points, as `route.trace` returns it. Sets travel as
/// sorted vectors, so two runs over the same export are bit-identical.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RouteTrace {
    pub src: String,
    pub dst: String,
    pub inside: Vec<String>,
    pub origin: Vec<String>,
    pub sink: Vec<String>,
    pub symbols: usize,
    pub projects: Vec<String>,
    pub chokepoints: Vec<String>,
    pub seams: Vec<RouteSeam>,
    pub shortest_path: Option<Vec<String>>,
}

/// `trace`'s result: what Python returns as one dict, split by outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum RouteOutcome {
    Error(String),
    Trace(RouteTrace),
}

fn edge_sets(edges: &BTreeMap<String, Vec<String>>) -> BTreeMap<String, BTreeSet<String>> {
    edges
        .iter()
        .map(|(o, ds)| (o.clone(), ds.iter().cloned().collect()))
        .collect()
}

pub(crate) fn reachable<'a, C>(
    edges: &'a BTreeMap<String, C>,
    src: &BTreeSet<String>,
) -> BTreeSet<String>
where
    &'a C: IntoIterator<Item = &'a String>,
{
    let mut seen: BTreeSet<String> = src.clone();
    let mut stack: VecDeque<String> = src.iter().cloned().collect();
    while let Some(cur) = stack.pop_front() {
        if let Some(nexts) = edges.get(&cur) {
            for nxt in nexts {
                if seen.insert(nxt.clone()) {
                    stack.push_back(nxt.clone());
                }
            }
        }
    }
    seen
}

pub(crate) fn invert<'a, C>(
    edges: &'a BTreeMap<String, C>,
) -> BTreeMap<String, BTreeSet<String>>
where
    &'a C: IntoIterator<Item = &'a String>,
{
    let mut inv: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (o, ds) in edges {
        for d in ds {
            inv.entry(d.clone()).or_default().insert(o.clone());
        }
    }
    inv
}

/// `route.trace`: a missing unambiguous path is an error in the result, not
/// a failure of the call. `src` and `dst` are the ends as the user wrote
/// them; `origin` and `sink`, the symbols they resolved to.
pub fn trace(
    graph: &Graph,
    (src, origin): (&str, &BTreeSet<String>),
    (dst, sink): (&str, &BTreeSet<String>),
    applied_seams: &[RouteSeam],
) -> RouteOutcome {
    let edges = edge_sets(&graph.strong_edges);
    let empty = BTreeSet::new();
    if mcview_graph::contracts::reaches(&edges, origin, sink, &empty).is_none() {
        return RouteOutcome::Error(format!(
            "there is no unambiguous path from «{src}» to «{dst}». \
             If there has to be one, the junction is probably a seam that is \
             not declared in the `.toml` of the project that uses it."
        ));
    }

    let forward = reachable(&edges, origin);
    let backward = reachable(&invert(&edges), sink);
    let inside: BTreeSet<String> = forward.intersection(&backward).cloned().collect();

    // Exact chokepoints: tested by removal. Without this node there is
    // no path at all.
    let mut chokes: Vec<String> = inside
        .iter()
        .filter(|s| !origin.contains(*s) && !sink.contains(*s))
        .filter(|s| {
            let without: BTreeSet<String> = std::iter::once((*s).clone()).collect();
            mcview_graph::contracts::reaches(&edges, origin, sink, &without).is_none()
        })
        .cloned()
        .collect();
    // Python sorts by `loc`; ids break a loc tie so the order cannot
    // depend on a set's iteration order.
    let sym_idx = graph.index();
    chokes.sort_by(|a, b| {
        let la = sym_idx.get(a).map(|s| s.loc()).unwrap_or_default();
        let lb = sym_idx.get(b).map(|s| s.loc()).unwrap_or_default();
        la.cmp(&lb).then_with(|| a.cmp(b))
    });

    let seams: Vec<RouteSeam> = applied_seams
        .iter()
        .filter(|c| inside.contains(&c.from) && inside.contains(&c.to))
        .cloned()
        .collect();
    let projects: Vec<String> = inside
        .iter()
        .map(|s| s.split(SEP).next().unwrap_or(s.as_str()).to_owned())
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect();

    RouteOutcome::Trace(RouteTrace {
        src: src.to_owned(),
        dst: dst.to_owned(),
        symbols: inside.len(),
        inside: inside.iter().cloned().collect(),
        origin: origin.iter().cloned().collect(),
        sink: sink.iter().cloned().collect(),
        projects,
        chokepoints: chokes,
        seams,
        shortest_path: mcview_graph::contracts::reaches(&edges, origin, sink, &empty),
    })
}

/// Python `f"{s:<width}"` (pads by code points).
fn pad_right(s: &str, width: usize) -> String {
    let n = s.chars().count();
    if n < width {
        format!("{s}{}", " ".repeat(width - n))
    } else {
        s.to_owned()
    }
}

/// `route.report` for a route over a weave: names and locs come
/// from the weave's graph.
pub fn report_weave(weave: &mcview_graph::weave::Weave, outcome: &RouteOutcome) -> String {
    let r = match outcome {
        RouteOutcome::Error(e) => return format!("\n  {}\n", crate::display_message(e)),
        RouteOutcome::Trace(r) => r,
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
        format!(
            "\n  ROUTE — {}  →  {}\n",
            display(&r.src),
            display(&r.dst)
        ),
        format!(
            "  {} symbols on some path · {} projects ({}) · {} seams crossed\n",
            r.symbols,
            r.projects.len(),
            r.projects.iter().map(|p| display(p)).collect::<Vec<_>>().join(", "),
            r.seams.len()
        ),
    ];
    if !r.chokepoints.is_empty() {
        f.push(format!(
            "  ── EVERYTHING GOES THROUGH HERE ── {} nodes: without them you do not get there ──",
            r.chokepoints.len()
        ));
        for s in r.chokepoints.iter().take(12) {
            f.push(format!(
                "     {} {}",
                pad_right(&display(&name_of(s)), 34),
                display(&loc_of(s))
            ));
        }
        // T-RUST-19GN: name the cut (the `… and N more (full list in
        // --json)` pattern `--orient` already uses) only when the
        // terminal list was actually shortened; `--json`/MCP carry
        // every chokepoint.
        if r.chokepoints.len() > 12 {
            f.push(format!(
                "     … and {} more chokepoints (full list in --json)",
                r.chokepoints.len() - 12
            ));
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
                "     {} {} {} → {}",
                pad_right(&display(&c.kind), 5),
                pad_right(&display(&c.literal), 40),
                display(&loc_of(&c.from)),
                display(&loc_of(&c.to))
            ));
        }
        if r.seams.len() > 8 {
            f.push(format!(
                "     … and {} more seams (full list in --json)",
                r.seams.len() - 8
            ));
        }
    }
    f.push("\n  ── ONE CONCRETE PATH ── to verify by reading ──".to_owned());
    if let Some(path) = &r.shortest_path {
        for s in path.iter().take(14) {
            f.push(format!("     {}", display(&loc_of(s))));
        }
        if path.len() > 14 {
            f.push(format!(
                "     … and {} more on the path (full list in --json)",
                path.len() - 14
            ));
        }
    }
    f.join("\n") + "\n"
}
