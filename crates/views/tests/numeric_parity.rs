//! Parity tests for the numeric views (T-RUST-05G): lexical/evolution
//! similarities, combine/prune/purity/NMI, and the MCL communities.
//!
//! Provenance: instantáneas de mcview; se regeneran con
//! `MCVIEW_BLESS=1 cargo test -p mcview-views --test numeric_parity`; todo cambio se
//! revisa en el diff del PR.
//!
//! Float parsing caveat (same as `heatmap_parity.rs`): serde_json's
//! decimal-to-f64 parse can differ by 1 ulp from a correctly rounded
//! parse. Weights are patched with the std parser; the exact `combine`
//! comparison re-parses the combine section's value literals with the
//! std parser. Values that originated as Python float32 are compared
//! after a cast through `f32`, which recovers the exact widened value.

use mcview_views::communities::{
    adjacency, cluster, contrast, describe, islands, matrix, mcl_on, merges, modularity, nodes_of,
    submodules, sweep_k, Contrast, Describe, IslandRow, MergeRow, SubmoduleRow, SweepK,
};
use mcview_views::graph::Graph;
use mcview_views::views::{
    combine, docs_tokens, evolution_view, lexical_view_docs, nmi, prune_rows, source_words,
    subtokens, CsrMatrix,
};
use mcview_golden::Golden;
use mcview_views::{pagerank, ProjectConfig};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Instant;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn exact_floats(text: &str, key: &str) -> Vec<f64> {
    let pat = format!("\"{key}\": ");
    text.split(&pat)
        .skip(1)
        .map(|part| {
            let lit: String = part
                .chars()
                .take_while(|c| {
                    c.is_ascii_digit() || *c == '.' || *c == '-' || *c == 'e' || *c == '+'
                })
                .collect();
            lit.parse::<f64>()
                .unwrap_or_else(|e| panic!("float literal for {key}: {lit:?}: {e}"))
        })
        .collect()
}

fn graph() -> Graph {
    let path = repo_root().join("crates/facts/tests/golden/graph.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing golden {}: {e}", path.display()));
    let mut g: Graph =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("graph.json deserialize: {e}"));
    let weights = exact_floats(&text, "weight");
    assert_eq!(weights.len(), g.weights.len(), "weight literals vs weights");
    for (entry, w) in g.weights.iter_mut().zip(weights) {
        entry.weight = w;
    }
    g
}

#[derive(Deserialize, Serialize)]
struct MatrixOracle {
    n: usize,
    #[allow(dead_code)]
    ncols: usize,
    #[allow(dead_code)]
    dtype: String,
    nnz: usize,
    entries: Vec<(usize, usize, f64)>,
}

#[derive(Deserialize, Serialize)]
struct ModularityPair {
    matrix: f64,
    sweep: f64,
}

#[derive(Deserialize, Serialize)]
struct CombinedMcl {
    groups: Vec<Vec<String>>,
    #[allow(dead_code)]
    purity: f64,
    nmi: f64,
}

#[derive(Deserialize, Serialize)]
struct NumericOracle {
    config: ProjectConfig,
    root_rel: String,
    nodes: Vec<String>,
    docs_tokens: Vec<Vec<String>>,
    lexical: MatrixOracle,
    evolution: MatrixOracle,
    adjacency: MatrixOracle,
    combine: MatrixOracle,
    cluster: BTreeMap<String, Vec<Vec<String>>>,
    sweep_k: SweepK,
    modularity_cluster_1p4: ModularityPair,
    submodules: Vec<SubmoduleRow>,
    merges: Vec<MergeRow>,
    islands: Vec<IslandRow>,
    contrast_1p4: Contrast,
    describe_1p4_ge6: Vec<Describe>,
    #[allow(dead_code)]
    purity_1p4: f64,
    nmi_1p4: f64,
    combined_mcl_1p4: CombinedMcl,
}

fn numeric_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/numeric/numeric.json")
}

fn oracle_text() -> String {
    let path = numeric_path();
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing oracle {}: {e}", path.display()))
}

fn oracle() -> Golden<NumericOracle> {
    Golden::open(numeric_path())
}

fn git_log() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/numeric/git_log.txt");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing git log {}: {e}", path.display()))
}

fn entries_of(mat: &CsrMatrix) -> Vec<(usize, usize, f64)> {
    let mut out = Vec::with_capacity(mat.nnz());
    for r in 0..mat.nrows {
        let (cols, vals) = mat.row(r);
        for (pos, &c) in cols.iter().enumerate() {
            out.push((r, c, vals[pos]));
        }
    }
    out
}

