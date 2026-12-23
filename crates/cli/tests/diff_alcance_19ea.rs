//! Candados de T-RUST-19EA: `--diff <ref> --from <entrada>` lista lo que la
//! entrada alcanzaba en la base y ya no alcanza en HEAD, aunque el símbolo
//! siga vivo por otro llamador.
//!
//! Fixture real (git + el binario), sin comandos de Unix: corre en Windows.

mod common;
use common::*;

use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

const TOML: &str = "[project]\nname = \"fx\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
     [roots]\ndirs = [\"src/main.rs\"]\nproduct_dirs = [\"src/main.rs\"]\n\n\
     [modules]\n\"Caja\" = [\"src/\"]\n\n\
     [areas]\ntest = [\"tests/\"]\n";

const CARGO: &str = "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";

// `main` mantiene vivos a `otro`, `helper` y `nested` en HEAD; `extra` solo
// lo llamaba `arranque`.
const BASE: &str = "fn main() {\n    otro();\n}\n\n\
fn otro() {\n    helper();\n}\n\n\
fn helper() {\n    nested();\n}\n\n\
fn nested() {}\n\n\
fn extra() {}\n\n\
fn arranque() {\n    helper();\n    extra();\n}\n";

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git corre");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn repo(nombre: &str) -> Dir {
    let dir = Dir(fixture(nombre));
    git(&dir.0, &["init", "-q"]);
    git(&dir.0, &["config", "user.email", "dev@example.com"]);
    git(&dir.0, &["config", "user.name", "dev"]);
    write(&dir.0, "mcview.toml", TOML);
    write(&dir.0, "Cargo.toml", CARGO);
    write(&dir.0, "src/main.rs", BASE);
    git(&dir.0, &["add", "."]);
    git(&dir.0, &["commit", "-q", "-m", "base"]);
    dir
}

fn diff_json(dir: &Path, extra: &[&str]) -> Value {
    let mut args = vec!["--diff", "HEAD", "--json"];
    args.extend(extra);
    let (code, out, err) = run(dir, &args);
    assert_eq!(code, 0, "{args:?} stderr: {err}\nstdout: {out}");
    serde_json::from_str(&out).expect("JSON válido")
}

