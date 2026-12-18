use super::Ctx;

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let pcfg = ctx.pcfg.clone();
    let r = index.memo("islands", "", |ix| {
        mcview_views::communities::islands(ix.views_graph(), &pcfg)
    });
    if args.json {
        println!("{}", serde_json::to_string_pretty(&r).unwrap());
        return;
    }
    println!("\n  ISLANDS — {}", pcfg.name);
    println!("  size is NOT a splitting criterion; fragmentation is\n");
    println!(
        "  {:44} {:>5} {:>5} {:>6} {:>6}",
        "file", "sym", "coh", "largest", "islands"
    );
    println!("  {}", "-".repeat(76));
    for f in r.iter().take(16) {
        let file: String = f.file.chars().take(44).collect();
        println!(
            "  {:44} {:5} {:5.2} {:4.0}% {:6}   {}",
            file, f.symbols, f.cohesion, f.mayor_pct * 100.0, f.islands, f.verdict
        );
    }
    let a_div = r.iter().find(|f| f.verdict.starts_with("DIVIDIR"));
    if let Some(f) = a_div {
        println!("\n  Where to cut {} — each island is a file:", f.file);
        for c in f.cortes.iter().take(6) {
            let names: Vec<&str> = c.iter().take(6).map(String::as_str).collect();
            println!("    [{:2}] {}", c.len(), names.join(", "));
        }
    }
    println!("\n  largest≥60% = one big thing, do not split even at 2,000 lines.");
    println!("  largest<30% with ≥3 islands = several things cohabiting.");
    println!("  cohesion<0.15 = it is not even cohesive; splitting does not fix it.\n");
    return;
}
