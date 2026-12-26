//! Candados de T-ONB-12 (`mcview setup --remove`): deshace solo lo que
//! `setup` puso —la skill, el servidor MCP, las entradas de hooks, el
//! bloque del `PATH` en cualquier perfil y el índice `.mcview`—
//! conservando `mcview.toml`, las copias previas y los cambios del
//! usuario hechos después de `setup`. Todo contra carpetas
//! temporales y un HOME aislado, con rutas por `join`: ningún caso
//! toca la configuración real ni usa comandos de Unix en el test (los
//! agentes falsos de Windows son `.cmd`, como en T-ONB-09).

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Corre el binario con HOME aislado bajo `raíz`, sin las variables de
/// cada agente, `SHELL` fijo, stdin cerrado y el `PATH` reducido a
/// `path_dirs`.
fn ejecutar(
    raíz: &Path,
    cwd: &Path,
    args: &[&str],
    path_dirs: &[PathBuf],
    shell_env: &str,
) -> (i32, String, String) {
    let home = raíz.join("home");
    let mut cmd = Command::new(bin());
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("SHELL", shell_env)
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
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

/// Un agente falso funcional en `dir`: responde `mcp get mcview` y
/// graba el `mcp add` en un estado; `mcp remove` borra el estado (y,
/// para opencode, saca `mcview` de su config remplazada por la CLI),
/// salvo que exista el archivo `{nombre}.fail-remove`. Devuelve
/// `(estado, log)`. En Unix es un script `sh`; en Windows, un `.cmd`.
fn agente_falso(dir: &Path, nombre: &str, config_opencode: Option<&Path>) -> (PathBuf, PathBuf) {
    fs::create_dir_all(dir).unwrap();
    let estado = dir.join(format!("{nombre}.estado"));
    let log = dir.join(format!("{nombre}.log"));
    let fail = dir.join(format!("{nombre}.fail-remove"));
    let config = config_opencode
        .map(|c| c.display().to_string())
        .unwrap_or_default();
    #[cfg(unix)]
    {
        // El PATH del falso es solo su carpeta: nada de comandos
        // externos salvo el python3 de ruta absoluta (para la config
        // de opencode), y borrar el estado es truncarlo (`: >`).
        let python3 = if Path::new("/usr/bin/python3").exists() {
            "/usr/bin/python3"
        } else {
            "python3"
        };
        let ruta = dir.join(nombre);
        let script = format!(
            "#!/bin/sh\n\
             ESTADO=\"{}\"\nLOG=\"{}\"\nFAIL=\"{}\"\nCONFIG=\"{}\"\n\
             if [ \"$1\" = \"mcp\" ] && [ \"$2\" = \"get\" ]; then\n\
             \x20 if [ -s \"$ESTADO\" ]; then IFS= read -r linea < \"$ESTADO\"; echo \"Command: $linea\"; exit 0; fi\n\
             \x20 echo 'No MCP server named \"mcview\"' >&2; exit 1\n\
             fi\n\
             if [ \"$1\" = \"mcp\" ] && [ \"$2\" = \"add\" ]; then\n\
             \x20 for a in \"$@\"; do echo \"arg:$a\" >> \"$LOG\"; done\n\
             \x20 echo \"$*\" > \"$ESTADO\"\n\
             \x20 exit 0\n\
             fi\n\
             if [ \"$1\" = \"mcp\" ] && [ \"$2\" = \"remove\" ]; then\n\
             \x20 for a in \"$@\"; do echo \"arg:$a\" >> \"$LOG\"; done\n\
             \x20 if [ -f \"$FAIL\" ]; then echo \"forced failure\" >&2; exit 3; fi\n\
             \x20 : > \"$ESTADO\"\n\
             \x20 if [ -n \"$CONFIG\" ] && [ -f \"$CONFIG\" ] && [ -x \"{python3}\" ]; then\n\
             \x20\x20 \"{python3}\" -c 'import json,sys; p=sys.argv[1]; d=json.load(open(p)); d.get(\"mcp\",{{}}).get(\"servers\",{{}}).pop(\"mcview\",None); open(p,\"w\").write(json.dumps(d,indent=2)+\"\\n\")' \"$CONFIG\"\n\
             \x20 fi\n\
             \x20 exit 0\n\
             fi\n\
             exit 0\n",
            estado.display(),
            log.display(),
            fail.display(),
            config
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
             set \"LOG={}\"\r\n\
             set \"FAIL={}\"\r\n\
             set \"CONFIG={}\"\r\n\
             set \"PSModulePath=\"\r\n\
             if not \"%~1\"==\"mcp\" exit 0\r\n\
             if \"%~2\"==\"get\" goto get\r\n\
             if \"%~2\"==\"add\" goto add\r\n\
             if \"%~2\"==\"remove\" goto remove\r\n\
             exit 0\r\n\
             :get\r\n\
             if not exist \"%ESTADO%\" goto nada\r\n\
             for %%F in (\"%ESTADO%\") do if %%~zF==0 goto nada\r\n\
             for /f \"usebackq delims=\" %%L in (\"%ESTADO%\") do echo Command: %%L\r\n\
             exit 0\r\n\
             :nada\r\n\
             echo No MCP server named \"mcview\" 1>&2\r\n\
             exit 1\r\n\
             :add\r\n\
             echo %*>>\"%LOG%\"\r\n\
             echo %*>\"%ESTADO%\"\r\n\
             exit 0\r\n\
             :remove\r\n\
             echo %*>>\"%LOG%\"\r\n\
             if exist \"%FAIL%\" goto falla\r\n\
             type nul > \"%ESTADO%\"\r\n\
             if not \"%CONFIG%\"==\"\" if exist \"%CONFIG%\" \"%SystemRoot%\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\" -NoProfile -Command \"$p='%CONFIG%'; $j=Get-Content -LiteralPath $p -Raw | ConvertFrom-Json; if ($j.mcp -and $j.mcp.servers) {{ $j.mcp.servers.PSObject.Properties.Remove('mcview') }}; $j | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath $p -Encoding ASCII\"\r\n\
             exit 0\r\n\
             :falla\r\n\
             echo forced failure 1>&2\r\n\
             exit 3\r\n",
            estado.display(),
            log.display(),
            fail.display(),
            config
        );
        fs::write(dir.join(format!("{nombre}.cmd")), script).unwrap();
    }
    #[cfg(not(any(unix, windows)))]
    {
        fs::write(dir.join(nombre), b"").unwrap();
    }
    (estado, log)
}

/// Raíz temporal con HOME y proyecto git mínimo ya configurado.
fn escenario(nombre: &str) -> (Dir, PathBuf, PathBuf) {
    let guarda = fixture(&format!("setup-onb12-{nombre}"));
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

fn canonico(doc: &Value) -> Vec<u8> {
    format!("{}\n", serde_json::to_string_pretty(doc).unwrap()).into_bytes()
}

fn leer_json(ruta: &Path) -> Value {
    let texto = fs::read_to_string(ruta)
        .unwrap_or_else(|e| panic!("{}: {e}", ruta.display()));
    serde_json::from_str(&texto)
        .unwrap_or_else(|_| panic!("no es JSON: {}: {texto}", ruta.display()))
}

fn escribir_bytes(ruta: &Path, contenido: &[u8]) {
    fs::create_dir_all(ruta.parent().unwrap()).unwrap();
    fs::write(ruta, contenido).unwrap();
}

fn anexar(ruta: &Path, texto: &str) {
    let mut f = fs::OpenOptions::new()
        .append(true)
        .open(ruta)
        .unwrap_or_else(|e| panic!("{}: {e}", ruta.display()));
    write!(f, "{texto}").unwrap();
}

/// El falso no guarda registro: su estado no existe o quedó vacío
/// (el `remove` no puede borrar archivos: el PATH del falso no trae
/// comandos externos, solo builtins).
fn sin_registro(estado: &Path) -> bool {
    match fs::read(estado) {
        Ok(b) => b.is_empty(),
        Err(_) => true,
    }
}

fn json_de(s: &str) -> Value {
    serde_json::from_str(s).unwrap_or_else(|_| panic!("no es JSON: {s}"))
}

/// La config de opencode con el servidor `mcview` (este binario) y
/// otro ajeno que debe quedar.
fn config_opencode(home: &Path) -> PathBuf {
    let ruta = home.join(".config/opencode/opencode.json");
    let doc = json!({
        "mcp": {"servers": {
            "mcview": {
                "type": "local",
                "command": [bin().display().to_string(), "--mcp"],
                "enabled": true
            },
            "otro": {
                "type": "local",
                "command": ["otrobin", "--mcp"],
                "enabled": true
            }
        }}
    });
    escribir_bytes(&ruta, &canonico(&doc));
    ruta
}

#[test]
fn setup_y_remove_dejan_los_archivos_del_usuario_como_estaban() {
    let (_guarda, raíz, proyecto) = escenario("restaura");
    let home = raíz.join("home");
    let toml = proyecto.join("mcview.toml");
    let toml_antes = fs::read(&toml).unwrap();

    let cfg_oc = config_opencode(&home);
    let settings = home.join(".claude/settings.json");
    let settings_doc = json!({
        "theme": "x",
        "hooks": {
            "PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "echo ajeno"}]}],
            "Stop": [{"hooks": [{"type": "command", "command": "echo fin"}]}]
        }
    });
    escribir_bytes(&settings, &canonico(&settings_doc));
    let codex_hooks = home.join(".codex/hooks.json");
    escribir_bytes(&codex_hooks, &canonico(&json!({"theme": "x"})));
    let grok_hooks = home.join(".grok/hooks/mcview.json");
    let grok_doc = json!({
        "hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "echo mio"}]}]}
    });
    escribir_bytes(&grok_hooks, &canonico(&grok_doc));
    #[cfg(unix)]
    let bashrc = home.join(".bashrc");
    #[cfg(unix)]
    let bashrc_antes = "# mia\nexport EDITOR=vim\nexport PATH=\"/opt/mio/bin:$PATH\"\n".to_owned();
    #[cfg(unix)]
    escribir_bytes(&bashrc, bashrc_antes.as_bytes());

    let binfake = raíz.join("bin");
    let mut estados = Vec::new();
    for nombre in ["claude", "codex", "grok"] {
        estados.push(agente_falso(&binfake, nombre, None).0);
    }
    let (estado_oc, log_oc) = agente_falso(&binfake, "opencode", Some(&cfg_oc));
    estados.push(estado_oc);
    let dirs = vec![binfake.clone()];

    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--yes", "--hooks"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 0, "setup: {out} {err}");
    assert!(proyecto.join(".mcview").is_dir(), "setup construyó el índice");
    #[cfg(unix)]
    assert!(
        fs::read_to_string(&bashrc).unwrap().contains("# >>> mcview PATH >>>"),
        "setup agregó el bloque"
    );

    // El usuario cambia sus archivos después de `setup`: sus cambios
    // quedan (quitar es editar, nunca restaurar la copia previa).
    #[cfg(unix)]
    anexar(&bashrc, "export EDITOR=nano\n");
    let mut settings_edit = leer_json(&settings);
    settings_edit
        .as_object_mut()
        .unwrap()
        .insert("lang".to_owned(), json!("es"));
    escribir_bytes(&settings, &canonico(&settings_edit));
    let mut codex_edit = leer_json(&codex_hooks);
    // Nuestro grupo Bash de Codex gana un handler ajeno del usuario.
    codex_edit["hooks"]["PreToolUse"][1]["hooks"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type": "command", "command": "echo mio"}));
    escribir_bytes(&codex_hooks, &canonico(&codex_edit));

    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--remove", "--yes"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 0, "remove: {out} {err}");
    assert!(out.contains(".mcview-bak"), "nombra las copias previas: {out}");

    // Byte a byte: lo del usuario, con sus cambios de después.
    #[cfg(unix)]
    assert_eq!(
        fs::read(&bashrc).unwrap(),
        format!("{bashrc_antes}export EDITOR=nano\n").into_bytes(),
        "el bloque salió; la línea a mano y el cambio quedaron"
    );
    let settings_esperado = json!({
        "theme": "x",
        "hooks": {
            "PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "echo ajeno"}]}],
            "Stop": [{"hooks": [{"type": "command", "command": "echo fin"}]}]
        },
        "lang": "es"
    });
    assert_eq!(fs::read(&settings).unwrap(), canonico(&settings_esperado));
    let codex_esperado = json!({
        "theme": "x",
        "hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "echo mio"}]}]}
    });
    assert_eq!(fs::read(&codex_hooks).unwrap(), canonico(&codex_esperado));
    assert_eq!(fs::read(&grok_hooks).unwrap(), canonico(&grok_doc));
    assert_eq!(fs::read(&toml).unwrap(), toml_antes, "mcview.toml se conserva");
    assert!(settings.with_extension("json.mcview-bak").exists());
    // opencode: salió solo el servidor `mcview`; el otro quedó.
    let oc = leer_json(&cfg_oc);
    assert!(oc["mcp"]["servers"].get("mcview").is_none(), "salió mcview: {oc}");
    assert_eq!(oc["mcp"]["servers"]["otro"]["command"][0], "otrobin");
    let log = fs::read_to_string(&log_oc).unwrap_or_default();
    assert!(log.contains("remove"), "opencode quitó por su CLI: {log}");
    // Skills, registros MCP, plugin e índice: fuera.
    for dest in [
        home.join(".claude/skills/mcview"),
        home.join(".agents/skills/mcview"),
        home.join(".config/opencode/skills/mcview"),
        home.join(".grok/skills/mcview"),
    ] {
        assert!(!dest.exists(), "la skill salió: {}", dest.display());
    }
    for estado in &estados {
        assert!(sin_registro(estado), "el registro salió: {}", estado.display());
    }
    let plugin = home.join(".config/opencode/plugin/mcview.js");
    assert!(!plugin.exists(), "el plugin creado por setup se borró");
    assert!(!proyecto.join(".mcview").exists(), "el índice se borró");

    // Segunda corrida: no hay nada que quitar y nada cambia.
    let vigilados: Vec<PathBuf> = vec![
        settings.clone(),
        codex_hooks.clone(),
        grok_hooks.clone(),
        toml.clone(),
        cfg_oc.clone(),
    ];
    let antes: Vec<Vec<u8>> = vigilados.iter().map(|r| fs::read(r).unwrap()).collect();
    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--remove", "--yes"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("Nothing to remove"), "{out}");
    for (ruta, contenido) in vigilados.iter().zip(&antes) {
        assert_eq!(fs::read(ruta).unwrap(), *contenido, "{}", ruta.display());
    }
}

#[test]
fn remove_dry_run_y_sin_terminal_no_escriben() {
    let (_guarda, raíz, proyecto) = escenario("seco");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    let (estado_claude, _) = agente_falso(&binfake, "claude", None);
    agente_falso(&binfake, "codex", None);
    let dirs = vec![binfake.clone()];
    #[cfg(unix)]
    let bashrc = home.join(".bashrc");
    #[cfg(unix)]
    escribir_bytes(&bashrc, b"# mia\n");
    let settings = home.join(".claude/settings.json");
    escribir_bytes(&settings, &canonico(&json!({"theme": "x"})));

    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--yes", "--hooks"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 0, "{out} {err}");
    let skill_md = home.join(".claude/skills/mcview/SKILL.md");
    let instantanea = |raíz: &Path| -> Vec<(String, Vec<u8>)> {
        let mut v = vec![];
        let mut leer = |ruta: &Path| {
            if let Ok(b) = fs::read(ruta) {
                v.push((ruta.display().to_string(), b));
            }
        };
        leer(&raíz.join("home/.claude/settings.json"));
        leer(&raíz.join("home/.claude/skills/mcview/SKILL.md"));
        leer(&estado_claude);
        #[cfg(unix)]
        leer(&raíz.join("home/.bashrc"));
        v
    };
    let antes = instantanea(&raíz);

    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--remove", "--dry-run"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("Plan (remove)"), "{out}");
    assert!(
        out.contains("unregister the MCP server"),
        "el plan nombra el MCP: {out}"
    );
    assert_eq!(instantanea(&raíz), antes, "el dry-run no escribió");

    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--remove"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 2, "{out} {err}");
    assert!(out.contains("no terminal"), "{out}");
    assert_eq!(instantanea(&raíz), antes, "sin terminal no escribió");

    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--remove", "--json"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 2, "{out} {err}");
    let plan = json_de(&out);
    assert_eq!(plan["remove"], true);
    assert_eq!(plan["applied"], false);
    assert_eq!(plan["nothing_written"], true);
    assert_eq!(instantanea(&raíz), antes, "el plan JSON no escribió");

    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--remove", "--yes", "--json"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 0, "{out} {err}");
    let res = json_de(&out);
    assert_eq!(res["applied"], true);
    assert_eq!(res["nothing_to_do"], false);
    let resultados = res["results"].as_array().unwrap();
    assert!(
        resultados.iter().any(|r| r["status"] == "ok"),
        "hubo quitas: {res}"
    );
    assert!(
        resultados.iter().all(|r| r["status"] != "failed"),
        "sin fallos: {res}"
    );
    assert!(sin_registro(&estado_claude), "el MCP salió");
    assert!(fs::read_to_string(&settings).unwrap().contains("theme"));
    let _ = skill_md;
}

#[test]
fn remove_rechaza_hooks_y_no_path() {
    let (_guarda, raíz, proyecto) = escenario("combo");
    for extra in ["--hooks", "--no-path"] {
        let (code, out, err) = ejecutar(
            &raíz,
            &proyecto,
            &["setup", "--remove", "--yes", extra],
            &[],
            "/bin/bash",
        );
        assert_eq!(code, 2, "{extra}: {out} {err}");
        assert!(
            err.contains("--remove cannot be combined with --hooks or --no-path"),
            "{extra}: {err}"
        );
    }
}

#[cfg(unix)]
#[test]
fn remove_quita_el_bloque_de_cualquier_perfil_aunque_shell_cambie() {
    // El bloque quedó en el perfil de zsh; al quitar, $SHELL ya es bash.
    let (_guarda, raíz, proyecto) = escenario("shell-cambio");
    let home = raíz.join("home");
    let zshrc = home.join(".zshrc");
    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--yes"],
        &[],
        "/usr/bin/zsh",
    );
    assert_eq!(code, 0, "{out} {err}");
    assert!(zshrc.is_file(), "setup creó .zshrc");
    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--remove", "--yes"],
        &[],
        "/bin/bash",
    );
    assert_eq!(code, 0, "{out} {err}");
    assert!(!zshrc.exists(), "el perfil creado por setup se borró");
    assert!(!home.join(".bashrc").exists());
}

#[cfg(unix)]
#[test]
fn remove_no_toca_bloque_malo_ni_editado_pero_si_el_bueno() {
    let (_guarda, raíz, proyecto) = escenario("bloque-malo");
    let home = raíz.join("home");
    // .bashrc: una sola marca y una línea PATH a mano (del usuario).
    let bashrc = home.join(".bashrc");
    let malo = "# >>> mcview PATH >>>\nexport PATH=\"/opt/mio/bin:$PATH\"\n";
    escribir_bytes(&bashrc, malo.as_bytes());
    // .zshrc: un bloque bueno, tal cual lo escribe setup.
    let zshrc = home.join(".zshrc");
    let bueno = "# >>> mcview PATH >>>\nexport PATH=\"/opt/mcview/bin:$PATH\"\n# <<< mcview PATH <<<\n";
    escribir_bytes(&zshrc, bueno.as_bytes());
    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--remove", "--yes"],
        &[],
        "/bin/bash",
    );
    assert_eq!(code, 1, "el bloque malo falla el paso: {out} {err}");
    assert_eq!(fs::read(&bashrc).unwrap(), malo.as_bytes(), ".bashrc intacto");
    assert!(
        out.contains(".bashrc") && out.contains("not touched"),
        "lo nombra sin tocarlo: {out}"
    );
    assert!(!zshrc.exists(), "el bloque bueno salió con su archivo");

    // Bloque editado a mano (otra línea adentro): tampoco se toca.
    let (_guarda, raíz, proyecto) = escenario("bloque-editado");
    let home = raíz.join("home");
    let bashrc = home.join(".bashrc");
    let editado = "# >>> mcview PATH >>>\nexport PATH=\"/opt/mcview/bin:$PATH\"\nexport EDITOR=vim\n# <<< mcview PATH <<<\n";
    escribir_bytes(&bashrc, editado.as_bytes());
    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--remove", "--yes"],
        &[],
        "/bin/bash",
    );
    assert_eq!(code, 1, "{out} {err}");
    assert_eq!(fs::read(&bashrc).unwrap(), editado.as_bytes());
    assert!(out.contains("edited by hand"), "{out}");
}

