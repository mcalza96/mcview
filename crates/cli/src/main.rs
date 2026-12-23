//! `mcview`: lee las opciones, resuelve la configuración, abre el índice de
//! `mcview-index` y despacha el modo (`modo.rs`) a su `cmd_*`, que presenta la
//! respuesta. El cálculo vive en los otros crates; el servidor MCP (`mcp.rs`)
//! usa las mismas funciones.
//!
//! Determinismo: todo mapa que cruza a salidas es `BTreeMap` o vectores
//! ordenados; ningún `HashMap` se itera en un resultado.

mod card;
mod check_dead;
mod init;
mod invocaciones;
mod mcp;
mod modo;
mod procedencia;
mod cmd_atlas;
mod cmd_blueprint;
mod cmd_calls;
mod cmd_common;
mod cmd_debt;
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
mod cmd_skill;
mod cmd_summary;
mod cmd_update;
mod cmd_views;
mod cmd_walkthrough;

use mcview_facts::{discover, Config as FactsConfig};
use mcview_index::Index;
use modo::{modo, Modo};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Instant;

#[derive(Debug, Default)]
struct Args {
    /// Las opciones tal como se escribieron: un valor por defecto no dice si
    /// alguien lo pidió.
    pub(crate) dados: Vec<String>,
    pub(crate) config: Option<String>,
    pub(crate) project: Option<String>,
    pub(crate) json: bool,
    pub(crate) map: bool,
    pub(crate) orient: Option<String>,
    pub(crate) no_twins: bool,
    pub(crate) sequence: Option<String>,
    /// `--calls FUNC` (T-RUST-19BE): per-call-site resolution listing.
    pub(crate) calls: Option<String>,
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
    /// `--diff REF --from ENTRY` (repeatable, T-RUST-19EA): entries whose
    /// firm reach is compared between the ref and HEAD. `--from` also sets
    /// `origin` for `--atlas`, as before.
    pub(crate) diff_from: Vec<String>,
    /// T-RUST-19BV: `--debt` — panel de señales de deuda estructural;
    /// `--since REF` lo compara contra el panel calculado en REF.
    pub(crate) debt: bool,
    pub(crate) debt_since: Option<String>,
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

const USAGE: &str = "usage: mcview hook [--setup claude|grok|opencode] | mcview update [--check] [--json] | mcview skill --setup claude|codex|opencode [--project] [--force] [--json] | mcview [--config PATH] [--project NAME] [--json] [--version] [--mcp] [--init [--force]] [--status STATUS [--limit N] [--procedencia]] [--no-duplicates] [--duplicates [TARGET] [--all]] [--diff REF [--fan-in N] [--from ENTRY]... [--limit N]] [--debt [--since REF]] [--risk] [--reindex] [--exists FILE [--lang ID]] [--views [--weights W]] [--islands] [--hierarchy] [--k] [--modules [--inflation F]] [--locks] [--propose FROM TO] [--map] [--orient TARGET [--no-twins] [--procedencia] [--flow [--cross] [--html|--mermaid [sequence|map]]]] [--sequence TARGET [--depth N] [--all [--weak] [--full]] [--runtime] [--html|--mermaid [sequence|map]] [--to TARGET [--decisions [--no-collapse]]]] [--calls FUNC] [--route NAME] [--latency RUTA [--depth N]] [--atlas [--workshop|--from SURFACE]] [--blueprint] [--seams] [--services] [--no-consumer] [--primitives] [--bridges] [--reach] [--walkthrough SPEC [--png FILE]] [--check-dead --root DIR [--symbols LIST|--json-stdin] [--git]]";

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
        a.dados.push(flag.to_owned());
        match flag {
            "--config" => a.config = Some(next_value("--config")),
            "--project" => a.project = Some(next_value("--project")),
            "--json" => a.json = true,
            "-V" | "--version" => a.version = true,
            "--map" => a.map = true,
            "--orient" => a.orient = Some(next_value("--orient")),
            "--no-twins" => a.no_twins = true,
            "--sequence" => a.sequence = Some(next_value("--sequence")),
            "--calls" => a.calls = Some(next_value("--calls")),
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
                    .ok()
                    .filter(|n| *n >= 0)
                    .unwrap_or_else(|| usage_error("--limit needs an integer, 0 or more"));
            }
            "--flow" => a.flow = true,
            "--html" => a.html = true,
            "--init" => a.init = true,
            "--force" => a.force = true,
            "--diff" => a.diff = Some(next_value("--diff")),
            "--debt" => a.debt = true,
            "--since" => a.debt_since = Some(next_value("--since")),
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
            "--from" => {
                let v = next_value("--from");
                a.origin = Some(v.clone());
                a.diff_from.push(v);
            }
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
                println!(
                    "`mcview --debt [--since REF] [--json]` prints the structural-debt \
                     signal panel (identical and near duplicates, split declared lines, \
                     concentration, liveness grades, long product files), each signal \
                     with its three heaviest examples and the command that lists the \
                     rest; --since REF adds the before → after change against REF. \
                     There is no total score, on purpose."
                );
                println!(
                    "`mcview update [--check] [--json]` updates mcview itself (the only \
                     command that uses the network); `mcview skill --setup \
                     claude|codex|opencode [--project] [--force] [--json]` installs the \
                     skill that travels inside the binary."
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

fn config_missing(first_line: &str, advice: &str) -> ! {
    eprintln!("{first_line}\n{advice}");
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
    pub(crate) nfiles: usize,
    pub(crate) t0: Instant,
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
        // T-RUST-19DP: `update` es el único subcomando que usa la red, y
        // `skill` escribe la copia de la skill; ninguno lee el proyecto.
        if raw.first().map(String::as_str) == Some("update") {
            std::process::exit(cmd_update::run(&raw[1..]));
        }
        if raw.first().map(String::as_str) == Some("skill") {
            std::process::exit(cmd_skill::run(&raw[1..]));
        }
    }
    let args = parse_args();
    let modo = modo(&args);
    if let Some(e) = modo::sin_efecto(&args, modo) {
        usage_error(&e);
    }

    // --mcp runs before everything, like `mcview.py --mcp`: the server
    // resolves its own config per call.
    if modo == Modo::Mcp {
        std::process::exit(mcp::serve());
    }

    // T-RUST-19AO: `--version` imprime la versión del workspace y sale 0.
    if modo == Modo::Version {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return;
    }

    // --init runs before config discovery, like `mcview.py --init`: it exists
    // for the repo that does not have a config yet.
    if modo == Modo::Init {
        std::process::exit(init::run(args.json, args.force));
    }

    // --check-dead runs before config discovery: it verifies candidates
    // over an explicit --root tree (its stdin may be another repo's
    // --status JSON), so no config of its own applies.
    if modo == Modo::CheckDead {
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
    if cfg_path.is_empty() || !Path::new(&cfg_path).exists() {
        // T-RUST-19DQ: el consejo nombra el paso que sí crea el archivo que
        // falta. `--init` solo escribe `./mcview.toml` (con `--project` o
        // `--config` es un error de uso), así que en esas variantes hay que
        // derivar y copiar, no prometer que `--init` crea ese archivo.
        let cwd = std::env::current_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| ".".to_owned());
        if let Some(p) = &args.config {
            config_missing(
                &format!("could not find the config at {p}."),
                &format!(
                    "Declaring the roots is mandatory. Run `mcview --init` at the project \
                     root: it derives mcview.toml in the current directory, not {p}. Read \
                     what it wrote, copy it to {p}, and check it with \
                     `mcview --map --config {p}` before believing a number — or write {p} \
                     by hand."
                ),
            );
        } else if let Some(p) = &args.project {
            let which = format!("mcview.{p}.toml");
            config_missing(
                &format!("could not find {which} walking up from {cwd}."),
                &format!(
                    "Declaring the roots is mandatory. Run `mcview --init` at the project \
                     root: it derives mcview.toml, not {which}. Read what it wrote, copy \
                     it to {which}, and check it with `mcview --map --project {p}` before \
                     believing a number — or write {which} by hand, or drop --project."
                ),
            );
        } else {
            config_missing(
                &format!("could not find mcview.toml walking up from {cwd}."),
                "Declaring the roots is mandatory. Run `mcview --init` at the project \
                 root to derive a starter mcview.toml from what this project already \
                 declares, read what it wrote, and check it with `mcview --map` before \
                 believing a number — or write mcview.toml by hand, or pass \
                 --config <path>.",
            );
        }
    }

    // --diff runs before the index opens, like `mcview.py`: both
    // snapshots are built from their own trees (the ref in a detached
    // worktree, removed afterwards).
    if let Some(reference) = &args.diff {
        cmd_diff::run(&args, &cfg_path, reference);
        return;
    }

    // --debt --since runs before the index opens, like --diff: the
    // before panel is computed over a detached worktree of REF,
    // removed afterwards (T-RUST-19BV).
    if let Some(reference) = &args.debt_since {
        cmd_debt::run_since(&args, &cfg_path, reference);
        return;
    }

    // --reindex: build/update the caches before opening (the stale
    // count is measured against the pre-run cache, like Python's).
    if modo == Modo::Reindex {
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
        nfiles,
        t0,
        // T-OPT-04: solo los modos que lo usan lo piden (abajo); el resto
        // no paga la detección de generados.
        generated: BTreeSet::new(),
    };

    run_modes(&mut ctx, modo);
    // Salida común: el índice no se destruye (el sistema recupera la
    // memoria al salir) y la caché se guarda antes, porque saltar los
    // destructores también salta el `Drop` de `DiskCache`.
    finish(&ctx, 0);
}

/// Despacha el modo sobre el índice ya abierto.
fn run_modes(ctx: &mut Ctx, modo: Modo) {
    match modo {
        Modo::Duplicates => {
            let code = cmd_duplicates::run(ctx);
            finish(ctx, code);
        }
        Modo::Debt => {
            let code = cmd_debt::run(ctx);
            finish(ctx, code);
        }
        Modo::Views => cmd_views::run(ctx),
        Modo::Orient => cmd_orient::run(ctx),
        Modo::NoConsumer | Modo::Primitives | Modo::Services | Modo::Bridges => {
            cmd_services::run(ctx)
        }
        Modo::Walkthrough => cmd_walkthrough::run(ctx),
        Modo::Blueprint => cmd_blueprint::run(ctx),
        Modo::Reach => cmd_reach::run(ctx),
        Modo::Seams => cmd_seams::run(ctx),
        Modo::Risk => cmd_risk::run(ctx),
        Modo::Islands => cmd_islands::run(ctx),
        Modo::Hierarchy => cmd_hierarchy::run(ctx),
        Modo::K => cmd_k::run(ctx),
        Modo::Modules => cmd_modules::run(ctx),
        Modo::Propose | Modo::Locks => {
            let code = cmd_locks::run(ctx);
            finish(ctx, code);
        }
        Modo::Sequence => {
            let code = cmd_sequence::run(ctx);
            finish(ctx, code);
        }
        Modo::Calls => {
            let code = cmd_calls::run(ctx);
            finish(ctx, code);
        }
        Modo::Route => cmd_route::run(ctx),
        Modo::Latency => cmd_latency::run(ctx),
        Modo::Atlas => cmd_atlas::run(ctx),
        Modo::Map => cmd_map::run(ctx),
        Modo::Status => {
            // T-RUST-18K (área `generated`, M-417): `--status` aparta el
            // generado y lo cuenta aparte.
            ctx.generated = ctx.index.generated_files().clone();
            cmd_status::run(ctx);
        }
        Modo::Resumen => cmd_summary::run(ctx),
        Modo::Mcp
        | Modo::Version
        | Modo::Init
        | Modo::CheckDead
        | Modo::Diff
        | Modo::Reindex
        | Modo::Exists => unreachable!("respondido antes de abrir el índice"),
    }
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

