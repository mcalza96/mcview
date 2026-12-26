//! Candados de T-ONB-11 (`mcview setup --hooks`, parte 4): fusiona las
//! entradas de hooks en la configuración de cada agente detectado, con
//! copia previa y sin tocar las ajenas; Codex entra vía su `hooks.json`
//! y se avisa que hay que aprobarlos con `/hooks`. Todo contra carpetas
//! temporales y un HOME aislado, con rutas por `join` (Windows bienvenido):
//! ningún caso toca la configuración real ni usa comandos de Unix en el
//! test (los agentes falsos de Windows son `.cmd`, como en T-ONB-09).

mod common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Corre el binario con HOME aislado bajo `raíz`, sin las variables de
/// cada agente (los destinos salen de HOME o de los valores por defecto),
/// stdin cerrado y el `PATH` reducido a `path_dirs`.
fn ejecutar_setup(
    raíz: &Path,
    cwd: &Path,
    args: &[&str],
    path_dirs: &[PathBuf],
) -> (i32, String, String) {
    let home = raíz.join("home");
    let mut cmd = Command::new(bin());
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("GROK_HOME")
        .env("PATH", std::env::join_paths(path_dirs).unwrap_or_default());
    #[cfg(windows)]
    cmd.env("PATHEXT", ".COM;.EXE;.BAT;.CMD");
    let out = cmd.output().expect("mcview corre");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// El directorio del binario real: con él en el `PATH`, el `mcview` que se
/// encuentra es este mismo binario.
fn bin_real() -> PathBuf {
    bin().parent().unwrap().to_path_buf()
}

/// Un agente falso funcional en `dir` (el mismo estilo que T-ONB-09):
/// responde `mcp get mcview` y graba el `mcp add` en un estado.
fn agente_falso(raíz_bin: &Path, nombre: &str) {
    fs::create_dir_all(raíz_bin).unwrap();
    let estado = raíz_bin.join(format!("{nombre}.estado"));
    #[cfg(unix)]
    {
        let ruta = raíz_bin.join(nombre);
        let script = format!(
            "#!/bin/sh\n\
             ESTADO=\"{}\"\n\
             if [ \"$1\" = \"mcp\" ] && [ \"$2\" = \"get\" ]; then\n\
             \x20 if [ -f \"$ESTADO\" ]; then IFS= read -r linea < \"$ESTADO\"; echo \"Command: $linea\"; exit 0; fi\n\
             \x20 echo 'No MCP server named \"mcview\"' >&2; exit 1\n\
             fi\n\
             if [ \"$1\" = \"mcp\" ] && [ \"$2\" = \"add\" ]; then echo \"$*\" > \"$ESTADO\"; exit 0; fi\n\
             exit 0\n",
            estado.display()
        );
        fs::write(&ruta, script).unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&ruta, fs::Permissions::from_mode(0o755)).unwrap();
    }
    #[cfg(windows)]
    {
        let script = format!(
            "@echo off\r\n\
             set \"ESTADO={}\"\r\n\
             if not \"%~1\"==\"mcp\" exit 0\r\n\
             if \"%~2\"==\"get\" goto get\r\n\
             if \"%~2\"==\"add\" goto add\r\n\
             exit 0\r\n\
             :get\r\n\
             if not exist \"%ESTADO%\" goto nada\r\n\
             for /f \"usebackq delims=\" %%L in (\"%ESTADO%\") do echo Command: %%L\r\n\
             exit 0\r\n\
             :nada\r\n\
             echo No MCP server named \"mcview\" 1>&2\r\n\
             exit 1\r\n\
             :add\r\n\
             echo %*>\"%ESTADO%\"\r\n\
             exit 0\r\n",
            estado.display()
        );
        fs::write(raíz_bin.join(format!("{nombre}.cmd")), script).unwrap();
    }
    #[cfg(not(any(unix, windows)))]
    {
        fs::write(raíz_bin.join(nombre), b"").unwrap();
    }
}

