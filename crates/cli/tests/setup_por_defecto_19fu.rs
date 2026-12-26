//! Candados de T-RUST-19FU: `mcview setup` incluye por defecto los
//! hooks de cada agente detectado y el bloque de `AGENTS.md` (y el mismo
//! bloque en `CLAUDE.md` con Claude Code detectado); `--no-hooks` y
//! `--no-agents-md` los dejan fuera, y `--remove` quita también el
//! bloque de `CLAUDE.md`. Todo contra carpetas temporales y un HOME
//! aislado, con rutas por `join` (Windows bienvenido), como en
//! `setup_onb11.rs` y `setup_onb17.rs`.

mod common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Corre el binario con HOME aislado bajo `raíz`, sin las variables de
/// cada agente, stdin cerrado y el `PATH` reducido a `path_dirs`.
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
        .env_remove("ZDOTDIR")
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

/// Raíz temporal con HOME y proyecto git mínimo ya configurado.
fn escenario(nombre: &str) -> (Dir, PathBuf, PathBuf) {
    let guarda = fixture(&format!("setup-19fu-{nombre}"));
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
fn por_defecto_el_plan_muestra_hooks_y_los_bloques_sin_escribir() {
    let (_g, raíz, proyecto) = escenario("plan");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    agente_falso(&binfake, "codex");
    let dirs = vec![binfake.clone(), bin_real()];

    let (code, out, err) =
        ejecutar_setup(&raíz, &proyecto, &["setup", "--dry-run"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("Claude Code hooks"), "el plan nombra los hooks: {out}");
    assert!(out.contains("approve them with /hooks"), "el plan avisa /hooks: {out}");
    assert!(out.contains("AGENTS.md block for"), "el plan muestra el bloque: {out}");
    assert!(out.contains("CLAUDE.md block for"), "y el de CLAUDE.md: {out}");
    assert!(out.contains("<!-- mcview:start -->"), "{out}");
    assert!(
        out.contains("## mcview: structure of this repository"),
        "el texto completo del bloque: {out}"
    );
    assert!(!proyecto.join("AGENTS.md").exists(), "el dry-run no escribe");
    assert!(!proyecto.join("CLAUDE.md").exists());
    assert!(!home.join(".claude/settings.json").exists());

    let (code, out, err) =
        ejecutar_setup(&raíz, &proyecto, &["setup", "--dry-run", "--json"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    let v = json_de(&out);
    assert_eq!(v["hooks"], true, "{v}");
    assert_eq!(v["agents_md"]["requested"], true, "{v}");
    assert_eq!(v["agents_md"]["state"], "absent", "{v}");
    assert_eq!(v["agents_md"]["claude_md"]["detected"], true, "{v}");
    assert_eq!(v["agents_md"]["claude_md"]["state"], "absent", "{v}");
    assert!(
        v["agents_md"]["claude_md"]["block"]
            .as_str()
            .unwrap()
            .contains("## mcview: structure of this repository"),
        "{v}"
    );
}

#[test]
fn por_defecto_instala_los_hooks_y_escribe_ambos_bloques() {
    let (_g, raíz, proyecto) = escenario("instala");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    agente_falso(&binfake, "codex");
    let dirs = vec![binfake.clone(), bin_real()];

    let (code, out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{out} {err}");

    let doc = leer_json(&home.join(".claude/settings.json"));
    assert!(tiene_grupo(&doc["hooks"]["SessionStart"], None), "Claude: {doc}");
    let codex_cfg = leer_json(&home.join(".codex/hooks.json"));
    assert!(tiene_grupo(&codex_cfg["hooks"]["SessionStart"], None), "Codex: {codex_cfg}");
    assert!(out.contains("approve them with /hooks"), "avisa la aprobación: {out}");

    for nombre in ["AGENTS.md", "CLAUDE.md"] {
        let texto = fs::read_to_string(proyecto.join(nombre))
            .unwrap_or_else(|e| panic!("{nombre}: {e}"));
        assert_eq!(texto.matches("<!-- mcview:start -->").count(), 1, "{nombre}: {texto}");
        assert_eq!(texto.matches("<!-- mcview:end -->").count(), 1, "{nombre}");
    }
}

#[test]
fn las_opciones_hooks_y_agents_md_se_aceptan_y_no_cambian_nada() {
    let (_g, raíz, proyecto) = escenario("acepta");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    let dirs = vec![binfake.clone(), bin_real()];

    let (code, por_defecto, err) =
        ejecutar_setup(&raíz, &proyecto, &["setup", "--dry-run", "--json"], &dirs);
    assert_eq!(code, 0, "{por_defecto} {err}");
    let (code, con_opciones, err) = ejecutar_setup(
        &raíz,
        &proyecto,
        &["setup", "--dry-run", "--json", "--hooks", "--agents-md"],
        &dirs,
    );
    assert_eq!(code, 0, "{con_opciones} {err}");
    let a = json_de(&por_defecto);
    let b = json_de(&con_opciones);
    assert_eq!(b["hooks"], true, "{b}");
    assert_eq!(b["plan"], a["plan"], "mismo plan que por defecto");
    assert_eq!(b["agents_md"], a["agents_md"], "mismo bloque que por defecto");
}

#[test]
fn no_hooks_ni_no_agents_md_dejan_todo_fuera_y_el_plan_lo_dice() {
    let (_g, raíz, proyecto) = escenario("no-todo");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    agente_falso(&binfake, "codex");
    let dirs = vec![binfake.clone(), bin_real()];
    let settings = home.join(".claude/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let ajeno = r#"{"theme":"x"}"#;
    fs::write(&settings, ajeno).unwrap();
    fs::write(proyecto.join("AGENTS.md"), "hola\n").unwrap();
    fs::write(proyecto.join("CLAUDE.md"), "mío\n").unwrap();

    let (code, out, err) = ejecutar_setup(
        &raíz,
        &proyecto,
        &["setup", "--dry-run", "--no-hooks", "--no-agents-md"],
        &dirs,
    );
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("not included (--no-hooks)"), "{out}");
    assert!(out.contains("not included (--no-agents-md)"), "{out}");

    let (code, out, err) = ejecutar_setup(
        &raíz,
        &proyecto,
        &["setup", "--dry-run", "--json", "--no-hooks", "--no-agents-md"],
        &dirs,
    );
    assert_eq!(code, 0, "{out} {err}");
    let v = json_de(&out);
    assert_eq!(v["hooks"], false, "{v}");
    assert_eq!(v["agents_md"]["requested"], false, "{v}");
    assert_eq!(v["agents_md"]["block"], serde_json::Value::Null, "{v}");
    assert_eq!(
        v["agents_md"]["claude_md"]["block"],
        serde_json::Value::Null,
        "{v}"
    );

    let (code, _out, err) = ejecutar_setup(
        &raíz,
        &proyecto,
        &["setup", "--yes", "--no-hooks", "--no-agents-md"],
        &dirs,
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(fs::read_to_string(&settings).unwrap(), ajeno, "settings intacta");
    assert!(!home.join(".codex/hooks.json").exists(), "sin hooks de Codex");
    assert!(!home.join(".claude/settings.json.mcview-bak").exists());
    assert_eq!(fs::read_to_string(proyecto.join("AGENTS.md")).unwrap(), "hola\n");
    assert_eq!(fs::read_to_string(proyecto.join("CLAUDE.md")).unwrap(), "mío\n");

    let (code, out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--help"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("--no-hooks"), "{out}");
    assert!(out.contains("--no-agents-md"), "{out}");
}

#[test]
fn claude_enlazado_a_agents_no_duplica_el_bloque() {
    let (_g, raíz, proyecto) = escenario("enlace");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    let dirs = vec![binfake.clone(), bin_real()];
    let agents = proyecto.join("AGENTS.md");
    let claude = proyecto.join("CLAUDE.md");
    fs::write(&agents, "hola\n").unwrap();
    if let Err(e) = enlace(&agents, &claude) {
        eprintln!("skipped: cannot create a symbolic link on this system ({e})");
        return;
    }

    let (code, out, err) =
        ejecutar_setup(&raíz, &proyecto, &["setup", "--dry-run"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("link to AGENTS.md"), "{out}");

    let (code, _out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{err}");
    let meta = fs::symlink_metadata(&claude).unwrap();
    assert!(meta.file_type().is_symlink(), "el enlace se conserva");
    let texto = fs::read_to_string(&agents).unwrap();
    assert_eq!(texto.matches("<!-- mcview:start -->").count(), 1, "{texto}");
    assert!(texto.starts_with("hola\n"), "{texto}");

    let (code, _out, err) =
        ejecutar_setup(&raíz, &proyecto, &["setup", "--remove", "--yes"], &dirs);
    assert_eq!(code, 0, "{err}");
    assert!(fs::symlink_metadata(&claude).unwrap().file_type().is_symlink());
    assert_eq!(fs::read_to_string(&agents).unwrap(), "hola\n");
}

#[test]
fn claude_que_importa_agents_no_recibe_el_bloque() {
    let (_g, raíz, proyecto) = escenario("importa");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    let dirs = vec![binfake.clone(), bin_real()];
    let claude = proyecto.join("CLAUDE.md");
    let propio = "mío\n@AGENTS.md\n";
    fs::write(&claude, propio).unwrap();

    let (code, out, err) =
        ejecutar_setup(&raíz, &proyecto, &["setup", "--dry-run"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("already imports AGENTS.md"), "{out}");

    let (code, _out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{err}");
    assert_eq!(fs::read_to_string(&claude).unwrap(), propio, "CLAUDE.md intacto");
    let agents = fs::read_to_string(proyecto.join("AGENTS.md")).unwrap();
    assert_eq!(agents.matches("<!-- mcview:start -->").count(), 1, "{agents}");
}

#[test]
fn recorrido_segunda_corrida_no_cambia_nada_y_quitar_restaura_todo() {
    let (_g, raíz, proyecto) = escenario("recorrido");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    agente_falso(&binfake, "codex");
    let dirs = vec![binfake.clone(), bin_real()];
    let settings = home.join(".claude/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, r#"{"theme":"x"}"#).unwrap();
    fs::write(proyecto.join("AGENTS.md"), "hola\n").unwrap();
    fs::write(proyecto.join("CLAUDE.md"), "mío\n").unwrap();

    let (code, _out, err) =
        ejecutar_setup(&raíz, &proyecto, &["setup", "--dry-run"], &dirs);
    assert_eq!(code, 0, "{err}");
    assert_eq!(fs::read_to_string(proyecto.join("AGENTS.md")).unwrap(), "hola\n");

    let (code, out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(fs::read_to_string(proyecto.join("AGENTS.md"))
        .unwrap()
        .contains("mcview:start"));
    assert!(fs::read_to_string(proyecto.join("CLAUDE.md"))
        .unwrap()
        .contains("mcview:start"));

    // Segunda corrida: nada que hacer y ni un byte cambia (ni la copia
    // previa de settings se pisa).
    let home_antes = contenido(&home);
    let proyecto_antes = contenido(&proyecto);
    let (code, out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(
        out.contains("Everything is already set up. Nothing to do."),
        "segunda vez: {out}"
    );
    assert_eq!(contenido(&home), home_antes, "HOME intacto en la segunda corrida");
    assert_eq!(
        contenido(&proyecto),
        proyecto_antes,
        "el proyecto intacto en la segunda corrida"
    );

    // Quitar deja AGENTS.md y CLAUDE.md como estaban y conserva lo ajeno.
    let (code, out, err) =
        ejecutar_setup(&raíz, &proyecto, &["setup", "--remove", "--yes"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert_eq!(fs::read_to_string(proyecto.join("AGENTS.md")).unwrap(), "hola\n");
    assert_eq!(fs::read_to_string(proyecto.join("CLAUDE.md")).unwrap(), "mío\n");
    let doc = leer_json(&settings);
    assert_eq!(doc["theme"], "x", "{doc}");
    assert!(
        !fs::read_to_string(&settings).unwrap().contains("mcview hook"),
        "los hooks de mcview salieron"
    );
}

#[test]
fn quitar_borra_claude_y_agents_si_solo_tenian_el_bloque() {
    let (_g, raíz, proyecto) = escenario("borra");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    let dirs = vec![binfake.clone(), bin_real()];

    let (code, _out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{err}");
    assert!(proyecto.join("CLAUDE.md").is_file());
    assert!(proyecto.join("AGENTS.md").is_file());

    let (code, _out, err) =
        ejecutar_setup(&raíz, &proyecto, &["setup", "--remove", "--yes"], &dirs);
    assert_eq!(code, 0, "{err}");
    assert!(!proyecto.join("CLAUDE.md").exists(), "CLAUDE.md solo tenía el bloque");
    assert!(!proyecto.join("AGENTS.md").exists());
}

#[test]
fn un_paso_que_falla_no_impide_los_demas_y_codex_sigue_avisando() {
    let (_g, raíz, proyecto) = escenario("falla-uno");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    agente_falso(&binfake, "codex");
    let dirs = vec![binfake.clone(), bin_real()];

    let codex_cfg = home.join(".codex/hooks.json");
    fs::create_dir_all(codex_cfg.parent().unwrap()).unwrap();
    let roto = "{ esto no es json [[[\n";
    fs::write(&codex_cfg, roto).unwrap();

    // Por defecto, sin --hooks a la vista: el paso de Codex falla y el
    // resto se instala igual.
    let (code, out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 1, "el paso de Codex falla: {out} {err}");
    assert_eq!(fs::read_to_string(&codex_cfg).unwrap(), roto, "intacto");
    let doc = leer_json(&home.join(".claude/settings.json"));
    assert!(tiene_grupo(&doc["hooks"]["SessionStart"], None), "Claude sí: {doc}");
    assert!(
        fs::read_to_string(proyecto.join("AGENTS.md"))
            .unwrap()
            .contains("mcview:start"),
        "el bloque de AGENTS.md sí"
    );
    assert!(
        fs::read_to_string(proyecto.join("CLAUDE.md"))
            .unwrap()
            .contains("mcview:start"),
        "el de CLAUDE.md sí"
    );
    assert!(out.contains("apply_patch"), "bloque para Codex: {out}");
    assert!(out.contains("/hooks"), "avisa la aprobación: {out}");
}

#[test]
fn fuera_de_proyecto_no_escribe_ni_agents_ni_claude() {
    let guarda = fixture("setup-19fu-fuera");
    let raíz = guarda.path().to_path_buf();
    fs::create_dir_all(raíz.join("home")).unwrap();
    let cwd = raíz.join("suelto");
    fs::create_dir_all(&cwd).unwrap();
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    let dirs = vec![binfake.clone(), bin_real()];

    let (code, out, err) = ejecutar_setup(&raíz, &cwd, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("not in a project"), "{out}");
    assert!(!cwd.join("AGENTS.md").exists(), "sin AGENTS.md fuera del proyecto");
    assert!(!cwd.join("CLAUDE.md").exists(), "sin CLAUDE.md fuera del proyecto");
    assert!(!cwd.join("mcview.toml").exists());
}

#[test]
fn grok_y_claude_juntos_no_duplican_los_hooks() {
    let (_g, raíz, proyecto) = escenario("grok");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude");
    agente_falso(&binfake, "grok");
    let dirs = vec![binfake.clone(), bin_real()];

    let (code, out, err) = ejecutar_setup(&raíz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(
        !home.join(".grok/hooks/mcview.json").exists(),
        "el archivo propio de Grok no se escribe si cubre Claude"
    );
    let doc = leer_json(&home.join(".claude/settings.json"));
    assert!(tiene_grupo(&doc["hooks"]["SessionStart"], None), "{doc}");
    assert!(out.contains("Grok uses the Claude Code hooks"), "{out}");
    assert!(!out.contains("may run twice"), "sin aviso de doble ejecución: {out}");
}

#[test]
fn remove_no_se_combina_con_no_hooks_ni_no_agents_md() {
    let (_g, raíz, proyecto) = escenario("combo");
    let dirs = vec![bin_real()];
    for extra in ["--no-hooks", "--no-agents-md"] {
        let (code, out, err) = ejecutar_setup(
            &raíz,
            &proyecto,
            &["setup", "--remove", "--yes", extra],
            &dirs,
        );
        assert_eq!(code, 2, "{extra}: {out} {err}");
        assert!(err.contains("cannot be combined"), "{extra}: {err}");
        assert!(err.contains(extra), "{extra}: {err}");
    }
}
