use super::Ctx;
use super::cmd_common::{config_dir_abs, json_for_display, status_map_from, weave_obs};
use mcview_graph::weave::config_label;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;
use mcview_index::Index;
use mcview_views::config::ProjectConfig;
use mcview_views::graph::Graph;
use mcview_views::display::display;
use mcview_views::route::RouteOutcome;
use mcview_views::sequence::{
    collect_ids, reach_all, reach_all_resolved, trace_with, trace_with_resolved, ReachOutcome,
    TraceOptions, TraceOutcome,
};

/// `trace_json` plus how many types the walk named without counting them as
/// steps; the key is absent when there were none.
pub(crate) fn trace_json_with_types(
    graph: &mcview_views::Graph,
    outcome: &mcview_views::sequence::TraceOutcome,
) -> String {
    let text = trace_json(outcome);
    let TraceOutcome::Traced(r) = outcome else {
        return text;
    };
    let types = mcview_views::sequence::types_left_out(graph, r);
    match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(mut v) if types != 0 => {
            v["types_left_out"] = types.into();
            serde_json::to_string_pretty(&v).unwrap_or(text)
        }
        _ => text,
    }
}

/// JSON de `trace` con las claves exactas de `views/sequence.py`.
pub(crate) fn trace_json(outcome: &mcview_views::sequence::TraceOutcome) -> String {
    match outcome {
        TraceOutcome::Error(e) => {
            serde_json::to_string_pretty(&json_for_display(serde_json::json!({"error": e})))
                .unwrap()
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
            serde_json::to_string_pretty(&json_for_display(v)).unwrap()
        }
    }
}

/// JSON de `reach_all` con las claves exactas de `views/sequence.py`.
/// With `full` (T-RUST-19CH), adds `reachable_ids`: every reached id.
pub(crate) fn reach_json(outcome: &mcview_views::sequence::ReachOutcome, full: bool) -> String {
    match outcome {
        ReachOutcome::Error(e) => {
            serde_json::to_string_pretty(&json_for_display(serde_json::json!({"error": e})))
                .unwrap()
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
            serde_json::to_string_pretty(&json_for_display(v)).unwrap()
        }
    }
}

/// El grafo unido de `proyecto▸punto`, con la entrada ya resuelta en él.
pub(crate) struct Unido {
    pub(crate) graph: Graph,
    pub(crate) cfg: ProjectConfig,
    pub(crate) rank: BTreeMap<String, f64>,
    pub(crate) entrada: Result<Entrada, String>,
    /// Los extremos resuelven, haya o no camino entre ellos.
    resuelve: bool,
}

/// Los símbolos que nombra la entrada y, si hay destino, lo que queda en
/// algún camino hacia él.
pub(crate) struct Entrada {
    pub(crate) ids: BTreeSet<String>,
    inside: Option<BTreeSet<String>>,
}

fn extremos_resuelven(entry: &str, to: Option<&str>, resuelve: impl Fn(&str) -> bool) -> bool {
    resuelve(entry) && to.is_none_or(resuelve)
}

pub(crate) fn unido(config_dir: &Path, entry: &str, to: Option<&str>) -> Result<Unido, String> {
    let weave = Index::weave_for(config_dir)?;
    let (graph, cfg) = Index::weave_views(&weave);
    let rank = mcview_views::heatmap::pagerank(&graph, &cfg);
    let input = Index::weave_input(&weave);
    let entrada = match input.resolve(entry) {
        Err(e) => Err(e),
        Ok(ids) => match to.map(|dst| input.route(entry, dst)) {
            None => Ok(Entrada { ids, inside: None }),
            Some(RouteOutcome::Trace(r)) => Ok(Entrada {
                ids,
                inside: Some(r.inside.iter().cloned().collect()),
            }),
            Some(RouteOutcome::Error(e)) => Err(e),
        },
    };
    let resuelve = extremos_resuelven(entry, to, |t| input.resolve(t).is_ok());
    Ok(Unido {
        resuelve,
        graph,
        cfg,
        rank,
        entrada,
    })
}

