use super::Args;
use super::cmd_common::{py_float, git_capture};
use std::path::Path;
use mcview_index::Index;

pub(crate) fn run(args: &Args, cfg_path: &str, reference: &str) {
    let repo = match git_capture(&["rev-parse", "--show-toplevel"]) {
        Some(r) => r,
        None => {
            eprintln!("git rev-parse failed");
            std::process::exit(1);
        }
    };
    let repo_path = Path::new(&repo);
    let before = match Index::snapshot_of(repo_path, Some(reference), Path::new(&cfg_path)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let after = match Index::snapshot_of(repo_path, None, Path::new(&cfg_path)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let d = mcview_views::diff::compare_with_fan_in(&before, &after, args.fan_in);
    let v = mcview_views::diff::verdict(&d);
    if args.json {
        let mut out = serde_json::Map::new();
        out.insert("verdict".to_owned(), serde_json::json!(v.label));
        out.insert("signals".to_owned(), serde_json::json!(v.signals));
        out.insert(
            "duplicacion_introducida".to_owned(),
            serde_json::to_value(&d.duplicacion_introducida).unwrap(),
        );
        out.insert(
            "huerfanos_nuevos".to_owned(),
            serde_json::to_value(&d.huerfanos_nuevos).unwrap(),
        );
        out.insert(
            "new_edges".to_owned(),
            serde_json::to_value(&d.new_edges).unwrap(),
        );
        out.insert(
            "net_symbols".to_owned(),
            serde_json::to_value(&d.net_symbols).unwrap(),
        );
        out.insert("net_total".to_owned(), serde_json::json!(d.net_total));
        out.insert("debiles_delta".to_owned(), serde_json::json!(d.debiles_delta));
        out.insert(
            "concentration".to_owned(),
            serde_json::json!({
                "before": d.concentration.before,
                "after": d.concentration.after,
            }),
        );
        out.insert(
            "change_heat_pct".to_owned(),
            serde_json::json!(d.change_heat_pct),
        );
        out.insert("files_touched".to_owned(), serde_json::json!(d.files_touched));
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::Value::Object(out)).unwrap()
        );
        return;
    }
    println!("\n  DIFF vs {reference} — {}\n", v.label.to_uppercase());
    for s in &v.signals {
        println!("    · {s}");
    }
    if v.signals.is_empty() {
        println!("    no signals");
    }
    if let Some(section) = mcview_views::diff::new_edges_section(&d.new_edges) {
        println!("\n{section}");
    }
    println!("\n  net symbols per area:");
    for (k, n) in &d.net_symbols {
        if *n != 0 {
            println!("    {k:16} {n:+}");
        }
    }
    println!(
        "\n  files touched: {}   mass they represent: {}%",
        d.files_touched,
        py_float(d.change_heat_pct)
    );
    println!(
        "  concentration (files = 50% of usage): {} → {}",
        d.concentration
            .before
            .map(|n| n.to_string())
            .unwrap_or_else(|| "None".to_owned()),
        d.concentration
            .after
            .map(|n| n.to_string())
            .unwrap_or_else(|| "None".to_owned())
    );
    for h in d.duplicacion_introducida.iter().take(8) {
        println!("\n    ⚠ structural twin: {}  {}  [{}]", h.name, h.file, h.area);
    }
    println!();
    return;
}
