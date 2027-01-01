//! The declared contracts: running them, and proposing which ones to declare.
//!
//! Mirror of `views/locks.py`. The verdict itself lives in the graph crate
//! (`mcview_graph::contracts`, T-RUST-03D): this module reads the `[[locks]]`
//! rows, resolves their targets as `--sequence` does
//! (`crate::sequence::resolve`: a bare name is that symbol), and proposes
//! candidates by removal, ordered by the heatmap ranking.
//!
//! Results travel as `serde_json::Value` objects, because that is what
//! Python returns: dicts whose keys appear and disappear by branch (an
//! error row carries `error` and no `kind`; a `cannot_reach` row carries
//! `"guarantee": null`; a PASS carries no `path`). A struct with skipped
//! `None`s would drop keys Python writes.
//!
//! One adaptation, forced by types: `contracts::verify` takes the graph
//! crate's facts-built `Graph`, which this crate — a consumer of the
//! exported graph — does not have. `verify` only ever reads `edges` and
//! `strong_edges`, so the view built here carries exactly those two; the
//! verdict logic itself is the graph crate's, uncopied.

use crate::config::ProjectConfig;
use crate::graph::Graph;
use crate::orient::{ResolveOutcome, resolve as orient_resolve};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The three contract classes, in Python's declaration order.
pub const KINDS: [&str; 3] = ["requires", "crosses", "cannot_reach"];

/// `locks._resolve`: a declared target → its symbol ids, through the
/// orient resolver. A surface may pin exact symbols; anything else is an
/// area, widened back to every symbol in its files, and so is a bare name.
/// `verify` and `propose` do not use it: there a bare name is that symbol.
pub fn resolve_target(
    graph: &Graph,
    cfg: &ProjectConfig,
    target: &str,
) -> Result<BTreeSet<String>, String> {
    let d = match orient_resolve(graph, cfg, target) {
        ResolveOutcome::Target(d) => d,
        ResolveOutcome::Error(e) => return Err(e.error),
    };
    if let Some(ids) = &d.symbol_ids {
        if !ids.is_empty() {
            return Ok(ids.iter().cloned().collect());
        }
    }
    let wanted: BTreeSet<&str> = d.files.iter().map(String::as_str).collect();
    let ids: BTreeSet<String> = graph
        .symbols
        .iter()
        .filter(|s| wanted.contains(s.file.as_str()))
        .map(|s| s.id.clone())
        .collect();
    if ids.is_empty() {
        // Python reads `d.get('class', '?')` over orient dicts that carry
        // "kind", never "class" — the '?' is the literal output. Mirrored.
        return Err(format!("«{target}» resolved to ? with no symbols"));
    }
    Ok(ids)
}

/// An endpoint nobody declared: absent, or a value that says nothing.
fn blank(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
    }
}

/// The `[[locks]]` from `cfg`, normalized. A contract with no kind, or
/// with two, is a declaration error reported as such. `mistyped` lists the
/// endpoints and guarantees that are not text: a badly written contract, not
/// a name that resolves to nothing. `--locks` fails on it.
pub fn read_rows(cfg: &ProjectConfig) -> Vec<Value> {
    let mut out = Vec::new();
    for (i, c) in cfg.locks.iter().enumerate() {
        let obj = c.as_object();
        let get = |k: &str| obj.and_then(|m| m.get(k)).cloned();
        let has = |k: &str| obj.map(|m| m.contains_key(k)).unwrap_or(false);
        let mut d = Map::new();
        let name = match get("name") {
            Some(v) => v,
            None => Value::String(format!("lock {}", i + 1)),
        };
        d.insert("name".to_owned(), name);
        d.insert("src".to_owned(), get("src").unwrap_or(Value::Null));
        d.insert("dst".to_owned(), get("dst").unwrap_or(Value::Null));
        let kinds: Vec<&str> = KINDS.iter().copied().filter(|t| has(t)).collect();
        if kinds.len() != 1 {
            d.insert(
                "error".to_owned(),
                Value::String(format!(
                    "must declare exactly one of {}; it has {}",
                    KINDS.join(", "),
                    kinds.len()
                )),
            );
        } else if blank(&d["src"]) || blank(&d["dst"]) {
            d.insert(
                "error".to_owned(),
                Value::String("missing `src` and/or `dst`".to_owned()),
            );
        } else {
            let kind = kinds[0];
            d.insert("kind".to_owned(), Value::String(kind.to_owned()));
            let guarantee = if kind == "cannot_reach" {
                Value::Null
            } else {
                get(kind).unwrap_or(Value::Null)
            };
            d.insert("guarantee".to_owned(), guarantee);
        }
        let mistyped: Vec<Value> = ["src", "dst", "requires", "crosses"]
            .into_iter()
            .filter(|k| get(k).is_some_and(|v| !v.is_string()))
            .map(Value::from)
            .collect();
        if !mistyped.is_empty() {
            d.insert("mistyped".to_owned(), Value::Array(mistyped));
        }
        out.push(Value::Object(d));
    }
    out
}

