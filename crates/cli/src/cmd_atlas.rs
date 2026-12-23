use super::Ctx;
use super::cmd_common::{config_dir_abs, json_for_display, status_map_from};
use std::collections::BTreeSet;
use mcview_index::Index;

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let index = &mut ctx.index;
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
    // Test code, settled before the graph is borrowed again (the same
    // predicate `--diagram` uses in `cmd_diagram`): T-DIA-03 needs it
    // twice — the module life colour leaves tests out, and the DIA-02
    // module drawing is built over the firm non-test edges. `test_scope`
    // borrows the index immutably while `views_graph` borrows it
    // mutably, so the sites are cloned out first and that borrow ends.
    let en_test: BTreeSet<(String, u32, String)> = {
        let sitios: Vec<(String, u32, String)> = {
            let vg = index.views_graph();
            vg.symbols
                .iter()
                .map(|s| (s.file.clone(), s.line, s.name.clone()))
                .collect()
        };
        let scope = index.test_scope();
        sitios
            .into_iter()
            .filter(|(file, line, name)| {
                scope.is_test(file, *line, name)
                    || pcfg.area_of(file) == "test"
                    || mcview_views::signals::es_test(name, file)
            })
            .collect()
    };
    let vgraph = index.views_graph();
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
    let es_test = |file: &str, line: u32, name: &str| {
        en_test.contains(&(file.to_owned(), line, name.to_owned()))
    };
    let modelo = mcview_views::atlas::build_excluding_tests(
        vgraph,
        &pcfg,
        &rank,
        &status_map,
        &roots,
        only.as_ref(),
        seam.as_ref(),
        "layer",
        &es_test,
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
    // T-DIA-03: the module level is drawn with the DIA-02 placement
    // (`diagram_layout::layout` over the common diagram model) inside
    // the same canvas page; file/symbol levels keep the circle canvas.
    // With a live dispatch seam the model carries its diamond node,
    // which the diagram has no node for, so the page keeps today's
    // drawing there. A surface slice (`--origin`) filters the diagram
    // to the modules the model actually carries.
    let colocado = if seam.as_ref().map(|s| s.via.is_empty()).unwrap_or(true) {
        let mut diagrama = mcview_views::diagram::build(
            vgraph, &pcfg, &rank, &status_map, &roots, es_test, None,
        );
        let ids: BTreeSet<String> =
            modelo.levels.module_.nodes.iter().map(|n| n.id.clone()).collect();
        diagrama.nodes.retain(|n| ids.contains(&n.id));
        diagrama.edges.retain(|e| ids.contains(&e.from) && ids.contains(&e.to));
        diagrama
            .omitted
            .retain(|o| ids.contains(&o.from) && ids.contains(&o.to));
        Some(mcview_views::diagram_layout::layout(&diagrama))
    } else {
        None
    };
    println!(
        "{}",
        mcview_views::canvas::page_datos_dia(&modelo.project, &datos, colocado.as_ref())
    );
    return;
}
}
