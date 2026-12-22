//! `mcview` — thin CLI over `mcview-index` (T-RUST-10B): la unión
//! hechos→grafo→vistas→censo vive en la biblioteca `mcview-index`
//! (la misma que consumirá el MCP de T-RUST-08); aquí solo parseo de
//! flags, resolución de la config, presentación y despacho de modos.
//!
//! T-RUST-07, recorte del PO (M-179, opción B): solo el subconjunto calculable.
//! Modos: resumen/censo con REDUNDANCY (T-RUST-07B, salvo
//! `--no-duplicates`), `--map`, `--sequence` (sin weave:
//! `--to` narra la ruta dentro del repo y `▸` no resuelve), `--blueprint`, `--seams`,
//! `--exists` y `--orient` con twins (salvo `--no-twins`), más `--flow`
//! con `--mermaid`/`--html` sobre `--orient`. Más `--json` transversal y
//! los modificadores `--depth`, `--all`, `--runtime`,
//! `--mermaid` (secuencia). Además `--mcp` (T-RUST-08):
//!
//! T-RUST-07C suma el resto de los flags de `mcview.py --help`:
//! `--diff`/`--risk`/`--status`/`--limit`/`--reindex`, la familia de
//! comunidades (`--views`/`--weights`/`--k`/`--islands`/`--hierarchy`/
//! `--modules`/`--inflation`), contratos y weave (`--locks`/`--propose`/
//! `--route`/`--cross`/`--no-collapse`/`--decisions`, `--sequence` con
//! `▸`/`--to`/`--html`), atlas (`--atlas`/`--workshop`/`--from`),
//! servicios (`--services`/`--no-consumer`/`--primitives`/`--bridges`/
//! `--reach`) y
//! `--walkthrough`/`--png`. Solo quedan fuera `--init`/`--force`
//! (T-RUST-07D). T-RUST-14A suma `--check-dead --root` (verificación de
//! candidatos a muerte en una pasada, puerto del `check_dead.py` de la
//! skill `mcview-repo`).
//! el servidor MCP por stdio de `src/mcp.rs` (paridad de protocolo fijada
//! por los tests Rust de `crates/cli/tests/mcp.rs`).
//!
//! Reglas de la biblioteca (M-171): la lógica vive en los crates; aquí solo
//! parseo de flags, discovery, E/S y los `print_rows` de presentación que el
//! propio epic asignó a este ticket (el encabezado de `views::orient` dice
//! "minus print_rows (CLI presentation, T-RUST-07)"). Sin estado global,
//! sin rutas propias del CLI dentro de los crates, sin Python en el camino.
//! Determinismo: todo mapa que cruza a salidas es `BTreeMap` o vectores
//! ordenados; ningún `HashMap` se itera en un resultado.

mod card;
mod check_dead;
mod init;
mod invocaciones;
mod mcp;
mod procedencia;
mod cmd_atlas;
mod cmd_blueprint;
mod cmd_common;
mod cmd_diff;
mod cmd_duplicates;
mod cmd_exists;
mod cmd_hook;
mod cmd_hierarchy;
mod cmd_islands;
mod cmd_k;
mod cmd_latency;
mod cmd_locks;
mod cmd_map;
mod cmd_modules;
mod cmd_orient;
mod cmd_reach;
mod cmd_risk;
mod cmd_route;
mod cmd_seams;
mod cmd_sequence;
mod cmd_services;
mod cmd_status;
mod cmd_summary;
mod cmd_views;
mod cmd_walkthrough;

use mcview_facts::{discover, Config as FactsConfig};
use mcview_index::Index;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Instant;

