//! Heat map — where the most-used code is, WITHOUT executing the system.
//!
//! Rust mirror of `views/heatmap.py`. The model is personalised PageRank:
//! a walker starts at the declared entry points (the product roots) and
//! follows the weighted references, teleporting back to an entry with
//! probability `1-d`. The stationary distribution estimates usage
//! frequency from structure, not traffic — structural centrality, nothing
//! more (the Python header measures it as a predictor of "it ran": AUC
//! 0.506, i.e. nothing).
//!
//! Parity notes (what makes the floats bit-comparable with the oracle):
//! accumulation follows the export's order — symbols and weights as the
//! golden lists them — and totals are summed in first-seen order, exactly
//! where Python sums a dict's values. Iteration order is therefore stated,
//! not inherited from a hash table.

use crate::config::ProjectConfig;
use crate::graph::Graph;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

pub const AMORTIGUACION: f64 = 0.85;
pub const ITERACIONES: usize = 60;
pub const TOLERANCIA: f64 = 1e-9;

/// CPython's built-in `sum()` for floats (≥3.12) is Neumaier compensated
/// summation, not a plain left fold: `sum(w for …)`, `sum(mass.values())`
/// and friends round differently from sequential `+=` in the last ulp.
/// Every place the Python oracle calls `sum()` is mirrored through here;
/// plain accumulation loops (`mass[f] += r`) stay sequential on both sides.
pub(crate) fn py_sum(items: impl Iterator<Item = f64>) -> f64 {
    let mut sum = 0.0f64;
    let mut compensated = 0.0f64;
    for x in items {
        let t = sum + x;
        if sum.abs() >= x.abs() {
            compensated += (sum - t) + x;
        } else {
            compensated += (x - t) + sum;
        }
        sum = t;
    }
    sum + compensated
}

/// Stationary distribution seeded at the product roots (the default call:
/// `d = AMORTIGUACION`, product symbols only).
pub fn pagerank(graph: &Graph, cfg: &ProjectConfig) -> BTreeMap<String, f64> {
    pagerank_with(graph, cfg, AMORTIGUACION, true)
}

/// `main` of a Cargo `build.rs`, from a `file:line:name` id.
fn is_build_script_main(id: &str) -> bool {
    let mut partes = id.rsplitn(3, ':');
    partes.next() == Some("main")
        && partes.next().is_some()
        && partes.next().and_then(|f| f.rsplit('/').next()) == Some("build.rs")
}

/// `views/heatmap.py:pagerank` with its two knobs explicit. Weights naming
/// a non-symbol (a bare file) or a self-loop are ignored; a node with no
/// outgoing edges returns its mass to the personalisation vector.
pub fn pagerank_with(
    graph: &Graph,
    cfg: &ProjectConfig,
    d: f64,
    solo_producto: bool,
) -> BTreeMap<String, f64> {
    let nodes: Vec<&str> = graph
        .symbols
        .iter()
        .filter(|s| !solo_producto || cfg.is_product(&s.file))
        .map(|s| s.id.as_str())
        .collect();
    let n = nodes.len();
    if n == 0 {
        return BTreeMap::new();
    }
    let idx: BTreeMap<&str, usize> = nodes.iter().enumerate().map(|(i, id)| (*id, i)).collect();

    let mut outgoing: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    for w in &graph.weights {
        let (Some(&i), Some(&j)) = (idx.get(w.origin.as_str()), idx.get(w.target.as_str()))
        else {
            continue;
        };
        if i == j {
            continue;
        }
        outgoing[i].push((j, w.weight));
    }
    for lst in &mut outgoing {
        let total = py_sum(lst.iter().map(|(_, w)| *w));
        if total != 0.0 {
            for pair in lst.iter_mut() {
                pair.1 /= total;
            }
        }
    }

    let mut roots: Vec<usize> = graph
        .product_roots
        .iter()
        .filter_map(|r| idx.get(r.as_str()).copied())
        .collect();
    // A build script runs once, when the project is compiled: it starts the
    // compiler's work, not the program's. Seeding it like an entry point gave
    // each one as much mass as the application's `main`. It keeps its liveness
    // and the mass something else sends it; with no other root, it seeds.
    let del_programa: Vec<usize> =
        roots.iter().copied().filter(|&i| !is_build_script_main(nodes[i])).collect();
    if !del_programa.is_empty() {
        roots = del_programa;
    }
    if roots.is_empty() {
        roots = graph
            .roots
            .iter()
            .filter_map(|r| idx.get(r.as_str()).copied())
            .collect();
        if roots.is_empty() {
            roots = (0..n).collect();
        }
    }
    let mut p = vec![0.0f64; n];
    for &i in &roots {
        p[i] = 1.0 / roots.len() as f64;
    }

    let mut rank = p.clone();
    for _ in 0..ITERACIONES {
        let mut nuevo = vec![0.0f64; n];
        let mut colgante = 0.0f64;
        for (i, &r) in rank.iter().enumerate() {
            if r == 0.0 {
                continue;
            }
            if !outgoing[i].is_empty() {
                for &(j, w) in &outgoing[i] {
                    nuevo[j] += d * r * w;
                }
            } else {
                colgante += r;
            }
        }
        let fuga = (1.0 - d) + d * colgante;
        for i in 0..n {
            nuevo[i] += fuga * p[i];
        }
        let delta = py_sum(nuevo.iter().zip(rank.iter()).map(|(a, b)| (a - b).abs()));
        rank = nuevo;
        if delta < TOLERANCIA {
            break;
        }
    }

    nodes
        .into_iter()
        .zip(rank)
        .map(|(id, mass)| (id.to_owned(), mass))
        .collect()
}

