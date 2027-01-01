use super::Args;
use super::cmd_common::{
    config_dir_abs, git_bytes, json_for_display, nul_names, py_float, py_slice_len, repo_of,
    round2, RepoPaths,
};
use mcview_index::Index;
use mcview_views::diff::{
    levels, AlcancePerdido, SimboloAlcancePerdido, Snapshot, SnapshotSymbol, SymKey,
};
use mcview_views::display::display;
use mcview_views::graph::{Graph, Symbol};
use mcview_views::sequence::{ReachOutcome, TraceOptions};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Lo que el alcance de `--from` no promete (T-RUST-19EA): el alcance es
/// firme y dentro de un proceso; un subcomando que dejó de invocarse lo
/// cubre `invocaciones_perdidas`.
pub(crate) const CAVEAT_ALCANCE: &str = "Firm reach inside one process only: it does not cross processes; a subcommand that stopped being invoked is covered by `invocaciones_perdidas`. Symbols with the same name in one file count as one, and a symbol that is gone from its file counts as moved, not lost, when HEAD reaches a new one with its name.";

pub(crate) fn run(args: &Args, cfg_path: &str, reference: &str) {
    let repo = match repo_of(&config_dir_abs(cfg_path)) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let a = match diff_answer(
        &repo,
        cfg_path,
        reference,
        args.fan_in,
        &args.diff_from,
        args.limit,
        args.json,
    ) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    if args.json {
        println!("{}", serde_json::to_string_pretty(&json_for_display(to_json(&a))).unwrap());
        return;
    }
    let DiffAnswer { report: d, verdict: v, after, .. } = a;
    println!("\n  DIFF vs {} — {}\n", display(reference), v.label.to_uppercase());
    for s in &v.signals {
        println!("    · {}", display(s));
    }
    if v.signals.is_empty() {
        println!("    no signals");
    }
    let small: Vec<String> = d.too_small.iter().map(|k| k.name.clone()).collect();
    if let Some(note) = mcview_views::duplicates::too_small_note(&small) {
        println!("    ({note})");
    }
    if let Some(section) = mcview_views::diff::new_edges_section(&d.new_edges, &after) {
        println!("\n{section}");
    }
    if !d.invocaciones_perdidas.is_empty() {
        println!("\n  SUBCOMANDOS DEL PROYECTO SIN INVOCACIÓN");
        for p in &d.invocaciones_perdidas {
            println!(
                "    {}  ← {}",
                display(&p.palabras.join(" ")),
                p.evidencia.iter().map(|e| display(e)).collect::<Vec<_>>().join(", ")
            );
        }
        println!(
            "    (solo llamadas del AST en Python y Rust: scripts de shell, comandos armados en texto y otros lenguajes no se ven; \
             tampoco un subcomando que el CLI declara sin literal (clap derive, una función decorada) ni `from subprocess import run`; \
             una lista sin ninguna opción pasada a un auxiliar y las palabras sueltas como argumentos de un auxiliar tampoco)"
        );
    }
    for a in &d.alcance_perdido {
        println!("\n  REACH LOST FROM {}", display(&a.entrada));
        if let Some(e) = &a.error {
            println!("    {}", display(e));
        } else {
            if !a.existe_en_head {
                println!(
                    "    {} does not exist in HEAD: this is what it reached at the ref",
                    display(&a.entrada)
                );
            }
            if a.perdidos.is_empty() && a.perdidos_fuera == 0 {
                println!("    nothing");
            }
            for p in &a.perdidos {
                println!("    {}  {}  [{}]", display(&p.symbol), display(&p.path), display(&p.nivel));
            }
            if a.perdidos_fuera > 0 {
                println!("    and {} more (--limit)", a.perdidos_fuera);
            }
        }
        println!("    ({})", display(&a.caveat));
    }
    println!("\n  net symbols per area:");
    for (k, n) in &d.net_symbols {
        if *n != 0 {
            println!("    {:16} {n:+}", display(k));
        }
    }
    println!(
        "\n  files touched: {}   mass they represent: {}%",
        d.files_touched,
        py_float(d.change_heat_pct)
    );
    println!(
        "  concentration (files = 50% of usage): {} → {}",
        d.concentration
            .before
            .map(|n| n.to_string())
            .unwrap_or_else(|| "None".to_owned()),
        d.concentration
            .after
            .map(|n| n.to_string())
            .unwrap_or_else(|| "None".to_owned())
    );
    for h in mcview_views::diff::best_twins(&d.duplicacion_introducida)
        .into_iter()
        .take(8)
    {
        let c = &h.components;
        let clase = if h.confidence >= mcview_views::diff::ALTA_CONFIANZA {
            "likely"
        } else {
            "shape-only"
        };
        let calls = if c.shared_calls.is_empty() {
            "-".to_owned()
        } else {
            c.shared_calls.iter().map(|s| display(s)).collect::<Vec<_>>().join(", ")
        };
        let fields = if c.shared_fields.is_empty() {
            "-".to_owned()
        } else {
            c.shared_fields.iter().map(|s| display(s)).collect::<Vec<_>>().join(", ")
        };
        println!(
            "\n    ⚠ structural twin {:.2} {clase}: {}  {}  [{}]  twin {}  shape {:.2}  stmts {}/{}  calls {calls}  fields {fields}",
            h.confidence,
            display(&h.name),
            display(&h.file),
            display(&h.area),
            display(&h.twin),
            c.shape,
            c.statements,
            c.twin_statements
        );
    }
    println!();
    return;
}

