use super::Ctx;
use super::cmd_common::{py_slice_len};
use super::cmd_seams::{is_empty, NOT_DETECTED_YET};

/// Espejo de `views/seams.py:print_reach`.
fn print_reach_rows(rows: &[mcview_views::seams::ReachRow], top: i64, undetected: bool) {
    println!("\n  REACHABILITY BY NAME — {} exported literals\n", rows.len());
    for e in mcview_views::seams::REACH_STATUSES {
        let n = rows.iter().filter(|f| f.status == e).count();
        println!("    {n:4}  {e}");
    }
    if undetected {
        println!("\n  {NOT_DETECTED_YET}");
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
                extra = format!("   only in: {}", bases.join(", "));
            }
            println!("     {:<44} {:<26}{extra}", f.literal, where_base);
        }
        if hits.len() > take {
            println!("     … and {} more", hits.len() - take);
        }
    }
    println!("\n  ORPHAN = nobody writes that name.  INERT_ONLY = only artifacts that do not");
    println!("  make it selectable write it (docs, tests): it looks alive and is never offered.");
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
    let mentions = mcview_views::seams::scan_mentions(
        &lits,
        &facts_cfg.root,
        &[root_string],
        &mut excludes,
        mcview_views::seams::DEFAULT_TOPE_BYTES,
    );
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
    let undetected = cat.declarado && is_empty(&cat);
    if args.json {
        if undetected {
            eprintln!("  {NOT_DETECTED_YET}");
        }
        println!("{}", serde_json::to_string_pretty(&rows).unwrap());
        return;
    }
    print_reach_rows(&rows, args.limit, undetected);
    return;
}