/// One `by_file` row: mass aggregated at file level.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileMass {
    pub file: String,
    pub mass: f64,
    pub pct: f64,
    pub symbols: usize,
    pub frios: usize,
}

/// Aggregates mass at file level — the unit that gets read and deleted.
/// Mass is summed over the export's symbol order, as Python sums over its
/// rank dict; rows sort by descending mass, then file.
pub fn by_file(graph: &Graph, rank: &BTreeMap<String, f64>) -> Vec<FileMass> {
    let mut seen: Vec<String> = Vec::new();
    let mut acc: BTreeMap<String, (f64, usize, usize)> = BTreeMap::new();
    for s in &graph.symbols {
        let Some(&r) = rank.get(&s.id) else { continue };
        let e = acc.entry(s.file.clone()).or_insert_with(|| {
            seen.push(s.file.clone());
            (0.0, 0, 0)
        });
        e.0 += r;
        e.1 += 1;
        if r <= 1e-12 {
            e.2 += 1;
        }
    }
    let total = py_sum(seen.iter().map(|f| acc[f.as_str()].0));
    let total = if total == 0.0 { 1.0 } else { total };
    let mut rows: Vec<FileMass> = seen
        .into_iter()
        .map(|file| {
            let (mass, symbols, frios) = acc[&file];
            FileMass {
                pct: 100.0 * mass / total,
                file,
                mass,
                symbols,
                frios,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        b.mass
            .partial_cmp(&a.mass)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.file.cmp(&b.file))
    });
    rows
}

/// How uneven the split is: files needed to reach 50% / 80% of the mass.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Concentration {
    pub archivos_50pct: Option<usize>,
    pub archivos_80pct: Option<usize>,
    pub total: usize,
}

pub fn concentration(rows: &[FileMass]) -> Concentration {
    let mut acumulado = 0.0f64;
    let mut mitad: Option<usize> = None;
    let mut ochenta: Option<usize> = None;
    for (i, f) in rows.iter().enumerate() {
        let i = i + 1;
        acumulado += f.pct;
        if mitad.is_none() && acumulado >= 50.0 {
            mitad = Some(i);
        }
        if ochenta.is_none() && acumulado >= 80.0 {
            ochenta = Some(i);
            break;
        }
    }
    Concentration {
        archivos_50pct: mitad,
        archivos_80pct: ochenta,
        total: rows.len(),
    }
}

/// One `by_module` row: mass per line of work.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModuleMass {
    pub module: String,
    pub pct: f64,
    pub symbols: usize,
    pub files: usize,
    pub frios: usize,
    pub area: String,
}

/// Aggregates mass per LINE OF WORK (`cfg.module_of`): a module lives in
/// several directories at once. `area` is the area of the module's first
/// file in sorted order, as Python takes it.
pub fn by_module(graph: &Graph, cfg: &ProjectConfig, rank: &BTreeMap<String, f64>) -> Vec<ModuleMass> {
    #[derive(Default)]
    struct Acc {
        mass: f64,
        symbols: usize,
        arch: BTreeSet<String>,
        frios: usize,
    }
    let mut seen: Vec<String> = Vec::new();
    let mut acc: BTreeMap<String, Acc> = BTreeMap::new();
    for s in &graph.symbols {
        let Some(&r) = rank.get(&s.id) else { continue };
        let m = cfg.module_of(&s.file);
        let e = acc.entry(m.clone()).or_insert_with(|| {
            seen.push(m);
            Acc::default()
        });
        e.mass += r;
        e.symbols += 1;
        e.arch.insert(s.file.clone());
        if r <= 1e-12 {
            e.frios += 1;
        }
    }
    let total = py_sum(seen.iter().map(|m| acc[m.as_str()].mass));
    let total = if total == 0.0 { 1.0 } else { total };
    let mut rows: Vec<ModuleMass> = seen
        .into_iter()
        .map(|module| {
            let e = &acc[&module];
            let first = e.arch.iter().next().map(String::as_str).unwrap_or("");
            ModuleMass {
                pct: 100.0 * e.mass / total,
                files: e.arch.len(),
                area: cfg.area_of(first).to_owned(),
                module,
                symbols: e.symbols,
                frios: e.frios,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        b.pct
            .partial_cmp(&a.pct)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.module.cmp(&b.module))
    });
    rows
}