/// T-RUST-19FY/19GL: marca `has_loop`/`inside_loop` en el árbol de un
/// `--sequence`, al responder. Solo archivos del relato cuyo lenguaje
/// tiene reglas de bucle (Rust, Python, Go, TypeScript/JavaScript —
/// la extensión decide, como en `entry_for_path`), uno por archivo;
/// un archivo que no se lee o no se analiza queda sin marca y sin
/// error. Rust se analiza por fragmento de función; los demás, una
/// sola vez por archivo entero. Solo enlaces firmes: un paso llegado
/// por un enlace ambiguo (fuera de `strong_edges`) no se marca, y una
/// línea con dos destinos del mismo nombre tampoco. En el tejido (`▸`)
/// no se marca: las raíces de los otros proyectos no están acá.
pub(crate) fn marcar_bucles(
    graph: &Graph,
    outcome: &mut TraceOutcome,
    root: &Path,
) {
    let TraceOutcome::Traced(r) = outcome else {
        return;
    };
    let idx = graph.index();
    // Los símbolos del árbol, agrupados por archivo `.rs`: el archivo
    // se lee una vez y de él solo se analiza el rango de cada función
    // del relato (línea a fin del símbolo), no el archivo entero.
    fn ids(n: &mcview_views::sequence::StepNode, out: &mut BTreeSet<String>) {
        out.insert(n.id.clone());
        for p in &n.steps {
            ids(p, out);
        }
    }
    let mut en_el_relato = BTreeSet::new();
    ids(&r.tree, &mut en_el_relato);
    let mut por_archivo: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for sid in &en_el_relato {
        if let Some(sym) = idx.get(sid) {
            // La extensión decide (T-RUST-19GL): Rust, Python, Go y
            // TypeScript/JavaScript; Astro no tiene gramática propia.
            let tiene_bucle = mcview_extract::entry_for_path(&sym.file)
                .is_some_and(|e| e.id != "astro");
            if tiene_bucle {
                por_archivo.entry(sym.file.clone()).or_default().push(sid.clone());
            }
        }
    }
    // Un hilo por tramo de archivos: el relato de `main` en este mismo
    // repo trae decenas de archivos y `--sequence` no puede demorarse
    // por reanalizarlos en serie.
    let analizar = |file: &str, sids: &[String]| -> Vec<(String, mcview_views::graph::Symbol, bool, Vec<mcview_extract::LoopSite>)> {
        let Ok(src) = std::fs::read_to_string(root.join(file)) else {
            return Vec::new();
        };
        if file.ends_with(".rs") {
            // Rust: fragmento por función del relato, como en 19FY.
            sids.iter()
                .filter_map(|sid| {
                    let sym = idx.get(sid)?.clone();
                    let m = mcview_extract::loop_marks_range(&src, sym.line, sym.end);
                    let propio = m.fns_with_loop.contains(&sym.line);
                    Some((sid.clone(), sym, propio, m.sites))
                })
                .collect()
        } else {
            // Python/Go/TypeScript: el archivo entero, una vez por
            // archivo (un método cortado solo no siempre parsea).
            let marcas = mcview_extract::loop_marks_for_path(file, &src);
            let propio_todas = &marcas.fns_with_loop;
            sids.iter()
                .filter_map(|sid| {
                    let sym = idx.get(sid)?.clone();
                    let propio = propio_todas.contains(&sym.line);
                    let sitios = marcas
                        .sites
                        .iter()
                        .filter(|s| s.fn_line == sym.line)
                        .cloned()
                        .collect();
                    Some((sid.clone(), sym, propio, sitios))
                })
                .collect()
        }
    };
    let archivos: Vec<(String, Vec<String>)> = por_archivo.into_iter().collect();
    let hilos = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(archivos.len().max(1));
    // sid -> (símbolo, bucle propio, sitios de su cuerpo)
    let mut datos: BTreeMap<String, (mcview_views::graph::Symbol, bool, Vec<mcview_extract::LoopSite>)> =
        BTreeMap::new();
    let volcar = |pares: Vec<(String, mcview_views::graph::Symbol, bool, Vec<mcview_extract::LoopSite>)>, datos: &mut BTreeMap<String, (mcview_views::graph::Symbol, bool, Vec<mcview_extract::LoopSite>)>| {
        for (sid, sym, propio, sitios) in pares {
            datos.insert(sid, (sym, propio, sitios));
        }
    };
    if hilos <= 1 || archivos.len() <= 1 {
        for (file, sids) in &archivos {
            volcar(analizar(file, sids), &mut datos);
        }
    } else {
        let trozo = archivos.len().div_ceil(hilos);
        let grupos: Vec<Vec<(String, mcview_views::graph::Symbol, bool, Vec<mcview_extract::LoopSite>)>> =
            std::thread::scope(|s| {
                let mut manijas = Vec::new();
                for grupo in archivos.chunks(trozo) {
                    let analizar = &analizar;
                    manijas.push(s.spawn(move || {
                        grupo.iter().flat_map(|(f, sids)| analizar(f, sids)).collect::<Vec<_>>()
                    }));
                }
                manijas.into_iter().map(|h| h.join().unwrap_or_default()).collect()
            });
        for g in grupos {
            volcar(g, &mut datos);
        }
    }
    fn aplicar(
        graph: &Graph,
        idx: &mcview_views::graph::SymbolIndex,
        datos: &BTreeMap<String, (mcview_views::graph::Symbol, bool, Vec<mcview_extract::LoopSite>)>,
        padre: &str,
        n: &mut mcview_views::sequence::StepNode,
    ) {
        let propio = datos.get(&n.id).is_some_and(|d| d.1);
        let firme = graph
            .strong_edges
            .get(padre)
            .is_some_and(|ds| ds.iter().any(|d| d == &n.id));
        // Solo enlaces firmes: un paso llegado por un enlace ambiguo no se marca.
        n.has_loop = propio && firme;
        if firme {
            n.inside_loop = llamada_en_bucle(graph, idx, datos, padre, &n.id);
        }
        for p in &mut n.steps {
            aplicar(graph, idx, datos, &n.id, p);
        }
    }
    r.tree.has_loop = datos.get(&r.tree.id).is_some_and(|d| d.1);
    let root_id = r.tree.id.clone();
    for p in &mut r.tree.steps {
        aplicar(graph, &idx, &datos, &root_id, p);
    }
}