#[derive(Debug, Default)]
struct Args {
    pub(crate) config: Option<String>,
    pub(crate) project: Option<String>,
    pub(crate) json: bool,
    pub(crate) map: bool,
    pub(crate) orient: Option<String>,
    pub(crate) no_twins: bool,
    pub(crate) sequence: Option<String>,
    pub(crate) depth: i64,
    pub(crate) to: Option<String>,
    pub(crate) todas: bool,
    /// `--sequence --all --weak`: follow the weak edges too (T-RUST-19BX).
    pub(crate) weak: bool,
    /// `--sequence --all --full`: every reached id (T-RUST-19CH).
    pub(crate) full: bool,
    pub(crate) runtime: bool,
    pub(crate) mermaid: Option<String>,
    pub(crate) blueprint: bool,
    pub(crate) seams: bool,
    pub(crate) no_duplicates: bool,
    pub(crate) mcp: bool,
    pub(crate) exists: Option<String>,
    /// `--lang ID` for `--exists` (T-RUST-19CJ): language of a candidate
    /// read from stdin or with an extension no row claims.
    pub(crate) lang: Option<String>,
    pub(crate) flow: bool,
    pub(crate) html: bool,
    pub(crate) init: bool,
    pub(crate) force: bool,
    // T-RUST-07C: los flags restantes de `mcview.py --help`.
    pub(crate) status: Option<String>,
    pub(crate) limit: i64,
    pub(crate) diff: Option<String>,
    /// `--diff --fan-in N`: minimum firm callers the destination had in
    /// the base for a new edge to be listed (default 5).
    pub(crate) fan_in: usize,
    pub(crate) risk: bool,
    pub(crate) reindex: bool,
    pub(crate) all_views: bool,
    pub(crate) weights: String,
    pub(crate) islands: bool,
    pub(crate) hierarchy: bool,
    pub(crate) k: bool,
    pub(crate) modules_flag: bool,
    pub(crate) inflation: f64,
    pub(crate) locks: bool,
    pub(crate) propose: Option<(String, String)>,
    pub(crate) no_collapse: bool,
    pub(crate) decisions: bool,
    pub(crate) walkthrough: Option<String>,
    pub(crate) png: Option<String>,
    pub(crate) route: Option<String>,
    // T-RUST-19J: `--latency RUTA` — vista de latencia de navegación.
    pub(crate) latency: Option<String>,
    pub(crate) workshop: bool,
    pub(crate) origin: Option<String>,
    pub(crate) atlas: bool,
    pub(crate) services: bool,
    pub(crate) no_consumer: bool,
    pub(crate) bridges: bool,
    pub(crate) reach: bool,
    pub(crate) cross: bool,
    pub(crate) primitives: bool,
    // T-RUST-14A: `--check-dead` (port of the skill's `check_dead.py`).
    pub(crate) check_dead: bool,
    // T-RUST-19Q (procedencia histórica, M-656): opt-in para --status y
    // --orient; fuera del camino por defecto por costo (pases de git).
    pub(crate) procedencia: bool,
    // T-RUST-17A: `--duplicates [TARGET] [--all]` — lista TODOS los
    // duplicados del proyecto, o solo los que tocan TARGET. Sin target
    // es el proyecto entero; `--all` se acepta y no acota nada más.
    pub(crate) duplicates_mode: bool,
    pub(crate) duplicates_target: Option<String>,
    pub(crate) check_root: Option<String>,
    pub(crate) check_symbols: Option<String>,
    pub(crate) json_stdin: bool,
    pub(crate) check_git: bool,
    // T-RUST-19AO: `--version` imprime la versión del workspace.
    pub(crate) version: bool,
}

const USAGE: &str = "usage: mcview hook [--setup claude|grok|opencode] | mcview [--config PATH] [--project NAME] [--json] [--version] [--mcp] [--init [--force]] [--status STATUS [--limit N] [--procedencia]] [--no-duplicates] [--duplicates [TARGET] [--all]] [--diff REF [--fan-in N]] [--risk] [--reindex] [--exists FILE [--lang ID]] [--views [--weights W]] [--islands] [--hierarchy] [--k] [--modules [--inflation F]] [--locks] [--propose FROM TO] [--map] [--orient TARGET [--no-twins] [--procedencia] [--flow [--cross] [--html|--mermaid [sequence|map]]]] [--sequence TARGET [--depth N] [--all [--weak] [--full]] [--runtime] [--html|--mermaid [sequence|map]] [--to TARGET [--decisions [--no-collapse]]]] [--route NAME] [--latency RUTA [--depth N]] [--atlas [--workshop|--from SURFACE]] [--blueprint] [--seams] [--services] [--no-consumer] [--primitives] [--bridges] [--reach] [--walkthrough SPEC [--png FILE]]] [--check-dead --root DIR [--symbols LIST|--json-stdin] [--git]]";

pub(crate) fn usage_error(msg: &str) -> ! {
    eprintln!("mcview: {msg}");
    eprintln!("{USAGE}");
    std::process::exit(2);
}

