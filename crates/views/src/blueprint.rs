//! Blueprint — the SKELETON of a conceptual diagram: nodes, edges, doors
//! and cuts, with `responsibility` deliberately empty.
//!
//! Rust mirror of `views/blueprint.py`. The split is a safety property:
//! everything computed here is checkable against the graph, and the one
//! field a human must supply (`responsibility`) is emitted named and
//! blank so the hole is visible instead of absent.
//!
//! Parity notes:
//!
//! * the census level of a symbol follows `Project.levels()` return
//!   order (later levels overwrite earlier ones in `level_of`), not the
//!   alphabetical order the exported `levels` map carries;
//! * edge evidence is collected over sorted targets, so which three
//!   calls land in `evidence` does not depend on hash order;
//! * `report` formatting follows Python's f-string widths counted in
//!   codepoints ([`char_len`]/[`trunc_pad`]).

use crate::atlas::{py_round, py_sum, resolve_declared};
use crate::config::ProjectConfig;
use crate::graph::Graph;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The caveats block, verbatim from `views/blueprint.py`.
pub const CAVEATS: [(&str, &str); 5] = [
    (
        "mass",
        "structural centrality, MEASURED not to predict execution (AUC 0.506). It says \
         where the system passes through, never what is most important.",
    ),
    (
        "edges",
        "the WRITTEN call graph. A call inside an `if` is here; one made by dynamic \
         dispatch is not.",
    ),
    (
        "unambiguous",
        "an edge is `unambiguous` when the name it resolves through belongs to a \
         single symbol. The rest may be homonyms — reach you cannot stand on.",
    ),
    (
        "cuts",
        "where the graph provably stops. A diagram must show the cut, not bridge it: on \
         the other side something chooses by name, and no static edge crosses that.",
    ),
    (
        "dead",
        "DEAD_CANDIDATE is a hypothesis with no static evidence of use, never a deletion \
         order.",
    ),
];

const DISPATCH_NOTE: &str = "beyond this point the target is chosen BY NAME. No edge in this \
graph crosses it — draw it as a cut, never as an arrow.";
const SEAM_NOTE: &str = "the join to another repository travels as a literal, not as a call.";

/// One node of the skeleton. `responsibility` is always `None` here:
/// filling it is the drawer's job, and the empty field is the point.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlueprintNode {
    pub id: String,
    pub responsibility: Option<String>,
    pub symbols: usize,
    pub files: usize,
    pub mass_pct: f64,
    pub cold: usize,
    pub declared: bool,
    pub levels: BTreeMap<String, usize>,
    pub area: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_running: Option<usize>,
}

/// One inter-node edge, with two counts: every written reference, and
/// those that resolve unambiguously; plus up to three evidence lines.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlueprintEdge {
    #[serde(rename = "from")]
    pub origin: String,
    #[serde(rename = "to")]
    pub target: String,
    pub refs: usize,
    pub unambiguous: usize,
    pub evidence: Vec<String>,
}

/// A declared door: where a user enters, and the modules it lands in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Door {
    pub id: String,
    pub declared: Vec<String>,
    pub enters: Vec<String>,
}

/// A cut: where the graph provably stops. Dispatch cuts carry
/// `at`/`opens` (possibly `null`, as Python emits them); seam cuts
/// carry `id`/`literals`. The double `Option` keeps "key present with
/// null" apart from "key absent" across the serde boundary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlueprintCut {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opens: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub literals: Option<Vec<String>>,
    pub note: String,
}

impl BlueprintCut {
    fn dispatch(at: Option<String>, opens: Option<String>) -> Self {
        BlueprintCut {
            kind: "dispatch".to_owned(),
            at: Some(at),
            opens: Some(opens),
            id: None,
            literals: None,
            note: DISPATCH_NOTE.to_owned(),
        }
    }

    fn seam(id: String, literals: Vec<String>) -> Self {
        BlueprintCut {
            kind: "seam".to_owned(),
            at: None,
            opens: None,
            id: Some(id),
            literals: Some(literals),
            note: SEAM_NOTE.to_owned(),
        }
    }
}

/// The skeleton: everything a drawing needs except the meaning.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    pub project: String,
    pub grouping: String,
    pub warnings: Vec<String>,
    pub grouping_note: Option<String>,
    pub nodes: Vec<BlueprintNode>,
    pub edges: Vec<BlueprintEdge>,
    pub doors: Vec<Door>,
    pub cuts: Vec<BlueprintCut>,
    pub caveats: BTreeMap<String, String>,
    pub for_whoever_draws_it: Vec<String>,
}

