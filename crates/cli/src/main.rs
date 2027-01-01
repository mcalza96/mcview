//! `mcview`: lee las opciones, resuelve la configuración, abre el índice de
//! `mcview-index` y despacha el modo (`modo.rs`) a su `cmd_*`, que presenta la
//! respuesta. El cálculo vive en los otros crates; el servidor MCP (`mcp.rs`)
//! usa las mismas funciones.
//!
//! Determinismo: todo mapa que cruza a salidas es `BTreeMap` o vectores
//! ordenados; ningún `HashMap` se itera en un resultado.

mod card;
mod check_dead;
#[cfg(any(test, target_env = "musl"))]
mod fast_memcmp;
mod init;
mod invocaciones;
mod mcp;
mod mcp_brief;
mod modo;
mod procedencia;
#[cfg(any(test, target_env = "musl"))]
mod sharded_alloc;
#[cfg(test)]
mod tmp_test;
mod cmd_atlas;
mod cmd_blueprint;
mod cmd_calls;
mod cmd_common;
mod cmd_debt;
mod cmd_diagram;
mod cmd_doctor;
mod cmd_doctor_mcp;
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
mod cmd_setup;
mod cmd_setup_agents_md;
mod cmd_setup_hooks;
mod cmd_setup_path;
mod cmd_setup_remove;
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

#[cfg(target_env = "musl")]
#[global_allocator]
static ALLOC: sharded_alloc::ShardedAlloc = sharded_alloc::ShardedAlloc::new();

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
    /// `--orient TARGET --impact` (T-RUST-19EZ, since 0.7.0): the full
    /// firm chain that reaches the symbol, and nothing else.
    pub(crate) impact: bool,
    pub(crate) sequence: Option<String>,
    /// `--calls FUNC` (T-RUST-19BE): per-call-site resolution listing.
    pub(crate) calls: Option<String>,
    pub(crate) depth: i64,
    pub(crate) to: Option<String>,
    pub(crate) todas: bool,
    /// `--sequence --all --weak`: follow the weak edges too (T-RUST-19BX).
    pub(crate) weak: bool,
    /// `--sequence --all --full`: every reached id (T-RUST-19CH);
    /// `--orient --impact --full`: every doubtful file (T-RUST-19GM).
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
    // T-DIA-01: `--diagram [--archify] [--min-refs N]` — the module
    // diagram model exported to archify JSON.
    // T-DIA-02: without `--archify`, `--diagram` draws the native
    // page; with `--svg` it prints only the SVG.
    pub(crate) diagram: bool,
    pub(crate) archify: bool,
    pub(crate) svg: bool,
    pub(crate) min_refs: Option<usize>,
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

/// T-ONB-05: la ayuda va agrupada por pregunta, un comando por línea, en
/// inglés (la salida visible es en inglés; la tarjeta de cinco preguntas
/// sale de la única fuente, `crate::card::CARD`).
const HELP_GROUPS: &str = r#"Getting started:
  mcview --init [--force] [--json]    propose a starter mcview.toml from what the project declares
  mcview                              census summary of the project
  mcview --map                        mass per file: where the system goes
  mcview --reindex                    rebuild the index cache
  mcview --config PATH                pin this config file (by default it is discovered walking up)
  mcview --project NAME               pick mcview.<name>.toml in a workspace
  mcview --json                       JSON answer where the command accepts it
  mcview --version | -V               print the version
  mcview --help | -h                  this grouped help

Orienting yourself:
  mcview --orient TARGET [--no-twins] [--flow [--cross] [--html|--mermaid [sequence|map]]] [--procedencia]   card of an area: who uses it, what it depends on, how to enter
  mcview --orient <file>::<symbol> --impact [--full] [--json]   what breaks if this function changes: every file that reaches it, directly or indirectly, product first; --full also lists every doubtful file (since 0.7.0)
  mcview --sequence TARGET [--depth N] [--all [--weak] [--full]] [--runtime] [--html|--mermaid [sequence|map]]   what an entry reaches, step by step
  mcview --sequence TARGET --to TARGET [--decisions [--no-collapse]]   everything leading to the destination, and nothing else
  mcview --calls FUNC [--json]          where each call of a function goes, and how it was resolved
  TARGET forms (since 0.7.0): name, path::symbol, path:symbol, path:line, path:line:symbol, path#symbol — accepted by --orient, --sequence (entry and --to), --duplicates and --calls
  mcview --status STATUS [--limit N] [--procedencia]   symbols in one liveness grade
  mcview --exists FILE|NAME [--lang ID]    does this already exist, by name or by shape? A name lists its exact definitions
  mcview --route NAME [--html]        what a message crosses between two workspace points
  mcview --reach [--limit N]          exported names nobody writes, or only docs and tests do

