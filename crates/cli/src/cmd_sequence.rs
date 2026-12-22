use super::Ctx;
use super::cmd_common::{config_dir_abs, config_label, status_map_from, weave_obs};
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use mcview_index::Index;

/// JSON de `trace` con las claves exactas de `views/sequence.py`.
pub(crate) fn trace_json(outcome: &mcview_views::sequence::TraceOutcome) -> String {
    use mcview_views::sequence::TraceOutcome;
    match outcome {
        TraceOutcome::Error(e) => {
            serde_json::to_string_pretty(&serde_json::json!({"error": e})).unwrap()
        }
        TraceOutcome::Traced(r) => {
            let mut v = serde_json::to_value(r).unwrap();
            if let Some(obj) = v.as_object_mut() {
                let en = obj.remove("en_algun_camino");
                if let Some(v) = en {
                    if !v.is_null() {
                        obj.insert("en_algun_camino".to_owned(), v);
                    }
                }
                let rt = obj.remove("runtime_observados");
                if let Some(serde_json::Value::Array(pair)) = rt {
                    if pair.len() == 2 {
                        obj.insert(
                            "runtime".to_owned(),
                            serde_json::json!({
                                "observados_en_el_relato": pair,
                                "regla": "confirma, no descarta",
                            }),
                        );
                    }
                }
            }
            serde_json::to_string_pretty(&v).unwrap()
        }
    }
}

/// JSON de `reach_all` con las claves exactas de `views/sequence.py`.
/// With `full` (T-RUST-19CH), adds `reachable_ids`: every reached id.
pub(crate) fn reach_json(outcome: &mcview_views::sequence::ReachOutcome, full: bool) -> String {
    use mcview_views::sequence::ReachOutcome;
    match outcome {
        ReachOutcome::Error(e) => {
            serde_json::to_string_pretty(&serde_json::json!({"error": e})).unwrap()
        }
        ReachOutcome::Reached(r) => {
            let mut v = serde_json::to_value(r).unwrap();
            if let Some(obj) = v.as_object_mut() {
                for key in ["executed", "narrated"] {
                    let present = obj.remove(key);
                    if let Some(val) = present {
                        if !val.is_null() {
                            obj.insert(key.to_owned(), val);
                        }
                    }
                }
                if full {
                    obj.insert(
                        "reachable_ids".to_owned(),
                        serde_json::to_value(&r.reachable_ids).unwrap(),
                    );
                }
            }
            serde_json::to_string_pretty(&v).unwrap()
        }
    }
}

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let vgraph = index.views_graph();
    let cfg_path = ctx.cfg_path.clone();
    let pcfg = ctx.pcfg.clone();
    let rank = ctx.rank.clone();
    let proven = ctx.proven.clone();
if args.sequence.is_some() && args.decisions {
    let entry = args.sequence.clone().expect("checked above");
    let Some(dst) = &args.to else {
        eprintln!(
            "  --decisions needs --to: the tree is built between an entry and a \
             destination.\n  e.g. --sequence 'principal▸Ingesta' \
             --to 'principal▸services/enrichment_service.py'"
        );
        std::process::exit(1);
    };
    let weave = match Index::weave_for(&config_dir_abs(&cfg_path)) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let statuses = status_map_from(weave.levels());
    let obs_map: Option<BTreeMap<String, i64>> = if args.runtime {
        let label = config_label(&cfg_path);
        let mut mapped: BTreeMap<String, i64> = BTreeMap::new();
        for (id, t) in index.runtime().clone() {
            let key = format!("{label}▸{id}");
            if weave.graph.symbols.contains_key(&key) {
                mapped.insert(key, t);
            }
        }
        Some(mapped)
    } else {
        None
    };
    let weave_input = Index::weave_input(&weave);
    let outcome = mcview_views::decisions::build(
        &weave_input,
        &entry,
        dst,
        &statuses,
        obs_map.as_ref(),
        !args.no_collapse,
    );
    if args.json {
        match &outcome {
            mcview_views::decisions::DecisionsOutcome::Error(e) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({"error": e})).unwrap()
                );
            }
            mcview_views::decisions::DecisionsOutcome::Model(m) => {
                println!("{}", serde_json::to_string_pretty(m).unwrap());
            }
        }
    } else if args.html {
        match &outcome {
            mcview_views::decisions::DecisionsOutcome::Model(m) => {
                let datos = serde_json::to_string(m).unwrap();
                println!(
                    "{}",
                    mcview_views::canvas::page_datos(&m.project, &datos)
                );
            }
            mcview_views::decisions::DecisionsOutcome::Error(_) => {
                println!("{}", mcview_views::decisions::report(&outcome));
            }
        }
    } else {
        println!("{}", mcview_views::decisions::report(&outcome));
    }
    return;
}