/// `Project.levels()` return order (extraction/core.py): later wins.
const LEVEL_ORDER: [&str; 5] = [
    "ALIVE_PRODUCT",
    "ALIVE_PRODUCT_WEAK",
    "ALIVE_NOT_PRODUCT",
    "ALIVE_BY_NESTING",
    "DEAD_CANDIDATE",
];

#[derive(Default)]
struct Acc {
    mass: f64,
    symbols: usize,
    files: BTreeSet<String>,
    cold: usize,
    by_level: BTreeMap<String, usize>,
    ran: usize,
}

/// The conceptual graph of the whole system, at the level of lines of
/// work. `obs`, when given, is the runtime observation per symbol; only
/// membership in it is read (`seen_running` counts per node).
pub fn build(
    graph: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    obs: Option<&BTreeMap<String, i64>>,
) -> Blueprint {
    let mut level_of: BTreeMap<String, String> = BTreeMap::new();
    for lv in LEVEL_ORDER {
        if let Some(ids) = graph.levels.get(lv) {
            for sid in ids {
                level_of.insert(sid.clone(), lv.to_owned());
            }
        }
    }
    for (lv, ids) in &graph.levels {
        if LEVEL_ORDER.contains(&lv.as_str()) {
            continue;
        }
        for sid in ids {
            level_of.insert(sid.clone(), lv.clone());
        }
    }

    // -- nodes ------------------------------------------------------------
    let mut seen: Vec<String> = Vec::new();
    let mut accs: BTreeMap<String, Acc> = BTreeMap::new();
    for (sid, r) in rank {
        let Some(s) = graph.symbol(sid) else { continue };
        let m = cfg.module_of(&s.file);
        let acc = accs.entry(m.clone()).or_insert_with(|| {
            seen.push(m);
            Acc::default()
        });
        acc.mass += *r;
        acc.symbols += 1;
        acc.files.insert(s.file.clone());
        if *r <= 1e-12 {
            acc.cold += 1;
        }
        let lv = level_of.get(sid).cloned().unwrap_or_default();
        *acc.by_level.entry(lv).or_default() += 1;
        if obs.is_some_and(|o| o.contains_key(sid)) {
            acc.ran += 1;
        }
    }
    let total = {
        let t = py_sum(seen.iter().map(|m| accs[m.as_str()].mass));
        if t == 0.0 {
            1.0
        } else {
            t
        }
    };

    let mut node_rows: Vec<(String, Acc)> = seen
        .into_iter()
        .map(|m| {
            let acc = accs.remove(&m).unwrap_or_default();
            (m, acc)
        })
        .collect();
    node_rows.sort_by(|a, b| {
        b.1.mass
            .partial_cmp(&a.1.mass)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });
    let nodes: Vec<BlueprintNode> = node_rows
        .into_iter()
        .map(|(m, acc)| BlueprintNode {
            id: m.clone(),
            responsibility: None,
            symbols: acc.symbols,
            files: acc.files.len(),
            mass_pct: py_round(100.0 * acc.mass / total, 2),
            cold: acc.cold,
            declared: cfg.modules.contains_key(&m),
            levels: acc
                .by_level
                .into_iter()
                .filter(|(k, _)| !k.is_empty())
                .collect(),
            area: acc
                .files
                .iter()
                .next()
                .map(|f| cfg.area_of(f).to_owned())
                .unwrap_or_else(|| "core".to_owned()),
            seen_running: obs.map(|_| acc.ran),
        })
        .collect();
    let known: BTreeSet<String> = nodes.iter().map(|n| n.id.clone()).collect();

    // -- edges --------------------------------------------------------------
    let mut refs: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut strong: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut sample: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for (o, ds) in &graph.edges {
        let Some(so) = graph.symbol(o) else { continue };
        let a = cfg.module_of(&so.file);
        let firmes: BTreeSet<&str> = graph
            .strong_edges
            .get(o)
            .map(|v| v.iter().map(String::as_str).collect())
            .unwrap_or_default();
        // Sorted targets, so the three evidence lines are stable.
        let mut targets: Vec<&String> = ds.iter().collect();
        targets.sort();
        for d in targets {
            let Some(sd) = graph.symbol(d) else { continue };
            let b = cfg.module_of(&sd.file);
            if a == b {
                continue;
            }
            let pair = (a.clone(), b.clone());
            *refs.entry(pair.clone()).or_default() += 1;
            if firmes.contains(d.as_str()) {
                *strong.entry(pair.clone()).or_default() += 1;
                let ev = sample.entry(pair).or_default();
                if ev.len() < 3 {
                    ev.push(format!(
                        "{}:{} {} → {}:{} {}",
                        so.file, so.line, so.name, sd.file, sd.line, sd.name
                    ));
                }
            }
        }
    }
    let mut edges: Vec<BlueprintEdge> = refs
        .into_iter()
        .filter(|((a, b), _)| known.contains(a) && known.contains(b))
        .map(|((a, b), n)| BlueprintEdge {
            unambiguous: strong.get(&(a.clone(), b.clone())).copied().unwrap_or(0),
            evidence: sample
                .get(&(a.clone(), b.clone()))
                .cloned()
                .unwrap_or_default(),
            origin: a,
            target: b,
            refs: n,
        })
        .collect();
    // refs came from a BTreeMap (pair order); a stable sort by -refs is
    // the Python `sorted(..., key=(-refs, pair))`.
    edges.sort_by(|x, y| y.refs.cmp(&x.refs));

    // -- doors ---------------------------------------------------------------
    let mut doors: Vec<Door> = Vec::new();
    for (name, objetivos) in &cfg.surfaces {
        let mut alcanza: BTreeSet<String> = BTreeSet::new();
        for o in objetivos {
            let (ids, err) = resolve_declared(graph, cfg, o);
            if err.is_none() {
                for i in &ids {
                    if let Some(s) = graph.symbol(i) {
                        alcanza.insert(cfg.module_of(&s.file));
                    }
                }
            }
        }
        doors.push(Door {
            id: name.clone(),
            declared: objetivos.clone(),
            enters: alcanza.into_iter().collect(),
        });
    }

    // -- cuts ------------------------------------------------------------------
    let mut cuts: Vec<BlueprintCut> = Vec::new();
    if !cfg.dispatch.is_empty() {
        cuts.push(BlueprintCut::dispatch(
            cfg.dispatch.get("at").cloned(),
            cfg.dispatch.get("opens").cloned(),
        ));
    }
    for (label, lits) in &cfg.seams {
        if label == "inert" || label == "selectors" || lits.is_empty() {
            continue;
        }
        cuts.push(BlueprintCut::seam(
            label.clone(),
            lits.iter().take(8).cloned().collect(),
        ));
    }

    let fallen: Vec<&String> = nodes
        .iter()
        .filter(|n| !n.declared)
        .map(|n| &n.id)
        .collect();
    let mut warnings: Vec<String> = Vec::new();
    if !fallen.is_empty() {
        let shown: Vec<&str> = fallen.iter().take(6).map(|s| s.as_str()).collect();
        warnings.push(format!(
            "{} of {} nodes are DIRECTORIES, not declared lines of work ({}{}). \
             They are folders that no `[modules]` entry covers. \
             Label them as folders or do not draw them.",
            fallen.len(),
            nodes.len(),
            shown.join(", "),
            if fallen.len() > 6 { "…" } else { "" }
        ));
    }
    if doors.is_empty() {
        warnings.push(
            "NO DOORS: this project declares no `[surfaces]`, so the diagram cannot show \
             where a user enters. That is a declaration, not a measurement — \
             `mcview --init` proposes the candidates commented out; naming and grouping \
             them is the part only a person can do."
                .to_owned(),
        );
    }

    let grouping = if cfg.modules.is_empty() {
        "directory"
    } else {
        "declared"
    };
    Blueprint {
        project: cfg.name.clone(),
        grouping: grouping.to_owned(),
        warnings,
        grouping_note: if cfg.modules.is_empty() {
            Some(
                "no [modules] in the .toml: these nodes are DIRECTORIES, which measure \
                 physical proximity and not responsibility. Label them as folders or \
                 declare the lines of work first."
                    .to_owned(),
            )
        } else {
            None
        },
        nodes,
        edges,
        doors,
        cuts,
        caveats: CAVEATS
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        for_whoever_draws_it: vec![
            "Fill `responsibility` on each node: one line, what it is FOR.".to_owned(),
            "Do NOT add nodes or edges. Every id you draw must appear above; anything \
             else is fabricated and the reader has no way to notice."
                .to_owned(),
            "Draw `cuts` as cuts. Joining both sides of a dispatch invents a call.".to_owned(),
            "An edge with `unambiguous: 0` is weak evidence — draw it dashed or leave it out."
                .to_owned(),
            "If you cannot name a node, say so. An unnamed node is honest; a guessed one is \
             the failure this output exists to prevent."
                .to_owned(),
        ],
    }
}

fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// Python `s[:n]` padded on the right to `width` (codepoints).
fn trunc_pad(s: &str, n: usize, width: usize) -> String {
    let cut: String = s.chars().take(n).collect();
    let len = char_len(&cut);
    if len >= width {
        cut
    } else {
        format!("{cut}{}", " ".repeat(width - len))
    }
}

/// The text report, byte-identical to `views/blueprint.py:report`.
pub fn report(r: &Blueprint) -> String {
    let mut f: Vec<String> = vec![
        format!("\n  BLUEPRINT — {}", r.project),
        format!(
            "  {} nodes · {} edges · {} doors · {} cuts    (grouping: {})\n",
            r.nodes.len(),
            r.edges.len(),
            r.doors.len(),
            r.cuts.len(),
            r.grouping
        ),
    ];
    if let Some(note) = &r.grouping_note {
        f.push(format!("  ⚠ {note}\n"));
    }
    for a in &r.warnings {
        f.push(format!("  ⚠ {a}\n"));
    }
    let ancho = r.nodes.iter().map(|n| char_len(&n.id)).max().unwrap_or(8);
    f.push(format!(
        "  {}  {:>5} {:>7} {:>5}   responsibility",
        trunc_pad("node", ancho, ancho),
        "sym",
        "mass",
        "cold"
    ));
    f.push(format!("  {}", "-".repeat(ancho + 34)));
    for n in r.nodes.iter().take(25) {
        let mark = if n.declared { "" } else { "  [folder]" };
        let resp = n
            .responsibility
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("— to be named");
        f.push(format!(
            "  {}  {:5} {:6.2}% {:5}   {}{}",
            trunc_pad(&n.id, ancho, ancho),
            n.symbols,
            n.mass_pct,
            n.cold,
            resp,
            mark
        ));
    }
    if r.nodes.len() > 25 {
        f.push(format!("  … and {} more nodes", r.nodes.len() - 25));
    }

    f.push("\n  EDGES (refs · unambiguous)".to_owned());
    for e in r.edges.iter().take(15) {
        f.push(format!(
            "  {} → {} {:5} · {}",
            trunc_pad(&e.origin, 24, 24),
            trunc_pad(&e.target, 24, 24),
            e.refs,
            e.unambiguous
        ));
    }
    if r.edges.len() > 15 {
        f.push(format!("  … and {} more edges", r.edges.len() - 15));
    }

    if !r.doors.is_empty() {
        f.push("\n  DOORS".to_owned());
        for d in &r.doors {
            let entra = d
                .enters
                .iter()
                .take(4)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            let entra = if entra.is_empty() {
                "(resolves to nothing)"
            } else {
                &entra
            };
            f.push(format!("  {} → {}", trunc_pad(&d.id, 24, 24), entra));
        }
    }
    if !r.cuts.is_empty() {
        f.push("\n  CUTS — the graph stops here; do not draw an arrow across".to_owned());
        for c in &r.cuts {
            let at_or_id =
                c.at.clone()
                    .flatten()
                    .filter(|s| !s.is_empty())
                    .or_else(|| c.id.clone());
            let shown = at_or_id.as_deref().unwrap_or("None");
            f.push(format!("  {}: {}", c.kind, shown));
        }
    }
    f.push("\n  --json gives the whole thing, with per-edge evidence and the caveats.".to_owned());
    f.join("\n") + "\n"
}

