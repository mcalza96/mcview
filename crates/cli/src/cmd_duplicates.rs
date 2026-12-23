use super::Ctx;
use super::cmd_common::{json_for_display, print_orient_error};
use mcview_views::display::display;
use mcview_index::Index;
use mcview_views::duplicates::{
    effective_min_statements, effective_min_statements_block, for_files, group_is_generated,
    sort_generated_last, DuplicatesReport,
};
use mcview_views::orient::{resolve, ResolveError, ResolveOutcome};
use std::collections::BTreeSet;

/// Los duplicados del proyecto, o solo los que tocan `target`, con los
/// grupos generados al final (T-RUST-18K). Los usan `--duplicates` y
/// `mcview_duplicates`.
pub(crate) fn compute(
    index: &mut Index,
    target: Option<&str>,
) -> Result<(DuplicatesReport, BTreeSet<String>), ResolveError> {
    let mut report = index.duplicates().clone();
    if let Some(target) = target {
        let pcfg = index.project_config().clone();
        match resolve(index.views_graph(), &pcfg, target) {
            ResolveOutcome::Target(t) => {
                report = for_files(&report, &t.files.iter().cloned().collect());
            }
            ResolveOutcome::Error(e) => return Err(e),
        }
    }
    let generated = index.generated_files().clone();
    sort_generated_last(&mut report, &generated);
    Ok((report, generated))
}

/// El JSON de `--duplicates --json` y de `mcview_duplicates`.
pub(crate) fn to_json(
    name: &str,
    target: Option<&str>,
    report: &DuplicatesReport,
    generated: &BTreeSet<String>,
) -> serde_json::Value {
    let type12: Vec<serde_json::Value> = report
        .type12
        .iter()
        .map(|g| {
            serde_json::json!({
                "fingerprint": g.fingerprint,
                "symbols": g.symbols,
                "generado": group_is_generated(&g.symbols, generated),
            })
        })
        .collect();
    let type3: Vec<serde_json::Value> = report
        .type3
        .iter()
        .map(|p| {
            serde_json::json!({
                "jaccard": p.jaccard,
                "a": p.a,
                "b": p.b,
                "tokens": p.tokens,
                "generado": group_is_generated(&[p.a.clone(), p.b.clone()], generated),
            })
        })
        .collect();
    serde_json::json!({
        "project": name,
        "target": target,
        "analizadas": report.analizadas,
        "blocks": report.blocks,
        "total": report.total(),
        "type12_grupos": report.type12.len(),
        "type3_pares": report.type3.len(),
        "grupos_identicos": report.type12.len(),
        "pares_casi_identicos": report.type3.len(),
        "type12": type12,
        "type3": type3,
    })
}

/// T-RUST-17A: TODOS los duplicados, sin el recorte de preview del
/// resumen (6+6) ni el tope 4+4 de `orient`.
fn print_duplicates(
    name: &str,
    target: Option<&str>,
    report: &DuplicatesReport,
    min_statements: i64,
    min_statements_block: i64,
    generated: &BTreeSet<String>,
) {
    let marca = |symbols: &[_]| {
        if group_is_generated(symbols, generated) { "  [generado]" } else { "" }
    };
    match target {
        Some(t) => println!("\n  DUPLICATES — {} (target: {})", display(name), display(t)),
        None => println!("\n  DUPLICATES — {}", display(name)),
    }
    // T-RUST-19EM (#323): el encabezado dice el mínimo que se aplicó de
    // verdad (el declarado manda solo sobre el piso de `analyze`).
    let min_statements = effective_min_statements(min_statements.max(0) as usize);
    let min_statements_block =
        effective_min_statements_block(min_statements_block.max(0) as usize);
    println!(
        "  REDUNDANCY ({} fingerprints: functions (≥{} statements, or identical in ≥3 files) + \
         {} nested blocks with ≥{})",
        report.analizadas, min_statements, report.blocks, min_statements_block
    );
    println!("    Type-1/2 (identical skeleton): {} groups", report.type12.len());
    for g in &report.type12 {
        let mut names: Vec<String> = g.symbols.iter().map(|s| display(&s.name)).collect();
        names.sort();
        names.dedup();
        let marca = marca(&g.symbols);
        println!("      ×{}  {}{}", g.symbols.len(), names.join(", "), marca);
        for s in &g.symbols {
            println!("            {}  {}", display(&s.loc()), display(&s.name));
        }
    }
    println!("    Type-3 (similar shape): {} pairs", report.type3.len());
    for p in &report.type3 {
        let marca = marca(&[p.a.clone(), p.b.clone()]);
        println!(
            "      {:.2}  ~{} tok  {} ~ {}{}",
            p.jaccard,
            p.tokens,
            display(&p.a.name),
            display(&p.b.name),
            marca
        );
        println!("            {}  {}", display(&p.a.loc()), display(&p.a.name));
        println!("            {}  {}", display(&p.b.loc()), display(&p.b.name));
    }
    println!(
        "    Total: {} ({} identical groups + {} near pairs)",
        report.total(),
        report.type12.len(),
        report.type3.len()
    );
}

pub(crate) fn run(ctx: &mut Ctx) -> i32 {
    let args = &ctx.args;
    let target = args.duplicates_target.as_deref();
    let (report, generated) = match compute(&mut ctx.index, target) {
        Ok(r) => r,
        Err(e) if args.json => {
            println!(
                "{}",
                serde_json::to_string_pretty(&json_for_display(
                    serde_json::to_value(&e).unwrap()
                ))
                .unwrap()
            );
            // `duplicates_mode_lists_all_groups_and_pairs` lo fija en 0.
            return 0;
        }
        Err(e) => {
            print_orient_error(&mut std::io::stderr(), &e.error, &e.modules, &e.coincidencias);
            return 2;
        }
    };
    if args.json {
        let out = to_json(&ctx.pcfg.name, target, &report, &generated);
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(out)).unwrap()
        );
    } else {
        print_duplicates(
            &ctx.pcfg.name,
            target,
            &report,
            ctx.facts_cfg.min_statements,
            ctx.facts_cfg.min_statements_block,
            &generated,
        );
    }
    0
}
