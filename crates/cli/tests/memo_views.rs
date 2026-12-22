//! Candado del memo de `--views`: la respuesta con caché es la misma que
//! sin caché, y ni un commit nuevo ni otro `--weights` sirven el resultado
//! viejo (los pesos y el historial de git entran en la clave).

use std::fs;
use std::path::Path;
use std::process::Command;

mod common;
use common::*;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn run_views(dir: &Path, args: &[&str], no_cache: bool) -> serde_json::Value {
    let mut cmd = Command::new(bin());
    cmd.args(args).current_dir(dir);
    if no_cache {
        cmd.env("MCVIEW_EXTRACT_NO_CACHE", "1");
    } else {
        cmd.env_remove("MCVIEW_EXTRACT_NO_CACHE");
    }
    let out = cmd.output().expect("mcview runs");
    assert!(
        out.status.success(),
        "{}: stderr: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(text.trim()).unwrap_or_else(|e| panic!("json: {e}\n{text}"))
}

fn modulo(nombre: &str, n: usize, otro: &str) -> String {
    let mut s = format!("from {otro} import {otro}_0\n\n");
    for i in 0..n {
        let sig = if i + 1 < n {
            format!("{nombre}_{}()", i + 1)
        } else {
            format!("{otro}_0()")
        };
        s.push_str(&format!("def {nombre}_{i}():\n    return {sig}\n\n"));
    }
    s
}

fn nnz_evolutiva(v: &serde_json::Value) -> u64 {
    v["nnz"]["evolutiva"].as_u64().expect("nnz evolutiva")
}

fn nnz_lexica(v: &serde_json::Value) -> u64 {
    v["nnz"]["lexica"].as_u64().expect("nnz lexica")
}

/// Nombres de los 8 módulos, y una palabra distinta por módulo para el
/// comentario y para el literal: `subtokens` descarta lo que mide menos de
/// 3, así que las marcas tienen que ser palabras, no sufijos numéricos.
const MODULOS: [&str; 8] = ["alfa", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta"];
const COMENTARIOS: [&str; 8] = ["rojo", "verde", "azul", "gris", "ocre", "vino", "tiza", "miel"];
const LITERALES: [&str; 8] = ["luna", "sol", "mar", "rio", "valle", "monte", "cielo", "tierra"];

/// Igual que `modulo`, pero cada función lleva un comentario y un literal:
/// cambiar solo esas palabras mueve el texto que lee la vista léxica sin
/// mover la forma del código (ni una línea).
fn modulo_marcado(f: usize, n: usize) -> String {
    let nombre = MODULOS[f];
    let otro = MODULOS[(f + 1) % MODULOS.len()];
    let mut s = format!("from {otro} import {otro}_0\n\n");
    for i in 0..n {
        let sig = if i + 1 < n {
            format!("{nombre}_{}()", i + 1)
        } else {
            format!("{otro}_0()")
        };
        s.push_str(&format!(
            "def {nombre}_{i}():\n    # nota {}\n    _ = \"literal {}\"\n    return {sig}\n\n",
            COMENTARIOS[f], LITERALES[f]
        ));
    }
    s
}

fn escribe_fixture(dir: &Path) {
    for f in 0..MODULOS.len() {
        fs::write(
            dir.join(format!("app/{}.py", MODULOS[f])),
            modulo_marcado(f, 6),
        )
        .unwrap();
    }
}

/// Reemplaza `de` por `a` en un solo módulo; exige que el texto estuviera
/// ahí (un fixture que no cambió no prueba nada).
fn edita(dir: &Path, f: usize, de: &str, a: &str) {
    let path = dir.join(format!("app/{}.py", MODULOS[f]));
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains(de), "{} no contiene {de:?}", MODULOS[f]);
    fs::write(&path, text.replace(de, a)).unwrap();
}

#[test]
fn views_memo_answers_as_without_cache_and_invalidates() {
    let dir = std::env::temp_dir().join(format!("mcview-memo-views-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::write(dir.join(".gitignore"), ".mcview/\n").unwrap();
    fs::write(dir.join("mcview.toml"), "language = \"python\"\n").unwrap();
    fs::write(dir.join("app/alfa.py"), modulo("alfa", 6, "beta")).unwrap();
    fs::write(dir.join("app/beta.py"), modulo("beta", 6, "alfa")).unwrap();
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "dev@example.com"]);
    git(&dir, &["config", "user.name", "dev"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "base"]);
    // delta en su propio commit (uno solo: no crea pares todavía).
    fs::write(dir.join("app/delta.py"), modulo("delta", 6, "alfa")).unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "delta"]);

    let args = ["--views", "--json"];
    let fresca = run_views(&dir, &args, true);
    let primera = run_views(&dir, &args, false);
    let guardada = run_views(&dir, &args, false);
    assert_eq!(primera, fresca, "la caché no cambia la respuesta");
    assert_eq!(guardada, fresca, "leer lo guardado responde igual");

    // Otros pesos: otra clave, nunca la respuesta vieja.
    let pesos = ["--views", "--json", "--weights", "0,0,0"];
    let fresca_pesos = run_views(&dir, &pesos, true);
    let con_cache_pesos = run_views(&dir, &pesos, false);
    assert_eq!(
        con_cache_pesos, fresca_pesos,
        "pesos: la caché no cambia la respuesta"
    );
    assert_ne!(
        con_cache_pesos, guardada,
        "los pesos entran en la clave del memo"
    );

    // Dos commits que se cancelan en contenido: el árbol queda idéntico al
    // de base (mismo hash de hechos), pero el log ahora co-cambia alfa con
    // delta y la vista evolutiva debe moverse.
    fs::write(dir.join("app/alfa.py"), modulo("alfa", 7, "beta")).unwrap();
    fs::write(dir.join("app/delta.py"), modulo("delta", 7, "alfa")).unwrap();
    git(&dir, &["commit", "-qam", "co-cambio"]);
    fs::write(dir.join("app/alfa.py"), modulo("alfa", 6, "beta")).unwrap();
    fs::write(dir.join("app/delta.py"), modulo("delta", 6, "alfa")).unwrap();
    git(&dir, &["commit", "-qam", "vuelta"]);

    let tras = run_views(&dir, &args, false);
    let tras_fresca = run_views(&dir, &args, true);
    assert_eq!(
        tras, tras_fresca,
        "tras un commit no se lee el resultado viejo"
    );
    assert_ne!(
        nnz_evolutiva(&tras),
        nnz_evolutiva(&guardada),
        "el historial de git mueve la vista evolutiva"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn views_memo_se_invalida_cuando_cambia_solo_el_texto() {
    let dir = std::env::temp_dir().join(format!(
        "mcview-memo-views-texto-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::write(dir.join(".gitignore"), ".mcview/\n").unwrap();
    fs::write(dir.join("mcview.toml"), "language = \"python\"\n").unwrap();
    escribe_fixture(&dir);
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "dev@example.com"]);
    git(&dir, &["config", "user.name", "dev"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "base"]);

    let args = ["--views", "--json"];
    let guardada = run_views(&dir, &args, false);
    let fresca = run_views(&dir, &args, true);
    assert_eq!(guardada, fresca, "la caché no cambia la respuesta");

    // Solo el comentario: mismos hechos (el parser los descarta), otro texto.
    // «verde» ya existe en beta, así que alfa y beta pasan a compartir token.
    edita(&dir, 0, "# nota rojo", "# nota verde");
    let con = run_views(&dir, &args, false);
    let sin = run_views(&dir, &args, true);
    assert_eq!(con, sin, "comentario: la caché no cambia la respuesta");
    assert_ne!(
        nnz_lexica(&con),
        nnz_lexica(&guardada),
        "un comentario editado entra en la vista léxica"
    );

    // Vuelve al texto base y cambia solo el literal (misma forma).
    escribe_fixture(&dir);
    edita(&dir, 0, "literal luna", "literal mar");
    let con = run_views(&dir, &args, false);
    let sin = run_views(&dir, &args, true);
    assert_eq!(con, sin, "literal: la caché no cambia la respuesta");
    assert_ne!(
        nnz_lexica(&con),
        nnz_lexica(&guardada),
        "un literal editado entra en la vista léxica"
    );
    let _ = fs::remove_dir_all(&dir);
}