/// What `--diff` and `mcview_diff` answer.
pub(crate) struct DiffAnswer {
    report: mcview_views::diff::DiffReport,
    verdict: mcview_views::diff::Verdict,
    /// The head snapshot rides along only so the text section can classify
    /// new-edge origins (T-RUST-19GQ); the JSON does not read it.
    after: Snapshot,
    changed_symbols: Option<Vec<serde_json::Value>>,
}

/// Both snapshots and their comparison (T-RUST-19CJ), with the functions that
/// changed when `changed` asks for them: that listing reads the index again.
pub(crate) fn diff_answer(
    repo: &Path,
    cfg_path: &str,
    reference: &str,
    fan_in: usize,
    froms: &[String],
    limit: i64,
    changed: bool,
) -> Result<DiffAnswer, String> {
    mcview_index::check_ref(reference)?;
    let cfg = mcview_facts::Config::load(Path::new(cfg_path))?;
    // The git listing waits on other processes: it runs beside the
    // snapshots, so it adds no time of its own.
    let (snapshots, gt) = std::thread::scope(|s| {
        let gt = s.spawn(|| git_touched(repo, &cfg, reference));
        let snapshots = Index::snapshot_of(repo, Some(reference), Path::new(cfg_path))
            .and_then(|before| {
                Ok((before, Index::snapshot_of(repo, None, Path::new(cfg_path))?))
            });
        (snapshots, gt.join())
    });
    let (before, after) = snapshots?;
    let gt = gt.map_err(|_| "reading the changed files from git failed".to_owned())??;
    let mut d = mcview_views::diff::compare_with_fan_in(&before, &after, fan_in);
    // T-RUST-19CV: el escaneo de invocaciones lee el repositorio (git), no las
    // instantáneas; el veredicto se calcula después de llenarlo.
    d.invocaciones_perdidas = crate::invocaciones::perdidas(repo, cfg_path, reference)?;
    // T-RUST-19EA: sin `--from` no se corre ningún alcance (salida y costo
    // de hoy); con entradas, el alcance sale de los dos snapshots ya
    // construidos arriba.
    if !froms.is_empty() {
        d.alcance_perdido = alcance_perdido(&before, &after, cfg_path, froms, limit)?;
    }
    // T-RUST-19GQ (A): `compare` only sees symbols appearing or
    // disappearing, so a body-only edit never counted as touched. The
    // git layer corrects `files_touched` / `change_heat_pct` here —
    // every analyzed file whose content changed against the reference,
    // weighed by the head snapshot (a deleted file weighs zero) —
    // before the verdict reads the heat. `compare` itself is untouched.
    d.files_touched = gt.touched.len();
    let mass_after: BTreeMap<&str, f64> =
        after.rows.iter().map(|f| (f.file.as_str(), f.pct)).collect();
    let heat: f64 = gt
        .touched
        .iter()
        .map(|f| mass_after.get(f.as_str()).copied().unwrap_or(0.0))
        .sum();
    d.change_heat_pct = round2(heat);
    let verdict = mcview_views::diff::verdict(&d);
    let changed_symbols =
        if changed { Some(changed_symbols(repo, cfg_path, reference)?) } else { None };
    Ok(DiffAnswer { report: d, verdict, after, changed_symbols })
}