#[test]
fn remove_quita_hooks_solo_los_de_mcview_y_conserva_lo_ajeno() {
    let (_guarda, raíz, proyecto) = escenario("hooks-ajenos");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude", None);
    let dirs = vec![binfake.clone()];
    let settings = home.join(".claude/settings.json");
    // Grupo Bash ajeno que ya trae mcview a mano junto a lo suyo;
    // grupo con hooks vacíos y lista vacía preexistentes.
    let doc = json!({
        "theme": "x",
        "hooks": {
            "PreToolUse": [{"matcher": "Bash", "hooks": [
                {"type": "command", "command": "echo ajeno"},
                {"type": "command", "command": "mcview hook", "timeout": 99}
            ]}],
            "Stop": [
                {"matcher": "Bash", "hooks": []},
                {"hooks": [{"type": "command", "command": "echo fin"}]}
            ],
            "UserPromptSubmit": []
        }
    });
    escribir_bytes(&settings, &canonico(&doc));
    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--yes", "--hooks"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 0, "{out} {err}");
    // El usuario agrega su handler al grupo SessionStart que puso setup.
    let mut tras = leer_json(&settings);
    tras["hooks"]["SessionStart"][0]["hooks"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type": "command", "command": "echo mio"}));
    escribir_bytes(&settings, &canonico(&tras));
    let expuesto = tras.clone();

    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--remove", "--yes"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 0, "{out} {err}");
    let final_doc = leer_json(&settings);
    assert_eq!(
        final_doc["hooks"]["PreToolUse"],
        json!([{"matcher": "Bash", "hooks": [{"type": "command", "command": "echo ajeno"}]}]),
        "el grupo compartido conserva solo lo ajeno: {final_doc}"
    );
    assert_eq!(
        final_doc["hooks"]["SessionStart"],
        json!([{"hooks": [{"type": "command", "command": "echo mio"}]}]),
        "el grupo de setup conserva el handler del usuario: {final_doc}"
    );
    assert_eq!(
        final_doc["hooks"]["Stop"], expuesto["hooks"]["Stop"],
        "los vacíos preexistentes quedan"
    );
    assert_eq!(final_doc["hooks"]["UserPromptSubmit"], json!([]));
    assert_eq!(final_doc["theme"], "x");
    assert!(
        !fs::read_to_string(&settings).unwrap().contains("--mcp"),
        "sin restos de mcview: {final_doc}"
    );
}

#[test]
fn remove_con_json_invalido_no_toca_el_archivo_y_sigue_con_el_resto() {
    let (_guarda, raíz, proyecto) = escenario("json-invalido");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude", None);
    let (estado_codex, _) = agente_falso(&binfake, "codex", None);
    let dirs = vec![binfake.clone()];
    let settings = home.join(".claude").join("settings.json");
    let roto = b"{ esto no es json [[[\n";
    escribir_bytes(&settings, roto);
    let codex_hooks = home.join(".codex/hooks.json");
    escribir_bytes(&codex_hooks, &canonico(&json!({"theme": "x"})));

    let (code, out, _) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--yes", "--hooks"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 1, "setup falla el paso de Claude: {out}");

    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--remove", "--yes"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 1, "{out} {err}");
    assert_eq!(fs::read(&settings).unwrap(), roto, "el inválido no se tocó");
    assert!(
        out.contains(&settings.display().to_string())
            && out.contains("delete every entry whose command is"),
        "dice cómo hacerlo a mano: {out}"
    );
    let codex_final = leer_json(&codex_hooks);
    assert!(
        !fs::read_to_string(&codex_hooks).unwrap().contains("mcview hook"),
        "Codex sí se limpió: {codex_final}"
    );
    assert!(sin_registro(&estado_codex), "el MCP de Codex salió igual");
}

#[test]
fn remove_deja_y_nombra_la_skill_modificada_a_mano() {
    let (_guarda, raíz, proyecto) = escenario("skill-tocada");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "claude", None);
    let dirs = vec![binfake.clone()];
    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--yes"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 0, "{out} {err}");
    let dest = home.join(".claude").join("skills").join("mcview");
    anexar(&dest.join("SKILL.md"), "\nnota a mano\n");

    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--remove", "--yes"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 1, "{out} {err}");
    assert!(
        out.contains("modified by hand") && out.contains(&dest.display().to_string()),
        "lo nombra: {out}"
    );
    assert!(
        fs::read_to_string(dest.join("SKILL.md")).unwrap().contains("nota a mano"),
        "lo tocado quedó"
    );
    assert!(!dest.join("references/card.md").exists(), "lo intacto salió");
    assert!(dest.join(".mcview-manifest.txt").is_file(), "con restos queda");
}

