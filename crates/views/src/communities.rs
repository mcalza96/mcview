//! Communities — Markov clustering over the reference graph, mirror of
//! `views/communities.py` (T2 of T-RUST-05G).
//!
//! Same algorithm as Python: same inflation, same column prune
//! (`poda` + top-40 per column in `cluster`; threshold only in `_mcl_on`,
//! whose Python `top_k` argument is accepted but never used), same
//! column normalisation. T-RUST-05G2 adds the standard MCL prune
//! (threshold + top-k per column) as an opt-in `PodaMcl` step in
//! `_mcl_on` and as an override of the hardcoded prune in `cluster`,
//! both `None` by default so every existing caller is unchanged. The expansion (`M @ M`), the inflation power,
//! the column pruning and the column sums run in parallel with rayon
//! over independent units (see `views.rs`); each unit keeps a fixed
//! summation order, so 1-thread and multi-thread pools give the exact
//! same partition.
//!
//! Groups are `Vec<String>` in node order, sorted by descending size
//! (stable, as Python's `sorted(..., key=len, reverse=True)`).

use crate::config::ProjectConfig;
use crate::graph::Graph;
use crate::views::{
    matmat_post_csc, matrix_bit_eq, normalize_csc, prune_column, round_ndigits, Column, CsrMatrix,
};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

fn idx_of(nodes: &[String]) -> BTreeMap<String, usize> {
    nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.clone(), i))
        .collect()
}

fn row_sums(a: &CsrMatrix) -> Vec<f64> {
    (0..a.nrows).map(|r| a.row(r).1.iter().sum()).collect()
}

// ------------------------------------------------------------------ nodes

/// `communities.py:nodes_of` with explicit knobs (defaults in `nodes_of`).
pub fn nodes_of_with(
    graph: &Graph,
    cfg: &ProjectConfig,
    solo_producto: bool,
    solo_nucleo: bool,
    quitar_hubs: f64,
) -> Vec<String> {
    let mut nodes: Vec<String> = graph
        .symbols
        .iter()
        .filter(|s| {
            (!solo_producto || cfg.is_product(&s.file))
                && (!solo_nucleo || cfg.area_of(&s.file) == "core")
        })
        .map(|s| s.id.clone())
        .collect();
    remove_hubs(graph, &mut nodes, quitar_hubs);
    nodes
}

/// Default `nodes_of`: product core symbols minus the top 1% hubs.
pub fn nodes_of(graph: &Graph, cfg: &ProjectConfig) -> Vec<String> {
    nodes_of_with(graph, cfg, true, true, 0.01)
}

fn remove_hubs(graph: &Graph, nodes: &mut Vec<String>, quitar_hubs: f64) {
    if quitar_hubs != 0.0 {
        let mut grado: BTreeMap<String, f64> = BTreeMap::new();
        for w in &graph.weights {
            *grado.entry(w.origin.clone()).or_insert(0.0) += w.weight;
            *grado.entry(w.target.clone()).or_insert(0.0) += w.weight;
        }
        // Stable sort by descending degree: ties keep node order.
        let mut ranking: Vec<usize> = (0..nodes.len()).collect();
        ranking.sort_by(|&a, &b| {
            let ga = grado.get(&nodes[a]).copied().unwrap_or(0.0);
            let gb = grado.get(&nodes[b]).copied().unwrap_or(0.0);
            gb.partial_cmp(&ga).unwrap_or(Ordering::Equal)
        });
        let corte = ((nodes.len() as f64 * quitar_hubs) as usize).max(1);
        let hubs: BTreeSet<String> = ranking
            .iter()
            .take(corte)
            .map(|&i| nodes[i].clone())
            .collect();
        nodes.retain(|n| !hubs.contains(n));
    }
}

// --------------------------------------------------------------- matrices

/// `communities.py:adjacency`: STRUCTURAL view, symmetrised, self-loops
/// skipped. Built through the float32 construction point.
pub fn adjacency(graph: &Graph, nodes: &[String]) -> CsrMatrix {
    let idx = idx_of(nodes);
    let mut triplets = Vec::new();
    for w in &graph.weights {
        let (Some(&i), Some(&j)) = (idx.get(&w.origin), idx.get(&w.target)) else {
            continue;
        };
        if i == j {
            continue;
        }
        triplets.push((i, j, w.weight));
        triplets.push((j, i, w.weight));
    }
    CsrMatrix::from_triplets_f32(nodes.len(), nodes.len(), &triplets)
}