/// ¿Alguna llamada directa `padre → hijo` corre dentro de un bucle del
/// padre? Por línea de `call_order` cruzada con los sitios del árbol;
/// la línea no se marca si dos destinos distintos comparten nombre en
/// ella o si los sitios de esa línea no concuerdan.
fn llamada_en_bucle(
    graph: &Graph,
    idx: &mcview_views::graph::SymbolIndex,
    datos: &BTreeMap<String, (mcview_views::graph::Symbol, bool, Vec<mcview_extract::LoopSite>)>,
    padre: &str,
    hijo: &str,
) -> bool {
    let (Some(psym), Some(csym)) = (idx.get(padre), idx.get(hijo)) else {
        return false;
    };
    let Some(orden) = graph.call_order.get(padre) else {
        return false;
    };
    let Some((_, _, sitios_padre)) = datos.get(padre) else {
        return false;
    };
    for (line, target) in orden {
        if target != hijo {
            continue;
        }
        let ambiguo = orden.iter().any(|(l, t)| {
            *l == *line
                && t != hijo
                && idx.get(t).is_some_and(|s| s.name == csym.name)
        });
        if ambiguo {
            continue;
        }
        let mut sitios = sitios_padre.iter().filter(|s| {
            s.line == *line && s.name == csym.name && s.fn_line == psym.line
        });
        let primero = sitios.next();
        if primero.is_some_and(|s| s.inside_loop) && sitios.all(|s| s.inside_loop) {
            return true;
        }
    }
    false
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

/// Con `--sequence proyecto▸objetivo` el JSON sale 0 aunque traiga `error`: lo fija
/// `workspace_answers_are_the_same_as_the_cli`.
fn codigo_json(error: Option<&String>, entry: &str) -> i32 {
    if error.is_some() && !entry.contains('▸') { 2 } else { 0 }
}

pub(crate) fn run(ctx: &mut Ctx) -> i32 {
    let args = &ctx.args;
    let index = &mut ctx.index;
    let vgraph = index.views_graph();
    let cfg_path = ctx.cfg_path.clone();
    let pcfg = ctx.pcfg.clone();
    let rank = ctx.rank.clone();
    let proven = ctx.proven.clone();
    let facts_root = ctx.facts_cfg.root.clone();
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
        let label = config_label(Path::new(&cfg_path));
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
    if let mcview_views::decisions::DecisionsOutcome::Error(e) = &outcome {
        if !extremos_resuelven(&entry, Some(dst), |t| weave_input.resolve(t).is_ok()) {
            if args.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json_for_display(
                        serde_json::json!({"error": e})
                    ))
                    .unwrap()
                );
            } else {
                eprintln!("\n  {}\n", mcview_views::display_message(e));
            }
            return 2;
        }
    }
    if args.json {
        match &outcome {
            mcview_views::decisions::DecisionsOutcome::Error(e) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json_for_display(
                        serde_json::json!({"error": e})
                    ))
                    .unwrap()
                );
            }
            mcview_views::decisions::DecisionsOutcome::Model(m) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json_for_display(
                        serde_json::to_value(m).unwrap()
                    ))
                    .unwrap()
                );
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
    return 0;
}