fn matrix_from(entries: &[(usize, usize, f64)], n: usize, through_f32: bool) -> CsrMatrix {
    if through_f32 {
        CsrMatrix::from_triplets_f32(n, n, entries)
    } else {
        CsrMatrix::from_triplets(n, n, entries)
    }
}

/// Support equality plus max relative deviation. Returns (max_rel, argmax).
fn compare_support_values(
    label: &str,
    rust: &[(usize, usize, f64)],
    oracle: &[(usize, usize, f64)],
) -> (f64, (usize, usize)) {
    let rust_support: BTreeSet<(usize, usize)> = rust.iter().map(|&(r, c, _)| (r, c)).collect();
    let oracle_support: BTreeSet<(usize, usize)> = oracle.iter().map(|&(r, c, _)| (r, c)).collect();
    assert_eq!(
        rust_support.len(),
        oracle_support.len(),
        "{label}: support sizes differ ({} vs {})",
        rust_support.len(),
        oracle_support.len()
    );
    assert!(
        rust_support == oracle_support,
        "{label}: support differs (only rust: {:?}, only oracle: {:?})",
        rust_support
            .difference(&oracle_support)
            .take(5)
            .collect::<Vec<_>>(),
        oracle_support
            .difference(&rust_support)
            .take(5)
            .collect::<Vec<_>>()
    );
    let oracle_map: BTreeMap<(usize, usize), f64> =
        oracle.iter().map(|&(r, c, v)| ((r, c), v)).collect();
    let (mut max_rel, mut argmax) = (0.0f64, (0usize, 0usize));
    for &(r, c, v) in rust {
        let expected = oracle_map[&(r, c)];
        let rel = if expected == 0.0 {
            (v - expected).abs()
        } else {
            (v - expected).abs() / expected.abs()
        };
        if rel > max_rel {
            max_rel = rel;
            argmax = (r, c);
        }
    }
    (max_rel, argmax)
}

/// Exact pull of the combine section's value literals (cells 3, 6, 9, ...
/// of its entries), correctly rounded via the std parser. Order-independent:
/// the golden is a sorted-keys dump (T-RUST-03C), so no sister section may be
/// assumed to follow `combine`; the entries array is bracket-matched.
fn combine_exact_values(text: &str, nnz: usize) -> Vec<f64> {
    let start = text.find("\"combine\":").expect("combine section");
    let seg = &text[start..];
    let entries_at = seg.find("\"entries\":").expect("combine entries");
    let body = &seg[entries_at..];
    // El array exterior de entries: del primer `[` a su `]` gemelo.
    let open = body.find('[').expect("entries array");
    let chars: Vec<char> = body.chars().collect();
    let mut depth = 0usize;
    let mut close = open;
    for (i, &c) in chars.iter().enumerate().skip(open) {
        if c == '[' {
            depth += 1;
        } else if c == ']' {
            depth -= 1;
            if depth == 0 {
                close = i;
                break;
            }
        }
    }
    assert!(depth == 0, "entries array brackets balance");
    let array: String = chars[open..=close].iter().collect();
    let bytes: Vec<char> = array.chars().collect();
    let mut tokens: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_ascii_digit() || c == '-' {
            let begin = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_digit() || matches!(bytes[i], '.' | 'e' | 'E' | '+' | '-'))
            {
                i += 1;
            }
            tokens.push(bytes[begin..i].iter().collect());
        } else {
            i += 1;
        }
    }
    assert_eq!(
        tokens.len(),
        3 * nnz,
        "combine entry literals ({} tokens, nnz {nnz})",
        tokens.len()
    );
    tokens
        .iter()
        .skip(2)
        .step_by(3)
        .map(|t| {
            t.parse::<f64>()
                .unwrap_or_else(|e| panic!("combine literal {t:?}: {e}"))
        })
        .collect()
}

fn canon(groups: &[Vec<String>]) -> BTreeSet<BTreeSet<String>> {
    groups.iter().map(|g| g.iter().cloned().collect()).collect()
}

fn sizes(groups: &[Vec<String>]) -> Vec<usize> {
    groups.iter().map(|g| g.len()).collect()
}