Before you change:
  mcview --diff REF [--fan-in N] [--from ENTRY]... [--limit N]   what a change did to the structure, against a git ref
  mcview --locks                      declared contracts in the .toml; exits 1 when any declared lock is BROKEN, 0 otherwise (also with --json)
  mcview --propose FROM TO            propose where a lock is worth declaring, and print the TOML block
  mcview --duplicates [TARGET] [--all]   duplicate groups, everywhere or only those touching TARGET
  mcview --no-duplicates              summary only: skip the duplicate analysis

Debt and health:
  mcview --debt [--since REF] [--inflation F] [--json]   structural-debt signal panel, each signal with its heaviest examples and the command that lists the rest; --since REF adds the before/after change. There is no total score, on purpose.
  mcview --risk                       death candidates, from safest to riskiest
  mcview --check-dead --root DIR [--symbols LIST|--json-stdin] [--git]   check death candidates in one pass over a tree
  mcview --views [--weights W]        every community view
  mcview --k                          the natural k (Newman modularity)
  mcview --islands                    which file to split, and where (the first one)
  mcview --hierarchy                  split by cohesion / merge by delta Q
  mcview --modules [--inflation F]    declared working lines against the discovered ones

Drawings and workspace views:
  mcview --blueprint                  skeleton diagram data: nodes, edges, doors and cuts
  mcview --diagram [--archify|--svg] [--min-refs N] [--since REF] [--all]   module diagram (firm edges only): by default at most 3 outgoing edges per node, strongest first; with --min-refs N, only edges of weight at least N; a node never loses all its outgoing edges. --archify prints archify JSON, --svg prints only the SVG, otherwise a standalone HTML page. With --since REF it draws what changed against REF instead (added green with +, removed red dashed with −, modified with its before → after weight): by default the touched modules and their neighbours, with --all everything; no dependency changes says so in one line
  mcview --atlas [--workshop|--from SURFACE]   interactive map of the workspace
  mcview --seams                      the literals joining this project to others
  mcview --services                   what runs in each process (what to restart)
  mcview --bridges [--html]           how the workspace projects join
  mcview --no-consumer                what is computed and only relayed, never read by a decision
  mcview --primitives                 functions reimplementing a declared primitive
  mcview --latency PATH [--depth N]   which awaits block a Next navigation, and from where
  mcview --walkthrough SPEC [--png FILE]   declared walkthrough; --png dumps it to an image

Agents:
  mcview --mcp                        serve the MCP over stdio (JSON-RPC)
  mcview hook [EVENT]                 read a harness event (JSON on stdin) and answer with its orientation
  mcview hook --setup claude|grok|opencode   print the hook config to install, to merge by hand
  mcview setup [--yes] [--dry-run] [--json] [--hooks] [--no-path] [--remove] [--agents-md] [--no-hooks] [--no-agents-md]   detect the project and your agents, show the plan and apply it after one confirmation (--yes to skip it); --remove undoes what setup added, keeping mcview.toml and your own changes; hooks and the mcview block in AGENTS.md (and CLAUDE.md for Claude Code) are included by default (--no-hooks/--no-agents-md leave them out)
  mcview doctor [--json]   read-only checks reusing setup detection: one line per check, with the command that fixes it; exits 1 when there are problems
  mcview skill --setup claude|codex|opencode|grok [--project] [--force] [--json]   install the skill that travels inside the binary
  mcview skill --remove claude|codex|opencode|grok [--project] [--json]   remove it, deleting only manifest-intact files
  mcview update [--check] [--json]    update mcview itself; the only command that uses the network