/// One `deletion_risk` row. `risk` measures impact if the verdict is
/// wrong, not the probability that it is; it only orders the candidates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeletionRisk {
    pub name: String,
    pub kind: String,
    pub loc: String,
    pub file: String,
    pub surroundings: f64,
    pub outgoing: f64,
    pub dead_frac: f64,
    pub surroundings_n: f64,
    pub outgoing_n: f64,
    pub risk: f64,
}

/// Orders dead candidates from SAFEST to RISKIEST to delete, combining
/// live mass around the symbol with mass of what it invokes (both
/// normalised to [0, 1]). `dead` keeps the caller's order; the final sort
/// by `risk` is stable, as Python's.
pub fn deletion_risk(
    graph: &Graph,
    dead: &[String],
    rank: &BTreeMap<String, f64>,
) -> Vec<DeletionRisk> {
    // Python sums the rank dict (node order); here that is the export's
    // symbol order, restricted to ids that carry mass.
    let total = py_sum(
        graph
            .symbols
            .iter()
            .filter_map(|s| rank.get(&s.id).copied()),
    );
    let total = if total == 0.0 { 1.0 } else { total };

    let dead_set: BTreeSet<&str> = dead.iter().map(String::as_str).collect();
    let mut live_mass: BTreeMap<String, f64> = BTreeMap::new();
    let mut alive: BTreeMap<String, usize> = BTreeMap::new();
    let mut todos: BTreeMap<String, usize> = BTreeMap::new();
    for s in &graph.symbols {
        *todos.entry(s.file.clone()).or_default() += 1;
        if !dead_set.contains(s.id.as_str()) {
            *alive.entry(s.file.clone()).or_default() += 1;
            *live_mass.entry(s.file.clone()).or_default() += rank.get(&s.id).copied().unwrap_or(0.0);
        }
    }

    let mut rows: Vec<DeletionRisk> = Vec::new();
    let sym_idx = graph.index();
    for sid in dead {
        let Some(s) = sym_idx.get(sid) else { continue };
        let file_todos = todos.get(&s.file).copied().unwrap_or(0);
        let file_alive = alive.get(&s.file).copied().unwrap_or(0);
        let outgoing_sum = graph
            .edges
            .get(sid)
            .map(|targets| py_sum(targets.iter().map(|t| rank.get(t).copied().unwrap_or(0.0))))
            .unwrap_or(0.0);
        rows.push(DeletionRisk {
            name: s.name.clone(),
            kind: s.kind.clone(),
            loc: s.loc(),
            file: s.file.clone(),
            surroundings: live_mass.get(&s.file).copied().unwrap_or(0.0) / total,
            outgoing: outgoing_sum / total,
            dead_frac: (file_todos - file_alive) as f64 / file_todos.max(1) as f64,
            surroundings_n: 0.0,
            outgoing_n: 0.0,
            risk: 0.0,
        });
    }
    let mx_sur = rows.iter().map(|r| r.surroundings).fold(0.0f64, f64::max);
    let mx_sur = if mx_sur == 0.0 { 1.0 } else { mx_sur };
    let mx_out = rows.iter().map(|r| r.outgoing).fold(0.0f64, f64::max);
    let mx_out = if mx_out == 0.0 { 1.0 } else { mx_out };
    for r in &mut rows {
        r.surroundings_n = r.surroundings / mx_sur;
        r.outgoing_n = r.outgoing / mx_out;
        let raw = 0.5 * r.surroundings_n * (1.0 - r.dead_frac) + 0.5 * r.outgoing_n;
        // Python `round(x, 4)`: round-half-even on the decimal value.
        r.risk = (raw * 10000.0).round_ties_even() / 10000.0;
    }
    rows.sort_by(|a, b| a.risk.partial_cmp(&b.risk).unwrap_or(Ordering::Equal));
    rows
}