/// `communities.py:_matrix`: symmetric adjacency of the product core
/// (no hub removal, self-loops skipped). Returns `(nodes, idx, A)`.
/// (Named `matrix`; `_matrix` is not a Rust identifier worth keeping.)
pub fn matrix(
    graph: &Graph,
    cfg: &ProjectConfig,
) -> (Vec<String>, BTreeMap<String, usize>, CsrMatrix) {
    let nodes: Vec<String> = graph
        .symbols
        .iter()
        .filter(|s| cfg.is_product(&s.file) && cfg.area_of(&s.file) == "core")
        .map(|s| s.id.clone())
        .collect();
    let idx = idx_of(&nodes);
    let mut triplets = Vec::new();
    for w in &graph.weights {
        let (Some(&i), Some(&j)) = (idx.get(&w.origin), idx.get(&w.target)) else {
            continue;
        };
        if i == j {
            continue;
        }
        triplets.push((i, j, w.weight));
        triplets.push((j, i, w.weight));
    }
    let a = CsrMatrix::from_triplets_f32(nodes.len(), nodes.len(), &triplets);
    (nodes, idx, a)
}

// ------------------------------------------------------------- modularity

/// `communities.py:modularity` (Newman's Q) over a CSR adjacency.
/// Groups with fewer than 2 known symbols contribute nothing.
pub fn modularity(particion: &[Vec<String>], idx: &BTreeMap<String, usize>, a: &CsrMatrix) -> f64 {
    let m2: f64 = a.data.iter().sum();
    if m2 == 0.0 {
        return 0.0;
    }
    let k = row_sums(a);
    let mut q = 0.0f64;
    for grupo in particion {
        let ii: Vec<usize> = grupo.iter().filter_map(|s| idx.get(s).copied()).collect();
        if ii.len() < 2 {
            continue;
        }
        let in_group: BTreeSet<usize> = ii.iter().copied().collect();
        let mut internal = 0.0f64;
        for &r in &ii {
            let (cols, vals) = a.row(r);
            for (pos, &c) in cols.iter().enumerate() {
                if in_group.contains(&(c as usize)) {
                    internal += vals[pos];
                }
            }
        }
        let deg: f64 = ii.iter().map(|&r| k[r]).sum();
        let t = deg / m2;
        q += internal / m2 - t * t;
    }
    q
}

// --------------------------------------------------------------------- MCL

/// Options of `communities.py:cluster` (Python defaults).
///
/// `poda_mcl` (T-RUST-05G2) overrides the hardcoded prune of T-RUST-05G
/// (`poda` + top-40 per column) with the standard MCL prune
/// (`umbral` + top-`top_k` per column). `None` keeps the T-RUST-05G
/// behaviour exactly, and it is the default so no caller changes.
#[derive(Clone, Debug, PartialEq)]
pub struct ClusterOptions {
    pub inflation: f64,
    pub iteraciones: usize,
    pub poda: f64,
    pub poda_mcl: Option<PodaMcl>,
    pub solo_producto: bool,
    pub solo_nucleo: bool,
    pub quitar_hubs: f64,
}

impl Default for ClusterOptions {
    fn default() -> Self {
        ClusterOptions {
            inflation: 1.8,
            iteraciones: 24,
            poda: 1e-5,
            poda_mcl: None,
            solo_producto: true,
            solo_nucleo: true,
            quitar_hubs: 0.01,
        }
    }
}

/// Optional standard MCL prune (T-RUST-05G2): after inflation, drop
/// entries below `umbral` and keep the top-`top_k` per column (ties at
/// the cut survive, as in `prune_columns`). Every option holding one is
/// `None` by default, so the T-RUST-05G behaviour is unchanged unless
/// the caller opts in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PodaMcl {
    pub umbral: f64,
    pub top_k: usize,
}

/// Groups from converged MCL columns: each column votes for its argmax
/// row (first maximum, ascending row). Group order is owner first-seen,
/// then a stable sort by descending size.
fn groups_from_columns(csc: &CsrMatrix, nodes: &[String]) -> Vec<Vec<String>> {
    let mut groups: Vec<Vec<String>> = Vec::new();
    let mut pos_of: BTreeMap<usize, usize> = BTreeMap::new();
    for j in 0..csc.nrows {
        let (rows_idx, vals) = csc.row(j);
        if rows_idx.is_empty() {
            continue;
        }
        let mut best = 0usize;
        for p in 1..rows_idx.len() {
            if vals[p] > vals[best] {
                best = p;
            }
        }
        let owner = rows_idx[best] as usize;
        let pos = match pos_of.get(&owner) {
            Some(&p) => p,
            None => {
                let p = groups.len();
                pos_of.insert(owner, p);
                groups.push(Vec::new());
                p
            }
        };
        groups[pos].push(nodes[j].clone());
    }
    groups.sort_by(|a, b| b.len().cmp(&a.len()));
    groups
}