"#;

fn print_help() {
    println!(
        "Usage: mcview [options] | mcview hook [EVENT] | mcview update [--check] [--json] | mcview skill --setup claude|codex|opencode|grok | mcview setup [--yes] [--dry-run] [--json] [--hooks] [--no-path] [--remove] [--agents-md] [--no-hooks] [--no-agents-md] | mcview doctor [--json]\n\nThe command for each question:\n{}",
        crate::card::CARD
    );
    print!("{HELP_GROUPS}");
}

pub(crate) fn usage_error(msg: &str) -> ! {
    eprintln!("mcview: {msg}");
    eprintln!("Run `mcview --help` for the commands grouped by question.");
    std::process::exit(2);
}

/// Lo que el nivel superior acepta: los flags de `parse_args` y los
/// subcomandos. `--setup` y `--check` quedan fuera a propósito: solo
/// viven bajo `hook`/`skill`/`update`, sugerirlos acá mandaría a un
/// comando que no existe.
const KNOWN: &[&str] = &[
    "--config", "--project", "--json", "--version", "--map", "--orient", "--impact", "--no-twins",
    "--sequence", "--depth", "--to", "--all", "--weak", "--full", "--runtime",
    "--mermaid", "--blueprint", "--seams", "--mcp", "--no-duplicates", "--duplicates",
    "--exists", "--lang", "--status", "--limit", "--flow", "--html", "--init",
    "--force", "--diff", "--debt", "--since", "--fan-in", "--risk", "--reindex",
    "--views", "--weights", "--islands", "--hierarchy", "--k", "--modules",
    "--inflation", "--locks", "--propose", "--no-collapse", "--decisions",
    "--walkthrough", "--png", "--route", "--latency", "--workshop", "--from",
    "--atlas", "--diagram", "--archify", "--svg", "--min-refs", "--services", "--no-consumer", "--primitives", "--bridges",
    "--reach", "--cross", "--calls", "--check-dead", "--procedencia", "--root", "--symbols",
    "--json-stdin", "--git", "--help", "hook", "skill", "setup", "doctor", "update",
];

/// La parecida más cercana a lo escrito, si la distancia la vuelve
/// creíble: `init` -> `--init`, `--orientt` -> `--orient`,
/// `doctoor` -> `doctor`.
fn suggestion(other: &str) -> Option<&'static str> {
    let raw = other.split('=').next().unwrap_or(other);
    let buscado = raw.trim_start_matches('-');
    if buscado.is_empty() {
        return None;
    }
    let mut mejor: Option<(&'static str, usize)> = None;
    for cand in KNOWN {
        let d = mcview_facts::edit_distance(buscado, cand.trim_start_matches('-'));
        if mejor.map_or(true, |(_, md)| d < md) {
            mejor = Some((cand, d));
        }
    }
    let (cand, d) = mejor?;
    let largo = buscado
        .chars()
        .count()
        .max(cand.trim_start_matches('-').chars().count());
    (d <= 2 && d * 3 <= largo).then_some(cand)
}

/// T-ONB-05: un argumento desconocido contesta en dos o tres líneas —
/// el error, la sugerencia si hay una parecida y `mcview --help` —
/// conservando `unrecognized arguments: X` en la primera y saliendo 2.
fn unknown_argument_error(other: &str) -> ! {
    eprintln!("mcview: unrecognized arguments: {other}");
    if let Some(s) = suggestion(other) {
        eprintln!("Did you mean `mcview {s}`?");
    }
    eprintln!("Run `mcview --help` for the commands grouped by question.");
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
            "--impact" => a.impact = true,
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
                // sale de `cmd_common` (`ORDEN` más la consulta
                // `NO_DIRECT_USE`, T-RUST-19FI), la misma que usa el MCP.
                let v = next_value("--status");
                if !cmd_common::status_valido(&v) {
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
            "--diagram" => a.diagram = true,
            "--archify" => a.archify = true,
            "--svg" => a.svg = true,
            "--min-refs" => {
                let v = next_value("--min-refs");
                a.min_refs = Some(
                    v.parse::<usize>()
                        .unwrap_or_else(|_| usage_error("--min-refs needs an integer, 0 or more")),
                );
            }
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
                print_help();
                std::process::exit(0);
            }
            other => unknown_argument_error(other),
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

/// The panic only carries text. The error code is checked and not the words,
/// which on Windows depend on the language of the system.
fn is_closed_pipe(msg: &str) -> bool {
    let codes: &[&str] =
        if cfg!(windows) { &["(os error 232)", "(os error 109)"] } else { &["(os error 32)"] };
    msg.starts_with("failed printing to stdout:")
        && codes.iter().any(|c| msg.trim_end().ends_with(c))
}

/// Closing the pipe early (`mcview … | head -1`) is not an error: exit in
/// silence. Any other failure while printing, such as a full disk, still is.
fn install_broken_pipe_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("");
        if is_closed_pipe(msg) {
            std::process::exit(0);
        }
        default_hook(info);
    }));
}

