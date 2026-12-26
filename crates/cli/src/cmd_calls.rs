use super::Ctx;
use mcview_views::display_message;

/// `--calls FUNC` (T-RUST-19BE): where each call of a function goes and
/// how the graph resolved it, in appearance order. The rows are the
/// graph's own decision-point records (`mcview_views::calls` only caps
/// and counts); `--json` prints the same report the MCP tool returns.
pub(crate) fn run(ctx: &mut Ctx) -> i32 {
    let target = ctx.args.calls.clone().expect("--calls without value");
    // The call-sites entry is read only here, on demand (19BE rework):
    // every other command works from the main derived blob alone.
    let _ = ctx.index.call_sites();
    let report = mcview_views::calls::calls_for(ctx.index.views_graph(), &ctx.pcfg, &target);
    match report {
        Err(e) => {
            if ctx.args.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({"error": e})).unwrap()
                );
            } else {
                eprintln!("{}", display_message(&e));
            }
            2
        }
        Ok(r) => {
            if ctx.args.json {
                println!("{}", serde_json::to_string_pretty(&r).unwrap());
            } else {
                println!(
                    "calls of {} ({} calls, {} by-name-only)",
                    display_message(&r.target),
                    r.calls.len(),
                    r.by_name_only_count
                );
                for c in &r.calls {
                    let dest = if c.targets.is_empty() {
                        "unresolved".to_owned()
                    } else if c.target_count == 1 {
                        c.targets[0].clone()
                    } else {
                        let mut s = format!("several ({}): {}", c.target_count, c.targets.join(", "));
                        if c.omitted_target_count > 0 {
                            s.push_str(&format!(" (+{} omitted)", c.omitted_target_count));
                        }
                        s
                    };
                    let strong = if c.strong { " (strong)" } else { "" };
                    let receiver = match &c.receiver_type {
                        Some(t) => format!(" (receiver: {t})"),
                        None => String::new(),
                    };
                    let within = match &c.within {
                        Some(f) => format!(" (inside {f})"),
                        None => String::new(),
                    };
                    // Names come from the analyzed repository: escaped, so none
                    // of them can open a line of its own (T-SEG-01).
                    let row = format!(
                        "{}: {} -> {} [{}]{strong}{receiver}{within}",
                        c.line, c.name, dest, c.resolution
                    );
                    println!("  {}", display_message(&row));
                }
                println!("\n{}", r.caveat);
            }
            0
        }
    }
}
