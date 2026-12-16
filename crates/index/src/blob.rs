//! Compact on-disk form of the derived blob (`index-v2`, T-RUST-19AU).
//!
//! The derived state is a [`ViewsGraph`] (every node an id string), the
//! PageRank map and the optional duplicates report. Plain JSON repeats each
//! id once per edge and once per weight: on a large repo the same ~60 bytes
//! appear millions of times and the blob grows to gigabytes. Here every
//! string is written once in a table and every reference is a `u32` index;
//! the structure keeps the original order (`Vec` order for symbols, weights,
//! roots and pagerank; `BTreeMap` order for the maps), so the decode rebuilds
//! exactly the same graph.
//!
//! The encoding is still JSON over those interned fields: one `to_string`
//! on save, read in place through `get_arc` on load, and the pack frame
//! keeps storing UTF-8 text.

use mcview_views::duplicates::DuplicatesReport;
use mcview_views::graph::{Graph as ViewsGraph, PageRankEntry, Symbol, Weight};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Version of the blob's meaning. A different one is a miss (the key
/// carries the index version too, so old blobs are never even looked up).
pub(crate) const VERSION: u32 = 2;

/// Interned strings: sorted and unique, so the table is deterministic.
struct Strings {
    list: Vec<String>,
    pos: HashMap<String, u32>,
}

impl Strings {
    /// The table from the set of every string the graph references.
    fn from_set(seen: HashSet<&str>) -> Self {
        let mut list: Vec<String> = seen.into_iter().map(str::to_owned).collect();
        list.sort_unstable();
        let pos = list
            .iter()
            .enumerate()
            .map(|(i, s)| (s.clone(), i as u32))
            .collect();
        Strings { list, pos }
    }

    /// Index of a string the encoder put in the table: a miss is an
    /// encoder bug, never user input.
    fn ix(&self, s: &str) -> u32 {
        self.pos[s]
    }
}

#[derive(Serialize, Deserialize)]
struct PackedSymbol {
    i: u32,
    n: u32,
    k: u32,
    f: u32,
    l: u32,
    e: u32,
}

