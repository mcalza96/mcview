//! T-RUST-19GH: el plugin de opencode también orienta al buscar dentro de
//! un solo archivo con la herramienta `grep` (`input.path` = archivo), como
//! en una primera lectura. Carpeta, sin `path` o archivo inexistente quedan
//! callados. Mismo modo de correr el plugin que `plugin_opencode_19bg.rs`.

mod common;
use common::*;

use std::path::Path;
use std::process::Command;

const UNO: &str = "paquete19gh/uno19gh.py";
const ORIENTACION: &str = "mcview orientation for paquete19gh/uno19gh.py";

/// Fixture indexada con dos archivos inventados enlazados, como en
/// `plugin_opencode_19bg.rs`.
fn fixture_indexada(nombre: &str) -> Dir {
    let d = fixture(nombre);
    std::fs::create_dir_all(d.join("paquete19gh")).unwrap();
    std::fs::write(
        d.join(UNO),
        "def filas19gh(rows):\n    return list(rows)\n",
    )
    .unwrap();
    std::fs::write(
        d.join("paquete19gh/dos19gh.py"),
        "from paquete19gh.uno19gh import filas19gh\n\ndef buscar19gh(rows):\n    return filas19gh(rows)\n",
    )
    .unwrap();
    std::fs::write(d.join(".gitignore"), ".mcview/\n*.mjs\n").unwrap();
    let (code, _, err) = run(&d.0, &["--init"]);
    assert_eq!(code, 0, "{err}");
    for args in [
        &["init", "-q", "."][..],
        &["add", "-A"],
        &["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "commit", "-qm", "base"],
    ] {
        assert!(Command::new("git").args(args).current_dir(&d.0).status().unwrap().success());
    }
    let (code, _, err) = run(&d.0, &["--reindex"]);
    assert_eq!(code, 0, "{err}");
    d
}

/// Armoniza el plugin contra un opencode mínimo: registra los ganchos de
/// herramienta y corre las llamadas pedidas, devolviendo cada resultado.
const ARNES: &str = r##"
import plugin from "./mcview.mjs";
import { join } from "node:path";
const hooks = {};
await plugin.setup({
  location: { directory: process.cwd() },
  tool: { hook: async (name, f) => { hooks[name] = f; } },
  event: { subscribe: async function* () { await new Promise(() => {}); } },
});
async function usar(id, tool, input, sessionID) {
  const e = { id, tool, sessionID, input, result: "ok-busqueda" };
  await hooks["execute.before"](e);
  await hooks["execute.after"](e);
  return e.result;
}
const buscar = (id, path, sessionID) =>
  usar(id, "grep", path === undefined ? { pattern: "filas19gh" } : { pattern: "filas19gh", path }, sessionID);
const leer = (id, path, sessionID) => usar(id, "read", { filePath: path }, sessionID);
const absoluto = join(process.cwd(), "paquete19gh/uno19gh.py");
console.log(JSON.stringify({
  grep_rel: await buscar("1", "paquete19gh/uno19gh.py", "s1"),
  grep_abs: await buscar("2", absoluto, "s-abs"),
  grep_repetida: await buscar("3", "paquete19gh/uno19gh.py", "s1"),
  leer_tras_buscar: await leer("4", "paquete19gh/uno19gh.py", "s1"),
  leer_primero: await leer("5", "paquete19gh/uno19gh.py", "s2"),
  grep_tras_leer: await buscar("6", "paquete19gh/uno19gh.py", "s2"),
  grep_carpeta: await buscar("7", "paquete19gh", "s3"),
  grep_tras_carpeta: await buscar("8", "paquete19gh/uno19gh.py", "s3"),
  grep_sin_path: await buscar("9", undefined, "s4"),
  grep_inexistente: await buscar("10", "paquete19gh/noexiste19gh.py", "s5"),
  grep_tras_inexistente: await buscar("11", "paquete19gh/uno19gh.py", "s5"),
}));
"##;

/// Corre `arnes` con el plugin embebido en `dir` y devuelve su JSON.
fn correr(dir: &Path, arnes: &str, extra: &[(&str, &str)]) -> serde_json::Value {
    std::fs::write(dir.join("mcview.mjs"), include_str!("../src/hook_opencode.js")).unwrap();
    std::fs::write(dir.join("arnes.mjs"), arnes).unwrap();
    let mut cmd = Command::new("node");
    cmd.arg("arnes.mjs")
        .current_dir(dir)
        .env("MCVIEW_BIN", bin());
    for (k, v) in extra {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("node corre (el plugin de opencode es JavaScript)");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).expect("una línea JSON")
}

#[test]
fn grep_en_un_archivo_avisa_una_sola_vez_y_comparte_con_la_lectura() {
    let d = fixture_indexada("busquedas-simple");
    let v = correr(&d.0, ARNES, &[]);
    let texto = |k: &str| v[k].as_str().unwrap().to_owned();
    // Relativo y absoluto: el aviso va al final del resultado de la búsqueda.
    assert!(texto("grep_rel").starts_with("ok-busqueda\n\n"), "{v}");
    assert!(texto("grep_rel").contains(ORIENTACION), "{v}");
    assert!(texto("grep_abs").contains(ORIENTACION), "{v}");
    // Una vez por archivo y sesión, compartido con la lectura en ambos sentidos.
    assert_eq!(texto("grep_repetida"), "ok-busqueda", "{v}");
    assert_eq!(texto("leer_tras_buscar"), "ok-busqueda", "{v}");
    assert!(texto("leer_primero").contains(ORIENTACION), "{v}");
    assert_eq!(texto("grep_tras_leer"), "ok-busqueda", "{v}");
    // Carpeta, sin `path` e inexistente: callados y sin gastar el aviso.
    assert_eq!(texto("grep_carpeta"), "ok-busqueda", "{v}");
    assert!(texto("grep_tras_carpeta").contains(ORIENTACION), "{v}");
    assert_eq!(texto("grep_sin_path"), "ok-busqueda", "{v}");
    assert_eq!(texto("grep_inexistente"), "ok-busqueda", "{v}");
    assert!(texto("grep_tras_inexistente").contains(ORIENTACION), "{v}");
}

const ARNES_SIMPLE: &str = r##"
import plugin from "./mcview.mjs";
const hooks = {};
await plugin.setup({
  location: { directory: process.cwd() },
  tool: { hook: async (name, f) => { hooks[name] = f; } },
  event: { subscribe: async function* () { await new Promise(() => {}); } },
});
async function usar(id, tool, input) {
  const e = { id, tool, sessionID: "s1", input, result: "ok-busqueda" };
  await hooks["execute.before"](e);
  await hooks["execute.after"](e);
  return e.result;
}
console.log(JSON.stringify({
  buscar: await usar("1", "grep", { pattern: "filas19gh", path: "paquete19gh/uno19gh.py" }),
  leer: await usar("2", "read", { filePath: "paquete19gh/uno19gh.py" }),
}));
"##;

#[test]
fn hook_reads_cero_apaga_la_busqueda() {
    let d = fixture_indexada("busquedas-apagada");
    let v = correr(&d.0, ARNES_SIMPLE, &[("MCVIEW_HOOK_READS", "0")]);
    assert_eq!(v["buscar"], "ok-busqueda", "{v}");
    assert_eq!(v["leer"], "ok-busqueda", "{v}");
}

const ARNES_SIN_BINARIO: &str = r##"
process.env.MCVIEW_BIN = "mcview-binario-que-no-existe-xyz";
const plugin = (await import("./mcview.mjs")).default;
const hooks = {};
await plugin.setup({
  location: { directory: process.cwd() },
  tool: { hook: async (name, f) => { hooks[name] = f; } },
  event: { subscribe: async function* () { await new Promise(() => {}); } },
});
async function usar(id, tool, input) {
  const e = { id, tool, sessionID: "s1", input, result: "ok-busqueda" };
  await hooks["execute.before"](e);
  await hooks["execute.after"](e);
  return e.result;
}
console.log(JSON.stringify({
  buscar: await usar("1", "grep", { pattern: "filas19gh", path: "paquete19gh/uno19gh.py" }),
  leer: await usar("2", "read", { filePath: "paquete19gh/uno19gh.py" }),
}));
"##;

#[test]
fn sin_binario_el_resultado_queda_intacto() {
    let d = fixture_indexada("busquedas-sin-binario");
    let v = correr(&d.0, ARNES_SIN_BINARIO, &[]);
    assert_eq!(v["buscar"], "ok-busqueda", "{v}");
    assert_eq!(v["leer"], "ok-busqueda", "{v}");
}