fn parse_args() -> Args {
    let mut a = Args {
        depth: 4,
        limit: 25,
        weights: "1,0.5,0.3".to_owned(),
        inflation: 1.4,
        fan_in: 5,
        ..Args::default()
    };
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < raw.len() {
        // T-RUST-19DS: sin valor también se nombran los estados válidos;
        // el chequeo va antes del cierre que pide `i` prestado.
        if raw[i] == "--status" && i + 1 >= raw.len() {
            usage_error(&format!(
                "--status needs a value; valid states: {}",
                cmd_common::estados_validos()
            ));
        }
        let flag = raw[i].as_str();
        let mut next_value = |name: &str| -> String {
            i += 1;
            if i >= raw.len() {
                usage_error(&format!("{name} needs a value"));
            }
            raw[i].clone()
        };
        if let Some(t) = flag.strip_prefix("--duplicates=") {
            a.duplicates_mode = true;
            if !t.is_empty() {
                a.duplicates_target = Some(t.to_owned());
            }
            i += 1;
            continue;
        }
        match flag {
            "--config" => a.config = Some(next_value("--config")),
            "--project" => a.project = Some(next_value("--project")),
            "--json" => a.json = true,
            "-V" | "--version" => a.version = true,
            "--map" => a.map = true,
            "--orient" => a.orient = Some(next_value("--orient")),
            "--no-twins" => a.no_twins = true,
            "--sequence" => a.sequence = Some(next_value("--sequence")),
            "--depth" => {
                let v = next_value("--depth");
                a.depth = v
                    .parse::<i64>()
                    .unwrap_or_else(|_| usage_error("--depth needs an integer"));
            }
            "--to" => a.to = Some(next_value("--to")),
            "--all" => a.todas = true,
            "--weak" => a.weak = true,
            "--full" => a.full = true,
            "--runtime" => a.runtime = true,
            "--mermaid" => {
                if i + 1 < raw.len() && (raw[i + 1] == "sequence" || raw[i + 1] == "map") {
                    i += 1;
                    a.mermaid = Some(raw[i].clone());
                } else if i + 1 < raw.len() && !raw[i + 1].starts_with("--") {
                    usage_error("--mermaid must be one of: sequence, map");
                } else {
                    a.mermaid = Some("sequence".to_owned());
                }
            }
            "--blueprint" => a.blueprint = true,
            "--seams" => a.seams = true,
            "--mcp" => a.mcp = true,
            "--no-duplicates" => a.no_duplicates = true,
            "--duplicates" => {
                a.duplicates_mode = true;
                // TARGET es opcional: solo se consume el siguiente
                // argumento si no es otro flag.
                if i + 1 < raw.len() && !raw[i + 1].starts_with("--") {
                    i += 1;
                    a.duplicates_target = Some(raw[i].clone());
                }
            }
            "--exists" => a.exists = Some(next_value("--exists")),
            "--lang" => a.lang = Some(next_value("--lang")),
            "--status" => {
                // T-RUST-19DS: un estado desconocido no puede contestar
                // «0 symbols» como si el nivel existiera vacío. La lista
                // sale de `cmd_common::ORDEN`, la misma que usa el MCP.
                let v = next_value("--status");
                if !cmd_common::ORDEN.contains(&v.as_str()) {
                    usage_error(&format!(
                        "--status: unknown state '{v}'; valid states: {}",
                        cmd_common::estados_validos()
                    ));
                }
                a.status = Some(v);
            }
            "--limit" => {
                let v = next_value("--limit");
                a.limit = v
                    .parse::<i64>()
                    .unwrap_or_else(|_| usage_error("--limit needs an integer"));
            }
            "--flow" => a.flow = true,
            "--html" => a.html = true,
            "--init" => a.init = true,
            "--force" => a.force = true,
            "--diff" => a.diff = Some(next_value("--diff")),
            "--fan-in" => {
                let v = next_value("--fan-in");
                a.fan_in = v
                    .parse::<usize>()
                    .unwrap_or_else(|_| usage_error("--fan-in needs an integer"));
            }
            "--risk" => a.risk = true,
            "--reindex" => a.reindex = true,
            "--views" => a.all_views = true,
            "--weights" => a.weights = next_value("--weights"),
            "--islands" => a.islands = true,
            "--hierarchy" => a.hierarchy = true,
            "--k" => a.k = true,
            "--modules" => a.modules_flag = true,
            "--inflation" => {
                let v = next_value("--inflation");
                a.inflation = v
                    .parse::<f64>()
                    .unwrap_or_else(|_| usage_error("--inflation needs a number"));
            }
            "--locks" => a.locks = true,
            "--propose" => {
                let from = next_value("--propose");
                let to = next_value("--propose");
                a.propose = Some((from, to));
            }
            "--no-collapse" => a.no_collapse = true,
            "--decisions" => a.decisions = true,
            "--walkthrough" => a.walkthrough = Some(next_value("--walkthrough")),
            "--png" => a.png = Some(next_value("--png")),
            "--route" => a.route = Some(next_value("--route")),
            "--latency" => a.latency = Some(next_value("--latency")),
            "--workshop" => a.workshop = true,
            "--from" => a.origin = Some(next_value("--from")),
            "--atlas" => a.atlas = true,
            "--services" => a.services = true,
            "--no-consumer" => a.no_consumer = true,
            "--primitives" => a.primitives = true,
            "--bridges" => a.bridges = true,
            "--reach" => a.reach = true,
            "--cross" => a.cross = true,
            "--check-dead" => a.check_dead = true,
            "--procedencia" => a.procedencia = true,
            "--root" => a.check_root = Some(next_value("--root")),
            "--symbols" => a.check_symbols = Some(next_value("--symbols")),
            "--json-stdin" => a.json_stdin = true,
            "--git" => a.check_git = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                println!();
                println!(
                    "--locks exits 1 when any declared lock is BROKEN, 0 otherwise \
                     (also with --json)."
                );
                std::process::exit(0);
            }
            other => usage_error(&format!("unrecognized arguments: {other}")),
        }
        i += 1;
    }
    a
}