/// What git says changed between `reference` and the working tree,
/// inside the configured root: every analyzed file (modified, added,
/// deleted, the new path of a rename, untracked), project-relative.
/// `modified` keeps the reference's repo-relative paths for
/// [`changed_symbols`]; `present` is the touched set without deletions,
/// which is what its outside-the-change callers are measured against.
struct GitTouched {
    modified: Vec<String>,
    present: BTreeSet<String>,
    touched: BTreeSet<String>,
}

/// `true` when the walk would collect `rel`: the index's own `wanted`
/// for the configured language, outside the excluded dirs and patterns.
/// One rule for every language, shared by the count and by
/// [`changed_symbols`] through [`git_touched`].
fn es_analizado(
    rel: &str,
    cfg: &mcview_facts::Config,
    excludes: &mut mcview_facts::DirExcludes,
    patterns: &[regex::Regex],
) -> bool {
    if !mcview_index::collect::wanted(rel, &cfg.language) {
        return false;
    }
    if patterns.iter().any(|p| p.is_match(rel)) {
        return false;
    }
    // Bundled JavaScript the walk leaves out; a deleted file has no size.
    let largo = std::fs::metadata(cfg.root.join(rel)).map_or(0, |m| m.len());
    if mcview_index::collect::js_grande(rel, largo) {
        return false;
    }
    let mut dir = String::new();
    let parts: Vec<&str> = rel.split('/').collect();
    for seg in &parts[..parts.len().saturating_sub(1)] {
        if !dir.is_empty() {
            dir.push('/');
        }
        dir.push_str(seg);
        if excludes.is_excluded(&dir) {
            return false;
        }
    }
    excludes.allows_file(rel)
}

/// The one git listing behind both the touched count and
/// [`changed_symbols`] (T-RUST-19GQ): a single `--name-status` diff
/// (renames paired by `-M`, so the new path counts once and the old
/// never does) plus the untracked files. No further project analysis.
fn git_touched(
    repo: &Path,
    cfg: &mcview_facts::Config,
    reference: &str,
) -> Result<GitTouched, String> {
    let rutas = RepoPaths::new(&cfg.root, repo);
    let scope = rutas.scope.clone();
    let mut excludes = cfg.dir_excludes();
    let patterns: Vec<regex::Regex> = cfg
        .excluded_patterns
        .iter()
        .filter_map(|p| regex::Regex::new(p).ok())
        .collect();
    let mut gt = GitTouched {
        modified: Vec::new(),
        present: BTreeSet::new(),
        touched: BTreeSet::new(),
    };
    let tokens = nul_names(git_bytes(
        repo,
        &["diff", "-z", "--name-status", "-M", reference, "--", &scope],
    )?);
    let mut i = 0;
    while i < tokens.len() {
        let status = &tokens[i];
        let kind = status.chars().next().unwrap_or(' ');
        if kind == 'R' || kind == 'C' {
            let Some(dest) = tokens.get(i + 2) else { break };
            if let Some(rel) = rutas.rel(dest) {
                if es_analizado(&rel, cfg, &mut excludes, &patterns) {
                    gt.touched.insert(rel.clone());
                    gt.present.insert(rel);
                }
            }
            i += 3;
            continue;
        }
        let Some(path) = tokens.get(i + 1) else { break };
        if kind == 'M' {
            gt.modified.push(path.clone());
        }
        if let Some(rel) = rutas.rel(path) {
            if es_analizado(&rel, cfg, &mut excludes, &patterns) {
                gt.touched.insert(rel.clone());
                if kind != 'D' {
                    gt.present.insert(rel);
                }
            }
        }
        i += 2;
    }
    // Untracked files are new files the diff cannot see.
    for p in nul_names(git_bytes(
        repo,
        &["ls-files", "-z", "--others", "--exclude-standard", "--", &scope],
    )?) {
        if let Some(rel) = rutas.rel(&p) {
            if es_analizado(&rel, cfg, &mut excludes, &patterns) {
                gt.touched.insert(rel.clone());
                gt.present.insert(rel);
            }
        }
    }
    Ok(gt)
}

