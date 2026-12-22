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
    let (d, v) = match compute(Path::new(&repo), cfg_path, reference, args.fan_in) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    if args.json {
        let mut out = to_json(&d, &v);
        match changed_symbols(Path::new(&repo), cfg_path, reference) {
            Ok(cs) => {
                if let serde_json::Value::Object(m) = &mut out {
                    m.insert("changed_symbols".to_owned(), serde_json::Value::Array(cs));
                }
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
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
    for h in mcview_views::diff::best_twins(&d.duplicacion_introducida)
        .into_iter()
        .take(8)
    {
        let c = &h.components;
        let clase = if h.confidence >= mcview_views::diff::ALTA_CONFIANZA {
            "likely"
        } else {
            "shape-only"
        };
        let calls = if c.shared_calls.is_empty() {
            "-".to_owned()
        } else {
            c.shared_calls.join(", ")
        };
        let fields = if c.shared_fields.is_empty() {
            "-".to_owned()
        } else {
            c.shared_fields.join(", ")
        };
        println!(
            "\n    ⚠ structural twin {:.2} {clase}: {}  {}  [{}]  twin {}  shape {:.2}  stmts {}/{}  calls {calls}  fields {fields}",
            h.confidence,
            h.name,
            h.file,
            h.area,
            h.twin,
            c.shape,
            c.statements,
            c.twin_statements
        );
    }
    println!();
    return;
}

/// Both snapshots and their comparison: the one computation `--diff` and
/// the MCP `mcview_diff` share (T-RUST-19CJ).
pub(crate) fn compute(
    repo: &Path,
    cfg_path: &str,
    reference: &str,
    fan_in: usize,
) -> Result<(mcview_views::diff::DiffReport, mcview_views::diff::Verdict), String> {
    let before = Index::snapshot_of(repo, Some(reference), Path::new(cfg_path))?;
    let after = Index::snapshot_of(repo, None, Path::new(cfg_path))?;
    let d = mcview_views::diff::compare_with_fan_in(&before, &after, fan_in);
    let v = mcview_views::diff::verdict(&d);
    Ok((d, v))
}

/// The `--diff --json` object.
pub(crate) fn to_json(
    d: &mcview_views::diff::DiffReport,
    v: &mcview_views::diff::Verdict,
) -> serde_json::Value {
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
        "perdieron_produccion".to_owned(),
        serde_json::to_value(&d.perdieron_produccion).unwrap(),
    );
    out.insert(
        "lost_last_product_use".to_owned(),
        serde_json::to_value(&d.lost_last_product_use).unwrap(),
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
    out.insert("movidas".to_owned(), serde_json::json!(d.movidas));
    serde_json::Value::Object(out)
}

/// `--diff REF --json`'s `changed_symbols` (T-RUST-19DC): one entry per
/// function or method that existed at `reference` and whose text changed
/// in the working tree, with the firm callers that sit outside the change.
/// `change` is `signature` when the header changed (the compiler checks
/// the callers) and `body` otherwise (same signature, new behaviour: the
/// risk no compiler catches). Functions new in the tree are not listed:
/// nothing called them before.
pub(crate) fn changed_symbols(
    repo: &Path,
    cfg_path: &str,
    reference: &str,
) -> Result<Vec<serde_json::Value>, String> {
    let mut idx = Index::open(Path::new(cfg_path))?;
    let root = idx.config().root.clone();
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let prefix = canon(&root)
        .strip_prefix(canon(repo))
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    let git = |args: &[&str]| -> Result<Vec<u8>, String> {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(args)
            .output()
            .map_err(|e| format!("git {}: {e}", args.join(" ")))?;
        if !out.status.success() {
            return Err(format!(
                "git {}: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        Ok(out.stdout)
    };
    let scope = if prefix.as_os_str().is_empty() {
        ".".to_owned()
    } else {
        prefix.to_string_lossy().into_owned()
    };
    // Repo-relative path → project-relative path (the graph's `file`).
    let rel = |p: &str| -> Option<String> {
        Path::new(p)
            .strip_prefix(&prefix)
            .ok()
            .map(|r| r.to_string_lossy().replace('\\', "/"))
    };
    let names = |raw: Vec<u8>| -> Vec<String> {
        raw.split(|b| *b == 0)
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect()
    };
    let modified = names(git(&["diff", "-z", "--name-only", "--diff-filter=M", reference, "--", &scope])?);
    // Every file the change touches, new and untracked ones included: a
    // caller there is part of the change, not outside it.
    let mut touched: std::collections::BTreeSet<String> = names(git(&[
        "diff", "-z", "--name-only", "--diff-filter=AMR", reference, "--", &scope,
    ])?)
    .iter()
    .filter_map(|p| rel(p))
    .collect();
    touched.extend(
        names(git(&["ls-files", "-z", "--others", "--exclude-standard", "--", &scope])?)
            .iter()
            .filter_map(|p| rel(p)),
    );

    let graph = idx.views_graph().clone();
    let sym_idx = graph.index();
    let outside = mcview_views::orient::firm_callers_from_outside(&graph, &touched);
    let mut out = Vec::new();
    for repo_path in &modified {
        let Some(file) = rel(repo_path) else { continue };
        let Ok(before_raw) = git(&["show", &format!("{reference}:{repo_path}")]) else {
            continue;
        };
        let before = String::from_utf8_lossy(&before_raw).into_owned();
        let Ok(after) = std::fs::read_to_string(root.join(&file)) else { continue };
        let (Some(bf), Some(af)) = (
            mcview_extract::extract_for_path(&file, &before),
            mcview_extract::extract_for_path(&file, &after),
        ) else {
            continue;
        };
        let funcs = |ff: &mcview_facts::FileFacts| -> Vec<(String, String, u32, u32)> {
            ff.symbols
                .iter()
                .filter(|s| s.kind == "function" || s.kind == "method")
                .map(|s| (s.name.clone(), s.kind.clone(), s.line, s.end))
                .collect()
        };
        let (bfuncs, afuncs) = (funcs(&bf), funcs(&af));
        // Same (name, kind) pairs by order of appearance: overloads and
        // homonymous methods of different types stay apart.
        let mut seen: std::collections::BTreeMap<(String, String), usize> = Default::default();
        for (name, kind, line, end) in &afuncs {
            let k = (name.clone(), kind.clone());
            let nth = *seen.entry(k.clone()).and_modify(|n| *n += 1).or_insert(0);
            let Some((_, _, bline, bend)) = bfuncs
                .iter()
                .filter(|(n, kd, _, _)| n == name && kd == kind)
                .nth(nth)
            else {
                continue;
            };
            let old = slice(&before, *bline, *bend);
            let new = slice(&after, *line, *end);
            if old == new {
                continue;
            }
            let change = if signature(&old) != signature(&new) {
                "signature"
            } else {
                "body"
            };
            // T-RUST-19DJ: a body change names the sibling match/if arms it
            // did not touch. Only Rust knows arms; elsewhere the field is
            // absent, never a false empty.
            let untouched = if change == "body"
                && mcview_extract::entry_for_path(&file).map(|e| e.id) == Some("rust")
            {
                Some(
                    mcview_extract::untouched_arms(&old, &new)
                        .into_iter()
                        .map(|a| {
                            serde_json::json!({
                                "loc": format!("{file}:{}", *line + a.line - 1),
                                "arm": a.arm,
                            })
                        })
                        .collect::<Vec<_>>(),
                )
            } else {
                None
            };
            let id = graph
                .symbols
                .iter()
                .find(|s| s.file == file && s.line == *line && &s.name == name)
                .map(|s| s.id.clone());
            let total = id
                .as_deref()
                .map(|id| {
                    graph
                        .strong_edges
                        .iter()
                        .filter(|(src, dsts)| {
                            src.as_str() != id
                                && dsts.iter().any(|d| {
                                    d == id
                                        && mcview_views::orient::call_site_with(&graph, &sym_idx, src, d)
                                            .is_some()
                                })
                        })
                        .count()
                })
                .unwrap_or(0);
            let outside_sites = id
                .as_deref()
                .and_then(|id| outside.get(id))
                .cloned()
                .unwrap_or_default();
            let mut entry = serde_json::json!({
                "symbol": name,
                "loc": format!("{file}:{line}"),
                "end_line": end,
                "change": change,
                "callers_outside_diff": outside_sites,
                "callers_total": total,
            });
            if let Some(arms) = untouched {
                entry["untouched_arms"] = serde_json::Value::Array(arms);
            }
            out.push(entry);
        }
    }
    Ok(out)
}

/// Lines `line..=end` (1-based) of `text`.
fn slice(text: &str, line: u32, end: u32) -> String {
    let (a, b) = (line.max(1) as usize - 1, end.max(line) as usize);
    text.lines()
        .skip(a)
        .take(b.saturating_sub(a))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The header of a definition, whitespace collapsed: everything before
/// the first `{` (Rust, Go, TS/JS), or through the first line ending in
/// `:` (Python), else the first line.
fn signature(def: &str) -> String {
    let mut head = String::new();
    for l in def.lines() {
        if let Some(i) = l.find('{') {
            head.push_str(&l[..i]);
            break;
        }
        head.push_str(l);
        head.push(' ');
        if l.trim_end().ends_with(':') {
            break;
        }
    }
    if head.trim().is_empty() {
        head = def.lines().next().unwrap_or("").to_owned();
    }
    head.split_whitespace().collect::<Vec<_>>().join(" ")
}