/// The files that could be doors, and the QUESTION to ask about them.
/// Reads `roots_by_reason`, which the graph already computed.
pub fn door_candidates(graph: &Graph, top: usize) -> (Vec<String>, String) {
    let mut counter: BTreeMap<String, usize> = BTreeMap::new();
    let mut encounter: Vec<String> = Vec::new();
    for (razon, ids) in &graph.roots_by_reason {
        if razon == "root_module" {
            continue;
        }
        for sid in ids {
            if let Some(s) = graph.symbol(sid) {
                let e = counter.entry(s.file.clone()).or_default();
                if *e == 0 {
                    encounter.push(s.file.clone());
                }
                *e += 1;
            }
        }
    }
    if !counter.is_empty() {
        // Counter.most_common: descending count, ties by first encounter.
        encounter.sort_by(|a, b| counter[b].cmp(&counter[a]));
        let list = encounter
            .into_iter()
            .take(top)
            .map(|a| format!("{}  ({} entries)", a, counter[&a]))
            .collect();
        return (
            list,
            "ASK THE USER which of these files are the doors of the product and how to \
             GROUP them (\"the web app\", \"the Telegram webhook\"). The grouping is a \
             statement about the product; nothing in the code knows it. Then declare them \
             under [surfaces] and run this again."
                .to_owned(),
        );
    }
    let n = graph
        .roots_by_reason
        .get("root_module")
        .map(|v| v.len())
        .unwrap_or(0);
    (
        Vec::new(),
        format!(
            "There are no route or handler roots to propose: all {n} roots come from \
             declaring DIRECTORIES in `dirs`. When everything is an entrance there is no \
             'how do you get in', and surfaces will not fix that. ASK THE USER what really \
             starts this project — `mcview --init` finds it — before trusting any flow."
        ),
    )
}