#[test]
fn numeric_views_match_oracle() {
    let g = graph();
    let mut o = oracle();
    let cfg = o.value().config.clone();
    let nodes = nodes_of(&g, &cfg);
    o.check(|o| &mut o.nodes, nodes.clone(), "nodes_of exact list");
    println!("nodes_of: {} symbols", nodes.len());
    assert_eq!(
        o.value().docs_tokens.len(),
        nodes.len(),
        "docs_tokens rows vs nodes"
    );

    // --- lexical (acceptance 1): support exact, values <= 1e-6 relative.
    let lex = lexical_view_docs(&o.value().docs_tokens, 30);
    assert_eq!(
        (lex.nrows, lex.ncols),
        (o.value().lexical.n, o.value().lexical.ncols),
        "lexical shape"
    );
    let (max_rel, argmax) =
        compare_support_values("lexical", &entries_of(&lex), &o.value().lexical.entries);
    println!(
        "lexical: oracle nnz={} rust nnz={} support_equal=true max_rel_dev={max_rel:e} at {argmax:?}",
        o.value().lexical.nnz,
        lex.nnz()
    );
    assert!(
        max_rel <= 1e-6,
        "lexical max relative deviation {max_rel:e} > 1e-6 at {argmax:?}"
    );

    // --- evolution (acceptance 1): counts are integers, Jaccard values are
    // cast through f32 on both sides, so entries must match exactly.
    let evo = evolution_view(&g.symbols, &nodes, &git_log(), &o.value().root_rel, 30);
    let oracle_evo_f32: Vec<(usize, usize, f64)> = o.value()
        .evolution
        .entries
        .iter()
        .map(|&(r, c, v)| (r, c, v as f32 as f64))
        .collect();
    let (max_rel_evo, _) = compare_support_values("evolution", &entries_of(&evo), &oracle_evo_f32);
    println!(
        "evolution: oracle nnz={} rust nnz={} support_equal=true max_rel_dev={max_rel_evo:e} (exact through f32)",
        o.value().evolution.nnz,
        evo.nnz()
    );
    assert_eq!(
        max_rel_evo, 0.0,
        "evolution entries must be exact through f32"
    );

    // --- adjacency: f32 construction on both sides, exact.
    let adj = adjacency(&g, &nodes);
    let oracle_adj_f32: Vec<(usize, usize, f64)> = o.value()
        .adjacency
        .entries
        .iter()
        .map(|&(r, c, v)| (r, c, v as f32 as f64))
        .collect();
    let (max_rel_adj, _) = compare_support_values("adjacency", &entries_of(&adj), &oracle_adj_f32);
    println!(
        "adjacency: oracle nnz={} rust nnz={} support_equal=true max_rel_dev={max_rel_adj:e} (exact through f32)",
        o.value().adjacency.nnz,
        adj.nnz()
    );
    assert_eq!(
        max_rel_adj, 0.0,
        "adjacency entries must be exact through f32"
    );

    // --- prune_rows exactness on the acceptance-1 matrices themselves:
    // pruning an already-pruned oracle matrix is the identity, ties at the
    // cut included (a "keep first top_k" bug would drop them).
    for (label, mat_o) in [("lexical", &o.value().lexical), ("evolution", &o.value().evolution)] {
        let m = matrix_from(&mat_o.entries, mat_o.n, true);
        let pruned = prune_rows(&m, 30);
        assert_eq!(
            entries_of(&pruned).len(),
            mat_o.entries.len(),
            "{label}: prune idempotence nnz"
        );
        for ((r, c, v), &(or_, oc, ov)) in entries_of(&pruned).iter().zip(mat_o.entries.iter()) {
            let oracle_at = (or_, oc);
            let rust_at = (*r, *c);
            assert_eq!(
                rust_at, oracle_at,
                "{label}: prune idempotence support at {oracle_at:?}"
            );
            assert_eq!(
                *v, ov as f32 as f64,
                "{label}: prune preserves values at {rust_at:?}"
            );
        }
        println!(
            "prune_rows({label}): identity on oracle matrix, nnz={}",
            mat_o.nnz
        );
    }

    // --- combine exactness on the oracle matrices (acceptance 2).
    let adj_o = matrix_from(&o.value().adjacency.entries, o.value().adjacency.n, true);
    let lex_o = matrix_from(&o.value().lexical.entries, o.value().lexical.n, true);
    let evo_o = matrix_from(&o.value().evolution.entries, o.value().evolution.n, true);
    let combined = combine(&adj_o, &lex_o, &evo_o, (1.0, 0.5, 0.3));
    let exact_values = combine_exact_values(&oracle_text(), o.value().combine.nnz);
    let combined_entries = entries_of(&combined);
    assert_eq!(
        combined_entries.len(),
        o.value().combine.nnz,
        "combine nnz vs oracle"
    );
    assert_eq!(
        combined_entries.len(),
        exact_values.len(),
        "combine exact literals vs entries"
    );
    let mut exact_matches = 0usize;
    for (idx, (&(r, c, v), &expected)) in
        combined_entries.iter().zip(exact_values.iter()).enumerate()
    {
        let (er, ec, _) = o.value().combine.entries[idx];
        assert_eq!((r, c), (er, ec), "combine support order at entry {idx}");
        if v.to_bits() == expected.to_bits() {
            exact_matches += 1;
        } else {
            let at = (r, c);
            panic!("combine entry {idx} at {at:?}: rust {v:?} != oracle {expected:?}");
        }
    }
    println!(
        "combine: oracle nnz={} exact_matches={exact_matches}/{} (bit-exact on oracle inputs)",
        o.value().combine.nnz, o.value().combine.nnz
    );

    // --- purity / nmi on the oracle 1.4 partition.
    let groups14: Vec<Vec<String>> = o.value().cluster["1.4"].clone();
    // Purity is counts only; compare bit-exact against std-parsed literals
    // (serde_json can be 1 ulp off on the stored decimal, see module note).
    let purity_exact = exact_floats(&oracle_text(), "purity_1p4");
    assert_eq!(purity_exact.len(), 1, "purity_1p4 literal");
    let purity = mcview_views::views::purity(&groups14, &g.symbols, &cfg, 5);
    println!(
        "purity(oracle 1.4): rust={purity:?} oracle={:?} diff={:e}",
        purity_exact[0],
        (purity - purity_exact[0]).abs()
    );
    assert_eq!(
        purity.to_bits(),
        purity_exact[0].to_bits(),
        "purity must be exact (counts only)"
    );
    let nmi_rust = nmi(&groups14, &g.symbols, &cfg, 3);
    let nmi_diff = (nmi_rust - o.value().nmi_1p4).abs();
    println!(
        "nmi(oracle 1.4): rust={nmi_rust:?} oracle={:?} abs_diff={nmi_diff:e}",
        o.value().nmi_1p4
    );
    // Python builds the pair list by iterating group *sets* (hash order is
    // per-process), so its compensated float sum differs from any fixed
    // order in the last ulps; two oracle generations already differ there.
    assert!(nmi_diff <= 1e-12, "nmi abs deviation {nmi_diff:e} > 1e-12");

    // --- _mcl_on over the combined matrix (acceptance 2/3 path).
    let combined_rust = combine(&adj, &lex, &evo, (1.0, 0.5, 0.3));
    let gs = mcl_on(&combined_rust, &nodes, 1.4);
    o.check_groups(
        |o| &mut o.combined_mcl_1p4.groups,
        &canon(&gs),
        "_mcl_on(combine, 1.4) partition",
    );
    assert_eq!(
        sizes(&gs),
        sizes(&o.value().combined_mcl_1p4.groups),
        "_mcl_on(combine, 1.4) group sizes"
    );
    let purity_c = mcview_views::views::purity(&gs, &g.symbols, &cfg, 5);
    let nmi_c = nmi(&gs, &g.symbols, &cfg, 3);
    let purity_c_exact = exact_floats(&oracle_text(), "purity");
    assert_eq!(purity_c_exact.len(), 1, "combined purity literal");
    println!(
        "_mcl_on(combine,1.4): groups={} purity rust={purity_c:?} oracle={:?}; nmi rust={nmi_c:?} oracle={:?}",
        gs.len(),
        purity_c_exact[0],
        o.value().combined_mcl_1p4.nmi
    );
    assert_eq!(
        purity_c.to_bits(),
        purity_c_exact[0].to_bits(),
        "combined purity exact"
    );
    assert!(
        (nmi_c - o.value().combined_mcl_1p4.nmi).abs() <= 1e-12,
        "combined nmi deviation"
    );
}

