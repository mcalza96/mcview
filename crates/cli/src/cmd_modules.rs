use super::Ctx;
use super::cmd_common::{json_for_display, print_no_modules, py_float};
use mcview_views::display::display;
use mcview_index::Index;
use mcview_views::config::ProjectConfig;

/// The discovered groups at `inflation` (memoized under the same key
/// `--modules` has always used, so `--debt` reads the same cache).
pub(crate) fn computed_groups(
    index: &mut Index,
    pcfg: &ProjectConfig,
    inflation: f64,
) -> Vec<Vec<String>> {
    index.memo("modules", &inflation.to_bits().to_string(), |ix| {
        mcview_views::communities::cluster(ix.views_graph(), pcfg, inflation)
    })
}

/// Declared-vs-discovered disagreement: the SPLIT lines `--modules`
/// prints, computed once for `--modules` and `--debt` alike.
pub(crate) fn split_lines(
    index: &mut Index,
    pcfg: &ProjectConfig,
    inflation: f64,
) -> mcview_views::communities::Contrast {
    let grupos = computed_groups(index, pcfg, inflation);
    let vgraph = index.views_graph();
    mcview_views::communities::contrast(vgraph, pcfg, &grupos)
}

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let pcfg = ctx.pcfg.clone();
    let rank = ctx.rank.clone();
    let inflation = args.inflation;
    let grupos: Vec<Vec<String>> = computed_groups(index, &pcfg, inflation);
    let vgraph = index.views_graph();
    let c = mcview_views::communities::contrast(vgraph, &pcfg, &grupos);
    let rows = mcview_views::heatmap::by_module(vgraph, &pcfg, &rank);
    if args.json {
        let describes: Vec<mcview_views::communities::Describe> = grupos
            .iter()
            .filter(|g| g.len() >= 6)
            .map(|g| mcview_views::communities::describe(vgraph, &pcfg, g, Some(&rank)))
            .collect();
        let out = serde_json::json!({
            "project": pcfg.name,
            "inflation": args.inflation,
            "declarados": rows,
            "contrast": c,
            "grupos": describes,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(out)).unwrap()
        );
        return;
    }
    if pcfg.modules.is_empty() {
        print_no_modules();
    }
    println!(
        "\n  LINES OF WORK — {}   (inflation {})",
        display(&pcfg.name),
        py_float(args.inflation)
    );
    println!("  declared by you vs discovered by the walker\n");
    println!(
        "  {:26} {:>7} {:>5} {:>6} {:>11}",
        "declared line", "mass", "sym", "cold", "sym/%mass"
    );
    println!("  {}", "-".repeat(62));
    for f in &rows {
        if f.symbols < 12 {
            continue;
        }
        let module: String = display(&f.module.chars().take(26).collect::<String>());
        println!(
            "  {:26} {:6.2}% {:5} {:5.0}% {:11.0}",
            module,
            f.pct,
            f.symbols,
            100.0 * f.frios as f64 / f.symbols as f64,
            f.symbols as f64 / f.pct.max(0.01)
        );
    }
    println!("\n  ── DISAGREEMENT ───────────────────────────────────────────");
    if !c.partidos.is_empty() {
        println!("\n  SPLIT — the name hides more than one thing:");
        for x in &c.partidos {
            let module: String = display(&x.module.chars().take(28).collect::<String>());
            println!(
                "    {:28} {:4} sym across {:2} groups · {:.0}% in the largest",
                module, x.symbols, x.grupos, x.concentration * 100.0
            );
        }
    } else {
        println!("\n  SPLIT: none — every declared line is coherent");
    }
    if !c.fundidos.is_empty() {
        println!("\n  MERGED — the code does not tell them apart:");
        for x in c.fundidos.iter().take(8) {
            let mods: Vec<String> = x
                .modules
                .iter()
                .take(3)
                .map(|m| display(&m.chars().take(22).collect::<String>()))
                .collect();
            println!("    {}", mods.join(" + "));
        }
    } else {
        println!("\n  MERGED: none");
    }
    let large: Vec<&Vec<String>> =
        grupos.iter().filter(|g| g.len() >= 8).collect();
    println!("\n  ── DISCOVERED GROUPS ({} with ≥8 symbols) ──", large.len());
    for g in large.iter().take(10) {
        let d = mcview_views::communities::describe(vgraph, &pcfg, g, Some(&rank));
        let dec: Vec<String> = d
            .declarados
            .iter()
            .take(2)
            .map(|(m, n)| format!("{}({n})", display(m)))
            .collect();
        let purity = d
            .declarados
            .first()
            .map(|(_, n)| *n as f64 / d.symbols as f64)
            .unwrap_or(0.0);
        println!(
            "\n    {:4} sym · {:3} files · purity {:.0}%",
            d.symbols, d.files, purity * 100.0
        );
        println!("         {}", dec.join(", "));
        if let Some((top, _)) = d.top_files.first() {
            println!("         {}", display(top));
        }
    }
    println!();
    return;
}