fn copiar_arbol(origen: &Path, destino: &Path) {
    fs::create_dir_all(destino).unwrap();
    for entrada in fs::read_dir(origen).unwrap() {
        let entrada = entrada.unwrap();
        let ruta = entrada.path();
        let hacia = destino.join(entrada.file_name());
        if ruta.is_dir() {
            copiar_arbol(&ruta, &hacia);
        } else {
            fs::copy(&ruta, &hacia).unwrap();
        }
    }
}

#[test]
fn remove_tambien_quita_la_copia_vieja_de_codex() {
    let (_guarda, raíz, proyecto) = escenario("codex-legado");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    agente_falso(&binfake, "codex", None);
    let dirs = vec![binfake.clone()];
    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--yes"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 0, "{out} {err}");
    // La copia vieja de Codex (`~/.codex/skills/mcview`), intacta:
    // Codex la sigue leyendo, así que quitarla también es quitar la
    // skill de Codex.
    let vigente = home.join(".agents/skills/mcview");
    let legado = home.join(".codex/skills/mcview");
    copiar_arbol(&vigente, &legado);

    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--remove", "--yes"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 0, "{out} {err}");
    assert!(!vigente.exists(), "la vigente salió");
    assert!(!legado.exists(), "la vieja salió: {out}");
}