#[test]
fn communities_match_oracle() {
    let g = graph();
    let mut o = oracle();
    let cfg = o.value().config.clone();

    // --- cluster partitions for every sweep inflation (acceptance 3).
    let mut all_groups: Vec<(f64, Vec<Vec<String>>)> = Vec::new();
    for infl in [1.15f64, 1.2, 1.25, 1.3, 1.4, 1.6, 1.8, 2.0, 2.5] {
        let key = format!("{infl:?}");
        let gs = cluster(&g, &cfg, infl);
        all_groups.push((infl, gs.clone()));
        o.check_groups(
            |o| o.cluster.get_mut(&key).unwrap(),
            &canon(&gs),
            &format!("cluster({infl}) partition sets"),
        );
        let oracle_groups = &o.value().cluster[&key];
        assert_eq!(
            sizes(&gs),
            sizes(oracle_groups),
            "cluster({infl}) group sizes in order"
        );
        println!(
            "cluster infl={infl}: oracle groups={} rust groups={} assigned={}",
            oracle_groups.len(),
            gs.len(),
            gs.iter().map(|x| x.len()).sum::<usize>()
        );
    }

    // --- modularity on the oracle partition, both graphs (acceptance 3).
    let oracle14 = o.value().cluster["1.4"].clone();
    let (_, idx_m, a_m) = matrix(&g, &cfg);
    let mod_matrix = modularity(&oracle14, &idx_m, &a_m);
    let rel_matrix = (mod_matrix - o.value().modularity_cluster_1p4.matrix).abs()
        / o.value().modularity_cluster_1p4.matrix.abs();
    println!(
        "modularity(oracle 1.4, _matrix): rust={mod_matrix:?} oracle={:?} rel_dev={rel_matrix:e}",
        o.value().modularity_cluster_1p4.matrix
    );
    assert!(
        rel_matrix <= 1e-6,
        "_matrix modularity rel dev {rel_matrix:e} > 1e-6"
    );
    let nodes = nodes_of(&g, &cfg);
    let idx_s: BTreeMap<String, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.clone(), i))
        .collect();
    let a_s = adjacency(&g, &nodes);
    let mod_sweep = modularity(&oracle14, &idx_s, &a_s);
    let rel_sweep =
        (mod_sweep - o.value().modularity_cluster_1p4.sweep).abs() / o.value().modularity_cluster_1p4.sweep.abs();
    println!(
        "modularity(oracle 1.4, sweep adjacency): rust={mod_sweep:?} oracle={:?} rel_dev={rel_sweep:e}",
        o.value().modularity_cluster_1p4.sweep
    );
    assert!(
        rel_sweep <= 1e-6,
        "sweep modularity rel dev {rel_sweep:e} > 1e-6"
    );

    // --- sweep_k (acceptance 3): counts exact, rounded Q within parse noise.
    let sweep = sweep_k(&g, &cfg);
    assert_eq!(sweep.symbols, o.value().sweep_k.symbols, "sweep symbols");
    assert_eq!(sweep.barrido.len(), o.value().sweep_k.barrido.len(), "sweep rows");
    let mut max_q_diff = 0.0f64;
    for (mine, theirs) in sweep.barrido.iter().zip(o.value().sweep_k.barrido.iter()) {
        assert_eq!(mine.inflation, theirs.inflation, "sweep inflation");
        assert_eq!(mine.k, theirs.k, "sweep k at infl={}", mine.inflation);
        max_q_diff = max_q_diff.max((mine.q - theirs.q).abs());
        assert!(
            (mine.q - theirs.q).abs() <= 1e-9,
            "sweep Q at {}: {} vs {}",
            mine.inflation,
            mine.q,
            theirs.q
        );
    }
    assert_eq!(sweep.declarada.k, o.value().sweep_k.declarada.k, "sweep declared k");
    max_q_diff = max_q_diff.max((sweep.declarada.q - o.value().sweep_k.declarada.q).abs());
    assert!(
        (sweep.declarada.q - o.value().sweep_k.declarada.q).abs() <= 1e-9,
        "sweep declared Q"
    );
    assert_eq!(
        sweep.optima.inflation, o.value().sweep_k.optima.inflation,
        "sweep optima inflation"
    );
    assert_eq!(sweep.optima.k, o.value().sweep_k.optima.k, "sweep optima k");
    max_q_diff = max_q_diff.max((sweep.optima.q - o.value().sweep_k.optima.q).abs());
    println!(
        "sweep_k: symbols={} optima infl={} k={} max_|dQ|={max_q_diff:e}",
        sweep.symbols, sweep.optima.inflation, sweep.optima.k
    );

    // --- submodules / merges / islands.
    let subs = submodules(&g, &cfg, &[]);
    assert_eq!(subs.len(), o.value().submodules.len(), "submodules rows");
    let mut max_sub_diff = 0.0f64;
    for (mine, theirs) in subs.iter().zip(o.value().submodules.iter()) {
        assert_eq!(mine.module, theirs.module, "submodule order");
        assert_eq!(
            mine.symbols, theirs.symbols,
            "submodule symbols {}",
            mine.module
        );
        assert_eq!(mine.k_sub, theirs.k_sub, "submodule k_sub {}", mine.module);
        assert_eq!(
            mine.inflation, theirs.inflation,
            "submodule inflation {}",
            mine.module
        );
        assert_eq!(
            mine.transversal, theirs.transversal,
            "submodule transversal {}",
            mine.module
        );
        max_sub_diff = max_sub_diff.max((mine.cohesion - theirs.cohesion).abs());
        max_sub_diff = max_sub_diff.max((mine.q_int - theirs.q_int).abs());
        assert!(
            (mine.cohesion - theirs.cohesion).abs() <= 1e-9,
            "submodule cohesion {}",
            mine.module
        );
        assert!(
            (mine.q_int - theirs.q_int).abs() <= 1e-9,
            "submodule Q_int {}",
            mine.module
        );
    }
    println!(
        "submodules: {} rows max_float_diff={max_sub_diff:e}",
        subs.len()
    );

    let mgs = merges(&g, &cfg);
    assert_eq!(mgs.len(), o.value().merges.len(), "merges rows");
    let mut max_merge_diff = 0.0f64;
    for (mine, theirs) in mgs.iter().zip(o.value().merges.iter()) {
        assert_eq!(
            (&mine.a, &mine.b),
            (&theirs.a, &theirs.b),
            "merge pair order"
        );
        max_merge_diff = max_merge_diff.max((mine.delta_q - theirs.delta_q).abs());
        assert!(
            (mine.delta_q - theirs.delta_q).abs() <= 1e-9,
            "merge delta_Q {}+{}",
            mine.a,
            mine.b
        );
    }
    println!(
        "merges: {} rows max_float_diff={max_merge_diff:e}",
        mgs.len()
    );

    let isl = islands(&g, &cfg);
    assert_eq!(isl.len(), o.value().islands.len(), "islands rows");
    let mut max_isl_diff = 0.0f64;
    for (mine, theirs) in isl.iter().zip(o.value().islands.iter()) {
        assert_eq!(mine.file, theirs.file, "island file order");
        assert_eq!(mine.symbols, theirs.symbols, "island symbols {}", mine.file);
        assert_eq!(mine.islands, theirs.islands, "island count {}", mine.file);
        assert_eq!(mine.verdict, theirs.verdict, "island verdict {}", mine.file);
        assert_eq!(mine.cortes, theirs.cortes, "island cortes {}", mine.file);
        max_isl_diff = max_isl_diff.max((mine.cohesion - theirs.cohesion).abs());
        max_isl_diff = max_isl_diff.max((mine.mayor_pct - theirs.mayor_pct).abs());
        assert!(
            (mine.cohesion - theirs.cohesion).abs() <= 1e-9,
            "island cohesion {}",
            mine.file
        );
        assert!(
            (mine.mayor_pct - theirs.mayor_pct).abs() <= 1e-9,
            "island mayor_pct {}",
            mine.file
        );
    }
    println!(
        "islands: {} rows max_float_diff={max_isl_diff:e}",
        isl.len()
    );

    // --- contrast / describe on the rust 1.4 partition.
    let groups14 = &all_groups
        .iter()
        .find(|(f, _)| *f == 1.4)
        .expect("1.4 groups")
        .1;
    let con = contrast(&g, &cfg, groups14);
    assert_eq!(
        con.partidos.len(),
        o.value().contrast_1p4.partidos.len(),
        "contrast partidos count"
    );
    for (mine, theirs) in con.partidos.iter().zip(o.value().contrast_1p4.partidos.iter()) {
        assert_eq!(mine.module, theirs.module, "contrast partido module");
        assert_eq!(mine.grupos, theirs.grupos, "contrast partido grupos");
        assert_eq!(mine.symbols, theirs.symbols, "contrast partido symbols");
        assert!(
            (mine.concentration - theirs.concentration).abs() <= 1e-9,
            "contrast concentration"
        );
    }
    assert_eq!(con.fundidos, o.value().contrast_1p4.fundidos, "contrast fundidos");
    println!(
        "contrast(1.4): partidos={} fundidos={}",
        con.partidos.len(),
        con.fundidos.len()
    );

    let rank = pagerank(&g, &cfg);
    let rust_describes: Vec<Describe> = groups14
        .iter()
        .filter(|gr| gr.len() >= 6)
        .map(|gr| describe(&g, &cfg, gr, Some(&rank)))
        .collect();
    assert_eq!(
        rust_describes.len(),
        o.value().describe_1p4_ge6.len(),
        "describe rows >=6"
    );
    let mut max_mass_rel = 0.0f64;
    for (mine, theirs) in rust_describes.iter().zip(o.value().describe_1p4_ge6.iter()) {
        assert_eq!(mine.symbols, theirs.symbols, "describe symbols");
        assert_eq!(mine.files, theirs.files, "describe files");
        assert_eq!(mine.declarados, theirs.declarados, "describe declarados");
        assert_eq!(mine.top_files, theirs.top_files, "describe top_files");
        let rel = if theirs.mass == 0.0 {
            (mine.mass - theirs.mass).abs()
        } else {
            (mine.mass - theirs.mass).abs() / theirs.mass.abs()
        };
        max_mass_rel = max_mass_rel.max(rel);
        assert!(
            rel <= 1e-9,
            "describe mass rel dev {rel:e} ({} vs {})",
            mine.mass,
            theirs.mass
        );
    }
    println!(
        "describe(1.4, >=6): {} groups max_mass_rel_dev={max_mass_rel:e}",
        rust_describes.len()
    );
}