/// Resuelve el `.toml` igual que `extraction/config.py:discover` + el
/// despacho de `mcview.py`: `--config` manda; si no, se descubre caminando
/// hacia arriba. Mensajes y código de salida idénticos a Python.
fn resolve_config(args: &Args) -> String {
    if let Some(c) = &args.config {
        return c.clone();
    }
    discover(args.project.as_deref(), None)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn config_missing(which: &str) -> ! {
    let cwd = std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| ".".to_owned());
    eprintln!(
        "could not find {which} walking up from {cwd}.\n\
         Declaring the roots is mandatory: write a {which} at the project \
         root, or pass --config <path>."
    );
    std::process::exit(1);
}

/// T-RUST-19A: contexto compartido de los comandos del CLI.
///
/// Los comandos reciben sus préstamos y clones ya calculados; ninguna
/// lógica cambia respecto al `main` original.
pub(crate) struct Ctx {
    pub(crate) args: Args,
    pub(crate) cfg_path: String,
    pub(crate) index: Index,
    pub(crate) facts_cfg: FactsConfig,
    pub(crate) pcfg: mcview_views::config::ProjectConfig,
    pub(crate) rank: BTreeMap<String, f64>,
    pub(crate) census: mcview_index::Census,
    pub(crate) proven: BTreeSet<String>,
    pub(crate) window: i64,
    pub(crate) dup_report: Option<mcview_views::duplicates::DuplicatesReport>,
    pub(crate) nfiles: usize,
    pub(crate) elapsed: f64,
    pub(crate) generated: BTreeSet<String>,
}

