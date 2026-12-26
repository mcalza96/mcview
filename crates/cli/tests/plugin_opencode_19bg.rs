//! Candado (a) de T-RUST-19BG: el plugin de opencode versionado en
//! `.opencode/plugin/mcview.js` es exactamente lo que imprime
//! `mcview hook --setup opencode` sin sus dos líneas de comentario iniciales
//! (las instrucciones de dónde guardarlo). Si alguien cambia el plugin
//! embebido, este test rompe y el versionado no queda viejo en silencio.

mod common;
use common::*;

use std::path::{Path, PathBuf};
use std::process::Command;

#[test]
fn el_plugin_versionado_es_la_salida_de_setup_opencode() {
    let out = Command::new(env!("CARGO_BIN_EXE_mcview"))
        .args(["hook", "--setup", "opencode"])
        .output()
        .expect("mcview corre");
    assert!(out.status.success(), "hook --setup opencode sale 0");
    let setup = String::from_utf8(out.stdout).expect("salida utf8");
    // Sin las dos primeras líneas: los comentarios que dicen dónde guardarlo.
    let esperado: String = setup.lines().skip(2).map(|l| format!("{l}\n")).collect();

    let ruta =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.opencode/plugin/mcview.js");
    let versionado =
        std::fs::read_to_string(&ruta).unwrap_or_else(|e| panic!("falta {}: {e}", ruta.display()));
    assert_eq!(
        versionado,
        esperado,
        "{} quedó viejo: regenéralo con `mcview hook --setup opencode` (sin las 2 primeras líneas)",
        ruta.display()
    );
}

/// Hace de opencode: registra los hooks del plugin, corre un comando que
/// cambia dos archivos (el segundo no se ve en su texto), compacta y vuelve a
/// leer. Imprime lo que cada resultado le entrega al modelo.
const ARNES: &str = r##"
import plugin from "./mcview.mjs";
import { appendFileSync } from "node:fs";
const hooks = {};
let compactar;
const compactado = new Promise((r) => { compactar = r; });
await plugin.setup({
  location: { directory: process.cwd() },
  tool: { hook: async (name, f) => { hooks[name] = f; } },
  event: {
    subscribe: async function* ({ types }) {
      await compactado;
      yield { type: types[0], data: { sessionID: "s1" } };
    },
  },
});
async function usar(id, tool, input, accion) {
  const e = { id, tool, sessionID: "s1", input, result: "ok" };
  await hooks["execute.before"](e);
  accion();
  await hooks["execute.after"](e);
  return e.result;
}
const comando = await usar("1", "shell", { command: "sed -i s/a/a/ app/util.py && ./script" }, () => {
  appendFileSync("app/util.py", "# x\n");
  appendFileSync("app/main.py", "# x\n");
});
const leer = (id) => usar(id, "read", { filePath: "app/util.py" }, () => {});
const repetida = await leer("2");
compactar();
await new Promise((r) => setTimeout(r, 0));
console.log(JSON.stringify({ comando, repetida, compactada: await leer("3") }));
"##;

#[test]
fn el_plugin_pregunta_tras_cada_comando_y_olvida_al_compactar() {
    let d = fixture("plugin-oc");
    std::fs::create_dir_all(d.join("app")).unwrap();
    std::fs::write(d.0.join("app/util.py"), "def filas(rows):\n    return list(rows)\n").unwrap();
    std::fs::write(
        d.0.join("app/main.py"),
        "from app.util import filas\n\ndef run(rows):\n    return filas(rows)\n",
    )
    .unwrap();
    std::fs::write(d.0.join(".gitignore"), ".mcview/\n*.mjs\n").unwrap();
    std::fs::write(d.0.join("mcview.mjs"), include_str!("../src/hook_opencode.js")).unwrap();
    std::fs::write(d.0.join("arnes.mjs"), ARNES).unwrap();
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

    let out = Command::new("node")
        .arg("arnes.mjs")
        .current_dir(&d.0)
        .env("MCVIEW_BIN", bin())
        .output()
        .expect("node corre (el plugin de opencode es JavaScript)");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("una línea JSON");
    let texto = |k: &str| v[k].as_str().unwrap().to_owned();
    // La nota de antes y la de después, las dos.
    assert!(texto("comando").contains("mcview orientation for app/util.py"), "{v}");
    assert!(texto("comando").contains("app/main.py was changed by a shell command"), "{v}");
    assert_eq!(texto("repetida"), "ok", "ya mostrado en la sesión: {v}");
    assert!(texto("compactada").contains("mcview orientation for app/util.py"), "{v}");
}