#[test]
fn parallel_pool_partitions_match_and_timing() {
    let g = graph();
    let o = oracle();
    let cfg = o.value().config.clone();

    let t0 = Instant::now();
    let many = cluster(&g, &cfg, 1.4);
    let elapsed_many = t0.elapsed();
    let threads_many = rayon::current_num_threads();

    let pool1 = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .expect("1-thread pool");
    let t1 = Instant::now();
    let (one, threads_one) = pool1.install(|| {
        let groups = cluster(&g, &cfg, 1.4);
        (groups, rayon::current_num_threads())
    });
    let elapsed_one = t1.elapsed();

    println!(
        "cluster(1.4) timing: threads={threads_many} elapsed_ms={} | threads={threads_one} elapsed_ms={}",
        elapsed_many.as_millis(),
        elapsed_one.as_millis()
    );
    assert_eq!(
        one, many,
        "1-thread partition must equal multi-thread partition exactly (Vec equality)"
    );
    assert_eq!(
        canon(&many),
        canon(&o.value().cluster["1.4"]),
        "multi-thread partition vs oracle"
    );
    println!("parallel: partitions identical ({} groups), 1-thread={threads_one} threads, default pool={threads_many} threads", many.len());
}

#[test]
fn synthetic_edges() {
    // _subtokens scanner cases (Python regex semantics).
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("getTenantId", vec!["get", "tenant"]),
        ("get_tenant_id", vec!["get", "tenant"]),
        ("HTTPRequestHandler", vec!["http", "request", "handler"]),
        ("ABCd123Ef", vec!["123"]),
        ("parseXML2DOM", vec!["parse", "xml", "dom"]),
        ("a1b2", vec![]),
        ("snake_case_name", vec!["snake", "case", "name"]),
    ];
    for (input, expected) in cases {
        assert_eq!(subtokens(input), expected, "subtokens({input:?})");
    }
    assert_eq!(
        source_words("foo1_bar _x9 a1 9z"),
        vec!["foo1_bar", "_x9", "a1", "z"],
        "_PALABRA scan"
    );

    // docs_tokens window: lines are [line-1, min(end, line+60)).
    let sym = |id: &str, name: &str, file: &str, line: u32, end: u32| mcview_views::Symbol {
        id: id.to_string(),
        name: name.to_string(),
        kind: "function".to_string(),
        file: file.to_string(),
        line,
        end,
    };
    let mut lines_a: Vec<String> = (0..30).map(|_| String::new()).collect();
    lines_a[9] = "zebra_word".to_string(); // line 10 (in window)
    lines_a[11] = "gamma_beta".to_string(); // line 12 (last in window: end=12)
    lines_a[19] = "outside_token".to_string(); // line 20 (past end)
    let mut sources: BTreeMap<String, String> = BTreeMap::new();
    sources.insert("a.py".to_string(), lines_a.join("\n"));
    let symbols = vec![sym("a.py:10:alpha_name", "alpha_name", "a.py", 10, 12)];
    let nodes = vec!["a.py:10:alpha_name".to_string()];
    let docs = docs_tokens(&symbols, &nodes, &sources);
    assert_eq!(
        docs[0],
        vec!["alpha", "name", "zebra", "word", "gamma", "beta"],
        "window includes lines 10..12 only (file stem 'a' filters out)"
    );

    // line+60 cap: end=100, line=1 -> window stops at line 61.
    let mut lines_b: Vec<String> = (0..70).map(|_| String::new()).collect();
    lines_b[60] = "inside_word".to_string(); // line 61
    lines_b[61] = "outside_word".to_string(); // line 62
    sources.insert("b.py".to_string(), lines_b.join("\n"));
    let symbols_b = vec![sym("b.py:1:beta_func", "beta_func", "b.py", 1, 100)];
    let docs_b = docs_tokens(&symbols_b, &["b.py:1:beta_func".to_string()], &sources);
    assert!(
        docs_b[0].iter().any(|t| t == "inside"),
        "line 61 inside window: {:?}",
        docs_b[0]
    );
    assert!(
        !docs_b[0].iter().any(|t| t == "outside"),
        "line 62 outside window: {:?}",
        docs_b[0]
    );

    // First 200 words only: the 201st word's unique token must be absent.
    let words: Vec<String> = (0..200).map(|i| format!("alpha{i:03}beta")).collect();
    let mut line_c = words.join(" ");
    line_c.push_str(" zeta200omega");
    sources.insert("c.py".to_string(), line_c);
    let symbols_c = vec![sym("c.py:1:gamma_func", "gamma_func", "c.py", 1, 1)];
    let docs_c = docs_tokens(&symbols_c, &["c.py:1:gamma_func".to_string()], &sources);
    assert!(
        !docs_c[0].iter().any(|t| t == "omega"),
        "201st word excluded: {:?}",
        &docs_c[0][docs_c[0].len().saturating_sub(3)..]
    );
    assert_eq!(
        docs_c[0].iter().filter(|t| *t == "alpha").count(),
        200,
        "exactly 200 body words"
    );

    // prune_rows: ties at the cut survive.
    let m = CsrMatrix::from_triplets(
        1,
        5,
        &[
            (0, 0, 5.0),
            (0, 1, 1.0),
            (0, 2, 4.0),
            (0, 3, 4.0),
            (0, 4, 2.0),
        ],
    );
    let pruned = prune_rows(&m, 2);
    assert_eq!(
        entries_of(&pruned),
        vec![(0, 0, 5.0), (0, 2, 4.0), (0, 3, 4.0)],
        "prune ties at cut kept"
    );
    assert_eq!(
        entries_of(&prune_rows(&m, 0)),
        entries_of(&m),
        "top_k=0 unchanged"
    );

    // Empty / degenerate inputs.
    let empty = CsrMatrix::new(0, 0);
    assert_eq!(
        combine(&empty, &empty, &empty, (1.0, 0.5, 0.3)).nnz(),
        0,
        "combine of empties"
    );
    assert_eq!(
        modularity(&[], &BTreeMap::new(), &empty),
        0.0,
        "modularity of empty graph"
    );
    assert_eq!(lexical_view_docs(&[], 30).nnz(), 0, "lexical of no docs");
    assert_eq!(
        lexical_view_docs(&[vec!["only".to_string()]], 30).nnz(),
        0,
        "lexical with df=1 vocab empty"
    );

    // evolution_view on a synthetic recorded log: a.py+b.py twice, a.py once
    // more. The single-file commit counts for nothing (`1 < len(touched)`),
    // so veces=(2,2), pairs=2 and the Jaccard is 1 exactly, both ways.
    let syms = vec![
        sym("a.py:1:aaa", "aaa", "a.py", 1, 1),
        sym("b.py:1:bbb", "bbb", "b.py", 1, 1),
    ];
    let log = format!(
        "{}\na.py\nb.py\n\n{}\na.py\nb.py\n\n{}\na.py\n",
        "a".repeat(40),
        "b".repeat(40),
        "c".repeat(40)
    );
    let nodes2 = vec!["a.py:1:aaa".to_string(), "b.py:1:bbb".to_string()];
    let evo = evolution_view(&syms, &nodes2, &log, "<repo>", 30);
    let expected_j = 1.0f64;
    assert_eq!(
        entries_of(&evo),
        vec![
            (0, 1, expected_j as f32 as f64),
            (1, 0, expected_j as f32 as f64)
        ],
        "synthetic evolution entries"
    );

    // purity/nmi trivial partition.
    let cfg0 = ProjectConfig::default();
    let one_group = vec![nodes2.clone()];
    assert_eq!(
        mcview_views::views::purity(&one_group, &syms, &cfg0, 5),
        0.0,
        "purity below min_grupo is 0"
    );
    assert_eq!(
        mcview_views::views::purity(&one_group, &syms, &cfg0, 2),
        0.5,
        "purity one group two modules = 1/2"
    );
    assert_eq!(
        nmi(&one_group, &syms, &cfg0, 3),
        0.0,
        "nmi min_grupo filter"
    );
}