fn edge_sets(edges: &BTreeMap<String, Vec<String>>) -> BTreeMap<String, BTreeSet<String>> {
    edges
        .iter()
        .map(|(o, ds)| (o.clone(), ds.iter().cloned().collect()))
        .collect()
}

fn graph_view(graph: &Graph) -> mcview_graph::Graph {
    let mut g = mcview_graph::Graph::default();
    g.edges = edge_sets(&graph.edges);
    g.strong_edges = edge_sets(&graph.strong_edges);
    g
}

fn locs(idx: &crate::graph::SymbolIndex, ids: &[String]) -> Vec<Value> {
    ids.iter()
        .map(|id| {
            Value::String(idx.get(id).map(|s| s.loc()).unwrap_or_else(|| id.clone()))
        })
        .collect()
}

/// Run every declared lock: `{project, locks, count}`.
pub fn verify(graph: &Graph, cfg: &ProjectConfig) -> Value {
    let idx = graph.index();
    let declared = read_rows(cfg);
    let view = graph_view(graph);
    let mut results: Vec<Value> = Vec::new();
    for d in &declared {
        let obj = d.as_object().expect("read_rows rows are objects");
        if let Some(err) = obj.get("error") {
            let mut r = obj.clone();
            r.insert(
                "verdict".to_owned(),
                Value::String(mcview_graph::contracts::EMPTY.to_owned()),
            );
            r.insert("why".to_owned(), err.clone());
            results.push(Value::Object(r));
            continue;
        }
        let kind_s = obj["kind"].as_str().unwrap_or("");
        let resolved =
            (|| -> Result<(BTreeSet<String>, BTreeSet<String>, BTreeSet<String>), String> {
                // A value that is not text names nothing. Resolving it as ""
                // would take the whole project, and an empty origin would
                // PASS without verifying anything.
                let ids = |v: &Value| match v.as_str() {
                    Some(t) => crate::sequence::resolve(graph, cfg, t),
                    None => Ok(BTreeSet::new()),
                };
                let src = ids(&obj["src"])?;
                if src.is_empty() {
                    return Err("the source did not resolve to any symbol in the project".to_owned());
                }
                let dst = ids(&obj["dst"])?;
                let guarantee = ids(&obj["guarantee"])?;
                Ok((src, dst, guarantee))
            })();
        let (src, dst, guarantee) = match resolved {
            Ok(t) => t,
            Err(why) => {
                let mut r = obj.clone();
                r.insert(
                    "verdict".to_owned(),
                    Value::String(mcview_graph::contracts::EMPTY.to_owned()),
                );
                r.insert("why".to_owned(), Value::String(why));
                results.push(Value::Object(r));
                continue;
            }
        };
        let kind =
            mcview_graph::contracts::Kind::parse(kind_s).unwrap_or_else(|e| panic!("locks: {e}"));
        let r = mcview_graph::contracts::verify(&view, &src, &dst, kind, &guarantee);
        let mut merged = obj.clone();
        merged.insert("verdict".to_owned(), Value::String(r.verdict));
        if let Some(path) = &r.path {
            merged.insert("path".to_owned(), Value::Array(locs(&idx, path)));
        }
        if let Some(evidence) = &r.evidence {
            merged.insert("evidence".to_owned(), Value::String(evidence.clone()));
        }
        if let Some(why) = &r.why {
            merged.insert("why".to_owned(), Value::String(why.clone()));
        }
        results.push(Value::Object(merged));
    }

    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for r in &results {
        if let Some(v) = r
            .as_object()
            .and_then(|m| m.get("verdict"))
            .and_then(Value::as_str)
        {
            *count.entry(v.to_owned()).or_default() += 1;
        }
    }
    let mut out = Map::new();
    out.insert("project".to_owned(), Value::String(cfg.name.clone()));
    out.insert("locks".to_owned(), Value::Array(results));
    out.insert(
        "count".to_owned(),
        Value::Object(
            count
                .into_iter()
                .map(|(k, v)| (k, Value::Number(v.into())))
                .collect(),
        ),
    );
    Value::Object(out)
}