/// Raíz temporal con HOME y proyecto git mínimo ya configurado (para que
/// el plan no tenga otro paso pendiente más que skill/MCP/hooks).
fn escenario(nombre: &str) -> (Dir, PathBuf, PathBuf) {
    let guarda = fixture(&format!("setup-onb11-{nombre}"));
    let raíz = guarda.path().to_path_buf();
    let home = raíz.join("home");
    let proyecto = raíz.join("proyecto");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(proyecto.join(".git")).unwrap();
    write(&proyecto, "pyproject.toml", "[project]\nname = \"shop\"\n");
    write(
        &proyecto,
        "app/main.py",
        "def create_app():\n    return 1\n\nif __name__ == \"__main__\":\n    create_app()\n",
    );
    write(
        &proyecto,
        "mcview.toml",
        "[project]\nname = \"shop\"\nroot = \".\"\n\n[roots]\ndirs = [\"app/\"]\n",
    );
    (guarda, raíz, proyecto)
}

fn json_de(s: &str) -> serde_json::Value {
    serde_json::from_str(s).unwrap_or_else(|_| panic!("no es JSON: {s}"))
}

/// `ruta` como va dentro de una cadena JSON: en Windows, con `\\` doblada.
fn en_json(ruta: &Path) -> String {
    ruta.display().to_string().replace('\\', "\\\\")
}

fn leer_json(ruta: &Path) -> serde_json::Value {
    json_de(&fs::read_to_string(ruta).unwrap_or_else(|e| panic!("{}: {e}", ruta.display())))
}

/// ¿Hay un grupo con este `matcher` y nuestro comando en la lista?
fn tiene_grupo(lista: &serde_json::Value, matcher: Option<&str>) -> bool {
    lista.as_array().is_some_and(|grupos| {
        grupos.iter().any(|g| {
            g.get("matcher").and_then(|m| m.as_str()) == matcher
                && g["hooks"]
                    .as_array()
                    .is_some_and(|hs| hs.iter().any(|h| h["command"] == "mcview hook"))
        })
    })
}