#[test]
fn remove_con_mcp_que_falla_nombra_el_comando_y_sigue() {
    let (_guarda, raíz, proyecto) = escenario("mcp-falla");
    let home = raíz.join("home");
    let binfake = raíz.join("bin");
    let (estado_claude, _) = agente_falso(&binfake, "claude", None);
    let (estado_codex, _) = agente_falso(&binfake, "codex", None);
    let dirs = vec![binfake.clone()];
    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--yes"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 0, "{out} {err}");
    escribir_bytes(&binfake.join("claude.fail-remove"), b"falla\n");

    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--remove", "--yes"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 1, "{out} {err}");
    assert!(
        out.contains("claude mcp remove -s user mcview"),
        "nombra el comando a mano: {out}"
    );
    assert!(!sin_registro(&estado_claude), "el que falló sigue registrado");
    assert!(sin_registro(&estado_codex), "Codex salió igual");
    assert!(
        !home.join(".claude/skills/mcview").exists(),
        "la skill de Claude salió igual"
    );
}

/// La entrada que `setup` deja con `codemode: false` (T-ONB-16) sale
/// completa al quitar y el servidor ajeno queda.
#[test]
fn remove_de_opencode_quita_la_entrada_con_codemode_y_conserva_al_otro() {
    let (_guarda, raíz, proyecto) = escenario("opencode-codemode");
    let home = raíz.join("home");
    let ruta = home.join(".config/opencode/opencode.json");
    let doc = json!({
        "mcp": {"servers": {
            "mcview": {
                "type": "local",
                "command": [bin().display().to_string(), "--mcp"],
                "enabled": true,
                "codemode": false
            },
            "otro": {
                "type": "local",
                "command": ["otrobin", "--mcp"],
                "enabled": true
            }
        }}
    });
    escribir_bytes(&ruta, &canonico(&doc));
    let binfake = raíz.join("bin");
    let (_estado, log_oc) = agente_falso(&binfake, "opencode", Some(&ruta));

    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--remove", "--yes"],
        &[binfake],
        "/bin/bash",
    );
    assert_eq!(code, 0, "{out} {err}");
    let oc = leer_json(&ruta);
    assert!(
        oc["mcp"]["servers"].get("mcview").is_none(),
        "salió la entrada completa, codemode incluido: {oc}"
    );
    assert_eq!(oc["mcp"]["servers"]["otro"]["command"][0], "otrobin", "{oc}");
    let log = fs::read_to_string(&log_oc).unwrap_or_default();
    assert!(log.contains("remove"), "opencode quitó por su CLI: {log}");
}

