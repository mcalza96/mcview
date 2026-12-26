//! Candados T-OPT-04: el conjunto de archivos generados viaja con la huella
//! del árbol y no se relee en cada comando. Cada escenario compara la corrida
//! con caché contra `MCVIEW_EXTRACT_NO_CACHE=1` (el oráculo, que nunca lee ni
//! escribe la instantánea):
//!
//! - una marca `@generated` nueva en la cabecera de un archivo;
//! - `.gitattributes` creado, cambiado y borrado en la raíz del proyecto;
//! - lo mismo en el directorio padre, fuera del árbol recorrido;
//! - `[generated]` cambiado en `mcview.toml`;
//! - con `MCVIEW_EXTRACT_NO_CACHE=1` no queda `.mcview/tree.meta`.

mod common;
use common::*;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Proyecto Python mínimo con dos funciones sin uso (`huerfana`, `suelta`)
/// para que el conjunto generado se note en la respuesta. `subdir` deja el
/// proyecto en `app/` con el tope del repo en el padre, como un repo real.
fn proyecto(tag: &str, subdir: bool) -> (Dir, PathBuf) {
    let base = fixture(&format!("opt04-{tag}"));
    // Tope de búsqueda de `.gitattributes`: sin esto subiría hasta el
    // proyecto que contiene el TMPDIR del arnés.
    fs::create_dir_all(base.join(".git")).unwrap();
    let root = if subdir { base.join("app") } else { base.to_path_buf() };
    fs::create_dir_all(&root).unwrap();
    write(
        &root,
        "mcview.toml",
        "[project]\nname = \"mini-opt04\"\nlanguage = \"python\"\n\n\
         [roots]\ndirs = [\"main.py\"]\nproduct_dirs = [\"main.py\"]\n",
    );
    write(&root, "main.py", "from hand import arranca\n\narranca()\n");
    write(
        &root,
        "hand.py",
        "def arranca():\n    return 1\n\ndef huerfana():\n    return 2\n",
    );
    write(&root, "gen.py", "def suelta():\n    return 3\n");
    (base, root)
}

fn comandos() -> Vec<Vec<&'static str>> {
    vec![
        vec!["--json"],
        vec!["--status", "DEAD_CANDIDATE", "--json"],
        vec!["--status", "DEAD_CANDIDATE"],
        vec!["--duplicates"],
        vec!["--orient", "arranca", "--json"],
        vec!["--map", "--json"],
        vec!["--sequence", "arranca", "--json"],
    ]
}

/// El resumen `--json` trae los segundos de la corrida: fuera antes de
/// comparar (todo lo demás es determinista).
fn normaliza(bytes: &[u8]) -> Vec<u8> {
    match serde_json::from_slice::<serde_json::Value>(bytes) {
        Ok(mut v) => {
            if let Some(obj) = v.as_object_mut() {
                obj.remove("seconds");
            }
            serde_json::to_vec(&v).expect("JSON")
        }
        Err(_) => bytes.to_vec(),
    }
}

