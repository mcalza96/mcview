use super::Ctx;
use super::cmd_common::{json_for_display, py_slice_len};
use mcview_views::display::display;

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let vgraph = index.views_graph();
    let rank = ctx.rank.clone();
    let census = ctx.census.clone();
    let dead_ids: Vec<String> = census
        .levels
        .get("DEAD_CANDIDATE")
        .map(|s| s.iter().cloned().collect())
        .unwrap_or_default();
    let rows = mcview_views::heatmap::deletion_risk(vgraph, &dead_ids, &rank);
    if args.json {
        let take = py_slice_len(rows.len(), args.limit);
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(
                serde_json::to_value(&rows[..take]).unwrap()
            ))
            .unwrap()
        );
        return;
    }
    let mut grouped: Vec<(String, Vec<&mcview_views::heatmap::DeletionRisk>)> =
        Vec::new();
    for f in &rows {
        if let Some(g) = grouped.iter_mut().find(|(file, _)| *file == f.file) {
            g.1.push(f);
        } else {
            grouped.push((f.file.clone(), vec![f]));
        }
    }
    let mut res: Vec<(String, usize, f64, f64)> = grouped
        .iter()
        .map(|(file, v)| {
            let mean = v.iter().map(|x| x.risk).sum::<f64>() / v.len() as f64;
            (file.clone(), v.len(), mean, v[0].dead_frac)
        })
        .collect();
    res.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
    println!(
        "\n  DELETION RISK — {} candidates across {} files",
        rows.len(),
        grouped.len()
    );
    println!("  from SAFEST to RISKIEST. It does not change the verdict, it changes the order.\n");
    println!("  {:46} {:>7} {:>6} {:>7}", "file", "dead", "%file", "risk");
    let trunc = |s: &str| -> String { display(&s.chars().take(46).collect::<String>()) };
    for r in res.iter().take(12) {
        println!(
            "  {:46} {:7} {:5.0}% {:7.3}",
            trunc(&r.0),
            r.1,
            100.0 * r.3,
            r.2
        );
    }
    println!("  {:46}", "…");
    for r in res.iter().rev().take(5).rev() {
        println!(
            "  {:46} {:7} {:5.0}% {:7.3}",
            trunc(&r.0),
            r.1,
            100.0 * r.3,
            r.2
        );
    }
    println!("\n  It ranks by IMPACT if the verdict is wrong, NOT by the probability");
    println!("  that it is: a dead symbol in a hot zone breaks more when deleted.");
    println!("  (The hypothesis 'hot zone = more false positives' was refuted:");
    println!("   the 4 worst-ranked turned out to be genuinely dead.)\n");
    return;
}