#[test]
fn remove_sin_opencode_en_path_nombra_su_comando() {
    let (_guarda, raíz, proyecto) = escenario("opencode-ausente");
    let home = raíz.join("home");
    let cfg_oc = config_opencode(&home);
    let antes = fs::read(&cfg_oc).unwrap();
    let binfake = raíz.join("bin");
    let (estado_claude, _) = agente_falso(&binfake, "claude", None);
    let dirs = vec![binfake.clone()];

    let (code, out, err) = ejecutar(
        &raíz,
        &proyecto,
        &["setup", "--remove", "--yes"],
        &dirs,
        "/bin/bash",
    );
    assert_eq!(code, 1, "{out} {err}");
    assert!(
        out.contains("opencode mcp remove --global mcview"),
        "nombra el comando a mano: {out}"
    );
    assert_eq!(fs::read(&cfg_oc).unwrap(), antes, "la config no se tocó");
    let _ = estado_claude;
}

#[test]
fn la_ayuda_nombra_remove_junto_a_hooks_y_no_path() {
    let (_guarda, raíz, _proyecto) = escenario("ayuda");
    let (code, out, err) = run(&raíz, &["--help"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("mcview setup [--yes] [--dry-run] [--json] [--hooks] [--no-path] [--remove]"),
        "{out}"
    );
    let (code, out, err) = run(&raíz, &["setup", "--help"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("[--remove]"), "{out}");
    assert!(out.contains("combined with --hooks or --no-path"), "{out}");
}

/// `docs/runtime-census.md` pide dejar los censos en `.mcview/`: son del
/// usuario y no se pueden volver a calcular. Sale el índice y ellos quedan,
/// con el `.gitignore` que los mantiene fuera de git.
#[test]
fn remove_conserva_los_censos_que_el_usuario_dejo_en_mcview() {
    let (_guarda, raíz, proyecto) = escenario("censo");
    let (code, out, err) = ejecutar(&raíz, &proyecto, &["--map"], &[], "/bin/bash");
    assert!(proyecto.join(".mcview/cache").is_dir(), "--map {code}: {out} {err}");
    let censo = proyecto.join(".mcview/api-liveness.jsonl");
    escribir_bytes(&censo, b"{\"n\":1}\n");

    let quitar = ["setup", "--remove", "--yes"];
    let (code, out, err) = ejecutar(&raíz, &proyecto, &quitar, &[], "/bin/bash");
    assert_eq!(code, 0, "remove: {out} {err}");
    assert!(out.contains("api-liveness.jsonl"), "nombra lo que queda: {out}");
    assert_eq!(fs::read(&censo).unwrap(), b"{\"n\":1}\n");
    assert!(proyecto.join(".mcview/.gitignore").is_file());
    assert!(!proyecto.join(".mcview/cache").exists(), "el índice salió");
    assert!(!proyecto.join(".mcview/tree.meta").exists(), "el índice salió");

    let (code, out, _) = ejecutar(&raíz, &proyecto, &quitar, &[], "/bin/bash");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Nothing to remove"), "segunda corrida: {out}");
    assert!(censo.is_file(), "el censo sigue");
}