fn corre(dir: &Path, args: &[&str], no_cache: bool) -> (Vec<u8>, Vec<u8>) {
    let mut cmd = Command::new(bin());
    cmd.args(args).current_dir(dir);
    if no_cache {
        cmd.env("MCVIEW_EXTRACT_NO_CACHE", "1");
    }
    let out = cmd.output().expect("mcview corre");
    assert_eq!(
        out.status.code(),
        Some(0),
        "mcview {args:?} falla: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    (normaliza(&out.stdout), out.stderr)
}

fn respuestas(dir: &Path, no_cache: bool) -> Vec<(String, Vec<u8>, Vec<u8>)> {
    comandos()
        .into_iter()
        .map(|c| {
            let (out, err) = corre(dir, &c, no_cache);
            (c.join(" "), out, err)
        })
        .collect()
}

fn calienta(dir: &Path) {
    // Primera corrida: llena el pack y deja la huella; la segunda ya entra
    // por el camino rápido, y los modos que usan generados los guardan.
    let _ = respuestas(dir, false);
    let _ = respuestas(dir, false);
}

fn limpia(base: &Path) {
    let _ = fs::remove_dir_all(base);
}

#[test]
fn candado_cabecera_generada() {
    let (base, root) = proyecto("cabecera", false);
    calienta(&root);
    let antes = respuestas(&root, false);
    assert_eq!(antes, respuestas(&root, true), "tibio != oráculo");
    let src = fs::read_to_string(root.join("hand.py")).expect("lee hand.py");
    fs::write(
        root.join("hand.py"),
        format!("# @generated por un mock\n{src}"),
    )
    .expect("marca");
    let despues = respuestas(&root, false);
    let oraculo = respuestas(&root, true);
    assert_eq!(despues, oraculo, "cabecera generada: caché != sin caché");
    assert_ne!(antes, oraculo, "el candado sería vacío");
    limpia(&base);
}

#[test]
fn candado_gitattributes_de_la_raiz() {
    let (base, root) = proyecto("attrs-raiz", false);
    let attrs = base.join(".gitattributes");
    calienta(&root);
    let antes = respuestas(&root, false);
    assert_eq!(antes, respuestas(&root, true), "tibio != oráculo");

    fs::write(&attrs, "hand.py linguist-generated\n").expect("crea attrs");
    let creado = respuestas(&root, false);
    let oraculo = respuestas(&root, true);
    assert_eq!(creado, oraculo, "attrs creado: caché != sin caché");
    assert_ne!(antes, oraculo, "el candado sería vacío");

    fs::write(&attrs, "gen.py linguist-generated\n").expect("cambia attrs");
    assert_eq!(
        respuestas(&root, false),
        respuestas(&root, true),
        "attrs cambiado: caché != sin caché"
    );

    fs::remove_file(&attrs).expect("borra attrs");
    assert_eq!(
        respuestas(&root, false),
        respuestas(&root, true),
        "attrs borrado: caché != sin caché"
    );
    assert_eq!(respuestas(&root, false), antes, "sin attrs vuelve al inicio");
    limpia(&base);
}

#[test]
fn candado_gitattributes_del_padre_fuera_del_arbol() {
    let (base, root) = proyecto("attrs-padre", true);
    let attrs = base.join(".gitattributes");
    calienta(&root);
    let antes = respuestas(&root, false);
    assert_eq!(antes, respuestas(&root, true), "tibio != oráculo");

    fs::write(&attrs, "app/hand.py linguist-generated\n").expect("crea attrs");
    let creado = respuestas(&root, false);
    let oraculo = respuestas(&root, true);
    assert_eq!(creado, oraculo, "attrs del padre: caché != sin caché");
    assert_ne!(antes, oraculo, "el candado sería vacío");

    fs::write(&attrs, "app/gen.py linguist-generated\n").expect("cambia attrs");
    assert_eq!(
        respuestas(&root, false),
        respuestas(&root, true),
        "attrs del padre cambiado: caché != sin caché"
    );

    fs::remove_file(&attrs).expect("borra attrs");
    assert_eq!(
        respuestas(&root, false),
        respuestas(&root, true),
        "attrs del padre borrado: caché != sin caché"
    );
    assert_eq!(respuestas(&root, false), antes, "sin attrs vuelve al inicio");
    limpia(&base);
}

#[test]
fn candado_generated_de_la_config() {
    let (base, root) = proyecto("config", false);
    calienta(&root);
    let antes = respuestas(&root, false);
    assert_eq!(antes, respuestas(&root, true), "tibio != oráculo");
    let toml = fs::read_to_string(root.join("mcview.toml")).expect("lee toml");
    fs::write(
        root.join("mcview.toml"),
        format!("{toml}\n[generated]\nfiles = [\"hand.py\"]\n"),
    )
    .expect("edita toml");
    let despues = respuestas(&root, false);
    let oraculo = respuestas(&root, true);
    assert_eq!(despues, oraculo, "[generated] cambiado: caché != sin caché");
    assert_ne!(antes, oraculo, "el candado sería vacío");
    limpia(&base);
}

#[test]
fn sin_cache_no_lee_ni_escribe_la_instantanea() {
    let (base, root) = proyecto("sin-cache", false);
    let oraculo = respuestas(&root, true);
    assert!(
        !root.join(".mcview/tree.meta").exists(),
        "MCVIEW_EXTRACT_NO_CACHE=1 no deja huella"
    );
    calienta(&root);
    assert_eq!(respuestas(&root, false), oraculo, "tibio != oráculo");
    limpia(&base);
}