#[test]
fn con_hooks_fusiona_en_los_cuatro_agentes_y_la_segunda_vez_no_cambia() {
    let (_guarda, raíz, proyecto) = escenario("cuatro");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    for nombre in ["claude", "codex", "grok", "opencode"] {
        agente_falso(&binfake, nombre);
    }
    let dirs = vec![binfake.clone(), bin_real()];

    // Claude ya trae un hook ajeno y otra clave: no se tocan.
    let settings = home.join(".claude/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let ajeno = r#"{"theme":"x","hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"echo ajeno"}]}]}}"#;
    fs::write(&settings, ajeno).unwrap();

    // opencode ya trae el MCP registrado en su config (su estado se lee
    // de ahí, no de la CLI): así la segunda vez sí es «nada que hacer».
    let oc_cfg = home.join(".config/opencode/opencode.json");
    fs::create_dir_all(oc_cfg.parent().unwrap()).unwrap();
    fs::write(
        &oc_cfg,
        format!(
            "{{\"mcp\":{{\"servers\":{{\"mcview\":{{\"type\":\"local\",\"command\":[\"{}\",\"--mcp\"]}}}}}}}}",
            en_json(&bin())
        ),
    )
    .unwrap();

    let (code, out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--yes", "--hooks"], &dirs);
    assert_eq!(code, 0, "{out} {err}");

    // Claude: fusionado, ajeno intacto y copia previa byte a byte.
    let doc = leer_json(&settings);
    assert_eq!(doc["theme"], "x", "{doc}");
    assert!(tiene_grupo(&doc["hooks"]["PreToolUse"], Some("Bash")), "nuestro Bash: {doc}");
    assert!(
        doc["hooks"]["PreToolUse"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["hooks"]
                .as_array()
                .is_some_and(|hs| hs.iter().any(|h| h["command"] == "echo ajeno"))),
        "el ajeno sigue: {doc}"
    );
    assert!(tiene_grupo(&doc["hooks"]["PreToolUse"], Some("Read")), "{doc}");
    assert!(tiene_grupo(&doc["hooks"]["SessionStart"], None), "{doc}");
    assert_eq!(
        fs::read_to_string(home.join(".claude/settings.json.mcview-bak")).unwrap(),
        ajeno,
        "respaldo = archivo original"
    );

    // Codex: hooks.json nuevo, con apply_patch y Bash; el resultado avisa /hooks.
    let codex_cfg = leer_json(&home.join(".codex/hooks.json"));
    assert!(tiene_grupo(&codex_cfg["hooks"]["PreToolUse"], Some("apply_patch")), "{codex_cfg}");
    assert!(tiene_grupo(&codex_cfg["hooks"]["PreToolUse"], Some("Bash")), "{codex_cfg}");
    assert!(tiene_grupo(&codex_cfg["hooks"]["SessionStart"], None), "{codex_cfg}");
    assert!(out.contains("approve them with /hooks"), "avisa la aprobación: {out}");

    // Grok (devolución 1, punto 2): Claude Code está detectado y
    // quedó con hooks, así que el archivo propio de Grok no se
    // escribe; el plan y el resultado dicen que Grok usa los de
    // Claude Code, y no hay aviso de doble ejecución.
    assert!(
        !home.join(".grok/hooks/mcview.json").exists(),
        "el archivo propio de Grok no se escribe si cubre Claude"
    );
    assert!(out.contains("Grok uses the Claude Code hooks"), "plan/result: {out}");
    assert!(!out.contains("may run twice"), "sin aviso de doble ejecución: {out}");

    // opencode: el plugin entero, igual que `hook --setup opencode` sin
    // sus dos líneas de instrucción.
    let plugin = fs::read_to_string(home.join(".config/opencode/plugin/mcview.js")).unwrap();
    assert!(plugin.contains("mcview.hook"), "plugin instalado");
    assert!(out.contains("hooks installed at"), "pasos de hooks: {out}");

    // Segunda vez con --hooks: nada que hacer y ningún archivo cambia.
    let claves = [
        ".claude/settings.json",
        ".claude/settings.json.mcview-bak",
        ".codex/hooks.json",
        ".config/opencode/plugin/mcview.js",
    ];
    let antes: Vec<Vec<u8>> = claves
        .iter()
        .map(|rel| fs::read(home.join(rel)).unwrap())
        .collect();
    let (code, out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--yes", "--hooks"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(
        out.contains("Everything is already set up. Nothing to do."),
        "segunda vez: {out}"
    );
    for (rel, bytes) in claves.iter().zip(&antes) {
        assert_eq!(&fs::read(home.join(rel)).unwrap(), bytes, "{rel} cambió");
    }
}

#[test]
fn sin_hooks_no_toca_la_configuracion_y_el_plan_lo_dice() {
    let (_guarda, raíz, proyecto) = escenario("sin-hooks");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    agente_falso(&binfake, "codex");
    let dirs = vec![binfake.clone(), bin_real()];
    let settings = home.join(".claude/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let ajeno = r#"{"theme":"x"}"#;
    fs::write(&settings, ajeno).unwrap();

    // --dry-run --json con --no-hooks (T-RUST-19FU: los hooks entran por
    // defecto; sin ellos el plan lo dice sin escribir).
    let (code, out, err) =
        ejecutar_setup(&raíz, &proyecto, &["setup", "--dry-run", "--json", "--no-hooks"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    let v = json_de(&out);
    assert_eq!(v["hooks"], false, "{v}");
    assert!(
        v["plan"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["area"] == "hooks" && p["action"] == "not included (--no-hooks)"),
        "{v}"
    );

    let (code, out, err) =
        ejecutar_setup(&raíz, &proyecto, &["setup", "--yes", "--no-hooks"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("not included (--no-hooks)"), "{out}");
    assert_eq!(fs::read_to_string(&settings).unwrap(), ajeno, "settings intacta");
    assert!(!home.join(".codex/hooks.json").exists(), "sin hooks de Codex");
    assert!(!home.join(".claude/settings.json.mcview-bak").exists());
}

#[test]
fn hooks_con_json_invalido_dejan_el_archivo_intacto_y_falla_solo_ese_paso() {
    let (_guarda, raíz, proyecto) = escenario("invalido");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    agente_falso(&binfake, "codex");
    let dirs = vec![binfake.clone(), bin_real()];

    let codex_cfg = home.join(".codex/hooks.json");
    fs::create_dir_all(codex_cfg.parent().unwrap()).unwrap();
    let roto = "{ esto no es json [[[\n";
    fs::write(&codex_cfg, roto).unwrap();

    let (code, out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--yes", "--hooks"], &dirs);
    assert_eq!(code, 1, "el paso de Codex falla: {out} {err}");
    assert_eq!(fs::read_to_string(&codex_cfg).unwrap(), roto, "intacto");
    assert!(!home.join(".codex/hooks.json.mcview-bak").exists());
    // Claude sí se instaló, y el bloque para pegar nombra a Codex.
    let doc = leer_json(&home.join(".claude/settings.json"));
    assert!(tiene_grupo(&doc["hooks"]["SessionStart"], None), "{doc}");
    assert!(out.contains("apply_patch"), "bloque para Codex: {out}");
    assert!(out.contains("/hooks"), "avisa la aprobación: {out}");
}

#[test]
fn hooks_en_archivo_vacio_instalan_desde_cero() {
    let (_guarda, raíz, proyecto) = escenario("vacio");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    let dirs = vec![binfake.clone(), bin_real()];
    let settings = home.join(".claude/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, "").unwrap();

    let (code, out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--yes", "--hooks"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    let doc = leer_json(&settings);
    assert!(tiene_grupo(&doc["hooks"]["SessionStart"], None), "{doc}");
    assert!(tiene_grupo(&doc["hooks"]["PreToolUse"], Some("Read")), "{doc}");
}

#[test]
fn el_json_del_plan_con_hooks_nombra_destino_y_estado() {
    let (_guarda, raíz, proyecto) = escenario("plan-json");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "codex");
    let dirs = vec![binfake.clone(), bin_real()];

    let (code, out, err) =
        ejecutar_setup(&raíz, &proyecto, &["setup", "--dry-run", "--json", "--hooks"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    let v = json_de(&out);
    assert_eq!(v["hooks"], true, "{v}");
    let codex = v["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == "codex")
        .expect("codex en el plan");
    assert_eq!(codex["hooks_status"], "absent", "{codex}");
    assert!(
        codex["hooks_dest"].as_str().unwrap_or_default().replace('\\', "/").ends_with(".codex/hooks.json"),
        "{codex}"
    );
    assert!(
        v["plan"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["area"] == "Codex hooks" && p["done"] == false),
        "{v}"
    );
    // El dry-run no escribió el archivo de Codex.
    assert!(!raíz.join("home/.codex/hooks.json").exists(), "{v}");
}

#[test]
fn hook_setup_codex_imprime_el_bloque_y_avisa_la_aprobacion() {
    let (_guarda, raíz, _proyecto) = escenario("setup-codex");
    let home = raíz.join("home");
    let mut cmd = Command::new(bin());
    cmd.args(["hook", "--setup", "codex"])
        .env("HOME", &home)
        .env("USERPROFILE", &home);
    let out = cmd.output().expect("mcview corre");
    assert_eq!(out.status.code(), Some(0));
    let texto = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(texto.contains("apply_patch"), "{texto}");
    assert!(texto.contains("/hooks"), "{texto}");
    assert!(texto.contains("mcview hook"), "{texto}");
}

#[test]
fn grok_con_archivo_previo_y_claude_a_instalar_avisa_y_no_borra_ninguno() {
    // Devolución 1 (punto 2): el aviso de doble ejecución queda solo
    // para cuando ambos archivos ya existían de antes; setup no borra
    // ninguno. Primero se instala lo de Grok sin Claude presente;
    // después aparece Claude y se instala lo suyo.
    let (_guarda, raíz, proyecto) = escenario("grok-previo");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "grok");
    let dirs = vec![binfake.clone(), bin_real()];

    let (code, out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--yes", "--hooks"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    let grok_cfg = home.join(".grok/hooks/mcview.json");
    let grok_doc = leer_json(&grok_cfg);
    assert!(tiene_grupo(&grok_doc["hooks"]["PostCompact"], None), "{grok_doc}");
    let grok_antes = fs::read(&grok_cfg).unwrap();

    agente_falso(&binfake, "claude");
    let (code, out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--yes", "--hooks"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("may run twice"), "avisa la doble ejecución: {out}");
    assert_eq!(fs::read(&grok_cfg).unwrap(), grok_antes, "el de Grok no se borra ni se toca");
    let doc = leer_json(&home.join(".claude/settings.json"));
    assert!(tiene_grupo(&doc["hooks"]["SessionStart"], None), "Claude instalado: {doc}");
}

#[test]
fn grok_se_instala_si_el_archivo_de_claude_es_ilegible() {
    // Devolución 1 (punto 2): si el archivo de Claude es ilegible, el
    // archivo propio de Grok sí se instala.
    let (_guarda, raíz, proyecto) = escenario("grok-ilegible");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    agente_falso(&binfake, "grok");
    let dirs = vec![binfake.clone(), bin_real()];
    let settings = home.join(".claude/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let roto = "{ esto no es json [[[\n";
    fs::write(&settings, roto).unwrap();

    let (code, out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--yes", "--hooks"], &dirs);
    assert_eq!(code, 1, "el paso de Claude falla: {out} {err}");
    assert_eq!(fs::read_to_string(&settings).unwrap(), roto, "Claude intacto");
    let grok_doc = leer_json(&home.join(".grok/hooks/mcview.json"));
    assert!(tiene_grupo(&grok_doc["hooks"]["PostCompact"], None), "Grok instalado: {grok_doc}");
    assert!(
        tiene_grupo(&grok_doc["hooks"]["PreToolUse"], Some("Read|read_file")),
        "{grok_doc}"
    );
    assert!(!out.contains("Grok uses the Claude Code hooks"), "no se salta a Grok: {out}");
}

#[test]
fn grok_se_instala_si_claude_falla_al_aplicar() {
    // Devolución 1 (punto 2): el plan cubre a Grok por Claude, pero
    // Claude falla al aplicar (su destino es un directorio: no se
    // puede escribir); entonces el de Grok sí se instala.
    let (_guarda, raíz, proyecto) = escenario("grok-falla-claude");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    agente_falso(&binfake, "grok");
    let dirs = vec![binfake.clone(), bin_real()];
    let settings = home.join(".claude/settings.json");
    fs::create_dir_all(&settings).unwrap();

    let (code, out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--yes", "--hooks"], &dirs);
    assert_eq!(code, 1, "el paso de Claude falla al aplicar: {out} {err}");
    assert!(settings.is_dir(), "el destino de Claude quedó intacto");
    let grok_doc = leer_json(&home.join(".grok/hooks/mcview.json"));
    assert!(tiene_grupo(&grok_doc["hooks"]["PostCompact"], None), "Grok instalado: {grok_doc}");
}

#[test]
fn con_hooks_sin_mcview_en_path_el_plan_avisa_que_los_hooks_fallaran() {
    // Devolución 1 (punto 4): con los hooks incluidos y mcview fuera
    // del PATH, el plan avisa que los hooks (que llaman a `mcview hook`
    // por nombre) fallarán en cada sesión. Con `--no-hooks`
    // (T-RUST-19FU: por defecto entran), no.
    let (_guarda, raíz, proyecto) = escenario("sin-path");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    let dirs = vec![binfake.clone()]; // sin bin_real: mcview no está en el PATH

    let (code, out, err) = ejecutar_setup(
        &raíz,
        &proyecto,
        &["setup", "--dry-run", "--json", "--no-hooks"],
        &dirs,
    );
    assert_eq!(code, 0, "{out} {err}");
    let v = json_de(&out);
    let sin_hooks: Vec<String> = v["warnings"]
        .as_array()
        .unwrap_or(&vec![])
        .iter()
        .filter_map(|w| w.as_str())
        .map(String::from)
        .collect();
    assert!(
        !sin_hooks.iter().any(|w| w.contains("installed hooks run mcview hook")),
        "con --no-hooks no va el aviso: {sin_hooks:?}"
    );

    let (code, out, err) =
        ejecutar_setup(&raíz, &proyecto, &["setup", "--dry-run", "--json", "--hooks"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    let v = json_de(&out);
    assert_eq!(v["path"]["mcview_on_path"], false, "{v}");
    assert!(
        v["warnings"].as_array().is_some_and(|ws| ws.iter().any(|w| {
            let w = w.as_str().unwrap_or_default();
            w.contains("not on PATH") && w.contains("mcview hook") && w.contains("fail")
        })),
        "el aviso está en el plan: {v}"
    );

    let (code, out, err) =
        ejecutar_setup(&raíz, &proyecto, &["setup", "--dry-run", "--hooks", "--no-path"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("will fail in every session"), "texto del plan: {out}");

    // Con el PATH en el plan (T-ONB-10) basta una terminal nueva.
    #[cfg(unix)]
    {
        let (code, out, err) =
            ejecutar_setup(&raíz, &proyecto, &["setup", "--dry-run", "--hooks"], &dirs);
        assert_eq!(code, 0, "{out} {err}");
        assert!(
            out.contains("will fail until you restart your agents from a new terminal"),
            "texto del plan: {out}"
        );
    }
}