/// Hace de opencode para la guía (T-ONB-18): registra el gancho `context`
/// que el plugin pide, corre dos peticiones de una sesión y una de otra,
/// llama dos veces al mismo evento y lee dos veces el mismo archivo.
/// `GUIA_MODO` selecciona el caso fail-open; con `contar`/`con-error` el
/// binario es el propio node, que ejecuta el archivo `hook` del directorio
/// (el shim cuenta cada evento y lo reenvía al mcview real).
const ARNES_GUIA: &str = r##"
import { appendFileSync } from "node:fs";
const modo = process.env.GUIA_MODO || "normal";
if (modo === "sin-binario") process.env.MCVIEW_BIN = "mcview-binario-que-no-existe-xyz";
else if (modo === "contar" || modo === "con-error") process.env.MCVIEW_BIN = process.execPath;
const plugin = (await import("./mcview.mjs")).default;
const hooks = {};
const delContexto = {};
const ctx = {
  location: { directory: process.cwd() },
  tool: { hook: async (n, f) => { hooks[n] = f; } },
  event: { subscribe: async function* () { await new Promise(() => {}); } },
};
if (modo !== "sin-session") {
  ctx.session = { hook: async (n, f) => {
    if (modo === "hook-falla") throw new Error("registro rechazado");
    delContexto[n] = f;
  } };
}
await plugin.setup(ctx);
const contexto = delContexto["context"] || null;
const textos = (e) => e.system.map((p) => (typeof p === "string" ? p : (p && p.text) || ""));
async function pedir(sessionID) {
  const e = { sessionID, system: [{ type: "text", text: "base" }], messages: [], model: {}, agent: "build", tools: {} };
  if (contexto) await contexto(e);
  return textos(e);
}
const s1a = await pedir("s1");
const s1b = await pedir("s1");
const s2 = await pedir("s2");
let mismo = null;
if (contexto) {
  const e = { sessionID: "s1", system: [{ type: "text", text: "base" }], messages: [], model: {}, agent: "build", tools: {} };
  await contexto(e);
  await contexto(e);
  mismo = textos(e);
}
async function usar(id, input) {
  const e = { id, tool: "read", sessionID: "s1", input, result: "ok" };
  await hooks["execute.before"](e);
  await hooks["execute.after"](e);
  return e.result;
}
const leer1 = await usar("a", { filePath: "app/util.py" });
const leer2 = await usar("b", { filePath: "app/util.py" });
console.log(JSON.stringify({ hooks: Object.keys(hooks), tiene_contexto: !!contexto, s1a, s1b, s2, mismo, leer1, leer2 }));
"##;

/// El archivo `hook` que node ejecuta cuando el binario es el propio node:
/// cuenta el evento y lo reenvía al mcview real en `REAL_MC_BIN`.
const SHIM_CONTADOR: &str = r##"
const { spawnSync } = require("node:child_process");
const { appendFileSync } = require("node:fs");
let d = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (c) => { d += c; });
process.stdin.on("end", () => {
  try { appendFileSync(process.env.CONTEO_FILE, d + "\n"); } catch {}
  const r = spawnSync(process.env.REAL_MC_BIN, ["hook"], { input: d, encoding: "utf8", timeout: 30000 });
  if (r.stdout) process.stdout.write(r.stdout);
  process.exit(r.status === 0 ? 0 : 1);
});
"##;

