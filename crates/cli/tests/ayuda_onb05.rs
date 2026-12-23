//! Candados de T-ONB-05: `--help` agrupa los comandos por pregunta, uno
//! por línea y en inglés, y un argumento desconocido contesta en dos o
//! tres líneas (error, sugerencia si hay una parecida y `mcview --help`)
//! conservando `unrecognized arguments: X` en la primera y saliendo 2.
//! La tarjeta de cinco preguntas se reutiliza desde `crate::card::CARD`
//! (mismo texto que lleva `skills/mcview/references/card.md`).

mod common;
use common::*;

/// Cada flag que acepta el analizador de `crates/cli/src/main.rs`
/// (`parse_args`), copiado a propósito en el test: si el parser suma
/// un flag y la ayuda no, este candado lo obliga a sumarse a la ayuda.
/// Incluye los flags de los subcomandos `hook`, `skill` y `update`.
const FLAGS: &[&str] = &[
    "--config", "--project", "--json", "--version", "--map", "--orient", "--no-twins",
    "--sequence", "--depth", "--to", "--all", "--weak", "--full", "--runtime",
    "--mermaid", "--blueprint", "--seams", "--mcp", "--no-duplicates", "--duplicates",
    "--exists", "--lang", "--status", "--limit", "--flow", "--html", "--init",
    "--force", "--diff", "--debt", "--since", "--fan-in", "--risk", "--reindex",
    "--views", "--weights", "--islands", "--hierarchy", "--k", "--modules",
    "--inflation", "--locks", "--propose", "--no-collapse", "--decisions",
    "--walkthrough", "--png", "--route", "--latency", "--workshop", "--from",
    "--atlas", "--services", "--no-consumer", "--primitives", "--bridges",
    "--reach", "--cross", "--check-dead", "--procedencia", "--root", "--symbols",
    "--json-stdin", "--git", "--help", "--setup", "--check",
];

#[test]
fn help_sale_0_agrupa_por_pregunta_y_reusa_la_tarjeta() {
    let dir = fixture("ayuda-onb05-grupos");
    let (code, out, err) = run(&dir, &["--help"]);
    assert_eq!(code, 0, "la ayuda sale 0: {err}");
    for grupo in [
        "Getting started",
        "Orienting yourself",
        "Before you change",
        "Debt",
        "Drawings",
        "Agents",
    ] {
        assert!(out.contains(grupo), "falta el grupo {grupo}: {out}");
    }
    // La tarjeta (una sola fuente) abre la ayuda con sus cinco preguntas.
    assert!(out.contains("Who uses X?"), "reusa la CARD: {out}");
    assert!(
        out.contains("Does something like this already exist?"),
        "reusa la CARD: {out}"
    );
    // Los subcomandos de agentes, con su forma histórica contigua.
    assert!(out.contains("mcview hook"), "{out}");
    assert!(out.contains("mcview update"), "{out}");
    assert!(out.contains("mcview skill --setup"), "{out}");
    assert!(out.contains("--check"), "{out}");
    // El gate de --locks se sigue documentando en la ayuda.
    assert!(out.contains("--locks"), "{out}");
    assert!(out.contains("BROKEN") && out.contains("exits 1"), "{out}");
    // Nada de la línea única de más de 1000 caracteres de antes.
    assert!(
        out.lines().all(|l| l.len() < 1000),
        "ninguna línea llega al uso único de antes: {out}"
    );
}

#[test]
fn cada_flag_del_analizador_aparece_en_help() {
    let dir = fixture("ayuda-onb05-flags");
    let (code, out, err) = run(&dir, &["--help"]);
    assert_eq!(code, 0, "{err}");
    for flag in FLAGS {
        assert!(out.contains(flag), "la ayuda no nombra {flag}: {out}");
    }
    for sub in ["hook", "skill", "update"] {
        assert!(
            out.contains(&format!("mcview {sub}")),
            "la ayuda no nombra el subcomando {sub}: {out}"
        );
    }
}

/// (argumentos, sugerencia esperada tras `mcview `); `None` = sin parecida.
const CASOS: &[(&[&str], Option<&str>)] = &[
    (&["init"], Some("--init")),
    (&["--orientt", "x"], Some("--orient")),
    (&["--statu", "DEAD_CANDIDATE"], Some("--status")),
    (&["setup"], None),
    (&["doctor"], None),
];

#[test]
fn desconocido_responde_en_dos_o_tres_lineas_con_sugerencia_si_la_hay() {
    let dir = fixture("ayuda-onb05-errores");
    for &(args, sugerencia) in CASOS {
        let (code, _out, err) = run(&dir, args);
        assert_eq!(code, 2, "{args:?}: sale 2: {err}");
        let primera = err.lines().next().unwrap_or("");
        assert_eq!(
            primera,
            format!("mcview: unrecognized arguments: {}", args[0]),
            "{args:?}: la primera línea conserva el diagnóstico: {err:?}"
        );
        assert!(
            err.lines().count() <= 3,
            "{args:?}: dos o tres líneas, no el uso entero: {err:?}"
        );
        assert!(
            err.contains("mcview --help"),
            "{args:?}: manda a la ayuda agrupada: {err:?}"
        );
        match sugerencia {
            Some(s) => assert!(
                err.contains(&format!("Did you mean `mcview {s}`?")),
                "{args:?}: sugiere {s}: {err:?}"
            ),
            None => assert!(
                !err.contains("Did you mean"),
                "{args:?}: sin parecida no inventa sugerencia: {err:?}"
            ),
        }
    }
}
