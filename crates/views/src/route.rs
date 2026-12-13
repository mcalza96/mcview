//! A route: everything a message can traverse between two points.
//!
//! Mirror of `views/route.py`. It does not enumerate paths; it returns the
//! DAG that contains them (`reachable_from(origin) ∩ reaches_(sink)` over
//! the strong graph), with its exact chokepoints (tested by removal, the
//! same primitive the contracts use) and one concrete shortest path.
//!
//! Scope notes vs the Python module, forced by the export shape:
//! - The Python input is a workspace weave (`weave.resolve` requires
//!   `project▸target` and delegates to `locks._resolve` per project). The
//!   exported graph is a single project, so resolution is the single-
//!   project locks resolver (`crate::locks::resolve_target`) — the same
//!   scope note `sequence` declares for its `--to` branch. A weave export
//!   (ids prefixed `label▸…`) still reads its projects off the prefix.
//! - `applied_seams` is not in the export; the caller passes the seams it
//!   applied (empty for a single project, exactly as a stub weave holds).
//! - The separator is the weave's `▸` (`weave.SEP`). `mcview-graph` does
//!   not expose it yet, so — as `atlas` and `journey` already do in this
//!   crate — the literal is used here, in this one place.

use crate::config::ProjectConfig;
use crate::graph::Graph;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// `weave.SEP`: the project/target separator in weave symbol ids.
pub const SEP: char = '▸';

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

