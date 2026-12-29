//! Qué modo responde una orden y qué modificadores lee.

use super::Args;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Modo {
    Mcp,
    Version,
    Init,
    CheckDead,
    Diff,
    Reindex,
    Exists,
    Duplicates,
    Debt,
    Views,
    Orient,
    NoConsumer,
    Primitives,
    Services,
    Bridges,
    Walkthrough,
    Blueprint,
    Reach,
    Seams,
    Risk,
    Islands,
    Hierarchy,
    K,
    Modules,
    Propose,
    Locks,
    Sequence,
    Calls,
    Route,
    Latency,
    Atlas,
    Diagram,
    Map,
    Status,
    Resumen,
}

use Modo::*;

/// El modo que responde: con varios pedidos gana el primero de esta lista.
pub(crate) fn modo(a: &Args) -> Modo {
    [
        (a.mcp, Mcp),
        (a.version, Version),
        (a.init, Init),
        (a.check_dead, CheckDead),
        (a.diff.is_some(), Diff),
        (a.reindex, Reindex),
        (a.exists.is_some(), Exists),
        (a.duplicates_mode, Duplicates),
        (a.debt, Debt),
        (a.all_views, Views),
        (a.orient.is_some(), Orient),
        (a.no_consumer, NoConsumer),
        (a.primitives, Primitives),
        (a.services, Services),
        (a.bridges, Bridges),
        (a.walkthrough.is_some(), Walkthrough),
        (a.blueprint, Blueprint),
        (a.reach, Reach),
        (a.seams, Seams),
        (a.risk, Risk),
        (a.islands, Islands),
        (a.hierarchy, Hierarchy),
        (a.k, K),
        (a.modules_flag, Modules),
        (a.propose.is_some(), Propose),
        (a.locks, Locks),
        (a.sequence.is_some(), Sequence),
        (a.calls.is_some(), Calls),
        (a.route.is_some(), Route),
        (a.latency.is_some(), Latency),
        (a.atlas, Atlas),
        (a.diagram, Diagram),
        (a.map, Map),
        (a.status.is_some(), Status),
    ]
    .into_iter()
    .find_map(|(pedido, modo)| pedido.then_some(modo))
    .unwrap_or(Resumen)
}

type Lee = fn(&Args, Modo) -> bool;

/// Cada modificador, dónde se lee y si la orden dada lo lee.
/// Con `--orient --flow`, la página gana sobre el diagrama y ambos sobre el
/// JSON; con `--sequence` y `--route` gana el JSON.
#[rustfmt::skip]
const MODIFICADORES: &[(&str, &str, Lee)] = &[
    ("--config", "every mode that reads a project; with --mcp each call picks its own with projectPath", lee_config),
    ("--project", "every mode that reads a project, without --config; with --mcp each call picks its own with project", |a, m| lee_config(a, m) && a.config.is_none()),
    ("--json", "every mode but --mcp, --version, --reindex and --walkthrough; a page or a diagram replaces it in --orient and --bridges", |a, m| match m {
        Mcp | Version | Reindex | Walkthrough => false,
        Orient => !(a.flow && (a.html || a.mermaid.is_some())),
        Bridges => !a.html,
        _ => true,
    }),
    ("--html", "--orient --flow, --bridges, and --sequence or --route without --json or --all", |a, m| match m {
        Orient => a.flow,
        Bridges => true,
        Sequence => !a.json && (a.decisions || !a.todas),
        Route => !a.json,
        _ => false,
    }),
    ("--mermaid", "--orient --flow without --html, and --sequence without --all, --decisions, --json or --html", |a, m| match m {
        Orient => a.flow && !a.html,
        Sequence => !(a.todas || a.decisions || a.json || a.html),
        _ => false,
    }),
    ("--flow", "--orient", |_, m| m == Orient),
    ("--impact", "--orient <file>::<symbol> --impact, without --flow, --html or --mermaid (since 0.7.0)", |a, m| {
        m == Orient && !a.flow && !a.html && a.mermaid.is_none()
    }),
    ("--no-twins", "--orient", |_, m| m == Orient),
    ("--cross", "--orient --flow, except in the map diagram", |a, m| {
        m == Orient && a.flow && (a.html || a.mermaid.as_deref() != Some("map"))
    }),
    ("--procedencia", "--status, and --orient without a page or a diagram", |a, m| match m {
        Status => true,
        Orient => !(a.flow && (a.html || a.mermaid.is_some())),
        _ => false,
    }),
    ("--limit", "--status, --risk --json, --reach without --json, and --diff with --from", |a, m| match m {
        Status => true,
        Risk => a.json,
        Reach => !a.json,
        Diff => !a.diff_from.is_empty(),
        _ => false,
    }),
    ("--depth", "--latency, and --sequence without --decisions", |a, m| m == Latency || m == Sequence && !a.decisions),
    ("--to", "--sequence without --all", |a, m| m == Sequence && (a.decisions || !a.todas)),
    ("--all", "--duplicates, --sequence without --decisions, and --diagram with --since", |a, m| m == Duplicates || m == Sequence && !a.decisions || m == Diagram && a.debt_since.is_some()),
    ("--weak", "--sequence --all", |a, m| m == Sequence && a.todas && !a.decisions),
    ("--full", "--sequence --all, and --orient --impact (T-RUST-19GM: every doubtful file)", |a, m| {
        (m == Sequence && a.todas && !a.decisions)
            || (m == Orient && a.impact && !a.flow && !a.html && a.mermaid.is_none())
    }),
    ("--runtime", "--sequence and --blueprint", |_, m| m == Sequence || m == Blueprint),
    ("--decisions", "--sequence --to", |_, m| m == Sequence),
    ("--no-collapse", "--sequence --to --decisions", |a, m| m == Sequence && a.decisions),
    ("--no-duplicates", "the summary (no other mode)", |_, m| m == Resumen),
    ("--fan-in", "--diff", |_, m| m == Diff),
    ("--lang", "--exists", |_, m| m == Exists),
    ("--weights", "--views", |_, m| m == Views),
    ("--inflation", "--modules, and --debt", |_, m| m == Modules || m == Debt),
    ("--since", "--debt, and --diagram", |_, m| m == Debt || m == Diagram),
    ("--workshop", "--atlas", |_, m| m == Atlas),
    ("--from", "--atlas without --workshop, and --diff", |a, m| {
        (m == Atlas && !a.workshop) || m == Diff
    }),
    ("--png", "--walkthrough", |_, m| m == Walkthrough),
    ("--force", "--init", |_, m| m == Init),
    ("--root", "--check-dead", |_, m| m == CheckDead),
    ("--symbols", "--check-dead without --json-stdin", |a, m| m == CheckDead && !a.json_stdin),
    ("--json-stdin", "--check-dead", |_, m| m == CheckDead),
    ("--git", "--check-dead", |_, m| m == CheckDead),
    ("--archify", "--diagram", |_, m| m == Diagram),
    ("--svg", "--diagram", |_, m| m == Diagram),
    ("--min-refs", "--diagram", |_, m| m == Diagram),
];

fn lee_config(_: &Args, m: Modo) -> bool {
    !matches!(m, Mcp | Version | Init | CheckDead)
}

/// El primer modificador escrito que esta orden no lee, dicho como error.
pub(crate) fn sin_efecto(a: &Args, m: Modo) -> Option<String> {
    a.dados.iter().find_map(|dado| {
        let (flag, donde, lee) = MODIFICADORES.iter().find(|(flag, ..)| flag == dado)?;
        (!lee(a, m)).then(|| format!("{flag} has no effect in this command; it is read by: {donde}"))
    })
}