if let Some(entry) = args.sequence.clone() {
    let use_weave = entry.contains('▸');
    let obs_set: Option<BTreeSet<String>> = if args.runtime {
        if proven.is_empty() {
            println!(
                "  no runtime census in .mcview/ or .salud/ — the steps go unmarked (absence of evidence, not evidence of absence)\n"
            );
        }
        if use_weave {
            Some(weave_obs(&proven, &config_label(&cfg_path)))
        } else {
            Some(proven.clone())
        }
    } else {
        None
    };
    let weave_owned: Option<mcview_graph::weave::Weave> = if use_weave {
        match Index::weave_for(&config_dir_abs(&cfg_path)) {
            Ok(w) => Some(w),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    } else {
        None
    };
    let wviews: Option<(
        mcview_views::graph::Graph,
        mcview_views::config::ProjectConfig,
        BTreeMap<String, f64>,
    )> = weave_owned.as_ref().map(|w| {
        let (g, c) = Index::weave_views(w);
        let r = mcview_views::heatmap::pagerank(&g, &c);
        (g, c, r)
    });
    let (graph_ref, cfg_ref, rank_ref): (
        &mcview_views::graph::Graph,
        &mcview_views::config::ProjectConfig,
        &BTreeMap<String, f64>,
    ) = match &wviews {
        Some((g, c, r)) => (g, c, r),
        None => (vgraph, &pcfg, &rank),
    };
    let mut resolved_ids: Option<BTreeSet<String>> = None;
    let mut resolved_inside: Option<BTreeSet<String>> = None;
    let mut resolve_error: Option<String> = None;
    if let Some(weave) = &weave_owned {
        let (ids, err) = weave.resolve(&entry);
        match err {
            Some(e) => resolve_error = Some(e),
            None => {
                resolved_ids = Some(ids);
                if let Some(dst) = &args.to {
                    match mcview_views::route::trace_weave(weave, &entry, dst) {
                        mcview_views::route::RouteOutcome::Trace(r) => {
                            resolved_inside =
                                Some(r.inside.iter().cloned().collect());
                        }
                        mcview_views::route::RouteOutcome::Error(e) => {
                            resolve_error = Some(e);
                        }
                    }
                }
            }
        }
    }
    let opts = mcview_views::sequence::TraceOptions {
        depth: args.depth,
        top: mcview_views::sequence::TOPE_POR_NIVEL,
        dst: args.to.as_deref(),
        obs: obs_set.as_ref(),
    };
    if args.todas {
        let opts_no_dst = mcview_views::sequence::TraceOptions {
            dst: None,
            ..opts
        };
        let traced = if let Some(e) = &resolve_error {
            mcview_views::sequence::TraceOutcome::Error(e.clone())
        } else if let Some(ids) = &resolved_ids {
            mcview_views::sequence::trace_with_resolved(
                graph_ref,
                rank_ref,
                &entry,
                ids,
                None,
                &opts_no_dst,
            )
        } else {
            mcview_views::sequence::trace_with(
                graph_ref,
                cfg_ref,
                rank_ref,
                &entry,
                &opts_no_dst,
            )
        };
        let narrated = match &traced {
            mcview_views::sequence::TraceOutcome::Traced(r) => {
                let mut vistos = BTreeSet::new();
                mcview_views::sequence::collect_ids(&r.tree, &mut vistos);
                Some(vistos)
            }
            mcview_views::sequence::TraceOutcome::Error(_) => Some(BTreeSet::new()),
        };
        let outcome = if let Some(e) = &resolve_error {
            mcview_views::sequence::ReachOutcome::Error(e.clone())
        } else if let Some(ids) = &resolved_ids {
            mcview_views::sequence::reach_all_resolved(
                graph_ref,
                cfg_ref,
                &entry,
                ids,
                obs_set.as_ref(),
                narrated.as_ref(),
                !args.weak,
            )
        } else {
            mcview_views::sequence::reach_all(
                graph_ref,
                cfg_ref,
                &entry,
                obs_set.as_ref(),
                narrated.as_ref(),
                !args.weak,
            )
        };
        if args.json {
            println!("{}", reach_json(&outcome, args.full));
        } else {
            println!(
                "{}",
                mcview_views::sequence::report_reach(graph_ref, cfg_ref, &outcome)
            );
            if let (true, mcview_views::sequence::ReachOutcome::Reached(r)) =
                (args.full, &outcome)
            {
                println!("  ── EVERY REACHED SYMBOL ({}) ──", r.reachable_ids.len());
                for id in &r.reachable_ids {
                    println!("  {id}");
                }
            }
        }
        return;
    }
    let outcome = if let Some(e) = &resolve_error {
        mcview_views::sequence::TraceOutcome::Error(e.clone())
    } else if let Some(ids) = &resolved_ids {
        mcview_views::sequence::trace_with_resolved(
            graph_ref,
            rank_ref,
            &entry,
            ids,
            resolved_inside.clone(),
            &opts,
        )
    } else {
        mcview_views::sequence::trace_with(graph_ref, cfg_ref, rank_ref, &entry, &opts)
    };
    if args.json {
        println!("{}", trace_json(&outcome));
        return;
    }
    if args.html {
        let comando = std::env::args().collect::<Vec<_>>().join(" ");
        let idx = graph_ref.index();
        println!(
            "{}",
            mcview_views::page::render_sequence(&outcome, &comando, &|sid| {
                mcview_views::sequence::lane(&idx, cfg_ref, sid)
            })
        );
        return;
    }
    if args.mermaid.is_some() {
        println!(
            "{}",
            mcview_views::sequence::mermaid(graph_ref, cfg_ref, &outcome)
        );
        return;
    }
    println!(
        "{}",
        mcview_views::sequence::report(graph_ref, cfg_ref, &outcome)
    );
    return;
}
}
