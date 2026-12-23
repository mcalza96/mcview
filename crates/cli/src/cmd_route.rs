use super::Ctx;
use super::cmd_common::{json_for_display, py_repr, config_dir_abs, status_map_from};
use mcview_views::display::display;
use std::collections::BTreeSet;
use mcview_index::Index;

/// The keys of `--route --json` and `mcview_route`.
pub(crate) fn route_json(outcome: &mcview_views::route::RouteOutcome) -> serde_json::Value {
    match outcome {
        mcview_views::route::RouteOutcome::Error(e) => {
            serde_json::json!({"error": e})
        }
        mcview_views::route::RouteOutcome::Trace(r) => {
            serde_json::json!({
                "src": r.src,
                "dst": r.dst,
                "inside": r.inside,
                "origin": r.origin,
                "sink": r.sink,
                "symbols": r.symbols,
                "projects": r.projects,
                "chokepoints": r.chokepoints,
                "seams": r.seams,
                "shortest_path": r.shortest_path,
            })
        }
    }
}

/// `src` and `dst` of a `[[routes]]` entry.
pub(crate) fn route_ends(decl: &toml::Value) -> (String, String) {
    let end = |k: &str| {
        decl.get(k)
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    (end("src"), end("dst"))
}

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let Some(route_name) = &args.route else { return };
    let cfg_path = ctx.cfg_path.clone();
    let ws_root = config_dir_abs(&cfg_path);
    let ws = ws_root.join("mcview.workspace.toml");
    if !ws.exists() {
        eprintln!(
            "  {} is missing — that is where [[routes]] are declared",
            display(&ws.display().to_string())
        );
        std::process::exit(1);
    }
    let text = std::fs::read_to_string(&ws).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    let doc: toml::Value = toml::from_str(&text).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    let decl: Vec<toml::Value> = doc
        .get("routes")
        .and_then(toml::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let elegido = decl
        .iter()
        .find(|d| d.get("name").and_then(toml::Value::as_str) == Some(route_name.as_str()));
    let Some(elegido) = elegido else {
        let names: Vec<String> = decl
            .iter()
            .map(|d| {
                display(&py_repr(
                    d.get("name").and_then(toml::Value::as_str).unwrap_or(""),
                ))
            })
            .collect();
        eprintln!("  declared routes: {}", names.join(", "));
        std::process::exit(1);
    };
    let (rsrc, rdst) = route_ends(elegido);
    let weave = match Index::weave_for(&ws_root) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let outcome = Index::weave_input(&weave).route(&rsrc, &rdst);
    if args.json {
        let out = route_json(&outcome);
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(out)).unwrap()
        );
        return;
    }
    if args.html {
        if let mcview_views::route::RouteOutcome::Trace(r) = &outcome {
            let (wgraph, wpcfg) = Index::weave_views(&weave);
            let wrank = mcview_views::heatmap::pagerank(&wgraph, &wpcfg);
            let status_map = status_map_from(weave.levels());
            let origin_set: BTreeSet<String> = r.origin.iter().cloned().collect();
            let inside_set: BTreeSet<String> = r.inside.iter().cloned().collect();
            let mut modelo = mcview_views::atlas::build(
                &wgraph,
                &wpcfg,
                &wrank,
                &status_map,
                &origin_set,
                Some(&inside_set),
                None,
                "depth",
            );
            modelo.project = format!("{route_name}: {rsrc} → {rdst}");
            println!("{}", mcview_views::canvas::page(&modelo));
            return;
        }
    }
    println!("{}", mcview_views::route::report_weave(&weave, &outcome));
    return;
}
