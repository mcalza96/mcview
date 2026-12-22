use super::Ctx;
use super::cmd_common::{config_dir_abs, config_label, status_map_from, weave_obs};
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;
use mcview_index::Index;
use mcview_views::config::ProjectConfig;
use mcview_views::graph::Graph;
use mcview_views::route::RouteOutcome;
use mcview_views::sequence::{
    collect_ids, reach_all, reach_all_resolved, trace_with, trace_with_resolved, ReachOutcome,
    TraceOptions, TraceOutcome,
};

/// JSON de `trace` con las claves exactas de `views/sequence.py`.
pub(crate) fn trace_json(outcome: &mcview_views::sequence::TraceOutcome) -> String {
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

/// El grafo unido de `proyecto▸punto`, con la entrada ya resuelta en él.
pub(crate) struct Unido {
    pub(crate) graph: Graph,
    pub(crate) cfg: ProjectConfig,
    pub(crate) rank: BTreeMap<String, f64>,
    pub(crate) entrada: Result<Entrada, String>,
}

/// Los símbolos que nombra la entrada y, si hay destino, lo que queda en
/// algún camino hacia él.
pub(crate) struct Entrada {
    pub(crate) ids: BTreeSet<String>,
    inside: Option<BTreeSet<String>>,
}

pub(crate) fn unido(config_dir: &Path, entry: &str, to: Option<&str>) -> Result<Unido, String> {
    let weave = Index::weave_for(config_dir)?;
    let (graph, cfg) = Index::weave_views(&weave);
    let rank = mcview_views::heatmap::pagerank(&graph, &cfg);
    let entrada = match weave.resolve(entry) {
        (_, Some(e)) => Err(e),
        (ids, None) => match to.map(|dst| mcview_views::route::trace_weave(&weave, entry, dst)) {
            None => Ok(Entrada { ids, inside: None }),
            Some(RouteOutcome::Trace(r)) => Ok(Entrada {
                ids,
                inside: Some(r.inside.iter().cloned().collect()),
            }),
            Some(RouteOutcome::Error(e)) => Err(e),
        },
    };
    Ok(Unido {
        graph,
        cfg,
        rank,
        entrada,
    })
}

/// `trace_with`, o la entrada ya resuelta si se camina el grafo unido.
pub(crate) fn trazar(
    graph: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    entry: &str,
    entrada: Option<&Result<Entrada, String>>,
    opts: &TraceOptions,
) -> TraceOutcome {
    match entrada {
        None => trace_with(graph, cfg, rank, entry, opts),
        Some(Err(e)) => TraceOutcome::Error(e.clone()),
        Some(Ok(en)) => {
            let inside = opts.dst.and(en.inside.clone());
            trace_with_resolved(graph, rank, entry, &en.ids, inside, opts)
        }
    }
}

/// `reach_all` sobre el mismo grafo, medido contra lo que contaría el relato.
pub(crate) fn alcanzar(
    graph: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    entry: &str,
    entrada: Option<&Result<Entrada, String>>,
    opts: &TraceOptions,
    weak: bool,
) -> ReachOutcome {
    let opts = TraceOptions { dst: None, ..*opts };
    let mut narrated = BTreeSet::new();
    if let TraceOutcome::Traced(r) = trazar(graph, cfg, rank, entry, entrada, &opts) {
        collect_ids(&r.tree, &mut narrated);
    }
    match entrada {
        None => reach_all(graph, cfg, entry, opts.obs, Some(&narrated), !weak),
        Some(Err(e)) => ReachOutcome::Error(e.clone()),
        Some(Ok(en)) => {
            reach_all_resolved(graph, cfg, entry, &en.ids, opts.obs, Some(&narrated), !weak)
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
    let unido = if use_weave {
        match unido(&config_dir_abs(&cfg_path), &entry, args.to.as_deref()) {
            Ok(u) => Some(u),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    } else {
        None
    };
    let (graph_ref, cfg_ref, rank_ref) = match &unido {
        Some(u) => (&u.graph, &u.cfg, &u.rank),
        None => (vgraph, &pcfg, &rank),
    };
    let entrada = unido.as_ref().map(|u| &u.entrada);
    let opts = TraceOptions {
        depth: args.depth,
        top: mcview_views::sequence::TOPE_POR_NIVEL,
        dst: args.to.as_deref(),
        obs: obs_set.as_ref(),
    };
    if args.todas {
        let outcome = alcanzar(graph_ref, cfg_ref, rank_ref, &entry, entrada, &opts, args.weak);
        if args.json {
            println!("{}", reach_json(&outcome, args.full));
        } else {
            println!(
                "{}",
                mcview_views::sequence::report_reach(graph_ref, cfg_ref, &outcome)
            );
            if let (true, ReachOutcome::Reached(r)) =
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
    let outcome = trazar(graph_ref, cfg_ref, rank_ref, &entry, entrada, &opts);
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