#[derive(Serialize, Deserialize)]
struct Packed {
    v: u32,
    s: Vec<String>,
    sy: Vec<PackedSymbol>,
    e: Vec<(u32, Vec<u32>)>,
    se: Vec<(u32, Vec<u32>)>,
    wo: Vec<u32>,
    wt: Vec<u32>,
    /// Unique weight bit patterns, and one index per weight: the values
    /// repeat massively (a handful of quotas covers most edges), so the
    /// table costs nothing and the per-weight index is a few bytes.
    wv: Vec<u64>,
    wi: Vec<u32>,
    co: Vec<(u32, Vec<(u32, u32)>)>,
    br: Vec<(u32, u32)>,
    mr: Vec<(u32, Vec<u32>)>,
    smr: Vec<(u32, Vec<u32>)>,
    r: Vec<u32>,
    pr: Vec<u32>,
    re: Vec<(u32, i64)>,
    rbr: Vec<(u32, Vec<u32>)>,
    lv: Vec<(u32, Vec<u32>)>,
    pg: Vec<(u32, f64)>,
    rk: Vec<(u32, f64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    du: Option<DuplicatesReport>,
}

fn pack_map(m: &BTreeMap<String, Vec<String>>, t: &Strings) -> Vec<(u32, Vec<u32>)> {
    m.iter()
        .map(|(k, vs)| (t.ix(k), vs.iter().map(|v| t.ix(v)).collect()))
        .collect()
}

pub(crate) fn encode(
    views: &ViewsGraph,
    rank: &BTreeMap<String, f64>,
    duplicates: &Option<DuplicatesReport>,
) -> String {
    // One pass over every string the graph references, straight into a
    // set: dedup first (hash), sort only the ~tens of thousands unique.
    let mut seen: HashSet<&str> = HashSet::new();
    for s in &views.symbols {
        seen.extend([s.id.as_str(), s.name.as_str(), s.kind.as_str(), s.file.as_str()]);
    }
    for (k, vs) in views
        .edges
        .iter()
        .chain(views.strong_edges.iter())
        .chain(views.module_refs.iter())
        .chain(views.strong_module_refs.iter())
        .chain(views.roots_by_reason.iter())
        .chain(views.levels.iter())
    {
        seen.insert(k);
        seen.extend(vs.iter().map(String::as_str));
    }
    for w in &views.weights {
        seen.extend([w.origin.as_str(), w.target.as_str()]);
    }
    for (k, vs) in &views.call_order {
        seen.insert(k);
        seen.extend(vs.iter().map(|(_, s)| s.as_str()));
    }
    for (k, v) in &views.branches {
        seen.extend([k.as_str(), v.as_str()]);
    }
    seen.extend(views.roots.iter().map(String::as_str));
    seen.extend(views.product_roots.iter().map(String::as_str));
    seen.extend(views.reasons.keys().map(String::as_str));
    seen.extend(views.pagerank.iter().map(|p| p.id.as_str()));
    seen.extend(rank.keys().map(String::as_str));

    let t = Strings::from_set(seen);
    // Weight values as an interning table of exact bit patterns: f64
    // keys are not `Ord` and `-0.0`/NaN must survive too.
    let mut wbits: Vec<u64> = views
        .weights
        .iter()
        .map(|w| w.weight.to_bits())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    wbits.sort_unstable();
    let wpos: HashMap<u64, u32> = wbits
        .iter()
        .enumerate()
        .map(|(i, b)| (*b, i as u32))
        .collect();
    let packed = Packed {
        v: VERSION,
        s: t.list.clone(),
        sy: views
            .symbols
            .iter()
            .map(|s| PackedSymbol {
                i: t.ix(&s.id),
                n: t.ix(&s.name),
                k: t.ix(&s.kind),
                f: t.ix(&s.file),
                l: s.line,
                e: s.end,
            })
            .collect(),
        e: pack_map(&views.edges, &t),
        se: pack_map(&views.strong_edges, &t),
        wo: views.weights.iter().map(|w| t.ix(&w.origin)).collect(),
        wt: views.weights.iter().map(|w| t.ix(&w.target)).collect(),
        wv: wbits.iter().copied().collect(),
        wi: views
            .weights
            .iter()
            .map(|w| wpos[&w.weight.to_bits()])
            .collect(),
        co: views
            .call_order
            .iter()
            .map(|(k, vs)| {
                (
                    t.ix(k),
                    vs.iter().map(|(l, s)| (*l, t.ix(s))).collect(),
                )
            })
            .collect(),
        br: views
            .branches
            .iter()
            .map(|(k, v)| (t.ix(k), t.ix(v)))
            .collect(),
        mr: pack_map(&views.module_refs, &t),
        smr: pack_map(&views.strong_module_refs, &t),
        r: views.roots.iter().map(|s| t.ix(s)).collect(),
        pr: views.product_roots.iter().map(|s| t.ix(s)).collect(),
        re: views
            .reasons
            .iter()
            .map(|(k, n)| (t.ix(k), *n))
            .collect(),
        rbr: pack_map(&views.roots_by_reason, &t),
        lv: pack_map(&views.levels, &t),
        pg: views
            .pagerank
            .iter()
            .map(|p| (t.ix(&p.id), p.mass))
            .collect(),
        rk: rank.iter().map(|(k, v)| (t.ix(k), *v)).collect(),
        du: duplicates.clone(),
    };
    serde_json::to_string(&packed).expect("derived blob serializes")
}

/// Decode a stored blob. `None` on any damage or a foreign version: the
/// caller rebuilds and overwrites, a miss is never an error.
pub(crate) fn decode(
    text: &str,
) -> Option<(ViewsGraph, BTreeMap<String, f64>, Option<DuplicatesReport>)> {
    let p: Packed = serde_json::from_str(text).ok()?;
    if p.v != VERSION {
        return None;
    }
    let get = |i: u32| -> Option<&str> { p.s.get(i as usize).map(String::as_str) };
    let own = |i: u32| -> Option<String> { get(i).map(str::to_owned) };
    let list = |v: &[u32]| -> Option<Vec<String>> { v.iter().map(|&i| own(i)).collect() };
    let map =
        |m: &[(u32, Vec<u32>)]| -> Option<BTreeMap<String, Vec<String>>> {
            m.iter()
                .map(|(k, vs)| Some((own(*k)?, list(vs)?)))
                .collect()
        };

    let symbols = p
        .sy
        .iter()
        .map(|s| {
            Some(Symbol {
                id: own(s.i)?,
                name: own(s.n)?,
                kind: own(s.k)?,
                file: own(s.f)?,
                line: s.l,
                end: s.e,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    if p.wo.len() != p.wt.len() || p.wo.len() != p.wi.len() {
        return None;
    }
    let weights = p
        .wo
        .iter()
        .zip(&p.wt)
        .zip(&p.wi)
        .map(|((&o, &t), &i)| {
            Some(Weight {
                origin: own(o)?,
                target: own(t)?,
                weight: f64::from_bits(*p.wv.get(i as usize)?),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let call_order = p
        .co
        .iter()
        .map(|(k, vs)| {
            Some((
                own(*k)?,
                vs.iter()
                    .map(|(l, s)| Some((*l, own(*s)?)))
                    .collect::<Option<Vec<_>>>()?,
            ))
        })
        .collect::<Option<BTreeMap<_, _>>>()?;
    let pagerank = p
        .pg
        .iter()
        .map(|(i, mass)| Some(PageRankEntry { id: own(*i)?, mass: *mass }))
        .collect::<Option<Vec<_>>>()?;
    let rank = p
        .rk
        .iter()
        .map(|(k, v)| Some((own(*k)?, *v)))
        .collect::<Option<BTreeMap<_, _>>>()?;
    let views = ViewsGraph {
        symbols,
        edges: map(&p.e)?,
        strong_edges: map(&p.se)?,
        weights,
        call_order,
        branches: p
            .br
            .iter()
            .map(|(k, v)| Some((own(*k)?, own(*v)?)))
            .collect::<Option<BTreeMap<_, _>>>()?,
        module_refs: map(&p.mr)?,
        strong_module_refs: map(&p.smr)?,
        roots: list(&p.r)?,
        product_roots: list(&p.pr)?,
        reasons: p
            .re
            .iter()
            .map(|(k, n)| Some((own(*k)?, *n)))
            .collect::<Option<BTreeMap<_, _>>>()?,
        roots_by_reason: map(&p.rbr)?,
        levels: map(&p.lv)?,
        pagerank,
    };
    Some((views, rank, p.du))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcview_views::duplicates::{DupSymbol, Type12Group};

    fn sym(id: &str, name: &str, file: &str, line: u32) -> Symbol {
        Symbol {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: "function".to_owned(),
            file: file.to_owned(),
            line,
            end: line + 3,
        }
    }

    /// Homonyms (same name in two files) and fractional weights, with
    /// every map channel populated.
    fn fixture() -> (ViewsGraph, BTreeMap<String, f64>, Option<DuplicatesReport>) {
        let a = "a.rs:1:dup".to_owned();
        let b = "b.rs:1:dup".to_owned();
        let main = "a.rs:9:main".to_owned();
        let views = ViewsGraph {
            symbols: vec![
                sym(&a, "dup", "a.rs", 1),
                sym(&b, "dup", "b.rs", 1),
                sym(&main, "main", "a.rs", 9),
            ],
            edges: BTreeMap::from([
                (main.clone(), vec![a.clone(), b.clone()]),
                (a.clone(), vec![b.clone()]),
            ]),
            strong_edges: BTreeMap::from([(main.clone(), vec![a.clone()])]),
            weights: vec![
                Weight { origin: main.clone(), target: a.clone(), weight: 0.5 },
                Weight { origin: main.clone(), target: b.clone(), weight: 0.25 },
            ],
            call_order: BTreeMap::from([(main.clone(), vec![(3u32, a.clone())])]),
            branches: BTreeMap::from([(main.clone(), "else".to_owned())]),
            module_refs: BTreeMap::from([("a.rs".to_owned(), vec!["b.rs".to_owned()])]),
            strong_module_refs: BTreeMap::from([("a.rs".to_owned(), vec!["b.rs".to_owned()])]),
            roots: vec![main.clone()],
            product_roots: vec![main.clone()],
            reasons: BTreeMap::from([("product".to_owned(), 1i64)]),
            roots_by_reason: BTreeMap::from([("product".to_owned(), vec![main.clone()])]),
            levels: BTreeMap::from([(
                "ALIVE_PRODUCT".to_owned(),
                vec![main.clone(), a.clone()],
            )]),
            pagerank: vec![PageRankEntry { id: main.clone(), mass: 0.75 }],
        };
        let rank = BTreeMap::from([(main, 0.75), (a.clone(), 0.125), (b.clone(), 0.125)]);
        let dups = DuplicatesReport {
            analizadas: 1,
            blocks: 0,
            type12: vec![Type12Group {
                fingerprint: "abcd1234".to_owned(),
                symbols: vec![
                    DupSymbol { name: "dup".to_owned(), file: "a.rs".to_owned(), line: 1, kind: "function".to_owned() },
                    DupSymbol { name: "dup".to_owned(), file: "b.rs".to_owned(), line: 1, kind: "function".to_owned() },
                ],
                espejo: false,
            }],
            type3: Vec::new(),
        };
        (views, rank, Some(dups))
    }

    #[test]
    fn roundtrip_rebuilds_the_same_graph() {
        // Candado (c): aristas, aristas firmes, pesos, niveles y rank.
        let (views, rank, dups) = fixture();
        let text = encode(&views, &rank, &dups);
        let (views2, rank2, dups2) = decode(&text).expect("el blob decodifica");
        assert_eq!(views2, views);
        assert_eq!(rank2, rank);
        assert_eq!(dups2, dups);
        // Determinista: el mismo estado da el mismo texto.
        assert_eq!(encode(&views, &rank, &dups), text);
    }

    #[test]
    fn ids_are_stored_once() {
        // La tabla de strings guarda cada id una vez; aristas y pesos solo
        // llevan índices.
        let (views, rank, dups) = fixture();
        let text = encode(&views, &rank, &dups);
        assert_eq!(text.matches("a.rs:1:dup").count(), 1);
        assert_eq!(text.matches("b.rs:1:dup").count(), 1);
        let plain = serde_json::to_string(&(&views, &rank, &dups)).expect("json plano");
        assert!(
            text.len() < plain.len(),
            "compacto {} < plano {}",
            text.len(),
            plain.len()
        );
    }

    #[test]
    fn damaged_or_foreign_blob_is_a_miss() {
        let (views, rank, dups) = fixture();
        let text = encode(&views, &rank, &dups);
        assert!(decode(&text[..text.len() / 2]).is_none(), "truncado es miss");
        assert!(decode("").is_none());
        // Versión ajena: se ignora sin error.
        let otro = text.replacen("\"v\":2", "\"v\":1", 1);
        assert!(decode(&otro).is_none(), "versión ajena es miss");
    }
}