pub(crate) fn reachable(
    edges: &BTreeMap<String, BTreeSet<String>>,
    src: &BTreeSet<String>,
) -> BTreeSet<String> {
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

pub(crate) fn invert(
    edges: &BTreeMap<String, BTreeSet<String>>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut inv: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (o, ds) in edges {
        for d in ds {
            inv.entry(d.clone()).or_default().insert(o.clone());
        }
    }
    inv
}

/// `route.trace`: unresolved targets and a missing unambiguous path are
/// errors in the result, not failures of the call.
pub fn trace(
    graph: &Graph,
    cfg: &ProjectConfig,
    src: &str,
    dst: &str,
    applied_seams: &[RouteSeam],
) -> RouteOutcome {
    let origin = match crate::locks::resolve_target(graph, cfg, src) {
        Ok(ids) => ids,
        Err(e) => return RouteOutcome::Error(e),
    };
    let sink = match crate::locks::resolve_target(graph, cfg, dst) {
        Ok(ids) => ids,
        Err(e) => return RouteOutcome::Error(e),
    };

    let edges = edge_sets(&graph.strong_edges);
    let empty = BTreeSet::new();
    if mcview_graph::contracts::reaches(&edges, &origin, &sink, &empty).is_none() {
        return RouteOutcome::Error(format!(
            "there is no unambiguous path from «{src}» to «{dst}». \
             If there has to be one, the junction is probably a seam that is \
             not declared in the `.toml` of the project that uses it."
        ));
    }

    let forward = reachable(&edges, &origin);
    let backward = reachable(&invert(&edges), &sink);
    let inside: BTreeSet<String> = forward.intersection(&backward).cloned().collect();

    // Exact chokepoints: tested by removal. Without this node there is
    // no path at all.
    let mut chokes: Vec<String> = inside
        .iter()
        .filter(|s| !origin.contains(*s) && !sink.contains(*s))
        .filter(|s| {
            let without: BTreeSet<String> = std::iter::once((*s).clone()).collect();
            mcview_graph::contracts::reaches(&edges, &origin, &sink, &without).is_none()
        })
        .cloned()
        .collect();
    // Python sorts by `loc`; ids break a loc tie so the order cannot
    // depend on a set's iteration order.
    chokes.sort_by(|a, b| {
        let la = graph.symbol(a).map(|s| s.loc()).unwrap_or_default();
        let lb = graph.symbol(b).map(|s| s.loc()).unwrap_or_default();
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
        shortest_path: mcview_graph::contracts::reaches(&edges, &origin, &sink, &empty),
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

fn loc_of(graph: &Graph, sid: &str) -> String {
    graph
        .symbol(sid)
        .unwrap_or_else(|| panic!("route: unknown symbol id {sid:?} (Python raises KeyError)"))
        .loc()
}

/// `route.report`: the trace as text, byte for byte.
pub fn report(graph: &Graph, outcome: &RouteOutcome) -> String {
    let r = match outcome {
        RouteOutcome::Error(e) => return format!("\n  {e}\n"),
        RouteOutcome::Trace(r) => r,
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
            let sym = graph.symbol(s).unwrap_or_else(|| {
                panic!("route: unknown symbol id {s:?} (Python raises KeyError)")
            });
            f.push(format!("     {} {}", pad_right(&sym.name, 34), sym.loc()));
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
                pad_right(&c.kind, 5),
                pad_right(&c.literal, 40),
                loc_of(graph, &c.from),
                loc_of(graph, &c.to)
            ));
        }
    }
    f.push("\n  ── ONE CONCRETE PATH ── to verify by reading ──".to_owned());
    if let Some(path) = &r.shortest_path {
        for s in path.iter().take(14) {
            f.push(format!("     {}", loc_of(graph, s)));
        }
    }
    f.join("\n") + "\n"
}

/// `route.trace` over a workspace weave (T-RUST-03E port carried by
/// T-RUST-07C): the same DAG as [`trace`], but resolution is the
/// weave's own (`project▸target` dispatch) and the seams crossed are
/// the weave's applied seams. The result is the same [`RouteOutcome`]
/// `trace` returns — one route type, two ways of naming its ends.
pub fn trace_weave(
    weave: &mcview_graph::weave::Weave,
    src: &str,
    dst: &str,
) -> RouteOutcome {
    let (origin, e1) = weave.resolve(src);
    if let Some(e) = e1 {
        return RouteOutcome::Error(e);
    }
    let (sink, e2) = weave.resolve(dst);
    if let Some(e) = e2 {
        return RouteOutcome::Error(e);
    }
    let edges = &weave.graph.strong_edges;
    let empty = BTreeSet::new();
    if mcview_graph::contracts::reaches(&edges, &origin, &sink, &empty).is_none() {
        return RouteOutcome::Error(format!(
            "there is no unambiguous path from «{src}» to «{dst}». \
             If there has to be one, the junction is probably a seam that is \
             not declared in the `.toml` of the project that uses it."
        ));
    }

    let forward = reachable(&edges, &origin);
    let backward = reachable(&invert(&edges), &sink);
    let inside: BTreeSet<String> = forward.intersection(&backward).cloned().collect();

    let mut chokes: Vec<String> = inside
        .iter()
        .filter(|s| !origin.contains(*s) && !sink.contains(*s))
        .filter(|s| {
            let without: BTreeSet<String> = std::iter::once((*s).clone()).collect();
            mcview_graph::contracts::reaches(&edges, &origin, &sink, &without).is_none()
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
    chokes.sort_by(|a, b| loc_of(a).cmp(&loc_of(b)).then_with(|| a.cmp(b)));

    let seams: Vec<RouteSeam> = weave
        .applied_seams
        .iter()
        .filter(|c| inside.contains(&c.from) && inside.contains(&c.to))
        .map(|c| RouteSeam {
            kind: c.kind.clone(),
            literal: c.literal.clone(),
            from: c.from.clone(),
            to: c.to.clone(),
        })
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
        shortest_path: mcview_graph::contracts::reaches(&edges, &origin, &sink, &empty),
    })
}

/// `route.report` for a [`trace_weave`] outcome: names and locs come
/// from the weave's graph.
pub fn report_weave(weave: &mcview_graph::weave::Weave, outcome: &RouteOutcome) -> String {
    let r = match outcome {
        RouteOutcome::Error(e) => return format!("\n  {e}\n"),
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
            f.push(format!("     {} {}", pad_right(&name_of(s), 34), loc_of(s)));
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
                pad_right(&c.kind, 5),
                pad_right(&c.literal, 40),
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