fn main() {
    let t0 = Instant::now();
    // `mcview hook` is a subcommand with its own arguments: agent hooks
    // (Claude Code, Grok, opencode) that read the event on stdin.
    {
        let raw: Vec<String> = std::env::args().skip(1).collect();
        if raw.first().map(String::as_str) == Some("hook") {
            std::process::exit(cmd_hook::run(&raw[1..]));
        }
    }
    let args = parse_args();

    // --mcp runs before everything, like `mcview.py --mcp`: the server
    // resolves its own config per call.
    if args.mcp {
        std::process::exit(mcp::serve());
    }

    // T-RUST-19AO: `--version` imprime la versión del workspace y sale 0.
    if args.version {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return;
    }

    // --init runs before config discovery, like `mcview.py --init`: it exists
    // for the repo that does not have a config yet.
    if args.init {
        std::process::exit(init::run(args.json, args.force));
    }

    // --check-dead runs before config discovery: it verifies candidates
    // over an explicit --root tree (its stdin may be another repo's
    // --status JSON), so no config of its own applies.
    if args.check_dead {
        let Some(root) = args.check_root else {
            usage_error("--check-dead needs --root");
        };
        std::process::exit(check_dead::run(
            root,
            args.check_symbols,
            args.json_stdin,
            args.check_git,
            args.json,
        ));
    }

    let cfg_path = resolve_config(&args);
    let which = if let Some(p) = &args.project {
        format!("mcview.{p}.toml")
    } else {
        "mcview.toml".to_owned()
    };
    if cfg_path.is_empty() || !Path::new(&cfg_path).exists() {
        config_missing(&which);
    }

    // --diff runs before the index opens, like `mcview.py`: both
    // snapshots are built from their own trees (the ref in a detached
    // worktree, removed afterwards).
    if let Some(reference) = &args.diff {
        cmd_diff::run(&args, &cfg_path, reference);
        return;
    }

    // --reindex: build/update the caches before opening (the stale
    // count is measured against the pre-run cache, like Python's).
    if args.reindex {
        let t = Instant::now();
        match Index::reindex(Path::new(&cfg_path)) {
            Ok(r) => {
                println!(
                    "  index: {} symbols · {} files · {} reparsed · {:.2}s",
                    r.symbols,
                    r.files,
                    r.reparsed,
                    t.elapsed().as_secs_f64()
                );
                return;
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }

    // `--exists` reads only the config and the files on disk: answered
    // before opening the index, it does not load the whole cache.
    if let Some(file) = &args.exists {
        cmd_exists::run_exists(&cfg_path, file, args.lang.as_deref(), args.json);
        return;
    }
    let mut index = match Index::open(Path::new(&cfg_path)) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };

    // La unión hechos→grafo→vistas→censo y sus cachés viven en
    // `mcview-index` (T-RUST-10B); el CLI consume el índice y presenta.
    // `facts_cfg` queda para la rama `--seams`, que lee su `seams` crudo.
    let facts_cfg = index.config().clone();
    let pcfg = index.project_config().clone();
    let rank = index.pagerank().clone();
    let census = index.census();
    let proven = census.proven.clone();
    let window = census.window;
    // REDUNDANCY para el resumen (salvo `--no-duplicates`), como en
    // `mcview.py`; los twins de `--orient` los pide su rama al índice.
    let dup_report: Option<mcview_views::duplicates::DuplicatesReport> =
        if !args.no_duplicates
            && !args.duplicates_mode
            && args.orient.is_none()
            && !args.blueprint
            && !args.seams
            && args.sequence.is_none()
            && args.latency.is_none()
            && !args.map
        {
            Some(index.duplicates().clone())
        } else {
            None
        };
    // REDUNDANCY para el resumen se calcula justo antes de imprimirlo
    // (como `mcview.py`, tras el despacho de modos): ningún modo
    // intermedio la paga.
    let elapsed = t0.elapsed().as_secs_f64();
    // `len(project.by_file)`: todo archivo que parsea cuenta, tenga o no
    // símbolos (el `defaultdict` de Python crea la entrada al resolver).
    let nfiles = census.files;

    // T-RUST-19A: los comandos comparten este contexto.
    let mut ctx = Ctx {
        args,
        cfg_path,
        index,
        facts_cfg,
        pcfg,
        rank,
        census,
        proven,
        window,
        dup_report,
        nfiles,
        elapsed,
        // T-OPT-04: solo los modos que lo usan lo piden (abajo); el resto
        // no paga la detección de generados.
        generated: BTreeSet::new(),
    };

    run_modes(&mut ctx);
    // Salida común: el índice no se destruye (el sistema recupera la
    // memoria al salir) y la caché se guarda antes, porque saltar los
    // destructores también salta el `Drop` de `DiskCache`.
    finish(&ctx, 0);
}

/// Despacha el modo pedido por los flags sobre el índice ya abierto.
fn run_modes(ctx: &mut Ctx) {
    // --duplicates [TARGET] [--all] (T-RUST-17A): TODOS los duplicados
    // del proyecto, o solo los que tocan TARGET, sin preview ni tope.
    // El `--all` (args.todas) se acepta; listar todo es el modo mismo.
    if ctx.args.duplicates_mode {
        // T-RUST-18K (área `generated`, M-417): el conjunto se pide una vez
        // y solo aquí: los grupos generados van al final, marcados.
        ctx.generated = ctx.index.generated_files().clone();
        let code = cmd_duplicates::run(ctx);
        finish(ctx, code);
    }

    // --views: structural + lexical + evolutionary (T-RUST-07C).
    // Python exige numpy/scipy aquí (`require_algebra`); el puerto
    // Rust no los necesita —la misma matemática corre sin ellos— así
    // que el modo responde siempre (delta declarado frente al oráculo
    // sin dependencias, que sale con el mensaje de instalación).
    if ctx.args.all_views {
        cmd_views::run(ctx);
        return;
    }

    // --orient: con twins salvo `--no-twins`; `--flow` adjunta la ruta y
    // habilita `--html`/`--mermaid` (mapa o secuencia), en ese orden de
    // precedencia, como `mcview.py`. Sin flow esos flags no hacen nada.
    if ctx.args.orient.is_some() {
        cmd_orient::run(ctx);
        return;
    }

    // El grafo se pide prestado tras la rama --orient (que muta el
    // índice vía `index.orient`) y sirve al resto de modos sin clonarlo.
    if ctx.args.no_consumer || ctx.args.primitives || ctx.args.services || ctx.args.bridges {
        cmd_services::run(ctx);
        return;
    }

    if ctx.args.walkthrough.is_some() {
        cmd_walkthrough::run(ctx);
        return;
    }

    if ctx.args.blueprint {
        cmd_blueprint::run(ctx);
        return;
    }

    if ctx.args.reach {
        cmd_reach::run(ctx);
        return;
    }

    if ctx.args.seams {
        cmd_seams::run(ctx);
        return;
    }

    if ctx.args.risk {
        cmd_risk::run(ctx);
        return;
    }

    if ctx.args.islands {
        cmd_islands::run(ctx);
        return;
    }

    if ctx.args.hierarchy {
        cmd_hierarchy::run(ctx);
        return;
    }

    if ctx.args.k {
        cmd_k::run(ctx);
        return;
    }

    if ctx.args.modules_flag {
        cmd_modules::run(ctx);
        return;
    }

    if ctx.args.locks || ctx.args.propose.is_some() {
        let code = cmd_locks::run(ctx);
        finish(ctx, code);
    }

    // --sequence + --decisions: el árbol de decisiones sobre el weave.
    if ctx.args.sequence.is_some() {
        let code = cmd_sequence::run(ctx);
        finish(ctx, code);
    }

    if ctx.args.route.is_some() {
        cmd_route::run(ctx);
        return;
    }

    // T-RUST-19J: `--latency RUTA` — cadena de navegación y sus costuras.
    if ctx.args.latency.is_some() {
        cmd_latency::run(ctx);
        return;
    }

    if ctx.args.atlas {
        cmd_atlas::run(ctx);
        return;
    }

    if ctx.args.map {
        cmd_map::run(ctx);
        return;
    }

    // `--status`: espejo de la rama homónima de `mcview.py` — lista un
    // nivel (`--status DEAD_CANDIDATE [--limit N] [--json]`); quien está
    // probado en runtime sale `ALIVE_PROVEN`. En `DEAD_CANDIDATE` además
    // ordenan primero las dos señales de T-RUST-18O (resto de
    // refactorización, chequeo sin conectar) y salen como campo `señal`
    // en el JSON. Sin señal el orden relativo no cambia (archivo, id).
    // T-RUST-18S afina 'chequeo': solo funciones/métodos a mano no-test,
    // doc solo en su primera línea.
    if ctx.args.status.is_some() {
        // T-RUST-18K (área `generated`, M-417): `--status` aparta el
        // generado (se cuenta aparte); ningún otro modo de aquí lo usa.
        ctx.generated = ctx.index.generated_files().clone();
        cmd_status::run(ctx);
        return;
    }

    cmd_summary::run(ctx);
}

/// Salida común del CLI: vacía stdout, guarda la caché de forma explícita y
/// termina sin destruir el índice. `process::exit` no corre destructores (el
/// sistema recupera la memoria al salir), así que la caché se guarda acá:
/// sin eso, el `Drop` de `DiskCache` no correría y el siguiente comando
/// reharía el trabajo.
fn finish(ctx: &Ctx, code: i32) -> ! {
    use std::io::Write as _;
    let _ = std::io::stdout().flush();
    ctx.index.save_cache();
    std::process::exit(code);
}