/// The exit code for a [`verify`] report: 1 when a lock is BROKEN or badly
/// written, because a badly written lock verifies nothing. The terminal exits
/// with it and the MCP server returns it as `exit_code`.
pub fn exit_code(report: &Value) -> i32 {
    let broken = report["count"][mcview_graph::contracts::BROKEN].as_i64().unwrap_or(0) > 0;
    let mistyped = report["locks"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|l| l["mistyped"].as_array().is_some_and(|fields| !fields.is_empty()));
    i32::from(broken || mistyped)
}

/// Escape for a TOML basic string (T-SEG-01): a repo name with a quote, a
/// newline or an invisible character must not break out of the quoted
/// value in a snippet meant to be pasted into `mcview.toml`. TOML's own
/// escapes keep the pasted value byte-identical to the name.
fn escapar_toml(texto: &str) -> String {
    let mut out = String::with_capacity(texto.len());
    for c in texto.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if crate::display::is_forbidden(c) => {
                let cp = c as u32;
                if cp <= 0xffff {
                    out.push_str(&format!("\\u{cp:04X}"));
                } else {
                    out.push_str(&format!("\\U{cp:08X}"));
                }
            }
            c => out.push(c),
        }
    }
    out
}

fn toml_block(src: &str, dst: &str, kind: &str, guarantee: &str) -> String {
    // Python `f'{kind:12s}'`: pad the kind to 12 columns.
    let padded = format!("{kind:<12}");
    let (src, dst, kind, guarantee) = (
        escapar_toml(src),
        escapar_toml(dst),
        escapar_toml(kind),
        escapar_toml(guarantee),
    );
    format!(
        "[[locks]]\nname = \"{src} → {dst} {kind} {guarantee}\"\nsrc  = \"{src}\"\ndst  = \"{dst}\"\n{padded} = \"{guarantee}\"\n"
    )
}

