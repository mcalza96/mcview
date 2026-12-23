use super::Ctx;
use super::cmd_common::json_for_display;
use mcview_index::WorkspaceSeams;
use mcview_views::display::display;
use mcview_views::seams::{Bridge, Catalog};

/// Por qué un catálogo declarado salió vacío: el lenguaje no se lee, o la
/// declaración no calza con nada. `None` cuando hay algo que mostrar o no
/// hay declaración.
pub(crate) fn why_empty(name: &str, language: &str, cat: &Catalog) -> Option<String> {
    if !cat.declarado || !(cat.exports.is_empty() && cat.touches.is_empty() && cat.consumes.is_empty()) {
        return None;
    }
    let keys = match language {
        "python" => "exports_tool, exports_route, touches_table, touches_rpc, consumes_route, consumes_tool",
        "typescript" => {
            "exports_route_files, exports_route_base, touches_table, touches_rpc, consumes_route, consumes_tool"
        }
        _ => {
            return Some(format!(
                "{name}: `[seams]` is declared, but seam literals are detected only in Python and TypeScript, \
                 not in {language}: the result is empty for that reason, not because of your declaration."
            ))
        }
    };
    Some(format!(
        "{name}: `[seams]` is declared, but no literal in the code matches it. \
         Keys read in {language}: {keys}. A dynamically built literal is not detected."
    ))
}

/// Lo que `--bridges` y `mcview_seams` dicen además de los puentes: qué
/// proyecto declara costuras y no tiene ninguna y, si no hay puentes, por qué.
/// Solo culpa a la declaración cuando de verdad falta, y nombra dónde.
pub(crate) fn bridges_notes(ws: &WorkspaceSeams, bridges: &[Bridge]) -> Vec<String> {
    let mut notes: Vec<String> = ws
        .catalogs
        .iter()
        .filter_map(|(name, cat)| why_empty(name, ws.languages.get(name)?, cat))
        .collect();
    if !bridges.is_empty() {
        return notes;
    }
    let mut projects = ws.catalogs.keys().chain(&ws.undeclared);
    if let (Some(only), None) = (projects.next(), projects.next()) {
        notes.push(format!("none. {only} is the only project here: a bridge needs two."));
    } else if !ws.undeclared.is_empty() {
        notes.push(format!("none. `[seams]` is undeclared on one side: {}.", ws.undeclared.join(", ")));
    } else if notes.is_empty() {
        notes.push("none. Every project declares `[seams]`, and no literal of one matches another's.".to_owned());
    }
    notes
}

/// El catálogo como JSON, el mismo en `--seams --json` y en `mcview_seams`.
pub(crate) fn catalog_json(cat: &Catalog) -> serde_json::Value {
    let mut out = serde_json::json!({
        "exports": cat.exports,
        "touches": cat.touches,
        "consumes": cat.consumes,
        "declarado": cat.declarado,
    });
    if cat.declarado {
        out["in_product"] = serde_json::json!(cat.in_product);
    }
    out
}

/// Espejo de `views/seams.py:print_rows` (rama declarada).
fn print_seams(name: &str, cat: &Catalog) {
    if !cat.declarado {
        println!(
            "\n  {}: no `[seams]` in the .toml — nothing declared to detect.",
            display(name)
        );
        println!("  It is optional: without it the rest of the tool works the same.\n");
        return;
    }
    println!("\n  COSTURAS — {}", display(name));
    println!("  the literals through which this project joins others\n");
    for (side, glosa) in [
        ("exports", "what others can ask it for"),
        ("touches", "the resources it uses"),
        ("consumes", "what it asks of others"),
    ] {
        let mapping = match side {
            "exports" => &cat.exports,
            "touches" => &cat.touches,
            _ => &cat.consumes,
        };
        if mapping.is_empty() {
            continue;
        }
        println!("  ── {} ── {glosa}", side.to_uppercase());
        for (kind, entries) in mapping {
            println!("    {}: {} distintos", display(kind), entries.len());
            let mut ordered: Vec<(&String, &Vec<String>)> = entries.iter().collect();
            ordered.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
            for (lit, locs) in ordered.into_iter().take(12) {
                let shown: String = display(&lit.chars().take(58).collect::<String>());
                println!("      {:3}×  {shown}", locs.len());
            }
        }
        println!();
    }
}

pub(crate) fn run(ctx: &mut Ctx) {
    let name = &ctx.pcfg.name;
    let cat = ctx.index.seams_catalog();
    let empty = why_empty(name, &ctx.facts_cfg.language, &cat);
    if ctx.args.json {
        if let Some(why) = empty {
            eprintln!("  {}", display(&why));
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(catalog_json(&cat))).unwrap()
        );
        return;
    }
    match empty {
        Some(why) => println!("\n  {}\n", display(&why)),
        None => print_seams(name, &cat),
    }
}
