use super::Ctx;
use mcview_facts::Config as FactsConfig;

/// `ProjectInput` para `seams::detect` con observaciones vacías. Sin `[seams]`
/// declarado no se usa (rama trivial); con declaración, los literales no
/// tienen productor en el extract (delta declarado, causa
/// `python_extract.rs:417-419` + `seams.rs` fuera de alcance).
pub(crate) fn seams_input(facts_cfg: &FactsConfig) -> mcview_views::seams::ProjectInput {
    let seams: mcview_views::seams::SeamsConfig = facts_cfg
        .seams
        .clone()
        .try_into()
        .unwrap_or_default();
    mcview_views::seams::ProjectInput {
        name: facts_cfg.name.clone(),
        language: facts_cfg.language.clone(),
        seams: Some(seams),
        py: Default::default(),
        ts: Default::default(),
    }
}

/// Con `[seams]` declarado el catálogo sale vacío porque nadie extrae los
/// literales todavía (AUD-22), no porque la declaración esté mal.
pub(crate) const NOT_DETECTED_YET: &str =
    "`[seams]` is declared, but this version does not detect seam literals yet:\n  \
     the result is empty for that reason, not because of your declaration.";

pub(crate) fn is_empty(cat: &mcview_views::seams::Catalog) -> bool {
    cat.exports.is_empty() && cat.touches.is_empty() && cat.consumes.is_empty()
}

/// Espejo de `views/seams.py:print_rows` (rama declarada).
fn print_seams(name: &str, cat: &mcview_views::seams::Catalog) {
    if !cat.declarado {
        println!("\n  {name}: no `[seams]` in the .toml — nothing declared to detect.");
        println!("  It is optional: without it the rest of the tool works the same.\n");
        return;
    }
    println!("\n  COSTURAS — {name}");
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
            println!("    {kind}: {} distintos", entries.len());
            let mut ordered: Vec<(&String, &Vec<String>)> = entries.iter().collect();
            ordered.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
            for (lit, locs) in ordered.into_iter().take(12) {
                let shown: String = lit.chars().take(58).collect();
                println!("      {:3}×  {shown}", locs.len());
            }
        }
        println!();
    }
}

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let facts_cfg = ctx.facts_cfg.clone();
    let pcfg = ctx.pcfg.clone();
    let declared = matches!(&facts_cfg.seams, toml::Value::Table(t) if !t.is_empty());
    if args.json {
        if !declared {
            let out = serde_json::json!({
                "exports": {},
                "touches": {},
                "consumes": {},
                "declarado": false,
            });
            println!("{}", serde_json::to_string_pretty(&out).unwrap());
        } else {
            let input = seams_input(&facts_cfg);
            let cat = mcview_views::seams::detect(&input);
            if is_empty(&cat) {
                eprintln!("  {NOT_DETECTED_YET}");
            }
            let out = serde_json::json!({
                "exports": cat.exports,
                "touches": cat.touches,
                "consumes": cat.consumes,
                "declarado": true,
            });
            println!("{}", serde_json::to_string_pretty(&out).unwrap());
        }
        return;
    }
    if !declared {
        println!("\n  {}: no `[seams]` in the .toml — nothing declared to detect.", pcfg.name);
        println!("  It is optional: without it the rest of the tool works the same.\n");
        return;
    }
    let input = seams_input(&facts_cfg);
    let cat = mcview_views::seams::detect(&input);
    if is_empty(&cat) {
        println!("\n  {}: {NOT_DETECTED_YET}\n", pcfg.name);
        return;
    }
    print_seams(&pcfg.name, &cat);
    return;
}
