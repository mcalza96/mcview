use super::Ctx;
use super::cmd_common::{git_capture};
use super::usage_error;
use std::collections::{BTreeMap, HashSet};

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let facts_cfg = ctx.facts_cfg.clone();
    let pcfg = ctx.pcfg.clone();
    let vgraph = index.views_graph();
    let repo = match git_capture(&["rev-parse", "--show-toplevel"]) {
        Some(r) => r,
        None => {
            eprintln!("git rev-parse failed");
            std::process::exit(1);
        }
    };
    let nodes = mcview_views::communities::nodes_of(vgraph, &pcfg);
    let e_mat = mcview_views::communities::adjacency(vgraph, &nodes);
    let root_str = facts_cfg.root.to_string_lossy().into_owned();
    let root_rel = root_str.replace(&format!("{repo}/"), "");
    let mut sources: BTreeMap<String, String> = BTreeMap::new();
    {
        // First-seen order, kept by the Vec; membership answered by the set.
        let sym_idx = vgraph.index();
        let mut files: Vec<&str> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        for sid in &nodes {
            if let Some(s) = sym_idx.get(sid) {
                if seen.insert(s.file.as_str()) {
                    files.push(&s.file);
                }
            }
        }
        for f in files {
            let text = std::fs::read_to_string(facts_cfg.root.join(f))
                .unwrap_or_default();
            sources.insert(f.to_owned(), text);
        }
    }
    let l_mat =
        mcview_views::views::lexical_view(&vgraph.symbols, &nodes, &sources, 30);
    let log_text = git_capture(&[
        "-C",
        &repo,
        "log",
        "-400",
        "--name-only",
        "--pretty=format:%H",
        "--",
        &root_rel,
    ])
    .unwrap_or_default();
    let v_mat = mcview_views::views::evolution_view(
        &vgraph.symbols,
        &nodes,
        &log_text,
        &root_rel,
        30,
    );
    let parts: Vec<f64> = args.weights.split(',').map(|s| s.trim().to_owned()).collect::<Vec<_>>().iter().map(|s| s.parse::<f64>().unwrap_or_else(|_| usage_error("--weights needs three numbers"))).collect();
    if parts.len() != 3 {
        usage_error("--weights needs three numbers (structural,lexical,evolutionary)");
    }
    let (we, wl, wv) = (parts[0], parts[1], parts[2]);
    let vacia = mcview_views::CsrMatrix::new(e_mat.nrows, e_mat.ncols);
    let combos: [(&str, (f64, f64, f64)); 4] = [
        ("structure only", (1.0, 0.0, 0.0)),
        ("+ lexical", (1.0, wl, 0.0)),
        ("+ evolution", (1.0, 0.0, wv)),
        ("all three", (we, wl, wv)),
    ];
    #[derive(Clone)]
    struct ViewRow {
        view: String,
        inflation: f64,
        k: usize,
        purity: f64,
        nmi: f64,
    }
    let mut rows: Vec<ViewRow> = Vec::new();
    for (etq, (a, b, c)) in combos {
        let s_mat = mcview_views::views::combine(
            &e_mat,
            if b != 0.0 { &l_mat } else { &vacia },
            if c != 0.0 { &v_mat } else { &vacia },
            (a, b, c),
        );
        let mut best: Option<ViewRow> = None;
        for infl in [1.2, 1.3, 1.4, 1.6] {
            let gs = mcview_views::communities::mcl_on(&s_mat, &nodes, infl);
            let m = mcview_views::views::nmi(&gs, &vgraph.symbols, &pcfg, 3);
            let best_nmi = best.as_ref().map(|r| r.nmi);
            if best.is_none() || m > best_nmi.unwrap_or(f64::NEG_INFINITY) {
                best = Some(ViewRow {
                    view: etq.to_owned(),
                    inflation: infl,
                    k: gs.iter().filter(|g| g.len() >= 5).count(),
                    purity: (mcview_views::views::purity(
                        &gs,
                        &vgraph.symbols,
                        &pcfg,
                        5,
                    ) * 1000.0)
                        .round_ties_even()
                        / 1000.0,
                    nmi: (m * 1000.0).round_ties_even() / 1000.0,
                });
            }
        }
        rows.push(best.expect("one inflation at least"));
    }
    if args.json {
        let mut resultados = Vec::new();
        for f in &rows {
            resultados.push(serde_json::json!({
                "view": f.view,
                "inflation": f.inflation,
                "k": f.k,
                "purity": f.purity,
                "NMI": f.nmi,
            }));
        }
        let out = serde_json::json!({
            "project": pcfg.name,
            "symbols": nodes.len(),
            "nnz": {
                "estructural": e_mat.nnz(),
                "lexica": l_mat.nnz(),
                "evolutiva": v_mat.nnz(),
            },
            "resultados": resultados,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return;
    }
    println!("\n  MULTIPLE VIEWS — {}   ({} symbols)", pcfg.name, nodes.len());
    println!("  topology says who calls whom, not what each thing is about\n");
    println!(
        "    structural nnz={}   lexical nnz={}   evolutionary nnz={}\n",
        e_mat.nnz(),
        l_mat.nnz(),
        v_mat.nnz()
    );
    println!("  {:20} {:>5} {:>4} {:>8} {:>7}", "view", "infl", "k", "purity", "NMI");
    let base = rows.first().map(|r| r.nmi).unwrap_or(0.0);
    for f in &rows {
        let d = f.nmi - base;
        let mark = if d != 0.0 { format!("   {d:+.3}") } else { String::new() };
        println!(
            "  {:20} {:5.1} {:4} {:8.3} {:7.3}{mark}",
            f.view, f.inflation, f.k, f.purity, f.nmi
        );
    }
    println!("\n  NMI = agreement with YOUR declared partition, penalizing");
    println!("  fragmentation. Purity is NO good for comparing: it grows with k by");
    println!("  construction (single-symbol groups give purity 1.0).");
    println!("\n  The weights {} are a declared choice, not an optimum.", args.weights);
    println!("  And the declared partition as a yardstick is partly circular: it rewards");
    println!("  agreeing with whoever wrote it, not with an external truth.\n");
    return;
}