/// MCL steps on the CSC of the matrix: one product with `post` (inflation
/// + prune), then column normalisation. Stops early when an iterate is
/// bit-identical to the previous one: the step is a deterministic
/// function of the matrix, so every further iteration would repeat it.
/// Returns the result and the steps actually run.
fn mcl_iterate(
    mut csc: CsrMatrix,
    iteraciones: usize,
    post: impl Fn(&mut Column) + Sync,
) -> (CsrMatrix, usize) {
    for hechas in 0..iteraciones {
        let cols = matmat_post_csc(&csc, &post);
        // Rows of the result are the product's columns: the CSC of the next
        // matrix (not the matrix itself), so the next product reads it the
        // same way.
        let mut next = CsrMatrix::from_rows(cols, csc.ncols);
        normalize_csc(&mut next);
        let converged = matrix_bit_eq(&next, &csc);
        csc = next;
        if converged {
            return (csc, hechas + 1);
        }
    }
    (csc, iteraciones)
}

/// `communities.py:cluster` with explicit options.
pub fn cluster_with(graph: &Graph, cfg: &ProjectConfig, opts: &ClusterOptions) -> Vec<Vec<String>> {
    match MclStart::new(graph, cfg, opts) {
        Some(start) => start.run(opts),
        None => Vec::new(),
    }
}

/// The part of `cluster_with` that does not depend on the inflation: the
/// node list (hub removal included) and the normalized start matrix.
/// `sweep_k` builds it once and runs each inflation from it; a run from
/// here does the same operations in the same order as before, so the
/// partition is unchanged.
struct MclStart {
    nodes: Vec<String>,
    m0: CsrMatrix,
}

impl MclStart {
    fn new(graph: &Graph, cfg: &ProjectConfig, opts: &ClusterOptions) -> Option<MclStart> {
        let nodes = nodes_of_with(
            graph,
            cfg,
            opts.solo_producto,
            opts.solo_nucleo,
            opts.quitar_hubs,
        );
        let n = nodes.len();
        if n == 0 {
            return None;
        }
        let idx = idx_of(&nodes);
        let mut triplets = Vec::new();
        for w in &graph.weights {
            let (Some(&i), Some(&j)) = (idx.get(&w.origin), idx.get(&w.target)) else {
                continue;
            };
            triplets.push((i, j, w.weight));
            triplets.push((j, i, w.weight));
        }
        let mut m0 = CsrMatrix::from_triplets_f32(n, n, &triplets).setdiag_row_max();
        m0.normalize_columns();
        Some(MclStart { nodes, m0 })
    }

    fn run(&self, opts: &ClusterOptions) -> Vec<Vec<String>> {
        let (poda, top_k) = match opts.poda_mcl {
            Some(p) => (p.umbral, p.top_k),
            None => (opts.poda, 40),
        };
        // Same product, inflation and prune as `matmat` + `inflate` +
        // `prune_columns`, column by column (bit-identical, see
        // `matmat_post_csc`). The state is the CSC of the matrix, so no
        // transpose is needed per iteration.
        let (csc, _) = mcl_iterate(self.m0.transpose(), opts.iteraciones, |col| {
            for (_, v) in col.iter_mut() {
                *v = v.powf(opts.inflation);
            }
            prune_column(col, poda, top_k);
        });
        groups_from_columns(&csc, &self.nodes)
    }
}

/// `communities.py:cluster` with Python defaults at `inflation`.
pub fn cluster(graph: &Graph, cfg: &ProjectConfig, inflation: f64) -> Vec<Vec<String>> {
    let mut opts = ClusterOptions::default();
    opts.inflation = inflation;
    cluster_with(graph, cfg, &opts)
}

/// `communities.py:_mcl_on` with explicit parameters. Python's `top_k`
/// argument is never used in its body (threshold pruning only); it is
/// kept here for signature parity and ignored, like upstream. Pass
/// `poda = None` for that exact behaviour, or `Some(PodaMcl)` for the
/// standard MCL prune (threshold + top-k per column) after inflation.
pub fn mcl_on_with_poda(
    a: &CsrMatrix,
    nodes: &[String],
    inflation: f64,
    iteraciones: usize,
    threshold: f64,
    poda: Option<PodaMcl>,
) -> Vec<Vec<String>> {
    mcl_on_run(a, nodes, inflation, iteraciones, threshold, poda).grupos
}

