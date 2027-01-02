//! Candados de T-ONB-05: `--help` agrupa los comandos por pregunta, uno
//! por línea y en inglés, y un argumento desconocido contesta en dos o
//! tres líneas (error, sugerencia si hay una parecida y `mcview --help`)
//! conservando `unrecognized arguments: X` en la primera y saliendo 2.
//! La tarjeta de cinco preguntas se reutiliza desde `crate::card::CARD`
//! (mismo texto que lleva `skills/mcview/references/card.md`).

mod common;
use common::*;

/// Los flags que acepta el analizador, leídos de los brazos `"--x" =>` de
/// `parse_args`: un flag nuevo sin ayuda pone rojo este candado solo.
fn flags_del_analizador() -> Vec<&'static str> {
    let fuente = include_str!("../src/main.rs");
    let cuerpo = fuente.split_once("fn parse_args()").expect("parse_args").1;
    let cuerpo = cuerpo.split_once("\nfn ").expect("fin de parse_args").0;
    cuerpo
        .lines()
        .filter_map(|l| l.trim_start().split_once(" => "))
        .filter(|(brazo, _)| brazo.starts_with('"'))
        .flat_map(|(brazo, _)| brazo.split(" | "))
        .map(|f| f.trim_matches('"'))
        .filter(|f| f.starts_with("--"))
        .collect()
}

/// Commands that still answer and that `--help` does not list: no agent
/// session outside this repository used them, and a long list hides the ones
/// that help. The commands come first, then the options only they read.
#[rustfmt::skip]
const UNLISTED: &[&str] = &[
    "--calls", "--route", "--reach", "--propose", "--debt", "--risk", "--check-dead", "--views",
    "--k", "--islands", "--hierarchy", "--modules", "--blueprint", "--atlas", "--seams",
    "--services", "--bridges", "--no-consumer", "--primitives", "--latency", "--walkthrough",
    "--procedencia", "--since", "--inflation", "--weights", "--root", "--symbols", "--json-stdin",
    "--git", "--workshop", "--png",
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

/// Un candado mal escrito también sale 1: la línea de `--locks` lo dice.
#[test]
fn la_linea_de_locks_nombra_el_candado_mal_escrito() {
    let dir = fixture("ayuda-onb05-locks");
    let (code, out, err) = run(&dir, &["--help"]);
    assert_eq!(code, 0, "{err}");
    let linea = out
        .lines()
        .find(|l| l.trim_start().starts_with("mcview --locks"))
        .expect("la ayuda trae --locks");
    assert!(linea.contains("BROKEN or badly written"), "{linea}");
}

#[test]
fn cada_flag_del_analizador_aparece_en_help() {
    let dir = fixture("ayuda-onb05-flags");
    let (code, out, err) = run(&dir, &["--help"]);
    assert_eq!(code, 0, "{err}");
    let flags = flags_del_analizador();
    assert!(flags.len() > 60, "se leyeron los flags del analizador: {flags:?}");
    // Palabra completa: `--to` no se da por escrito porque exista otro más largo.
    let palabras: std::collections::BTreeSet<&str> = out
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .collect();
    for flag in flags.iter().chain(&["--setup", "--check"]) {
        assert_ne!(
            palabras.contains(flag),
            UNLISTED.contains(flag),
            "{flag} is either in the help or in UNLISTED, not both: {out}"
        );
    }
    for sub in ["hook", "skill", "setup", "doctor", "update"] {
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
    // T-ONB-08: ocupa el lugar de `setup`, que ya es un subcomando.
    (&["wizard"], None),
    // T-ONB-13: `doctor` ya es un subcomando; con una letra de más se sugiere.
    (&["doctoor"], Some("doctor")),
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

#[test]
fn todo_flag_del_analizador_se_puede_sugerir() {
    // Un flag con una letra de más se sugiere a sí mismo: la lista de
    // sugerencias no se queda atrás del analizador.
    let dir = fixture("ayuda-onb05-sugerencias");
    for flag in flags_del_analizador().into_iter().filter(|f| f.len() > 6) {
        let (code, _out, err) = run(&dir, &[&format!("{flag}x")]);
        assert_eq!(code, 2, "{flag}x: {err}");
        assert!(err.contains(&format!("Did you mean `mcview {flag}`?")), "{flag}x: {err}");
    }
}
