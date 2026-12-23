use super::Ctx;
use super::cmd_common::{json_for_display, ORDEN, glosa, round2};
use mcview_views::display::display;
use mcview_views::duplicates::{effective_min_statements, effective_min_statements_block};
use std::collections::BTreeMap;
use std::collections::BTreeSet;

#[allow(clippy::too_many_arguments)]
fn print_summary(
    name: &str,
    symbols: usize,
    files: usize,
    elapsed: f64,
    reasons: &BTreeMap<String, i64>,
    levels: &BTreeMap<String, BTreeSet<String>>,
    proven: &BTreeSet<String>,
    window: i64,
    json: bool,
    dup: Option<&mcview_views::duplicates::DuplicatesReport>,
    min_statements: i64,
    min_statements_block: i64,
) {
    if json {
        let mut levels_obj = serde_json::Map::new();
        for k in ORDEN {
            let ids = levels.get(k);
            let n = ids.map(|s| s.len()).unwrap_or(0);
            let pr = ids
                .map(|s| s.intersection(proven).count())
                .unwrap_or(0);
            levels_obj.insert(
                k.to_owned(),
                serde_json::json!({"n": n, "runtime_proven": pr}),
            );
        }
        let out = serde_json::json!({
            "project": name,
            "symbols": symbols,
            "seconds": round2(elapsed),
            "roots": reasons,
            "runtime_window_min": window / 60,
            "levels": levels_obj,
            "duplicates": match dup {
                Some(r) => serde_json::json!({
                    "type12_grupos": r.type12.len(),
                    "type3_pares": r.type3.len(),
                }),
                None => serde_json::Value::Null,
            },
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(out)).unwrap()
        );
        return;
    }
    println!("\n{}", "=" .repeat(66));
    println!("  MCVIEW — {}", display(name));
    println!("{}", "=" .repeat(66));
    println!("  {symbols} symbols · {files} files · {elapsed:.1}s");
    println!("\n  DECLARED ROOTS");
    let mut ordered: Vec<(&String, &i64)> = reasons.iter().collect();
    ordered.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    for (k, v) in ordered {
        println!("    {:24} {v}", display(k));
    }
    if reasons.is_empty() {
        println!("    none — check [roots] in the .toml; with no roots everything looks dead");
    }
    println!("\n  LIVENESS LEVELS");
    for k in ORDEN {
        let n = levels.get(k).map(|s| s.len()).unwrap_or(0);
        let pr = levels
            .get(k)
            .map(|s| s.intersection(proven).count())
            .unwrap_or(0);
        let extra = if pr > 0 {
            format!("   ({pr} proven at runtime)")
        } else {
            String::new()
        };
        println!("    {k:20} {n:5}{extra}");
        println!("    {:20}       {}", "", glosa(k));
    }
    if window > 0 {
        let n = proven.len();
        println!("\n  RUNTIME: {n} symbols executed (window {} min)", window / 60);
        let dead = levels.get("DEAD_CANDIDATE");
        if let Some(d) = dead {
            let contra: Vec<&String> = d.intersection(proven).collect();
            if !contra.is_empty() {
                println!(
                    "    ⚠ {} DEAD_CANDIDATE symbols EXECUTED — the static analysis was wrong, check the roots:",
                    contra.len()
                );
                let mut sorted = contra;
                sorted.sort();
                for sid in sorted.into_iter().take(5) {
                    println!("        {}", display(sid));
                }
            }
        }
    } else {
        println!("\n  RUNTIME: no census — the candidates are NOT deletable yet");
    }
    if let Some(dup) = dup {
        // T-RUST-19EM (#323): el mismo mínimo efectivo que `--duplicates`.
        let min_statements = effective_min_statements(min_statements.max(0) as usize);
        let min_statements_block =
            effective_min_statements_block(min_statements_block.max(0) as usize);
        println!(
            "\n  REDUNDANCY ({} fingerprints: functions (≥{} statements, or identical in ≥3 files) + \
             {} nested blocks with ≥{})",
            dup.analizadas, min_statements, dup.blocks, min_statements_block
        );
        println!("    Type-1/2 (identical skeleton): {} groups", dup.type12.len());
        for g in dup.type12.iter().take(6) {
            let mut names: Vec<String> = g.symbols.iter().map(|s| display(&s.name)).collect();
            names.sort();
            names.dedup();
            let joined = names.join(", ");
            let shown: String = joined.chars().take(60).collect();
            println!("      ×{}  {shown}", g.symbols.len());
            for s in g.symbols.iter().take(3) {
                println!("            {}", display(&s.loc()));
            }
        }
        println!("    Type-3 (similar shape): {} pairs", dup.type3.len());
        for p in dup.type3.iter().take(6) {
            println!(
                "      {:.2}  ~{} tok  {} ~ {}",
                p.jaccard,
                p.tokens,
                display(&p.a.name),
                display(&p.b.name)
            );
            println!("            {}", display(&p.a.loc()));
            println!("            {}", display(&p.b.loc()));
        }
    }
    println!("\n  Detail: --status <STATUS> [--limit N] [--json]\n");
}

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let facts_cfg = ctx.facts_cfg.clone();
    let pcfg = ctx.pcfg.clone();
    let census = ctx.census.clone();
    let proven = ctx.proven.clone();
    let window = ctx.window;
    let dup_report = (!args.no_duplicates).then(|| ctx.index.duplicates().clone());
    let nfiles = ctx.nfiles;
    let elapsed = ctx.t0.elapsed().as_secs_f64();
print_summary(
    &pcfg.name,
    census.symbols,
    nfiles,
    elapsed,
    &census.reasons,
    &census.levels,
    &proven,
    window,
    args.json,
    dup_report.as_ref(),
    facts_cfg.min_statements,
    facts_cfg.min_statements_block,
);
}
