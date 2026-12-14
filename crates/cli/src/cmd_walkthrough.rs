use super::Ctx;
use super::cmd_common::{config_dir_abs};
use mcview_index::Index;

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let Some(spec_path) = &args.walkthrough else { return };
    let index = &mut ctx.index;
    let vgraph = index.views_graph();
    let cfg_path = ctx.cfg_path.clone();
    let pcfg = ctx.pcfg.clone();
    let rank = ctx.rank.clone();
    let spec = match mcview_views::walkthrough::load(spec_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let crosses = spec
        .stage
        .iter()
        .any(|st| st.verify.as_deref().unwrap_or("").contains('▸'));
    // (base graph, pcfg, rank, resolver) — project or weave.
    let (bp, failures) = if crosses {
        let weave = match Index::weave_for(&config_dir_abs(&cfg_path)) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        };
        let (wgraph, wpcfg) = Index::weave_views(&weave);
        let wrank = mcview_views::heatmap::pagerank(&wgraph, &wpcfg);
        let bp = mcview_views::blueprint::build(&wgraph, &wpcfg, &wrank, None);
        let failures = mcview_views::walkthrough::verify(&spec, &|target: &str| {
            let (ids, err) = weave.resolve(target);
            (ids.into_iter().collect(), err)
        });
        (bp, failures)
    } else {
        let bp = mcview_views::blueprint::build(vgraph, &pcfg, &rank, None);
        let failures = mcview_views::walkthrough::verify(&spec, &|target: &str| {
            match mcview_views::sequence::resolve(vgraph, &pcfg, target) {
                Ok(ids) => (ids.into_iter().collect(), None),
                Err(e) => (Vec::new(), Some(e)),
            }
        });
        (bp, failures)
    };
    if !failures.is_empty() {
        eprintln!(
            "  the walkthrough does not check out:\n    {}",
            failures.join("\n    ")
        );
        std::process::exit(1);
    }
    let caveats: Vec<(String, String)> = mcview_views::blueprint::CAVEATS
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let svg = mcview_views::walkthrough::draw(&spec, &bp.cuts, &caveats);
    if let Some(png_dest) = &args.png {
        let hecho = mcview_views::walkthrough::to_png(&svg, png_dest);
        println!(
            "{}",
            if hecho.is_some() {
                format!("  wrote {}", png_dest)
            } else {
                "  no converter (rsvg-convert / cairosvg): PNG skipped, SVG below"
                    .to_owned()
            }
        );
        if hecho.is_some() {
            return;
        }
    }
    println!("{svg}");
    return;
}
