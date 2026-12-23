use super::Ctx;
use super::cmd_common::json_for_display;
use std::collections::BTreeMap;

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let vgraph = index.views_graph();
    let pcfg = ctx.pcfg.clone();
    let rank = ctx.rank.clone();
    let census = ctx.census.clone();
    let obsmap: BTreeMap<String, i64> = census.observed.clone();
    let bp = mcview_views::blueprint::build(
        &vgraph,
        &pcfg,
        &rank,
        if args.runtime { Some(&obsmap) } else { None },
    );
    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(
                serde_json::to_value(&bp).unwrap()
            ))
            .unwrap()
        );
    } else {
        println!("{}", mcview_views::blueprint::report(&bp));
    }
    return;
}