/// El grafo de vistas de un snapshot: un símbolo por clave del diff
/// (`file`, `name`), las aristas firmes del snapshot como recorrido y la
/// línea menor de cada extremo según las aristas. Es lo que `--sequence
/// <entrada> --all` recorre en cada lado sin volver a analizar el repo: la
/// identidad ya viene colapsada a la del diff, así que un símbolo que
/// cambió de línea es el mismo en los dos lados.
fn grafo(snapshot: &Snapshot) -> Graph {
    fn minima(m: &mut BTreeMap<(String, String), u32>, key: (String, String), line: u32) {
        let e = m.entry(key).or_insert(line.max(1));
        *e = (*e).min(line.max(1));
    }
    let mut linea: BTreeMap<(String, String), u32> = BTreeMap::new();
    for e in &snapshot.edges {
        minima(
            &mut linea,
            (e.origin_file.clone(), e.origin_name.clone()),
            e.origin_line,
        );
        minima(
            &mut linea,
            (e.target_file.clone(), e.target_name.clone()),
            e.target_line,
        );
    }
    let mut id_of: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut symbols: Vec<Symbol> = Vec::new();
    for s in &snapshot.symbols {
        let key = (s.file.clone(), s.name.clone());
        if id_of.contains_key(&key) {
            continue;
        }
        let line = linea.get(&key).copied().unwrap_or(1);
        let id = format!("{}:{}:{}", s.file, line, s.name);
        id_of.insert(key, id.clone());
        symbols.push(Symbol {
            id,
            name: s.name.clone(),
            kind: "function".to_owned(),
            file: s.file.clone(),
            line,
            end: line,
        });
    }
    let mut strong: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut call_order: BTreeMap<String, BTreeSet<(u32, String)>> = BTreeMap::new();
    for e in &snapshot.edges {
        let (Some(o), Some(t)) = (
            id_of.get(&(e.origin_file.clone(), e.origin_name.clone())),
            id_of.get(&(e.target_file.clone(), e.target_name.clone())),
        ) else {
            continue;
        };
        strong.entry(o.clone()).or_default().insert(t.clone());
        call_order
            .entry(o.clone())
            .or_default()
            .insert((e.origin_line.max(1), t.clone()));
    }
    let strong_edges: BTreeMap<String, Vec<String>> = strong
        .into_iter()
        .map(|(k, v)| (k, v.into_iter().collect()))
        .collect();
    let call_order: BTreeMap<String, Vec<(u32, String)>> = call_order
        .into_iter()
        .map(|(k, v)| (k, v.into_iter().collect()))
        .collect();
    let mut levels: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (nombre, claves) in [
        ("DEAD_CANDIDATE", &snapshot.dead),
        ("ALIVE_PRODUCT_WEAK", &snapshot.weak),
        ("ALIVE_NOT_PRODUCT", &snapshot.alive_not_product),
    ] {
        let ids: Vec<String> = claves
            .iter()
            .filter_map(|k| id_of.get(&(k.file.clone(), k.name.clone())).cloned())
            .collect();
        if !ids.is_empty() {
            levels.insert(nombre.to_owned(), ids);
        }
    }
    Graph {
        symbols,
        edges: strong_edges.clone(),
        strong_edges,
        call_order,
        levels,
        ..Graph::default()
    }
}

