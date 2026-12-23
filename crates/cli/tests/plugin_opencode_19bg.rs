//! Candado (a) de T-RUST-19BG: el plugin de opencode versionado en
//! `.opencode/plugin/mcview.js` es exactamente lo que imprime
//! `mcview hook --setup opencode` sin sus dos líneas de comentario iniciales
//! (las instrucciones de dónde guardarlo). Si alguien cambia el plugin
//! embebido, este test rompe y el versionado no queda viejo en silencio.

mod common;
use common::*;

use std::path::PathBuf;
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
    let d = std::env::temp_dir().join(format!("mcview-plugin-oc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("app")).unwrap();
    let d = Dir(d);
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