/// One `_mcl_on` run: the partition plus the converged matrix density
/// and the iteration counts (`iteraciones` is the requested count, kept
/// for output parity; `corridas` is how many actually ran before the
/// bit-identical early stop, at most `iteraciones`).
pub struct MclRun {
    pub grupos: Vec<Vec<String>>,
    pub nnz: usize,
    pub iteraciones: usize,
    pub corridas: usize,
}

/// `_mcl_on` with explicit parameters and run statistics for the
/// before/after measurement (T-RUST-05G2): same iterations, same
/// inflation, with (`Some`) or without (`None`) the standard prune.
pub fn mcl_on_run(
    a: &CsrMatrix,
    nodes: &[String],
    inflation: f64,
    iteraciones: usize,
    threshold: f64,
    poda: Option<PodaMcl>,
) -> MclRun {
    let mut csc = a.as_f32().setdiag_row_max().transpose();
    normalize_csc(&mut csc);
    let (csc, corridas) = mcl_iterate(csc, iteraciones, |col| {
        for (_, v) in col.iter_mut() {
            *v = v.powf(inflation);
        }
        match poda {
            Some(p) => prune_column(col, p.umbral, p.top_k),
            None => col.retain(|&(_, v)| v >= threshold),
        }
    });
    let nnz = csc.nnz();
    let grupos = groups_from_columns(&csc, nodes);
    MclRun {
        grupos,
        nnz,
        iteraciones,
        corridas,
    }
}

pub fn mcl_on_with(
    a: &CsrMatrix,
    nodes: &[String],
    inflation: f64,
    iteraciones: usize,
    threshold: f64,
    _top_k: usize,
) -> Vec<Vec<String>> {
    mcl_on_with_poda(a, nodes, inflation, iteraciones, threshold, None)
}

/// `_mcl_on` with Python defaults (20 iterations, threshold 1e-5).
pub fn mcl_on(a: &CsrMatrix, nodes: &[String], inflation: f64) -> Vec<Vec<String>> {
    mcl_on_with(a, nodes, inflation, 20, 1e-5, 30)
}

/// `mcl_on` for several inflations over one shared start (the start does
/// not depend on the inflation): same groups as one `mcl_on` per
/// inflation, without rebuilding the start each time.
pub fn mcl_on_all(a: &CsrMatrix, nodes: &[String], inflaciones: &[f64]) -> Vec<Vec<Vec<String>>> {
    let mut start = a.as_f32().setdiag_row_max().transpose();
    normalize_csc(&mut start);
    inflaciones
        .iter()
        .map(|&inflation| {
            let (csc, _) = mcl_iterate(start.clone(), 20, |col| {
                for (_, v) in col.iter_mut() {
                    *v = v.powf(inflation);
                }
                col.retain(|&(_, v)| v >= 1e-5);
            });
            groups_from_columns(&csc, nodes)
        })
        .collect()
}

// ----------------------------------------------------------- describe/contrast

/// `communities.py:describe` result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Describe {
    pub symbols: usize,
    pub files: usize,
    pub mass: f64,
    pub declarados: Vec<(String, usize)>,
    pub top_files: Vec<(String, usize)>,
}

/// Summarises a group by its files and dominant declared modules.
/// Ties break by name (as Python), so output is process-independent.
pub fn describe(
    graph: &Graph,
    cfg: &ProjectConfig,
    grupo: &[String],
    rank: Option<&BTreeMap<String, f64>>,
) -> Describe {
    let by_id: BTreeMap<&str, &crate::graph::Symbol> =
        graph.symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut arch: BTreeMap<String, usize> = BTreeMap::new();
    let mut mods: BTreeMap<String, usize> = BTreeMap::new();
    for sid in grupo {
        if let Some(s) = by_id.get(sid.as_str()) {
            *arch.entry(s.file.clone()).or_insert(0) += 1;
            *mods.entry(cfg.module_of(&s.file)).or_insert(0) += 1;
        }
    }
    let mass = match rank {
        Some(rank) => grupo
            .iter()
            .map(|sid| rank.get(sid).copied().unwrap_or(0.0))
            .sum(),
        None => 0.0,
    };
    let files = arch.len();
    let mut declarados: Vec<(String, usize)> = mods.into_iter().collect();
    declarados.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut top_files: Vec<(String, usize)> = arch.into_iter().collect();
    top_files.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top_files.truncate(4);
    Describe {
        symbols: grupo.len(),
        files,
        mass,
        declarados,
        top_files,
    }
}

