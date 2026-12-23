use super::Ctx;
use super::cmd_common::json_for_display;
use mcview_views::display::display;

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let pcfg = ctx.pcfg.clone();
    let r = index.memo("k", "", |ix| mcview_views::communities::sweep_k(ix.views_graph(), &pcfg));
    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(
                serde_json::to_value(&r).unwrap()
            ))
            .unwrap()
        );
        return;
    }
    println!(
        "\n  NATURAL K — {}   ({} core symbols)",
        display(&pcfg.name),
        r.symbols
    );
    println!("  Newman modularity: internal density minus what chance would predict\n");
    println!("    {:>10} {:>5} {:>8}", "inflation", "k", "Q");
    for f in &r.barrido {
        let mark = if f.q == r.optima.q { "  ←" } else { "" };
        println!("    {:10.2} {:5} {:8.3}{mark}", f.inflation, f.k, f.q);
    }
    let (d, o) = (&r.declarada, &r.optima);
    println!("\n    declared by you:   k={}   Q={:.3}", format_args!("{:3}", d.k), d.q);
    println!("    graph optimum:     k={}   Q={:.3}", format_args!("{:3}", o.k), o.q);
    if d.q > 0.0 {
        println!(
            "    → your partition captures {:.0}% of the reachable modularity",
            100.0 * d.q / o.q
        );
    }
    println!("\n    Q>0.3 = clear modular structure · Q<0.3 = high coupling");
    println!("    Careful: maximizing Q has a resolution limit — k is an order of");
    println!("    magnitude, not an exact number.\n");
    return;
}
