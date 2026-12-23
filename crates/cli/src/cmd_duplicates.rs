use super::Ctx;
use super::cmd_common::{print_orient_error};
use std::collections::BTreeSet;

/// T-RUST-17A: TODOS los duplicados, sin el recorte de preview del
/// resumen (6+6) ni el tope 4+4 de `orient`. Con target, solo los que
/// lo tocan (filtrados en `duplicates::for_files`).
fn print_duplicates(
    name: &str,
    target: Option<&str>,
    report: &mcview_views::duplicates::DuplicatesReport,
    min_statements: i64,
    min_statements_block: i64,
    json: bool,
    generated: &BTreeSet<String>,
) {
    use mcview_views::duplicates::{group_is_generated, sort_generated_last};
    // T-RUST-18K (área `generated`, M-417): los grupos generados van al
    // final marcados, sin esconderse; mismo orden que MCP y orient.
    let mut ordered = report.clone();
    sort_generated_last(&mut ordered, generated);
    let generado12: Vec<bool> = ordered
        .type12
        .iter()
        .map(|g| group_is_generated(&g.symbols, generated))
        .collect();
    let generado3: Vec<bool> = ordered
        .type3
        .iter()
        .map(|p| group_is_generated(&[p.a.clone(), p.b.clone()], generated))
        .collect();
    if json {
        let type12: Vec<serde_json::Value> = ordered
            .type12
            .iter()
            .zip(generado12.iter())
            .map(|(g, gen)| {
                serde_json::json!({
                    "fingerprint": g.fingerprint,
                    "symbols": g.symbols,
                    "generado": gen,
                })
            })
            .collect();
        let type3: Vec<serde_json::Value> = ordered
            .type3
            .iter()
            .zip(generado3.iter())
            .map(|(p, gen)| {
                serde_json::json!({
                    "jaccard": p.jaccard,
                    "a": p.a,
                    "b": p.b,
                    "tokens": p.tokens,
                    "generado": gen,
                })
            })
            .collect();
        let out = serde_json::json!({
            "project": name,
            "target": target,
            "analizadas": ordered.analizadas,
            "blocks": ordered.blocks,
            "total": ordered.total(),
            "type12_grupos": ordered.type12.len(),
            "type3_pares": ordered.type3.len(),
            "grupos_identicos": ordered.type12.len(),
            "pares_casi_identicos": ordered.type3.len(),
            "type12": type12,
            "type3": type3,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return;
    }
    match target {
        Some(t) => println!("\n  DUPLICATES — {name} (target: {t})"),
        None => println!("\n  DUPLICATES — {name}"),
    }
        println!(
        "  REDUNDANCY ({} fingerprints: functions (≥{} statements, or identical in ≥3 files) + \
         {} nested blocks with ≥{})",
        ordered.analizadas, min_statements, ordered.blocks, min_statements_block
    );
    println!("    Type-1/2 (identical skeleton): {} groups", ordered.type12.len());
    for (g, gen) in ordered.type12.iter().zip(generado12.iter()) {
        let mut names: Vec<&str> = g.symbols.iter().map(|s| s.name.as_str()).collect();
        names.sort();
        names.dedup();
        let marca = if *gen { "  [generado]" } else { "" };
        println!("      ×{}  {}{}", g.symbols.len(), names.join(", "), marca);
        for s in &g.symbols {
            println!("            {}  {}", s.loc(), s.name);
        }
    }
    println!("    Type-3 (similar shape): {} pairs", ordered.type3.len());
    for (p, gen) in ordered.type3.iter().zip(generado3.iter()) {
        let marca = if *gen { "  [generado]" } else { "" };
        println!(
            "      {:.2}  ~{} tok  {} ~ {}{}",
            p.jaccard, p.tokens, p.a.name, p.b.name, marca
        );
        println!("            {}  {}", p.a.loc(), p.a.name);
        println!("            {}  {}", p.b.loc(), p.b.name);
    }
    println!(
        "    Total: {} ({} identical groups + {} near pairs)",
        ordered.total(),
        ordered.type12.len(),
        ordered.type3.len()
    );
}

pub(crate) fn run(ctx: &mut Ctx) -> i32 {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let facts_cfg = ctx.facts_cfg.clone();
    let pcfg = ctx.pcfg.clone();
    let generated = ctx.generated.clone();
    let full = index.duplicates().clone();
    let report = match &args.duplicates_target {
        None => full,
        Some(target) => {
            let vgraph = index.views_graph().clone();
            match mcview_views::orient::resolve(&vgraph, &pcfg, target) {
                mcview_views::orient::ResolveOutcome::Target(resolved) => {
                    let files: BTreeSet<String> =
                        resolved.files.iter().cloned().collect();
                    mcview_views::duplicates::for_files(&full, &files)
                }
                mcview_views::orient::ResolveOutcome::Error(e) => {
                    if args.json {
                        let out = serde_json::json!({
                            "error": e.error,
                            "modules": e.modules,
                            "coincidencias": e.coincidencias,
                        });
                        println!("{}", serde_json::to_string_pretty(&out).unwrap());
                        // `duplicates_mode_lists_all_groups_and_pairs` lo fija en 0.
                        return 0;
                    } else {
                        print_orient_error(
                            &mut std::io::stderr(),
                            &e.error,
                            &e.modules,
                            &e.coincidencias,
                        );
                    }
                    return 2;
                }
            }
        }
    };
    print_duplicates(
        &pcfg.name,
        args.duplicates_target.as_deref(),
        &report,
        facts_cfg.min_statements,
        facts_cfg.min_statements_block,
        args.json,
        &generated,
    );
    0
}