/// One split declared module (`contrast` "partidos").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Partido {
    pub module: String,
    pub grupos: usize,
    pub symbols: usize,
    pub concentration: f64,
}

/// One group absorbing several declared modules (`contrast` "fundidos").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fundido {
    pub grupo: usize,
    pub modules: Vec<String>,
}

/// `communities.py:contrast` result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Contrast {
    pub partidos: Vec<Partido>,
    pub fundidos: Vec<Fundido>,
}

/// Declared-vs-discovered disagreement with explicit minima.
pub fn contrast_with(
    graph: &Graph,
    cfg: &ProjectConfig,
    grupos: &[Vec<String>],
    min_grupo: usize,
    min_symbols: usize,
) -> Contrast {
    let mut grupo_de: BTreeMap<String, usize> = BTreeMap::new();
    for (g, grupo) in grupos.iter().enumerate() {
        if grupo.len() < min_grupo {
            continue;
        }
        for sid in grupo {
            grupo_de.insert(sid.clone(), g);
        }
    }
    // reparto[module] = [(grupo, count)] in first-seen order; modules in
    // first-seen order over the symbol list, as Python's dicts.
    let mut mod_order: Vec<String> = Vec::new();
    let mut reparto: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
    for s in &graph.symbols {
        let Some(&g) = grupo_de.get(&s.id) else {
            continue;
        };
        let module = cfg.module_of(&s.file);
        if !reparto.contains_key(&module) {
            mod_order.push(module.clone());
            reparto.insert(module.clone(), Vec::new());
        }
        let gs = reparto.get_mut(&module).unwrap();
        match gs.iter_mut().find(|(gg, _)| *gg == g) {
            Some((_, c)) => *c += 1,
            None => gs.push((g, 1)),
        }
    }
    let mut partidos: Vec<Partido> = Vec::new();
    let mut fund_order: Vec<usize> = Vec::new();
    let mut fundidos_map: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for module in &mod_order {
        let gs = &reparto[module.as_str()];
        let total: usize = gs.iter().map(|&(_, c)| c).sum();
        if total < min_symbols {
            continue;
        }
        let principal = gs.iter().map(|&(_, c)| c).max().unwrap_or(0);
        // Dominant group: first entry attaining the max (Python `max`).
        let dominante = gs
            .iter()
            .find(|&&(_, c)| c == principal)
            .map(|&(g, _)| g)
            .unwrap_or(0);
        if (principal as f64) / (total as f64) < 0.5 {
            partidos.push(Partido {
                module: module.clone(),
                grupos: gs.len(),
                symbols: total,
                concentration: round_ndigits(principal as f64 / total as f64, 2),
            });
        }
        if !fundidos_map.contains_key(&dominante) {
            fund_order.push(dominante);
            fundidos_map.insert(dominante, Vec::new());
        }
        fundidos_map
            .get_mut(&dominante)
            .unwrap()
            .push(module.clone());
    }
    partidos.sort_by(|a, b| {
        a.concentration
            .partial_cmp(&b.concentration)
            .unwrap_or(Ordering::Equal)
    });
    let fundidos = fund_order
        .into_iter()
        .filter_map(|g| {
            let modules = fundidos_map.remove(&g)?;
            if modules.len() > 1 {
                Some(Fundido { grupo: g, modules })
            } else {
                None
            }
        })
        .collect();
    Contrast { partidos, fundidos }
}

/// `communities.py:contrast` with Python defaults (5 / 20).
pub fn contrast(graph: &Graph, cfg: &ProjectConfig, grupos: &[Vec<String>]) -> Contrast {
    contrast_with(graph, cfg, grupos, 5, 20)
}

// ------------------------------------------------------------------ sweep

/// One `sweep_k` row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SweepRow {
    pub inflation: f64,
    pub k: usize,
    #[serde(rename = "Q")]
    pub q: f64,
}

/// The declared partition entry of `sweep_k`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeclaredRow {
    pub k: usize,
    #[serde(rename = "Q")]
    pub q: f64,
}

/// `communities.py:sweep_k` result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SweepK {
    pub symbols: usize,
    pub barrido: Vec<SweepRow>,
    pub declarada: DeclaredRow,
    pub optima: SweepRow,
}

