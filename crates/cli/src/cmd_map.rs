use super::Ctx;
use super::cmd_common::print_no_modules;
use mcview_views::heatmap::{Concentration, FileMass};

/// El JSON de `--map --json` y de `mcview_map`; `rows` son las filas a listar.
pub(crate) fn to_json(name: &str, rows: &[FileMass], conc: &Concentration) -> serde_json::Value {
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
    serde_json::json!({
        "project": name,
        "concentration": {
            "archivos_50pct": conc.archivos_50pct,
            "archivos_80pct": conc.archivos_80pct,
            "total": conc.total,
        },
        "files": files,
    })
}

fn print_map(name: &str, rows: &[FileMass], conc: &Concentration, has_modules: bool) {
    if !has_modules {
        print_no_modules();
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
    if args.json {
        let out = to_json(&pcfg.name, &rows, &conc);
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
    } else {
        print_map(&pcfg.name, &rows, &conc, !pcfg.modules.is_empty());
    }
}