if let Some(entry) = args.sequence.clone() {
    let use_weave = entry.contains('▸');
    let obs_set: Option<BTreeSet<String>> = if args.runtime {
        if proven.is_empty() {
            let notice = "  no runtime census in .mcview/ or .salud/ — the steps go unmarked (absence of evidence, not evidence of absence)\n";
            // With `--json`, stdout is only the JSON.
            if args.json {
                eprintln!("{notice}");
            } else {
                println!("{notice}");
            }
        }
        if use_weave {
            Some(weave_obs(&proven, &config_label(Path::new(&cfg_path))))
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
    // Un extremo que no resuelve es un error de uso, como en `--orient`; que
    // resuelvan y no haya camino es una respuesta.
    let resuelven = |to: Option<&str>| match &unido {
        Some(u) => u.resuelve,
        None => extremos_resuelven(&entry, to, |t| {
            mcview_views::sequence::resolve(vgraph, &pcfg, t).is_ok()
        }),
    };
    if args.todas {
        let outcome = alcanzar(graph_ref, cfg_ref, rank_ref, &entry, entrada, &opts, args.weak);
        let error = match &outcome {
            ReachOutcome::Error(e) if !resuelven(None) => Some(e),
            _ => None,
        };
        if args.json {
            println!("{}", reach_json(&outcome, args.full));
            return codigo_json(error, &entry);
        } else if let Some(e) = error {
            eprintln!("\n  {}\n", mcview_views::display_message(e));
            return 2;
        } else {
            println!(
                "{}",
                mcview_views::sequence::report_reach(&outcome)
            );
            if let (true, ReachOutcome::Reached(r)) =
                (args.full, &outcome)
            {
                println!("  ── EVERY REACHED SYMBOL ({}) ──", r.reachable_ids.len());
                for id in &r.reachable_ids {
                    let past = r.through_types_ids.binary_search(id).is_ok();
                    println!("  {}{}", display(id), if past { "  ~type" } else { "" });
                }
            }
        }
        return 0;
    }
    let mut outcome = trazar(graph_ref, cfg_ref, rank_ref, &entry, entrada, &opts);
    if !use_weave {
        marcar_bucles(graph_ref, &mut outcome, &facts_root);
    }
    let error = match &outcome {
        TraceOutcome::Error(e) if !resuelven(opts.dst) => Some(e),
        _ => None,
    };
    if args.json {
        println!("{}", trace_json_with_types(graph_ref, &outcome));
        return codigo_json(error, &entry);
    }
    if let Some(e) = error {
        eprintln!("\n  {}\n", mcview_views::display_message(e));
        return 2;
    }
    if args.html {
        // The page names the tool, never the binary's path.
        let mut comando = "mcview".to_owned();
        for arg in std::env::args().skip(1) {
            comando.push(' ');
            comando.push_str(&arg);
        }
        let idx = graph_ref.index();
        println!(
            "{}",
            mcview_views::page::render_sequence(&outcome, &comando, &|sid| {
                mcview_views::sequence::lane(&idx, cfg_ref, sid)
            })
        );
        return 0;
    }
    if args.mermaid.is_some() {
        println!(
            "{}",
            mcview_views::sequence::mermaid(graph_ref, cfg_ref, &outcome)
        );
        return 0;
    }
    println!(
        "{}",
        mcview_views::sequence::report(graph_ref, cfg_ref, &outcome)
    );
}
0
}
