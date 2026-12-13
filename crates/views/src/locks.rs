//! The declared contracts: running them, and proposing which ones to
//! declare (`views/locks.py`, T-RUST-07C).
//!
//! The verdict primitive lives in `mcview-graph::contracts` (reached
//! here through `verify_edges` over the exported graph's two edge
//! maps); this module is the composition Python keeps in
//! `views/locks.py`: reading `[[locks]]` rows, resolving `src`/`dst`/
//! guarantee through the orient resolver (`sequence::resolve`, the
//! same `_resolve` contract), and proposing candidates by removal —
//! so what gets proposed is exactly what later gets verified.
//!
//! Order note: Python sorts propose's middle set by `-rank` over set
//! iteration (hash order on ties); here ties break by symbol id, so
//! the output is process-independent (declared, as in the MCP port).

use crate::config::ProjectConfig;
use crate::graph::Graph;
use mcview_graph::contracts::{self, Kind};
use serde_json::Value as JsonValue;
use std::collections::{BTreeMap, BTreeSet};

pub const LOCK_KINDS: [&str; 3] = ["requires", "crosses", "cannot_reach"];

fn toml_to_json(v: &toml::Value) -> JsonValue {
    match v {
        toml::Value::String(s) => JsonValue::String(s.clone()),
        toml::Value::Integer(i) => serde_json::json!(i),
        toml::Value::Float(f) => serde_json::json!(f),
        toml::Value::Boolean(b) => JsonValue::Bool(*b),
        toml::Value::Datetime(d) => JsonValue::String(d.to_string()),
        toml::Value::Array(items) => {
            JsonValue::Array(items.iter().map(toml_to_json).collect())
        }
        toml::Value::Table(t) => JsonValue::Object(
            t.iter().map(|(k, v)| (k.clone(), toml_to_json(v))).collect(),
        ),
    }
}

/// Python truthiness over a raw TOML value (missing = falsy).
fn toml_truthy(v: Option<&toml::Value>) -> bool {
    match v {
        None | Some(toml::Value::Boolean(false)) => false,
        Some(toml::Value::String(s)) => !s.is_empty(),
        Some(toml::Value::Integer(i)) => *i != 0,
        Some(toml::Value::Float(f)) => *f != 0.0,
        Some(toml::Value::Array(a)) => !a.is_empty(),
        Some(toml::Value::Table(t)) => !t.is_empty(),
        Some(_) => true,
    }
}

/// One normalized `[[locks]]` row (`locks.py:read_rows`).
#[derive(Clone, Debug, PartialEq)]
pub struct LockRow {
    pub name: JsonValue,
    pub src: JsonValue,
    pub dst: JsonValue,
    pub error: Option<String>,
    pub kind: Option<String>,
    pub guarantee: JsonValue,
}

/// `locks.py:read_rows` over the raw `[[locks]]` tables.
pub fn read_rows(locks: &[toml::Value]) -> Vec<LockRow> {
    let mut out = Vec::new();
    for (i, c) in locks.iter().enumerate() {
        let kinds: Vec<&str> = LOCK_KINDS
            .iter()
            .copied()
            .filter(|k| c.get(k).is_some())
            .collect();
        let name = c
            .get("name")
            .map(toml_to_json)
            .unwrap_or_else(|| JsonValue::String(format!("lock {}", i + 1)));
        let src = c.get("src").map(toml_to_json).unwrap_or(JsonValue::Null);
        let dst = c.get("dst").map(toml_to_json).unwrap_or(JsonValue::Null);
        let mut row = LockRow {
            name,
            src,
            dst,
            error: None,
            kind: None,
            guarantee: JsonValue::Null,
        };
        if kinds.len() != 1 {
            row.error = Some(format!(
                "must declare exactly one of {}; it has {}",
                LOCK_KINDS.join(", "),
                kinds.len()
            ));
        } else if !toml_truthy(c.get("src")) || !toml_truthy(c.get("dst")) {
            row.error = Some("missing `src` and/or `dst`".to_owned());
        } else {
            row.kind = Some(kinds[0].to_owned());
            row.guarantee = if kinds[0] == "cannot_reach" {
                JsonValue::Null
            } else {
                c.get(kinds[0]).map(toml_to_json).unwrap_or(JsonValue::Null)
            };
        }
        out.push(row);
    }
    out
}