/// Corre el arnés de la guía en `dir` con el modo dado.
fn correr_guia(dir: &Path, modo: &str, shim: Option<&str>) -> serde_json::Value {
    std::fs::write(dir.join("mcview.mjs"), include_str!("../src/hook_opencode.js")).unwrap();
    std::fs::write(dir.join("arnes-guia.mjs"), ARNES_GUIA).unwrap();
    if let Some(s) = shim {
        std::fs::write(dir.join("hook"), s).unwrap();
    }
    let out = Command::new("node")
        .arg("arnes-guia.mjs")
        .current_dir(dir)
        .env("GUIA_MODO", modo)
        .env("MCVIEW_BIN", bin())
        .env("REAL_MC_BIN", bin())
        .env("CONTEO_FILE", dir.join("conteo.txt"))
        .output()
        .expect("node corre (el plugin de opencode es JavaScript)");
    assert!(out.status.success(), "modo {modo}: {}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8(out.stdout).unwrap();
    serde_json::from_str(stdout.trim()).expect("una línea JSON")
}

/// Fixture con índice, como en `el_plugin_pregunta_tras_cada_comando...`.
fn fixture_gui_indexada(nombre: &str) -> Dir {
    let d = fixture(nombre);
    std::fs::create_dir_all(d.join("app")).unwrap();
    std::fs::write(d.0.join("app/util.py"), "def filas(rows):\n    return list(rows)\n").unwrap();
    std::fs::write(
        d.0.join("app/main.py"),
        "from app.util import filas\n\ndef run(rows):\n    return filas(rows)\n",
    )
    .unwrap();
    std::fs::write(d.0.join(".gitignore"), ".mcview/\n*.mjs\n").unwrap();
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

#[test]
fn la_guia_se_pide_una_vez_por_sesion() {
    let d = fixture_gui_indexada("guia-contar");
    let v = correr_guia(&d.0, "contar", Some(SHIM_CONTADOR));
    assert_eq!(v["tiene_contexto"], true, "{v}");
    let s1a = v["s1a"].as_array().expect("s1a es lista");
    assert_eq!(s1a.len(), 2, "base más una guía: {v}");
    assert_eq!(s1a[0], "base", "{v}");
    let guia = s1a[1].as_str().expect("la guía es texto");
    assert!(guia.starts_with("mcview is set up in this repository"), "la guía de SessionStart: {guia}");
    // La segunda petición de la sesión y la de otra sesión llevan el mismo texto.
    assert_eq!(v["s1b"], v["s1a"], "misma sesión, mismo texto: {v}");
    assert_eq!(v["s2"], v["s1a"], "otra sesión, la misma guía: {v}");
    // Dos corridas sobre el mismo evento no la agregan dos veces.
    assert_eq!(v["mismo"], v["s1a"], "una sola copia por petición: {v}");
    // SessionStart se pidió una vez por sesión (s1 y s2), ni una más.
    let conteo = std::fs::read_to_string(d.0.join("conteo.txt")).expect("el shim contó");
    let starts: Vec<serde_json::Value> = conteo
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|e| e["hook_event_name"] == "SessionStart")
        .collect();
    let mut sesiones: Vec<&str> = starts.iter().filter_map(|e| e["session_id"].as_str()).collect();
    sesiones.sort();
    assert_eq!(sesiones, ["s1", "s2"], "un SessionStart por sesión: {conteo}");
    // El archivo ya orientado no se orienta de nuevo en la petición siguiente.
    assert!(v["leer1"].as_str().unwrap().contains("mcview orientation for app/util.py"), "{v}");
    assert_eq!(v["leer2"], "ok", "ya mostrado en la sesión: {v}");
}

#[test]
fn sin_mcview_toml_no_hay_guia() {
    let d = fixture("guia-sin-toml");
    let v = correr_guia(&d.0, "normal", None);
    assert_eq!(v["tiene_contexto"], true, "{v}");
    assert_eq!(v["s1a"], serde_json::json!(["base"]), "sin toml no agrega nada: {v}");
}

#[test]
fn sin_binario_no_hay_guia_y_los_ganchos_siguen() {
    let d = fixture("guia-sin-binario");
    let v = correr_guia(&d.0, "sin-binario", None);
    assert_eq!(v["s1a"], serde_json::json!(["base"]), "sin binario no agrega nada: {v}");
    let hooks = v["hooks"].as_array().expect("hooks registrados");
    assert!(hooks.iter().any(|h| h == "execute.before"), "{v}");
    assert!(hooks.iter().any(|h| h == "execute.after"), "{v}");
    assert_eq!(v["leer1"], "ok", "sin binario el resultado no cambia: {v}");
}

#[test]
fn con_error_del_binario_no_hay_guia() {
    let d = fixture("guia-con-error");
    let v = correr_guia(&d.0, "con-error", Some("process.exit(3);\n"));
    assert_eq!(v["s1a"], serde_json::json!(["base"]), "con error no agrega nada: {v}");
    let hooks = v["hooks"].as_array().expect("hooks registrados");
    assert!(hooks.iter().any(|h| h == "execute.before"), "{v}");
}

#[test]
fn sin_gancho_context_el_plugin_sigue_orientando() {
    for modo in ["sin-session", "hook-falla"] {
        let d = fixture_gui_indexada(&format!("guia-{modo}"));
        let v = correr_guia(&d.0, modo, None);
        assert_eq!(v["tiene_contexto"], false, "modo {modo}: {v}");
        assert_eq!(v["s1a"], serde_json::json!(["base"]), "modo {modo}: {v}");
        assert!(
            v["leer1"].as_str().unwrap().contains("mcview orientation for app/util.py"),
            "modo {modo} sigue orientando: {v}"
        );
        assert_eq!(v["leer2"], "ok", "modo {modo}: {v}");
    }
}