/// What is worth locking on the `src`→`dst` path, ordered by mass. A
/// `crosses` candidate interposes today; a `requires` candidate is called
/// by everyone who arrives today. Both are tested by removal — the same
/// primitive the verdict uses.
pub fn propose(
    graph: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    src: &str,
    dst: &str,
    top: usize,
) -> Value {
    let origin = match crate::sequence::resolve(graph, cfg, src) {
        Ok(ids) => ids,
        Err(e) => return serde_json::json!({"error": e}),
    };
    let sink = match crate::sequence::resolve(graph, cfg, dst) {
        Ok(ids) => ids,
        Err(e) => return serde_json::json!({"error": e}),
    };
    let view = graph_view(graph);
    let edges = &view.strong_edges;
    let empty = BTreeSet::new();
    let idx = graph.index();
    if mcview_graph::contracts::reaches(edges, &origin, &sink, &empty).is_none() {
        return serde_json::json!({"error": format!(
            "there is no unambiguous path from «{src}» to «{dst}» — \
             there is no connection to lock"
        )});
    }

    // Only nodes that sit on some path are candidates.
    let forward = crate::route::reachable(edges, &origin);
    let backward = crate::route::reachable(&crate::route::invert(edges), &sink);
    let mut middle: Vec<String> = forward
        .intersection(&backward)
        .filter(|s| !origin.contains(*s) && !sink.contains(*s))
        .cloned()
        .collect();
    // Python sorts by `-rank` over a set, so a mass tie takes the set's
    // iteration order; here the tie-break is the symbol id, declared.
    middle.sort_by(|a, b| {
        let ra = rank.get(a.as_str()).copied().unwrap_or(0.0);
        let rb = rank.get(b.as_str()).copied().unwrap_or(0.0);
        rb.partial_cmp(&ra)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.cmp(b))
    });
    middle.truncate(top * 12);

    // The guarantee to paste: the bare name, or `file::symbol` when only that
    // passes: the bare one may also take other symbols.
    let to_paste = |sym: &crate::graph::Symbol, kind| {
        let passes = |target: &str| {
            crate::sequence::resolve(graph, cfg, target).is_ok_and(|ids| {
                mcview_graph::contracts::verify(&view, &origin, &sink, kind, &ids).verdict
                    == mcview_graph::contracts::PASS
            })
        };
        let qualified = format!("{}::{}", sym.file, sym.name);
        if !passes(&sym.name) && passes(&qualified) {
            qualified
        } else {
            sym.name.clone()
        }
    };

    let mut out: Vec<Value> = Vec::new();
    let mut blocks: Vec<String> = Vec::new();
    for sid in &middle {
        for (kind_s, kind) in [
            ("crosses", mcview_graph::contracts::Kind::Crosses),
            ("requires", mcview_graph::contracts::Kind::Requires),
        ] {
            let guarantee: BTreeSet<String> = std::iter::once(sid.clone()).collect();
            if mcview_graph::contracts::evaluate(edges, &origin, &sink, kind, &guarantee).is_none()
            {
                let Some(sym) = idx.get(sid) else { break };
                // Python `round(x, 3)`: round-half-even on the decimal value.
                let mass_pct = (rank.get(sid.as_str()).copied().unwrap_or(0.0) * 100.0 * 1000.0)
                    .round_ties_even()
                    / 1000.0;
                let mut cand = Map::new();
                cand.insert("kind".to_owned(), Value::String(kind_s.to_owned()));
                cand.insert("guarantee".to_owned(), Value::String(sym.name.clone()));
                cand.insert("loc".to_owned(), Value::String(sym.loc()));
                cand.insert("mass_pct".to_owned(), serde_json::json!(mass_pct));
                out.push(Value::Object(cand));
                blocks.push(toml_block(src, dst, kind_s, &to_paste(sym, kind)));
                break;
            }
        }
        if out.len() >= top {
            break;
        }
    }

    if out.is_empty() {
        // An empty list here means the opposite of "found nothing": there
        // is NOTHING INTERPOSED. It is said out loud.
        let direct = mcview_graph::contracts::reaches(edges, &origin, &sink, &empty);
        let mut r = Map::new();
        r.insert("src".to_owned(), Value::String(src.to_owned()));
        r.insert("dst".to_owned(), Value::String(dst.to_owned()));
        r.insert("candidates".to_owned(), Value::Array(vec![]));
        r.insert("toml".to_owned(), Value::String(String::new()));
        r.insert(
            "no_candidates".to_owned(),
            Value::String(
                "no node interposes today: the origin reaches the sink without any \
                 mandatory step to lock. It is not that the measurement is missing — \
                 there is no chokepoint. To have one, it has to be built."
                    .to_owned(),
            ),
        );
        r.insert(
            "direct_path".to_owned(),
            Value::Array(direct.map(|p| locs(&idx, &p)).unwrap_or_default()),
        );
        return Value::Object(r);
    }

    let mut r = Map::new();
    r.insert("src".to_owned(), Value::String(src.to_owned()));
    r.insert("dst".to_owned(), Value::String(dst.to_owned()));
    r.insert("candidates".to_owned(), Value::Array(out));
    r.insert("toml".to_owned(), Value::String(blocks.join("\n")));
    Value::Object(r)
}