fn edge_maps(graph: &Graph) -> (BTreeMap<String, BTreeSet<String>>, BTreeMap<String, BTreeSet<String>>) {
    let conv = |m: &BTreeMap<String, Vec<String>>| -> BTreeMap<String, BTreeSet<String>> {
        m.iter()
            .map(|(k, v)| (k.clone(), v.iter().cloned().collect()))
            .collect()
    };
    (conv(&graph.strong_edges), conv(&graph.edges))
}

/// One verified lock (`locks.py:verify` row).
#[derive(Clone, Debug, PartialEq)]
pub struct LockResult {
    pub row: LockRow,
    pub verdict: String,
    pub path: Option<Vec<String>>,
    pub evidence: Option<String>,
    pub why: Option<String>,
}

/// `locks.py:verify` result.
#[derive(Clone, Debug, PartialEq)]
pub struct VerifyReport {
    pub project: String,
    pub locks: Vec<LockResult>,
    /// Verdict counts in first-seen order (Python dict insertion).
    pub count: Vec<(String, i64)>,
}

fn resolve(graph: &Graph, cfg: &ProjectConfig, target: &JsonValue) -> Result<BTreeSet<String>, String> {
    match target.as_str() {
        Some(t) => crate::sequence::resolve(graph, cfg, t),
        None => crate::sequence::resolve(graph, cfg, ""),
    }
}

/// `locks.py:verify`: run every declared contract.
pub fn verify(
    graph: &Graph,
    cfg: &ProjectConfig,
    project_name: &str,
    declared: &[toml::Value],
) -> VerifyReport {
    let (strong, full) = edge_maps(graph);
    let mut results: Vec<LockResult> = Vec::new();
    let mut count: Vec<(String, i64)> = Vec::new();
    let bump = |count: &mut Vec<(String, i64)>, verdict: &str| {
        if let Some(e) = count.iter_mut().find(|(k, _)| k == verdict) {
            e.1 += 1;
        } else {
            count.push((verdict.to_owned(), 1));
        }
    };
    for row in read_rows(declared) {
        if let Some(err) = row.error.clone() {
            bump(&mut count, contracts::EMPTY);
            results.push(LockResult {
                row,
                verdict: contracts::EMPTY.to_owned(),
                path: None,
                evidence: None,
                why: Some(err),
            });
            continue;
        }
        let kind = Kind::parse(row.kind.as_deref().expect("kind checked"))
            .expect("LOCK_KINDS are parseable");
        let src_r = resolve(graph, cfg, &row.src);
        let dst_r = resolve(graph, cfg, &row.dst);
        let guarantee_r = if kind == Kind::CannotReach {
            Ok(BTreeSet::new())
        } else {
            resolve(graph, cfg, &row.guarantee)
        };
        let resolved = [src_r, dst_r, guarantee_r]
            .into_iter()
            .collect::<Result<Vec<_>, String>>();
        match resolved {
            Err(e) => {
                bump(&mut count, contracts::EMPTY);
                results.push(LockResult {
                    row,
                    verdict: contracts::EMPTY.to_owned(),
                    path: None,
                    evidence: None,
                    why: Some(e),
                });
            }
            Ok(parts) => {
                let v = contracts::verify_edges(
                    &strong,
                    &full,
                    &parts[0],
                    &parts[1],
                    kind,
                    &parts[2],
                );
                bump(&mut count, &v.verdict.clone());
                let path = v.path.map(|p| {
                    p.iter()
                        .map(|id| {
                            graph
                                .symbol(id)
                                .map(|s| s.loc())
                                .unwrap_or_else(|| id.clone())
                        })
                        .collect()
                });
                results.push(LockResult {
                    row,
                    verdict: v.verdict,
                    path,
                    evidence: v.evidence,
                    why: v.why,
                });
            }
        }
    }
    VerifyReport {
        project: project_name.to_owned(),
        locks: results,
        count,
    }
}

/// One propose candidate (`locks.py:propose`).
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Candidate {
    pub kind: String,
    pub guarantee: String,
    pub loc: String,
    pub mass_pct: f64,
}