/// Natural-k sweep with explicit inflations. Both partitions are scored
/// over the same graph (the one MCL saw: `nodes_of` adjacency).
pub fn sweep_k_with(graph: &Graph, cfg: &ProjectConfig, inflaciones: &[f64]) -> SweepK {
    let nodes = nodes_of(graph, cfg);
    let idx = idx_of(&nodes);
    let a = adjacency(graph, &nodes);
    let mut rows: Vec<SweepRow> = Vec::new();
    // `cluster(graph, cfg, infl)` per inflation, with the shared start
    // (nodes, normalized matrix) built once.
    let base = ClusterOptions::default();
    let start = MclStart::new(graph, cfg, &base);
    for &infl in inflaciones {
        let mut opts = base.clone();
        opts.inflation = infl;
        let grupos = match &start {
            Some(st) => st.run(&opts),
            None => Vec::new(),
        };
        rows.push(SweepRow {
            inflation: infl,
            k: grupos.iter().filter(|g| g.len() >= 5).count(),
            q: round_ndigits(modularity(&grupos, &idx, &a), 3),
        });
    }
    let mut decl_order: Vec<String> = Vec::new();
    let mut decl: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for s in &graph.symbols {
        if idx.contains_key(&s.id) {
            let module = cfg.module_of(&s.file);
            if !decl.contains_key(&module) {
                decl_order.push(module.clone());
                decl.insert(module.clone(), Vec::new());
            }
            decl.get_mut(&module).unwrap().push(s.id.clone());
        }
    }
    let decl_groups: Vec<Vec<String>> = decl_order.iter().map(|m| decl[m].clone()).collect();
    let declarada = DeclaredRow {
        k: decl_groups.len(),
        q: round_ndigits(modularity(&decl_groups, &idx, &a), 3),
    };
    // Python `max` returns the first row attaining the maximum Q
    // (Rust's `Iterator::max_by` would return the last, so fold manually).
    let optima = rows
        .iter()
        .fold(None::<&SweepRow>, |best, row| match best {
            Some(b) if row.q <= b.q => Some(b),
            _ => Some(row),
        })
        .cloned()
        .unwrap_or(SweepRow {
            inflation: 0.0,
            k: 0,
            q: declarada.q,
        });
    SweepK {
        symbols: nodes.len(),
        barrido: rows,
        declarada,
        optima,
    }
}

/// `sweep_k` with Python's default inflations.
pub fn sweep_k(graph: &Graph, cfg: &ProjectConfig) -> SweepK {
    sweep_k_with(graph, cfg, &[1.15, 1.2, 1.25, 1.3, 1.4, 1.6, 1.8, 2.0, 2.5])
}

// ----------------------------------------------------- submodules / merges

/// One `submodules` row. `inflation` is `None` when no inflation beat the
/// initial `{"Q_int": 0.0, "k_sub": 1}` (Python omits the key then).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SubmoduleRow {
    pub module: String,
    pub symbols: usize,
    pub cohesion: f64,
    pub transversal: bool,
    #[serde(rename = "Q_int")]
    pub q_int: f64,
    pub k_sub: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inflation: Option<f64>,
}