/// El alcance firme de cada entrada en la base y en HEAD
/// (`cmd_sequence::alcanzar`, el de `--sequence <entrada> --all`), restado
/// por la identidad del diff: lo que la base alcanzaba y HEAD ya no, con
/// su nivel en HEAD. La base es el commit completo (su snapshot), no los
/// archivos de HEAD.
fn alcance_perdido(
    before: &Snapshot,
    after: &Snapshot,
    cfg_path: &str,
    froms: &[String],
    limit: i64,
) -> Result<Vec<AlcancePerdido>, String> {
    let idx = Index::open(Path::new(cfg_path))?;
    let cfg = idx.project_config().clone();
    let grafo_antes = grafo(before);
    let grafo_despues = grafo(after);
    let rank_antes = mcview_views::heatmap::pagerank(&grafo_antes, &cfg);
    let rank_despues = mcview_views::heatmap::pagerank(&grafo_despues, &cfg);
    let opts = TraceOptions::new();
    let clave = |s: &SnapshotSymbol| SymKey {
        file: s.file.clone(),
        name: s.name.clone(),
    };
    let claves_de = |g: &Graph, ids: &[String]| -> BTreeSet<SymKey> {
        let por_id: BTreeMap<&str, &Symbol> =
            g.symbols.iter().map(|s| (s.id.as_str(), s)).collect();
        ids.iter()
            .filter_map(|id| por_id.get(id.as_str()))
            .map(|s| SymKey {
                file: s.file.clone(),
                name: s.name.clone(),
            })
            .collect()
    };
    let en_base: BTreeSet<SymKey> = before.symbols.iter().map(clave).collect();
    let en_head: BTreeSet<SymKey> = after.symbols.iter().map(clave).collect();
    let niveles = levels(after);

    let mut out = Vec::new();
    for entrada in froms {
        // Una función de entrada no es alcance perdido: su ausencia en HEAD se
        // dice con `existe_en_head`. Si la entrada es un archivo, lo que se
        // borró de él sí se lista.
        let entrada_claves: BTreeSet<SymKey> =
            mcview_views::sequence::resolve(&grafo_antes, &cfg, entrada)
                .map(|ids| {
                    let v: Vec<String> = ids.into_iter().collect();
                    claves_de(&grafo_antes, &v)
                })
                .unwrap_or_default();
        let head_existe =
            mcview_views::sequence::resolve(&grafo_despues, &cfg, entrada).is_ok();
        let base = crate::cmd_sequence::alcanzar(
            &grafo_antes,
            &cfg,
            &rank_antes,
            entrada,
            None,
            &opts,
            false,
        );
        let base_ids = match base {
            ReachOutcome::Reached(r) => r.reachable_ids,
            ReachOutcome::Error(e) => {
                out.push(AlcancePerdido {
                    entrada: entrada.clone(),
                    error: Some(e),
                    existe_en_head: head_existe,
                    perdidos: Vec::new(),
                    perdidos_fuera: 0,
                    caveat: CAVEAT_ALCANCE.to_owned(),
                });
                continue;
            }
        };
        let head = crate::cmd_sequence::alcanzar(
            &grafo_despues,
            &cfg,
            &rank_despues,
            entrada,
            None,
            &opts,
            false,
        );
        let head_claves = match head {
            ReachOutcome::Reached(r) => claves_de(&grafo_despues, &r.reachable_ids),
            ReachOutcome::Error(_) => BTreeSet::new(),
        };
        let mut perdidas: Vec<SymKey> = claves_de(&grafo_antes, &base_ids)
            .difference(&head_claves)
            .filter(|k| entrada_claves.len() > 1 || !entrada_claves.contains(*k))
            .cloned()
            .collect();
        // Cambiar de archivo no es perder alcance: los que ya no están en
        // HEAD se cuentan por nombre contra los nuevos que HEAD alcanza.
        let por_nombre = |claves: &mut dyn Iterator<Item = &SymKey>| {
            let mut n: BTreeMap<String, usize> = BTreeMap::new();
            claves.for_each(|k| *n.entry(k.name.clone()).or_default() += 1);
            n
        };
        let idas = por_nombre(&mut perdidas.iter().filter(|k| !en_head.contains(*k)));
        let nuevas = por_nombre(&mut head_claves.iter().filter(|k| !en_base.contains(*k)));
        perdidas.retain(|k| {
            en_head.contains(k) || idas[&k.name] > nuevas.get(&k.name).copied().unwrap_or(0)
        });
        perdidas.sort();
        let total = perdidas.len();
        let mostrados = py_slice_len(total, limit);
        let perdidos: Vec<SimboloAlcancePerdido> = perdidas
            .iter()
            .take(mostrados)
            .map(|k| SimboloAlcancePerdido {
                symbol: k.name.clone(),
                path: k.file.clone(),
                nivel: niveles.get(k).copied().unwrap_or("gone").to_owned(),
            })
            .collect();
        out.push(AlcancePerdido {
            entrada: entrada.clone(),
            error: None,
            existe_en_head: head_existe,
            perdidos_fuera: total - mostrados,
            perdidos,
            caveat: CAVEAT_ALCANCE.to_owned(),
        });
    }
    Ok(out)
}

