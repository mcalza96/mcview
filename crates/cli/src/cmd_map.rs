use super::Ctx;

fn print_map(
    name: &str,
    rows: &[mcview_views::heatmap::FileMass],
    conc: &mcview_views::heatmap::Concentration,
    has_modules: bool,
    json: bool,
) {
    if json {
        let files: Vec<serde_json::Value> = rows
            .iter()
            .map(|f| {
                serde_json::json!({
                    "file": f.file,
                    "pct": f.pct,
                    "symbols": f.symbols,
                    "frios": f.frios,
                })
            })
            .collect();
        let out = serde_json::json!({
            "project": name,
            "concentration": {
                "archivos_50pct": conc.archivos_50pct,
                "archivos_80pct": conc.archivos_80pct,
                "total": conc.total,
            },
            "files": files,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return;
    }
    if !has_modules {
        println!("\n  \u{26a0} no [modules] in the .toml: grouping by DIRECTORY. Every row below");
        println!("    is a folder, so this measures proximity, not lines of work. Declaring");
        println!("    them by responsibility is what makes this table mean something.");
    }
    println!("\n  HEAT MAP — {name}");
    println!("  expected usage mass, derived from structure (without executing anything)");
    let c50 = conc
        .archivos_50pct
        .map(|n| n.to_string())
        .unwrap_or_else(|| "None".to_owned());
    let c80 = conc
        .archivos_80pct
        .map(|n| n.to_string())
        .unwrap_or_else(|| "None".to_owned());
    println!("\n  {c50} files concentrate 50% of usage · {c80} hold 80%   (of {})\n", conc.total);
    let ancho = 42usize;
    let top = rows.first().map(|f| f.pct).unwrap_or(1.0).max(1e-9);
    for f in rows.iter().take(30) {
        let n = std::cmp::max(1, (f.pct / top * ancho as f64) as usize);
        let barra = "█".repeat(n);
        println!("  {:5.2}% {barra:<ancho$} {}", f.pct, f.file);
    }
    let cold = rows.iter().filter(|f| f.pct < 0.01).count();
    println!("\n  {cold} product files with mass < 0.01% — cold periphery.");
    println!("  They are not DEAD_CANDIDATE: they are referenced, but the system");
    println!("  barely goes through them. It is where entropy piles up unsignalled.\n");
}

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let vgraph = index.views_graph();
    let pcfg = ctx.pcfg.clone();
    let rank = ctx.rank.clone();
    let rows = mcview_views::heatmap::by_file(&vgraph, &rank);
    let conc = mcview_views::heatmap::concentration(&rows);
    print_map(&pcfg.name, &rows, &conc, !pcfg.modules.is_empty(), args.json);
    return;
}