/// `locks.py:propose` result.
#[derive(Clone, Debug, PartialEq)]
pub enum ProposeOutcome {
    Error(String),
    NoCandidates {
        src: String,
        dst: String,
        no_candidates: String,
        direct_path: Vec<String>,
    },
    Candidates {
        src: String,
        dst: String,
        candidates: Vec<Candidate>,
        toml: String,
    },
}

fn reachable_from(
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

fn round3(x: f64) -> f64 {
    (x * 1000.0).round_ties_even() / 1000.0
}

fn toml_block(src: &str, dst: &str, c: &Candidate) -> String {
    format!(
        "[[locks]]\nname = \"{src} → {dst} {} {}\"\nsrc  = \"{src}\"\ndst  = \"{dst}\"\n{:<12} = \"{}\"\n",
        c.kind, c.guarantee, c.kind, c.guarantee
    )
}

/// `locks.py:propose`: what is worth locking between two parts.
pub fn propose(
    graph: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    src: &str,
    dst: &str,
    top: usize,
) -> ProposeOutcome {
    let origin = match crate::sequence::resolve(graph, cfg, src) {
        Ok(v) => v,
        Err(e) => return ProposeOutcome::Error(e),
    };
    let sink = match crate::sequence::resolve(graph, cfg, dst) {
        Ok(v) => v,
        Err(e) => return ProposeOutcome::Error(e),
    };
    let (strong, _full) = edge_maps(graph);
    let empty: BTreeSet<String> = BTreeSet::new();
    if contracts::reaches(&strong, &origin, &sink, &empty).is_none() {
        return ProposeOutcome::Error(format!(
            "there is no unambiguous path from «{src}» to «{dst}» — \
             there is no connection to lock"
        ));
    }
    let forward = reachable_from(&strong, &origin);
    let mut invert: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (o, ds) in &strong {
        for d in ds {
            invert.entry(d.clone()).or_default().insert(o.clone());
        }
    }
    let backward = reachable_from(&invert, &sink);
    let mut middle: Vec<String> = forward
        .intersection(&backward)
        .filter(|s| !origin.contains(*s) && !sink.contains(*s))
        .cloned()
        .collect();
    middle.sort_by(|a, b| {
        rank.get(b)
            .copied()
            .unwrap_or(0.0)
            .partial_cmp(&rank.get(a).copied().unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.cmp(b))
    });
    middle.truncate(top * 12);

    let mut out: Vec<Candidate> = Vec::new();
    for sid in &middle {
        for kind_s in ["crosses", "requires"] {
            let kind = Kind::parse(kind_s).expect("known kind");
            let guarantee: BTreeSet<String> = [sid.clone()].into_iter().collect();
            if contracts::evaluate(&strong, &origin, &sink, kind, &guarantee).is_none() {
                let sym = graph.symbol(sid);
                out.push(Candidate {
                    kind: kind_s.to_owned(),
                    guarantee: sym.map(|s| s.name.clone()).unwrap_or_default(),
                    loc: sym.map(|s| s.loc()).unwrap_or_default(),
                    mass_pct: round3(rank.get(sid).copied().unwrap_or(0.0) * 100.0),
                });
                break;
            }
        }
        if out.len() >= top {
            break;
        }
    }
    if out.is_empty() {
        let direct =
            contracts::reaches(&strong, &origin, &sink, &empty).unwrap_or_default();
        let locs: Vec<String> = direct
            .iter()
            .map(|id| {
                graph
                    .symbol(id)
                    .map(|s| s.loc())
                    .unwrap_or_else(|| id.clone())
            })
            .collect();
        return ProposeOutcome::NoCandidates {
            src: src.to_owned(),
            dst: dst.to_owned(),
            no_candidates:
                "no node interposes today: the origin reaches the sink without any \
                 mandatory step to lock. It is not that the measurement is missing — \
                 there is no chokepoint. To have one, it has to be built."
                    .to_owned(),
            direct_path: locs,
        };
    }
    let toml = out
        .iter()
        .map(|c| toml_block(src, dst, c))
        .collect::<Vec<_>>()
        .join("\n");
    ProposeOutcome::Candidates {
        src: src.to_owned(),
        dst: dst.to_owned(),
        candidates: out,
        toml,
    }
}
