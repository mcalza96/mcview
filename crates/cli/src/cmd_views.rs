use super::Ctx;
use super::cmd_common::{config_dir_abs, git_capture, json_for_display, repo_of, RepoPaths};
use mcview_views::display::display;
use super::usage_error;
use std::collections::{BTreeMap, HashSet};

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let facts_cfg = ctx.facts_cfg.clone();
    let pcfg = ctx.pcfg.clone();
    let repo = match repo_of(&config_dir_abs(&ctx.cfg_path)) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let root_rel = RepoPaths::new(&facts_cfg.root, &repo).scope;
    let log_text = git_capture(
        &repo,
        &["log", "-400", "--name-only", "--pretty=format:%H", "--", &root_rel],
    )
    .unwrap_or_default();
    let parts: Vec<f64> = args.weights.split(',').map(|s| s.trim().to_owned()).collect::<Vec<_>>().iter().map(|s| s.parse::<f64>().unwrap_or_else(|_| usage_error("--weights needs three numbers"))).collect();
    if parts.len() != 3 {
        usage_error("--weights needs three numbers (structural,lexical,evolutionary)");
    }
    let (we, wl, wv) = (parts[0], parts[1], parts[2]);
    // La clave del memo: los pesos, la raíz relativa, el historial de git y
    // el texto de los archivos que lee la vista léxica entran en los
    // parámetros. La configuración y los hechos extraídos ya están en
    // `facts_hash` (la otra mitad de la clave, dentro de `Index::memo`),
    // pero el texto NO: editar un comentario o un literal no cambia los
    // hechos, y la vista léxica sí lee ese texto.
    let (nodes, sources) = {
        let vgraph = index.views_graph();
        let nodes = mcview_views::communities::nodes_of(vgraph, &pcfg);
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
        let mut sources: BTreeMap<String, String> = BTreeMap::new();
        for f in files {
            let text = std::fs::read_to_string(facts_cfg.root.join(f)).unwrap_or_default();
            sources.insert(f.to_owned(), text);
        }
        (nodes, sources)
    };
    let text_hash = {
        let mut material = String::new();
        for (f, text) in &sources {
            material.push_str(f);
            material.push('\0');
            material.push_str(&mcview_views::blake2b_hex(text.as_bytes(), 32));
            material.push('\n');
        }
        mcview_views::blake2b_hex(material.as_bytes(), 32)
    };
    // `v2`: un memo guardado cuando la vista evolutiva solo contaba `.py` no
    // responde por esta.
    let params = format!(
        "v2|{}|{}|{}|{}",
        args.weights,
        root_rel,
        mcview_views::blake2b_hex(log_text.as_bytes(), 32),
        text_hash
    );
    // Una tupla en vez de una struct local: es serializable sin agregar
    // serde-derive a este crate. (view, inflation, k, purity, NMI).
    type MemoRow = (String, f64, usize, f64, f64);
    let (symbols, nnz, rows): (usize, [usize; 3], Vec<MemoRow>) =
        index.memo("views", &params, |ix| {
            let vgraph = ix.views_graph();
            let e_mat = mcview_views::communities::adjacency(vgraph, &nodes);
            let l_mat =
                mcview_views::views::lexical_view(&vgraph.symbols, &nodes, &sources, 30);
            let v_mat = mcview_views::views::evolution_view(
                &vgraph.symbols,
                &nodes,
                &log_text,
                &root_rel,
                30,
            );
            let vacia = mcview_views::CsrMatrix::new(e_mat.nrows, e_mat.ncols);
            let combos: [(&str, (f64, f64, f64)); 4] = [
                ("structure only", (1.0, 0.0, 0.0)),
                ("+ lexical", (1.0, wl, 0.0)),
                ("+ evolution", (1.0, 0.0, wv)),
                ("all three", (we, wl, wv)),
            ];
            let inflaciones = [1.2, 1.3, 1.4, 1.6];
            let mut rows: Vec<MemoRow> = Vec::new();
            for (etq, (a, b, c)) in combos {
                let s_mat = mcview_views::views::combine(
                    &e_mat,
                    if b != 0.0 { &l_mat } else { &vacia },
                    if c != 0.0 { &v_mat } else { &vacia },
                    (a, b, c),
                );
                let todas =
                    mcview_views::communities::mcl_on_all(&s_mat, &nodes, &inflaciones);
                let mut best: Option<MemoRow> = None;
                for (infl, gs) in inflaciones.iter().zip(todas) {
                    let m = mcview_views::views::nmi(&gs, &vgraph.symbols, &pcfg, 3);
                    let best_nmi = best.as_ref().map(|r| r.4);
                    if best.is_none() || m > best_nmi.unwrap_or(f64::NEG_INFINITY) {
                        best = Some((
                            etq.to_owned(),
                            *infl,
                            gs.iter().filter(|g| g.len() >= 5).count(),
                            (mcview_views::views::purity(&gs, &vgraph.symbols, &pcfg, 5)
                                * 1000.0)
                                .round_ties_even()
                                / 1000.0,
                            (m * 1000.0).round_ties_even() / 1000.0,
                        ));
                    }
                }
                rows.push(best.expect("one inflation at least"));
            }
            (nodes.len(), [e_mat.nnz(), l_mat.nnz(), v_mat.nnz()], rows)
        });
    if args.json {
        let mut resultados = Vec::new();
        for (view, inflation, k, purity, nmi) in &rows {
            resultados.push(serde_json::json!({
                "view": view,
                "inflation": inflation,
                "k": k,
                "purity": purity,
                "NMI": nmi,
            }));
        }
        let out = serde_json::json!({
            "project": pcfg.name,
            "symbols": symbols,
            "nnz": {
                "estructural": nnz[0],
                "lexica": nnz[1],
                "evolutiva": nnz[2],
            },
            "resultados": resultados,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(out)).unwrap()
        );
        return;
    }
    println!(
        "\n  MULTIPLE VIEWS — {}   ({} symbols)",
        display(&pcfg.name),
        symbols
    );
    println!("  topology says who calls whom, not what each thing is about\n");
    println!(
        "    structural nnz={}   lexical nnz={}   evolutionary nnz={}\n",
        nnz[0], nnz[1], nnz[2]
    );
    println!("  {:20} {:>5} {:>4} {:>8} {:>7}", "view", "infl", "k", "purity", "NMI");
    let base = rows.first().map(|r| r.4).unwrap_or(0.0);
    for (view, inflation, k, purity, nmi) in &rows {
        let d = nmi - base;
        let mark = if d != 0.0 { format!("   {d:+.3}") } else { String::new() };
        println!(
            "  {:20} {:5.1} {:4} {:8.3} {:7.3}{mark}",
            display(view),
            inflation,
            k,
            purity,
            nmi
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