/// The `--diff --json` object.
pub(crate) fn to_json(a: &DiffAnswer) -> serde_json::Value {
    let (d, v) = (&a.report, &a.verdict);
    let mut out = serde_json::Map::new();
    out.insert("verdict".to_owned(), serde_json::json!(v.label));
    out.insert("signals".to_owned(), serde_json::json!(v.signals));
    out.insert(
        "duplicacion_introducida".to_owned(),
        serde_json::to_value(&d.duplicacion_introducida).unwrap(),
    );
    if !d.too_small.is_empty() {
        out.insert(
            "too_small".to_owned(),
            serde_json::to_value(&d.too_small).unwrap(),
        );
    }
    out.insert(
        "huerfanos_nuevos".to_owned(),
        serde_json::to_value(&d.huerfanos_nuevos).unwrap(),
    );
    out.insert(
        "perdieron_produccion".to_owned(),
        serde_json::to_value(&d.perdieron_produccion).unwrap(),
    );
    out.insert(
        "lost_last_product_use".to_owned(),
        serde_json::to_value(&d.lost_last_product_use).unwrap(),
    );
    out.insert(
        "new_edges".to_owned(),
        serde_json::to_value(&d.new_edges).unwrap(),
    );
    out.insert(
        "net_symbols".to_owned(),
        serde_json::to_value(&d.net_symbols).unwrap(),
    );
    out.insert("net_total".to_owned(), serde_json::json!(d.net_total));
    out.insert("debiles_delta".to_owned(), serde_json::json!(d.debiles_delta));
    out.insert(
        "concentration".to_owned(),
        serde_json::json!({
            "before": d.concentration.before,
            "after": d.concentration.after,
        }),
    );
    out.insert(
        "change_heat_pct".to_owned(),
        serde_json::json!(d.change_heat_pct),
    );
    out.insert("files_touched".to_owned(), serde_json::json!(d.files_touched));
    out.insert("movidas".to_owned(), serde_json::json!(d.movidas));
    if d.other_names > 0 {
        out.insert("other_names".to_owned(), serde_json::json!(d.other_names));
    }
    out.insert(
        "invocaciones_perdidas".to_owned(),
        serde_json::to_value(&d.invocaciones_perdidas).unwrap(),
    );
    if !d.alcance_perdido.is_empty() {
        out.insert(
            "alcance_perdido".to_owned(),
            serde_json::to_value(&d.alcance_perdido).unwrap(),
        );
    }
    if let Some(changed) = &a.changed_symbols {
        out.insert("changed_symbols".to_owned(), serde_json::json!(changed));
    }
    serde_json::Value::Object(out)
}