/// `(symbol, path, nivel)` de la lista perdida de una entrada.
fn perdidos_de(v: &Value, entrada: &str) -> Vec<(String, String, String)> {
    let filas = v["alcance_perdido"]
        .as_array()
        .unwrap_or_else(|| panic!("alcance_perdido: {v}"));
    let fila = filas
        .iter()
        .find(|f| f["entrada"] == entrada)
        .unwrap_or_else(|| panic!("entrada {entrada} en alcance_perdido: {v}"));
    fila["perdidos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["symbol"].as_str().unwrap().to_owned(),
                p["path"].as_str().unwrap().to_owned(),
                p["nivel"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn una_entrada_que_deja_de_llamar_lista_lo_perdido_con_su_nivel() {
    let dir = repo("alcance-perdido-19ea");
    // `arranque` deja de llamar y `extra` se borra; tres líneas en blanco
    // arriba mueven todas las líneas sin cambiar ningún símbolo.
    write(
        &dir.0,
        "src/main.rs",
        &format!(
            "\n\n\n{}",
            BASE.replace("fn arranque() {\n    helper();\n    extra();\n}", "fn arranque() {}")
                .replace("fn extra() {}\n\n", "")
        ),
    );

    // Sin `--from` no hay clave nueva: la salida de hoy no cambia.
    let sin_from = diff_json(&dir.0, &[]);
    assert!(
        sin_from.as_object().unwrap().get("alcance_perdido").is_none(),
        "sin --from no aparece alcance_perdido: {sin_from}"
    );

    let v = diff_json(&dir.0, &["--from", "arranque", "--from", "otro"]);
    let f = &v["alcance_perdido"].as_array().unwrap()[0];
    assert_eq!(f["entrada"], "arranque", "{v}");
    assert_eq!(f["existe_en_head"], true, "{v}");
    assert_eq!(f["perdidos_fuera"], 0, "{v}");
    assert!(
        f["caveat"].as_str().unwrap().contains("does not cross processes"),
        "el caveat nombra el alcance entre procesos: {v}"
    );
    // `helper` y `nested` siguen vivos por `otro` (desde `main`); `extra`
    // ya no existe en HEAD. El corrimiento de líneas no crea pérdidas.
    assert_eq!(
        perdidos_de(&v, "arranque"),
        [
            ("extra".to_owned(), "src/main.rs".to_owned(), "gone".to_owned()),
            ("helper".to_owned(), "src/main.rs".to_owned(), "ALIVE_PRODUCT".to_owned()),
            ("nested".to_owned(), "src/main.rs".to_owned(), "ALIVE_PRODUCT".to_owned()),
        ],
        "{v}"
    );
    // La otra entrada no perdió nada.
    assert!(perdidos_de(&v, "otro").is_empty(), "{v}");

    // La salida humana también lo dice.
    let (code, out, err) = run(&dir.0, &["--diff", "HEAD", "--from", "arranque"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("REACH LOST FROM arranque"), "{out}");
    assert!(out.contains("helper"), "{out}");
    assert!(out.contains("ALIVE_PRODUCT"), "{out}");
}

#[test]
fn cambiar_de_archivo_no_es_alcance_perdido() {
    let dir = repo("alcance-movido-19ea");
    let sin_extra = BASE.replace("fn extra() {}\n\n", "");
    let movida = format!("mod aparte;\n\n{}", sin_extra.replace("    extra();", "    aparte::extra();"));
    write(&dir.0, "src/main.rs", &movida);
    write(&dir.0, "src/aparte.rs", "pub fn extra() {}\n");
    git(&dir.0, &["add", "."]);
    let v = diff_json(&dir.0, &["--from", "arranque"]);
    assert!(perdidos_de(&v, "arranque").is_empty(), "{v}");

    // Movida y además sin llamar: sí se perdió.
    write(&dir.0, "src/main.rs", &movida.replace("    aparte::extra();\n", ""));
    let v = diff_json(&dir.0, &["--from", "arranque"]);
    assert_eq!(
        perdidos_de(&v, "arranque"),
        [("extra".to_owned(), "src/main.rs".to_owned(), "gone".to_owned())],
        "{v}"
    );
}

#[test]
fn entrada_archivo_lista_lo_que_se_borro_de_el() {
    let dir = repo("alcance-archivo-19ea");
    let sin_extra = BASE
        .replace("fn extra() {}\n\n", "")
        .replace("    extra();\n", "");
    write(&dir.0, "src/main.rs", &sin_extra);
    let v = diff_json(&dir.0, &["--from", "src/main.rs"]);
    assert_eq!(
        perdidos_de(&v, "src/main.rs"),
        [("extra".to_owned(), "src/main.rs".to_owned(), "gone".to_owned())],
        "{v}"
    );
}

#[test]
fn un_cambio_que_no_toca_el_alcance_lista_vacio() {
    let dir = repo("alcance-vacio-19ea");
    // Árbol limpio contra HEAD: la base es HEAD y el alcance no cambia.
    let v = diff_json(&dir.0, &["--from", "arranque"]);
    let f = &v["alcance_perdido"].as_array().unwrap()[0];
    assert_eq!(f["existe_en_head"], true, "{v}");
    assert_eq!(f["perdidos"], json!([]), "{v}");
    assert_eq!(f["perdidos_fuera"], 0, "{v}");
}

#[test]
fn entrada_borrada_lo_dice_y_lista_lo_que_alcanzaba() {
    let dir = repo("alcance-borrada-19ea");
    write(
        &dir.0,
        "src/main.rs",
        &BASE.replace("fn arranque() {\n    helper();\n    extra();\n}\n", ""),
    );

    let v = diff_json(&dir.0, &["--from", "arranque"]);
    let f = &v["alcance_perdido"].as_array().unwrap()[0];
    assert_eq!(f["existe_en_head"], false, "{v}");
    assert_eq!(
        perdidos_de(&v, "arranque")
            .iter()
            .map(|(s, _, _)| s.as_str())
            .collect::<Vec<_>>(),
        ["extra", "helper", "nested"],
        "{v}"
    );

    let (code, out, err) = run(&dir.0, &["--diff", "HEAD", "--from", "arranque"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("arranque"), "{out}");
    assert!(out.contains("does not exist in HEAD"), "{out}");
}

#[test]
fn el_limit_recorta_y_dice_cuantos_quedan_fuera() {
    let dir = repo("alcance-limit-19ea");
    write(
        &dir.0,
        "src/main.rs",
        &BASE.replace("fn arranque() {\n    helper();\n    extra();\n}", "fn arranque() {}"),
    );

    let v = diff_json(&dir.0, &["--from", "arranque", "--limit", "2"]);
    let f = &v["alcance_perdido"].as_array().unwrap()[0];
    let perdidos = perdidos_de(&v, "arranque");
    assert_eq!(perdidos.len(), 2, "{v}");
    assert_eq!(f["perdidos_fuera"], 1, "quedó uno fuera: {v}");
    // Orden determinista por (path, symbol).
    assert_eq!(perdidos[0].0, "extra", "{v}");
    assert_eq!(perdidos[1].0, "helper", "{v}");
}

#[test]
fn mcp_diff_from_da_el_mismo_alcance_perdido_que_el_cli() {
    let dir = repo("alcance-mcp-19ea");
    write(
        &dir.0,
        "src/main.rs",
        &BASE.replace("fn arranque() {\n    helper();\n    extra();\n}", "fn arranque() {}"),
    );

    let cli = diff_json(&dir.0, &["--from", "arranque"]);
    let via_mcp = mcp(
        &dir.0,
        "mcview_diff",
        json!({"ref": "HEAD", "from": ["arranque"]}),
    );
    assert_eq!(
        via_mcp["alcance_perdido"], cli["alcance_perdido"],
        "mcp: {via_mcp}\ncli: {cli}"
    );
    assert!(
        via_mcp["caveat"].as_str().unwrap().contains("does not cross processes"),
        "el caveat de la herramienta lo dice: {via_mcp}"
    );

    // `limit` por MCP recorta igual que `--limit`.
    let recortado = mcp(
        &dir.0,
        "mcview_diff",
        json!({"ref": "HEAD", "from": ["arranque"], "limit": 1}),
    );
    let f = &recortado["alcance_perdido"].as_array().unwrap()[0];
    assert_eq!(f["perdidos"].as_array().unwrap().len(), 1, "{recortado}");
    assert_eq!(f["perdidos_fuera"], 2, "{recortado}");
}

#[test]
fn entrada_que_no_existe_en_la_base_lo_dice() {
    let dir = repo("alcance-sin-base-19ea");
    let v = diff_json(&dir.0, &["--from", "no_existe"]);
    let f = &v["alcance_perdido"].as_array().unwrap()[0];
    assert_eq!(f["entrada"], "no_existe", "{v}");
    assert_eq!(f["existe_en_head"], false, "{v}");
    assert!(
        f["error"].as_str().unwrap().contains("no_existe"),
        "el error nombra la entrada: {v}"
    );
    assert_eq!(f["perdidos"], json!([]), "{v}");
    assert_eq!(f["perdidos_fuera"], 0, "{v}");
}

#[test]
fn from_sin_diff_y_limit_sin_from_son_error_de_uso() {
    let dir = repo("alcance-uso-19ea");
    for args in [
        &["--from", "arranque"][..],
        &["--diff", "HEAD", "--limit", "2", "--json"][..],
    ] {
        let (code, out, err) = run(&dir.0, args);
        assert_eq!(code, 2, "{args:?}: {out}{err}");
        assert_eq!(out, "", "{args:?}");
        assert!(
            err.contains("has no effect in this command"),
            "{args:?}: {err}"
        );
    }
}
