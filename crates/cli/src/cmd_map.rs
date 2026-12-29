use super::Ctx;
use super::cmd_common::json_for_display;
use mcview_views::display::display;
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
    // T-ONB-03: con 0 archivos medidos no hay mapa que listar: una frase,
    // sin el «None files concentrate» de la tabla vacía.
    if conc.total == 0 {
        println!("\n  HEAT MAP — {}", display(name));
        println!("  no files were measured: there is nothing to map yet.\n");
        return;
    }
    if !has_modules {
        // T-RUST-19GN: `--map` rows are files (`by_file`), unlike
        // `--modules`, where `print_no_modules` (grouping by directory)
        // is true. Say what these rows are instead of calling them folders.
        println!("\n  ⚠ no [modules] in the .toml: --map lists files, not lines of work.");
        println!("    Every row below is a file, so this measures where usage mass");
        println!("    falls per file. Declaring [modules] does not change this table.");
    }
    println!("\n  HEAT MAP — {}", display(name));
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
        println!("  {:5.2}% {barra:<ancho$} {}", f.pct, display(&f.file));
    }
    let cold = rows.iter().filter(|f| f.pct < 0.01).count();
    println!("\n  {cold} product files with mass < 0.01% — cold periphery.");
    println!("  They are not DEAD_CANDIDATE: they are referenced, but the system");
    println!("  barely goes through them. It is where entropy piles up unsignalled.\n");
}

/// Per-file mass rows and their concentration: the computation
/// `--map` prints and `--debt` reuses, done once here.
pub(crate) fn file_rows(index: &mut mcview_index::Index) -> (Vec<FileMass>, Concentration) {
    let rank = index.pagerank().clone();
    let rows = mcview_views::heatmap::by_file(index.views_graph(), &rank);
    let conc = mcview_views::heatmap::concentration(&rows);
    (rows, conc)
}

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let pcfg = ctx.pcfg.clone();
    let (rows, conc) = file_rows(index);
    if args.json {
        let out = to_json(&pcfg.name, &rows, &conc);
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(out)).unwrap()
        );
    } else {
        print_map(&pcfg.name, &rows, &conc, !pcfg.modules.is_empty());
    }
}
