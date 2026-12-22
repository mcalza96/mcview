use super::Ctx;
use super::cmd_common::{py_count_repr};

pub(crate) fn run(ctx: &mut Ctx) -> i32 {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let vgraph = index.views_graph();
    let pcfg = ctx.pcfg.clone();
    let rank = ctx.rank.clone();
    if let Some((from, to)) = &args.propose {
        let outcome =
            mcview_views::locks::propose(vgraph, &pcfg, &rank, from, to, 10);
        if args.json {
            println!("{}", serde_json::to_string_pretty(&outcome).unwrap());
            return 0;
        }
        if let Some(e) = outcome.get("error").and_then(serde_json::Value::as_str) {
            println!("\n  {e}\n");
            return 0;
        }
        let get_str = |k: &str| {
            outcome
                .get(k)
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        println!("\n  CANDIDATES — {} → {}\n", get_str("src"), get_str("dst"));
        let candidates = outcome
            .get("candidates")
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default();
        if candidates.is_empty() {
            println!("    {}\n", get_str("no_candidates"));
            if let Some(dp) = outcome
                .get("direct_path")
                .and_then(serde_json::Value::as_array)
            {
                for step in dp.iter().take(6) {
                    println!("      ↳ {}", step.as_str().unwrap_or_default());
                }
            }
            println!();
        } else {
            for c in &candidates {
                let field = |k: &str| c.get(k).and_then(serde_json::Value::as_str).unwrap_or_default();
                println!(
                    "    {:6.2}%  {:12} {:34} {}",
                    c.get("mass_pct").and_then(serde_json::Value::as_f64).unwrap_or(0.0),
                    field("kind"),
                    field("guarantee"),
                    field("loc")
                );
            }
            println!("\n  To lock it, paste into the .toml:\n\n{}", get_str("toml"));
        }
        return 0;
    }
    let report = mcview_views::locks::verify(vgraph, &pcfg);
    // T-RUST-19CA: `--locks` es gate: un contrato BROKEN sale 1. La
    // salida no cambia; solo el código de salida.
    let broken = report
        .get("count")
        .and_then(serde_json::Value::as_object)
        .and_then(|m| m.get(mcview_graph::contracts::BROKEN))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);
    let display_val = |v: &serde_json::Value| match v {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    // A badly written contract verifies nothing, so the gate cannot be green.
    let mut mistyped = false;
    for c in report["locks"].as_array().into_iter().flatten() {
        for field in c.get("mistyped").and_then(serde_json::Value::as_array).into_iter().flatten() {
            mistyped = true;
            eprintln!(
                "mcview: [[locks]] «{}» is badly written: `{}` must be text",
                display_val(&c["name"]),
                display_val(field)
            );
        }
    }
    let code = i32::from(broken > 0 || mistyped);
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
        return code;
    }
    let project = report
        .get("project")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    println!("\n  LOCKS ON CONNECTIONS — {project}\n");
    if let Some(rows) = report.get("locks").and_then(serde_json::Value::as_array) {
        for c in rows {
            println!(
                "    {:9} {}",
                c.get("verdict").and_then(serde_json::Value::as_str).unwrap_or_default(),
                c.get("name").map(display_val).unwrap_or_default()
            );
            if let Some(w) = c.get("why").and_then(serde_json::Value::as_str) {
                if !w.is_empty() {
                    println!("              {w}");
                }
            }
            if let Some(p) = c.get("path").and_then(serde_json::Value::as_array) {
                for step in p.iter().take(6) {
                    println!("              ↳ {}", step.as_str().unwrap_or_default());
                }
            }
        }
    }
    let count: Vec<(String, i64)> = report
        .get("count")
        .and_then(serde_json::Value::as_object)
        .map(|m| {
            m.iter()
                .map(|(k, v)| (k.clone(), v.as_i64().unwrap_or(0)))
                .collect()
        })
        .unwrap_or_default();
    println!("\n  {}\n", py_count_repr(&count));
    code
}
