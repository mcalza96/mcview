use super::Ctx;
use super::cmd_common::json_for_display;
use mcview_views::display::display;

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let pcfg = ctx.pcfg.clone();
    let (subs, merges) = index.memo("hierarchy", "", |ix| {
        let vgraph = ix.views_graph();
        (
            mcview_views::communities::submodules(vgraph, &pcfg, &pcfg.crosscutting_modules),
            mcview_views::communities::merges(vgraph, &pcfg),
        )
    });
    if args.json {
        let out = serde_json::json!({
            "project": pcfg.name,
            "submodules": subs,
            "merges": merges,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(out)).unwrap()
        );
        return;
    }
    fn verdict(c: f64, k: usize, transversal: bool) -> String {
        if transversal {
            "crosscutting — plumbing, not applicable".to_owned()
        } else if c >= 0.40 {
            "cohesive — leave it".to_owned()
        } else if c >= 0.15 {
            format!("split into {k}")
        } else {
            "SCATTERED — not a module".to_owned()
        }
    }
    println!("\n  HIERARCHY — {}", display(&pcfg.name));
    println!("  the same Markov chain, run INSIDE each module\n");
    println!("  ── SPLIT ──────────────────────────────────────────────────");
    println!("  cohesion = fraction of the module's references that stay inside\n");
    println!(
        "  {:26} {:>5} {:>6} {:>6}   verdict",
        "module", "sym", "cohes", "k_sub"
    );
    let mut sorted_subs = subs.clone();
    sorted_subs.sort_by(|a, b| {
        b.cohesion
            .partial_cmp(&a.cohesion)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for f in &sorted_subs {
        let module: String = display(&f.module.chars().take(26).collect::<String>());
        println!(
            "  {:26} {:5} {:6.2} {:6}   {}",
            module,
            f.symbols,
            f.cohesion,
            f.k_sub,
            verdict(f.cohesion, f.k_sub, f.transversal)
        );
    }
    println!("\n  ── MERGE ──────────────────────────────────────────────────");
    let positives: Vec<&mcview_views::communities::MergeRow> =
        merges.iter().filter(|x| x.delta_q > 0.0).collect();
    println!("  ΔQ>0 = there are more edges between those two modules than chance predicts\n");
    for x in merges.iter().take(8) {
        let a: String = display(&x.a.chars().take(24).collect::<String>());
        let b: String = display(&x.b.chars().take(24).collect::<String>());
        println!("    {:+8.4}  {:24} + {}", x.delta_q, a, b);
    }
    if !positives.is_empty() {
        let largest = positives[0].delta_q;
        println!("\n    {} pairs with ΔQ>0 out of {}.", positives.len(), merges.len());
        println!(
            "    The largest is {largest:.4} — judge the MAGNITUDE, not the sign:"
        );
        println!("    a merge that moves less than 5% of total Q changes nothing.");
    }
    println!();
    return;
}