/// `communities.py:submodules` with explicit parameters.
pub fn submodules_with(
    graph: &Graph,
    cfg: &ProjectConfig,
    crosscutting: &[String],
    inflaciones: &[f64],
    min_symbols: usize,
) -> Vec<SubmoduleRow> {
    let sym_idx = graph.index();
    let (nodes, idx, a) = matrix(graph, cfg);
    let krows = row_sums(&a);
    let mut mod_order: Vec<String> = Vec::new();
    let mut porm: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for sid in &nodes {
        let sym = sym_idx.get(sid).expect("matrix node is a symbol");
        let module = cfg.module_of(&sym.file);
        if !porm.contains_key(&module) {
            mod_order.push(module.clone());
            porm.insert(module.clone(), Vec::new());
        }
        porm.get_mut(&module).unwrap().push(sid.clone());
    }
    let mut out: Vec<SubmoduleRow> = Vec::new();
    for module in &mod_order {
        let miembros = &porm[module.as_str()];
        if miembros.len() < min_symbols {
            continue;
        }
        let ii: Vec<usize> = miembros.iter().map(|s| idx[s]).collect();
        let sub_idx: BTreeMap<usize, usize> = ii
            .iter()
            .copied()
            .enumerate()
            .map(|(n, o)| (o, n))
            .collect();
        let sub = a.submatrix(&ii, &sub_idx);
        let internal: f64 = sub.data.iter().sum();
        if internal == 0.0 {
            continue;
        }
        let sub_idx_names: BTreeMap<String, usize> = miembros
            .iter()
            .enumerate()
            .map(|(n, s)| (s.clone(), n))
            .collect();
        let mut best_q = 0.0f64;
        let mut best = SubmoduleRow {
            module: module.clone(),
            symbols: miembros.len(),
            cohesion: 0.0,
            transversal: crosscutting.iter().any(|c| c == module),
            q_int: 0.0,
            k_sub: 1,
            inflation: None,
        };
        for &infl in inflaciones {
            let parts = mcl_on(&sub, miembros, infl);
            let q = modularity(&parts, &sub_idx_names, &sub);
            let k = parts.iter().filter(|g| g.len() >= 4).count();
            // Python compares raw q against the *rounded* stored Q_int.
            if q > best_q {
                best_q = round_ndigits(q, 3);
                best.q_int = best_q;
                best.k_sub = k;
                best.inflation = Some(infl);
            }
        }
        let total: f64 = ii.iter().map(|&r| krows[r]).sum();
        let cohesion = if total != 0.0 { internal / total } else { 0.0 };
        best.cohesion = round_ndigits(cohesion, 3);
        out.push(best);
    }
    out.sort_by(|a, b| b.q_int.partial_cmp(&a.q_int).unwrap_or(Ordering::Equal));
    out
}

/// `communities.py:submodules` with Python defaults.
pub fn submodules(
    graph: &Graph,
    cfg: &ProjectConfig,
    crosscutting: &[String],
) -> Vec<SubmoduleRow> {
    submodules_with(graph, cfg, crosscutting, &[1.2, 1.4, 1.7, 2.0], 25)
}

/// One `merges` row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MergeRow {
    pub a: String,
    pub b: String,
    #[serde(rename = "delta_Q")]
    pub delta_q: f64,
}

/// `communities.py:merges` with explicit minimum module size.
pub fn merges_with(graph: &Graph, cfg: &ProjectConfig, min_symbols: usize) -> Vec<MergeRow> {
    let sym_idx = graph.index();
    let (nodes, idx, a) = matrix(graph, cfg);
    let m2: f64 = a.data.iter().sum();
    if m2 == 0.0 {
        return Vec::new();
    }
    let k = row_sums(&a);
    let mut mod_order: Vec<String> = Vec::new();
    let mut porm: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for sid in &nodes {
        let sym = sym_idx.get(sid).expect("matrix node is a symbol");
        let module = cfg.module_of(&sym.file);
        if !porm.contains_key(&module) {
            mod_order.push(module.clone());
            porm.insert(module.clone(), Vec::new());
        }
        porm.get_mut(&module).unwrap().push(idx[sid]);
    }
    let mods: Vec<(&String, &Vec<usize>)> = mod_order
        .iter()
        .filter(|m| porm[*m].len() >= min_symbols)
        .map(|m| (m, &porm[m.as_str()]))
        .collect();
    let mut pairs: Vec<MergeRow> = Vec::new();
    for x in 0..mods.len() {
        for y in (x + 1)..mods.len() {
            let (ma, ia) = mods[x];
            let (mb, ib) = mods[y];
            let in_b: BTreeSet<usize> = ib.iter().copied().collect();
            let mut between = 0.0f64;
            for &r in ia {
                let (cols, vals) = a.row(r);
                for (pos, &c) in cols.iter().enumerate() {
                    if in_b.contains(&(c as usize)) {
                        between += vals[pos];
                    }
                }
            }
            if between == 0.0 {
                continue;
            }
            let ka: f64 = ia.iter().map(|&r| k[r]).sum();
            let kb: f64 = ib.iter().map(|&r| k[r]).sum();
            let dq = 2.0 * between / m2 - 2.0 * (ka / m2) * (kb / m2);
            pairs.push(MergeRow {
                a: ma.clone(),
                b: mb.clone(),
                delta_q: round_ndigits(dq, 4),
            });
        }
    }
    pairs.sort_by(|a, b| b.delta_q.partial_cmp(&a.delta_q).unwrap_or(Ordering::Equal));
    pairs
}

/// `communities.py:merges` with Python's default minimum (15).
pub fn merges(graph: &Graph, cfg: &ProjectConfig) -> Vec<MergeRow> {
    merges_with(graph, cfg, 15)
}