/// `--diff REF --json`'s `changed_symbols` (T-RUST-19DC): one entry per
/// function or method that existed at `reference` and whose text changed
/// in the working tree, with the firm callers that sit outside the change.
/// `change` is `signature` when the header changed (the compiler checks
/// the callers) and `body` otherwise (same signature, new behaviour: the
/// risk no compiler catches). Functions new in the tree are not listed:
/// nothing called them before.
fn changed_symbols(
    repo: &Path,
    cfg_path: &str,
    reference: &str,
) -> Result<Vec<serde_json::Value>, String> {
    let mut idx = Index::open(Path::new(cfg_path))?;
    let root = idx.config().root.clone();
    let rutas = RepoPaths::new(&root, repo);
    let git = |args: &[&str]| git_bytes(repo, args);
    // T-RUST-19GQ: the one git listing shared with the touched count.
    // Every present file the change touches, new and untracked ones
    // included: a caller there is part of the change, not outside it.
    let gt = git_touched(repo, idx.config(), reference)?;
    let modified = gt.modified;
    let touched = gt.present;

    let graph = idx.views_graph().clone();
    let sym_idx = graph.index();
    let outside = mcview_views::orient::firm_callers_from_outside(&graph, &touched);
    let mut out = Vec::new();
    for repo_path in &modified {
        let Some(file) = rutas.rel(repo_path) else { continue };
        let Ok(before_raw) = git(&["show", &format!("{reference}:{repo_path}")]) else {
            continue;
        };
        let before = String::from_utf8_lossy(&before_raw).into_owned();
        let Ok(after) = std::fs::read_to_string(root.join(&file)) else { continue };
        let (Some(bf), Some(af)) = (
            mcview_extract::extract_for_path(&file, &before),
            mcview_extract::extract_for_path(&file, &after),
        ) else {
            continue;
        };
        let funcs = |ff: &mcview_facts::FileFacts| -> Vec<(String, String, u32, u32)> {
            ff.symbols
                .iter()
                .filter(|s| s.kind == "function" || s.kind == "method")
                .map(|s| (s.name.clone(), s.kind.clone(), s.line, s.end))
                .collect()
        };
        let (bfuncs, afuncs) = (funcs(&bf), funcs(&af));
        // Same (name, kind) pairs by order of appearance: overloads and
        // homonymous methods of different types stay apart.
        let mut seen: std::collections::BTreeMap<(String, String), usize> = Default::default();
        for (name, kind, line, end) in &afuncs {
            let k = (name.clone(), kind.clone());
            let nth = *seen.entry(k.clone()).and_modify(|n| *n += 1).or_insert(0);
            let Some((_, _, bline, bend)) = bfuncs
                .iter()
                .filter(|(n, kd, _, _)| n == name && kd == kind)
                .nth(nth)
            else {
                continue;
            };
            let old = slice(&before, *bline, *bend);
            let new = slice(&after, *line, *end);
            if old == new {
                continue;
            }
            let change = if signature(&old) != signature(&new) {
                "signature"
            } else {
                "body"
            };
            // T-RUST-19DJ: a body change names the sibling match/if arms it
            // did not touch. Only Rust knows arms; elsewhere the field is
            // absent, never a false empty.
            let untouched = if change == "body"
                && mcview_extract::entry_for_path(&file).map(|e| e.id) == Some("rust")
            {
                Some(
                    mcview_extract::untouched_arms(&old, &new)
                        .into_iter()
                        .map(|a| {
                            serde_json::json!({
                                "loc": format!("{file}:{}", *line + a.line - 1),
                                "arm": a.arm,
                            })
                        })
                        .collect::<Vec<_>>(),
                )
            } else {
                None
            };
            let id = graph
                .symbols
                .iter()
                .find(|s| s.file == file && s.line == *line && &s.name == name)
                .map(|s| s.id.clone());
            let total = id
                .as_deref()
                .map(|id| {
                    graph
                        .strong_edges
                        .iter()
                        .filter(|(src, dsts)| {
                            src.as_str() != id
                                && dsts.iter().any(|d| {
                                    d == id
                                        && mcview_views::orient::call_site_with(&graph, &sym_idx, src, d)
                                            .is_some()
                                })
                        })
                        .count()
                })
                .unwrap_or(0);
            let outside_sites = id
                .as_deref()
                .and_then(|id| outside.get(id))
                .cloned()
                .unwrap_or_default();
            let mut entry = serde_json::json!({
                "symbol": name,
                "loc": format!("{file}:{line}"),
                "end_line": end,
                "change": change,
                "callers_outside_diff": outside_sites,
                "callers_total": total,
            });
            if let Some(arms) = untouched {
                entry["untouched_arms"] = serde_json::Value::Array(arms);
            }
            out.push(entry);
        }
    }
    Ok(out)
}

/// Lines `line..=end` (1-based) of `text`.
fn slice(text: &str, line: u32, end: u32) -> String {
    let (a, b) = (line.max(1) as usize - 1, end.max(line) as usize);
    text.lines()
        .skip(a)
        .take(b.saturating_sub(a))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The header of a definition, whitespace collapsed: everything before
/// the first `{` (Rust, Go, TS/JS), or through the first line ending in
/// `:` (Python), else the first line.
fn signature(def: &str) -> String {
    let mut head = String::new();
    for l in def.lines() {
        if let Some(i) = l.find('{') {
            head.push_str(&l[..i]);
            break;
        }
        head.push_str(l);
        head.push(' ');
        if l.trim_end().ends_with(':') {
            break;
        }
    }
    if head.trim().is_empty() {
        head = def.lines().next().unwrap_or("").to_owned();
    }
    head.split_whitespace().collect::<Vec<_>>().join(" ")
}
