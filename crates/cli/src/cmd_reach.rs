use super::Ctx;
use super::cmd_common::{json_for_display, py_slice_len};
use mcview_views::display::display;
use super::cmd_seams::why_empty;

/// Espejo de `views/seams.py:print_reach`.
fn print_reach_rows(rows: &[mcview_views::seams::ReachRow], top: i64, empty: Option<&str>) {
    println!("\n  REACHABILITY BY NAME — {} exported literals\n", rows.len());
    for e in mcview_views::seams::REACH_STATUSES {
        let n = rows.iter().filter(|f| f.status == e).count();
        println!("    {n:4}  {e}");
    }
    if let Some(why) = empty {
        println!("\n  {}", display(why));
        return;
    }
    if rows.is_empty() {
        println!("\n  (no exported literals of the requested kinds — is [seams] declared?)");
        return;
    }
    let take = py_slice_len(rows.len(), top);
    for e in ["ORPHAN", "INERT_ONLY"] {
        let hits: Vec<&mcview_views::seams::ReachRow> =
            rows.iter().filter(|f| f.status == e).collect();
        if hits.is_empty() {
            continue;
        }
        println!("\n  ── {e}  ({})", hits.len());
        for f in hits.iter().take(take) {
            let where0 = f.declared_in.first().cloned().unwrap_or_else(|| "?".to_owned());
            let where_base = where0.rsplit('/').next().unwrap_or(&where0);
            let mut extra = String::new();
            if e == "INERT_ONLY" {
                let bases: Vec<&str> = f
                    .mentioned_in
                    .iter()
                    .take(3)
                    .map(|x| x.rsplit('/').next().unwrap_or(x.as_str()))
                    .collect();
                extra = format!(
                    "   only in: {}",
                    bases.iter().map(|b| display(b)).collect::<Vec<_>>().join(", ")
                );
            }
            println!(
                "     {:<44} {:<26}{extra}",
                display(&f.literal),
                display(where_base)
            );
        }
        if hits.len() > take {
            println!("     … and {} more", hits.len() - take);
        }
    }
    println!("\n  ORPHAN = nobody writes that name.  INERT_ONLY = only artifacts that do not");
    println!("  make it selectable write it (docs, tests): it looks alive and is never offered.");
}

/// La declaración no es una mención: `file` solo cuenta si escribe `lit` más
/// veces de las que lo declara.
fn only_declares(file: &str, lit: &str, locs: &[String]) -> bool {
    let declared = locs
        .iter()
        .filter_map(|l| l.rsplit_once(':'))
        .filter(|(rel, _)| std::path::Path::new(file).ends_with(rel))
        .count();
    declared > 0
        && std::fs::read_to_string(file).is_ok_and(|txt| txt.matches(lit).count() <= declared)
}

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let facts_cfg = ctx.facts_cfg.clone();
    let cat = index.seams_catalog();
    let mut lits: Vec<String> = cat
        .exports
        .get("tool")
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    lits.sort();
    lits.dedup();
    let root_string = facts_cfg.root.to_string_lossy().into_owned();
    let mut excludes = facts_cfg.dir_excludes();
    let mut mentions = mcview_views::seams::scan_mentions(
        &lits,
        &facts_cfg.root,
        &[root_string],
        &mut excludes,
        mcview_views::seams::DEFAULT_TOPE_BYTES,
    );
    if let Some(tools) = cat.exports.get("tool") {
        for (lit, locs) in tools {
            if let Some(files) = mentions.get_mut(lit) {
                files.retain(|f| !only_declares(f, lit, locs));
            }
        }
    }
    let seams_table = match &facts_cfg.seams {
        toml::Value::Table(t) => Some(t),
        _ => None,
    };
    let str_list = |key: &str| -> Vec<String> {
        seams_table
            .and_then(|t| t.get(key))
            .and_then(toml::Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    let rows = mcview_views::seams::reachability(
        &cat,
        &mentions,
        &str_list("inert"),
        &["tool".to_owned()],
        &str_list("selectors"),
    );
    let empty = why_empty(&ctx.pcfg.name, &facts_cfg.language, &cat);
    if args.json {
        if let Some(why) = empty {
            eprintln!("  {}", display(&why));
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(
                serde_json::to_value(&rows).unwrap()
            ))
            .unwrap()
        );
        return;
    }
    print_reach_rows(&rows, args.limit, empty.as_deref());
    return;
}