// ------------------------------------------------------------------ islands

/// One `islands` row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IslandRow {
    pub file: String,
    pub symbols: usize,
    pub cohesion: f64,
    pub mayor_pct: f64,
    pub islands: usize,
    pub verdict: String,
    pub cortes: Vec<Vec<String>>,
}

/// `communities.py:islands` with explicit minimum file size.
pub fn islands_with(graph: &Graph, cfg: &ProjectConfig, min_symbols: usize) -> Vec<IslandRow> {
    let sym_idx = graph.index();
    let (nodes, idx, a) = matrix(graph, cfg);
    let krows = row_sums(&a);
    let mut file_order: Vec<String> = Vec::new();
    let mut por_arch: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for sid in &nodes {
        let sym = sym_idx.get(sid).expect("matrix node is a symbol");
        if !por_arch.contains_key(&sym.file) {
            file_order.push(sym.file.clone());
            por_arch.insert(sym.file.clone(), Vec::new());
        }
        por_arch.get_mut(&sym.file).unwrap().push(sid.clone());
    }
    let mut out: Vec<IslandRow> = Vec::new();
    for file in &file_order {
        let ms = &por_arch[file.as_str()];
        if ms.len() < min_symbols {
            continue;
        }
        let ii: Vec<usize> = ms.iter().map(|s| idx[s]).collect();
        let sub_idx: BTreeMap<usize, usize> = ii
            .iter()
            .copied()
            .enumerate()
            .map(|(n, o)| (o, n))
            .collect();
        let sub = a.submatrix(&ii, &sub_idx);
        let internal: f64 = sub.data.iter().sum();
        let total: f64 = ii.iter().map(|&r| krows[r]).sum();
        let n = ms.len();
        let mut ady: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
        for x in 0..n {
            for y in (x + 1)..n {
                if sub.get(x, y) > 0.0 {
                    ady[x].insert(y);
                    ady[y].insert(x);
                }
            }
        }
        let mut seen = vec![false; n];
        let mut comps: Vec<Vec<usize>> = Vec::new();
        for start in 0..n {
            if seen[start] {
                continue;
            }
            let mut comp: Vec<usize> = Vec::new();
            let mut queue: VecDeque<usize> = VecDeque::new();
            seen[start] = true;
            queue.push_back(start);
            while let Some(x) = queue.pop_front() {
                comp.push(x);
                for &y in &ady[x] {
                    if !seen[y] {
                        seen[y] = true;
                        queue.push_back(y);
                    }
                }
            }
            comps.push(comp);
        }
        comps.sort_by(|a, b| b.len().cmp(&a.len()));
        let mayor = comps[0].len() as f64 / n as f64;
        let coh = if total != 0.0 { internal / total } else { 0.0 };
        let n_islands = comps.iter().filter(|c| c.len() >= 2).count();
        let verdict = if mayor >= 0.60 {
            "one big thing — do not split".to_string()
        } else if coh < 0.15 {
            "NOT cohesive — rethink it, do not split".to_string()
        } else if n_islands >= 3 {
            format!("SPLIT along the islands ({n_islands})")
        } else {
            "no clear signal".to_string()
        };
        let cortes: Vec<Vec<String>> = comps
            .iter()
            .filter(|c| c.len() >= 2)
            .map(|c| {
                let mut names: Vec<String> = c
                    .iter()
                    .map(|&i| sym_idx.get(&ms[i]).expect("island symbol").name.clone())
                    .collect();
                names.sort();
                names
            })
            .collect();
        out.push(IslandRow {
            file: file.clone(),
            symbols: n,
            cohesion: round_ndigits(coh, 2),
            mayor_pct: round_ndigits(mayor, 2),
            islands: n_islands,
            verdict,
            cortes,
        });
    }
    fn rank(verdict: &str) -> usize {
        if verdict.starts_with("SPLIT") {
            0
        } else if verdict.starts_with("NOT cohesive") {
            1
        } else if verdict.starts_with("no clear") {
            2
        } else {
            3
        }
    }
    out.sort_by(|a, b| {
        rank(&a.verdict).cmp(&rank(&b.verdict)).then_with(|| {
            a.mayor_pct
                .partial_cmp(&b.mayor_pct)
                .unwrap_or(Ordering::Equal)
        })
    });
    out
}

/// `communities.py:islands` with Python's default minimum (10).
pub fn islands(graph: &Graph, cfg: &ProjectConfig) -> Vec<IslandRow> {
    islands_with(graph, cfg, 10)
}
