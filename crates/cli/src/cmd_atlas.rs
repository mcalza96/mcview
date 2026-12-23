use super::Ctx;
use super::cmd_common::{config_dir_abs, json_for_display, status_map_from};
use std::collections::BTreeSet;
use mcview_index::Index;

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let vgraph = index.views_graph();
    let cfg_path = ctx.cfg_path.clone();
    let pcfg = ctx.pcfg.clone();
    let rank = ctx.rank.clone();
    let census = ctx.census.clone();
if args.atlas && args.workshop {
    let modelo = match Index::workshop_for(&config_dir_abs(&cfg_path)) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{}", mcview_views::display_message(&e));
            std::process::exit(1);
        }
    };
    if args.json {
        println!(
            "{}",
            serde_json::to_string(&json_for_display(modelo.clone())).unwrap()
        );
        return;
    }
    let title = modelo
        .get("project")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let datos = serde_json::to_string(&modelo).unwrap();
    println!("{}", mcview_views::canvas::page_datos(&title, &datos));
    return;
}

if args.atlas {
    let status_map = status_map_from(&census.levels);
    let sym_idx = vgraph.index();
    let mut roots: BTreeSet<String> = vgraph
        .product_roots
        .iter()
        .filter(|r| {
            sym_idx
                .get(r)
                .map(|s| pcfg.is_product(&s.file))
                .unwrap_or(false)
        })
        .cloned()
        .collect();
    let mut only: Option<BTreeSet<String>> = None;
    let mut seam: Option<mcview_views::atlas::Seam> = None;
    if let Some(surface) = &args.origin {
        let sr = mcview_views::atlas::from_surface(vgraph, &pcfg, surface);
        if let Some(err) = sr.error {
            eprintln!("  {}", mcview_views::display_message(&err));
            std::process::exit(1);
        }
        roots = sr.entries;
        only = Some(sr.reachable);
        seam = sr.seam;
    }
    let modelo = mcview_views::atlas::build(
        vgraph,
        &pcfg,
        &rank,
        &status_map,
        &roots,
        only.as_ref(),
        seam.as_ref(),
        "layer",
    );
    let mut v = serde_json::to_value(&modelo).unwrap();
    if let serde_json::Value::Object(obj) = &mut v {
        obj.insert(
            "surface".to_owned(),
            serde_json::to_value(&args.origin).unwrap(),
        );
    }
    if args.json {
        println!("{}", serde_json::to_string(&json_for_display(v.clone())).unwrap());
        return;
    }
    let datos = serde_json::to_string(&v).unwrap();
    println!(
        "{}",
        mcview_views::canvas::page_datos(&modelo.project, &datos)
    );
    return;
}
}