/// Gives the parser the memory of `sharded_alloc`, before anything is parsed.
#[cfg(target_env = "musl")]
fn install_parser_memory() {
    use sharded_alloc::c_interface::{calloc, free, malloc, realloc};
    // SAFETY: no other thread runs yet and no tree exists; the four functions
    // belong together.
    unsafe { mcview_extract::set_parser_allocator(Some(malloc), Some(calloc), Some(realloc), Some(free)) };
}

fn main() {
    #[cfg(target_env = "musl")]
    install_parser_memory();
    install_broken_pipe_hook();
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
        // T-ONB-08/09: `setup` detecta, muestra el plan y lo aplica tras
        // una confirmación (o con --yes); no abre el índice para decidir.
        if raw.first().map(String::as_str) == Some("setup") {
            let code = cmd_setup::run(&raw[1..]);
            cmd_common::warn_state_link();
            std::process::exit(code);
        }
        // T-ONB-13: `doctor` solo lee (misma detección que `setup`); no
        // abre el índice ni escribe nada.
        if raw.first().map(String::as_str) == Some("doctor") {
            let code = cmd_doctor::run(&raw[1..]);
            cmd_common::warn_state_link();
            std::process::exit(code);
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
        let code = init::run(args.json, args.force);
        cmd_common::warn_state_link();
        std::process::exit(code);
    }

    // --check-dead runs before config discovery: it verifies candidates
    // over an explicit --root tree (its stdin may be another repo's
    // --status JSON), so no config of its own applies.
    if modo == Modo::CheckDead {
        let Some(root) = args.check_root else {
            usage_error("--check-dead needs --root");
        };
        let code = check_dead::run(
            root,
            args.check_symbols,
            args.json_stdin,
            args.check_git,
            args.json,
        );
        cmd_common::warn_state_link();
        std::process::exit(code);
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
        cmd_common::warn_state_link();
        return;
    }

    // --debt --since runs before the index opens, like --diff: the
    // before panel is computed over a detached worktree of REF,
    // removed afterwards (T-RUST-19BV). `--diagram --since REF`
    // takes the same pre-index path (T-DIA-05): its before diagram
    // comes from that worktree too. `--debt` keeps command priority.
    if let Some(reference) = &args.debt_since {
        if args.diagram && !args.debt {
            cmd_diagram::run_since(&args, &cfg_path, reference);
            cmd_common::warn_state_link();
            return;
        }
        cmd_debt::run_since(&args, &cfg_path, reference);
        cmd_common::warn_state_link();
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
                cmd_common::warn_state_link();
                return;
            }
            Err(e) => {
                eprintln!("{e}");
                cmd_common::warn_state_link();
                std::process::exit(1);
            }
        }
    }

    // `--exists` reads only the config and the files on disk: answered
    // before opening the index, it does not load the whole cache.
    if let Some(file) = &args.exists {
        cmd_exists::run_exists(&cfg_path, file, args.lang.as_deref(), args.json);
        cmd_common::warn_state_link();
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
        Modo::Diagram => {
            let code = cmd_diagram::run(ctx);
            finish(ctx, code);
        }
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
    cmd_common::warn_state_link();
    std::process::exit(code);
}

