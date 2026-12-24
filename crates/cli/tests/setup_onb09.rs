//! Candados de T-ONB-09 (`mcview setup`, parte 2): aplicar el plan. Primera
//! vez (proyecto, skill y MCP con agentes falsos que graban sus argumentos),
//! segunda vez sin nada que hacer, un agente que falla, rutas con espacios,
//! skill intacta vieja que se actualiza, skill modificada a mano que no se
//! pisa, HOME que es un repo git, otro `mcview` en el `PATH`, la copia vieja
//! de Codex y el registro MCP de opencode (ya hecho e ilegible). Todo contra
//! carpetas temporales y un HOME aislado, con rutas por `join`: ningún caso
//! toca la configuración real ni usa comandos de Unix en el test (los
//! agentes falsos de Windows son `.cmd`).

mod common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Corre `exe` con HOME aislado bajo `raíz`, sin las variables de cada
/// agente (los destinos salen de HOME), stdin cerrado y el `PATH` reducido
/// a `path_dirs`.
fn ejecutar_exe(
    exe: &Path,
    raiz: &Path,
    cwd: &Path,
    args: &[&str],
    path_dirs: &[PathBuf],
) -> (i32, String, String) {
    let home = raiz.join("home");
    let mut cmd = Command::new(exe);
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
    // Un binario recién copiado puede dar «Text file busy»: otra prueba lanzó
    // un proceso mientras la copia seguía abierta y lo heredó un instante.
    let mut intentos = 0;
    let out = loop {
        match cmd.output() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && intentos < 100 => {
                intentos += 1;
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            r => break r.expect("mcview corre"),
        }
    };
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn ejecutar(
    raiz: &Path,
    cwd: &Path,
    args: &[&str],
    path_dirs: &[PathBuf],
) -> (i32, String, String) {
    ejecutar_exe(&bin(), raiz, cwd, args, path_dirs)
}

/// El directorio del binario real: con él en el `PATH`, el `mcview` que se
/// encuentra es este mismo binario (sin aviso de «otro binario»).
fn bin_real() -> PathBuf {
    bin().parent().unwrap().to_path_buf()
}

/// Un agente falso funcional en `dir`: responde `mcp get mcview` desde un
/// archivo de estado, graba cada llamada (`log`) y el estado en `mcp add`
/// (falla a propósito si existe el archivo `fail-add` en `dir`). Devuelve
/// `(estado, log)`. En Unix es un script `sh`; en Windows, un `.cmd`.
fn agente_falso(dir: &Path, nombre: &str) -> (PathBuf, PathBuf) {
    fs::create_dir_all(dir).unwrap();
    let estado = dir.join(format!("{nombre}.estado"));
    let log = dir.join(format!("{nombre}.log"));
    let fail = dir.join(format!("{nombre}.fail-add"));
    #[cfg(unix)]
    {
        let ruta = dir.join(nombre);
        let script = format!(
            "#!/bin/sh\n\
             ESTADO=\"{}\"\nLOG=\"{}\"\nFAIL=\"{}\"\n\
             if [ \"$1\" = \"mcp\" ] && [ \"$2\" = \"get\" ]; then\n\
             \x20 if [ -f \"$ESTADO\" ]; then IFS= read -r linea < \"$ESTADO\"; echo \"Command: $linea\"; exit 0; fi\n\
             \x20 echo 'No MCP server named \"mcview\"' >&2; exit 1\n\
             fi\n\
             if [ \"$1\" = \"mcp\" ] && [ \"$2\" = \"add\" ]; then\n\
             \x20 if [ -f \"$FAIL\" ]; then echo \"forced failure\" >&2; exit 3; fi\n\
             \x20 for a in \"$@\"; do echo \"arg:$a\" >> \"$LOG\"; done\n\
             \x20 echo \"$*\" > \"$ESTADO\"\n\
             \x20 exit 0\n\
             fi\n\
             exit 0\n",
            estado.display(),
            log.display(),
            fail.display()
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
             if exist \"%FAIL%\" goto falla\r\n\
             echo %*>>\"%LOG%\"\r\n\
             echo %*>\"%ESTADO%\"\r\n\
             exit 0\r\n\
             :falla\r\n\
             echo forced failure 1>&2\r\n\
             exit 3\r\n",
            estado.display(),
            log.display(),
            fail.display()
        );
        fs::write(dir.join(format!("{nombre}.cmd")), script).unwrap();
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (estado.clone(), log.clone());
        fs::write(dir.join(nombre), b"").unwrap();
    }
    (estado, log)
}

/// Deja el registro MCP del agente falso como si ya apuntara a `exe`, sin
/// pasar por `mcp add` (para armar el «segunda vez» y los ya registrados).
fn registrar_como_hecho(estado: &Path, exe: &Path) {
    fs::write(estado, format!("mcp add mcview -- {} --mcp\n", exe.display())).unwrap();
}

fn json_de(s: &str) -> serde_json::Value {
    serde_json::from_str(s).unwrap_or_else(|_| panic!("no es JSON: {s}"))
}

/// Raíz temporal con HOME y proyecto git mínimo con una entrada Python real
/// (para que `--init`/`proponer` tenga de dónde derivar raíces).
fn escenario(nombre: &str) -> (Dir, PathBuf, PathBuf) {
    let guarda = fixture(&format!("setup-onb09-{nombre}"));
    let raiz = guarda.0.clone();
    let home = raiz.join("home");
    let proyecto = raiz.join("proyecto");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(proyecto.join(".git")).unwrap();
    write(&proyecto, "pyproject.toml", "[project]\nname = \"shop\"\n");
    write(
        &proyecto,
        "app/main.py",
        "def create_app():\n    return 1\n\nif __name__ == \"__main__\":\n    create_app()\n",
    );
    (guarda, raiz, proyecto)
}

/// `ruta` como va dentro de una cadena JSON: en Windows, con `\\` doblada.
fn en_json(ruta: &Path) -> String {
    ruta.display().to_string().replace('\\', "\\\\")
}

fn copiar_dir(origen: &Path, destino: &Path) {
    fs::create_dir_all(destino).unwrap();
    for entrada in fs::read_dir(origen).unwrap() {
        let entrada = entrada.unwrap();
        let ruta = entrada.path();
        if ruta.is_dir() {
            copiar_dir(&ruta, &destino.join(entrada.file_name()));
        } else {
            fs::copy(&ruta, destino.join(entrada.file_name())).unwrap();
        }
    }
}

#[test]
fn primera_vez_aplica_proyecto_skill_y_mcp() {
    let (_guarda, raiz, proyecto) = escenario("primera");
    let binfake = raiz.join("bin");
    let (_estado_c, log_c) = agente_falso(&binfake, "claude");
    let (_estado_x, log_x) = agente_falso(&binfake, "codex");
    let dirs = vec![binfake.clone(), bin_real()];

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    // Proyecto aplicado, con sus raíces al cierre y la primera respuesta.
    assert!(proyecto.join("mcview.toml").is_file(), "{out}");
    assert!(out.contains("mcview.toml written"), "{out}");
    assert!(out.contains("Your product starts at"), "{out}");
    assert!(out.contains("app/main.py:create_app"), "{out}");
    assert!(out.contains("First answer"), "{out}");
    assert!(out.contains("reachable from product"), "{out}");
    assert!(proyecto.join(".mcview").is_dir(), "índice construido: {out}");
    // Skill instalada en ambos agentes.
    for rel in [".claude/skills/mcview", ".agents/skills/mcview"] {
        let skill = raiz.join("home").join(rel);
        assert!(skill.join("SKILL.md").is_file(), "skill en {rel}");
        assert!(
            skill.join(".mcview-version").is_file(),
            "versión anotada en {rel}"
        );
    }
    // MCP registrado con la CLI de cada agente y la ruta completa de este
    // binario.
    let exe = bin().display().to_string();
    let log_claude = fs::read_to_string(&log_c).unwrap();
    assert!(log_claude.contains("mcp"), "{log_claude}");
    assert!(log_claude.contains("add"), "{log_claude}");
    assert!(log_claude.contains("-s"), "claude con scope user: {log_claude}");
    assert!(log_claude.contains(&exe), "claude registra este binario: {log_claude}");
    let log_codex = fs::read_to_string(&log_x).unwrap();
    assert!(log_codex.contains(&exe), "codex registra este binario: {log_codex}");
    // Nada de «nada escrito»: --yes aplicó.
    assert!(!out.contains("Nothing was written"), "{out}");
}

#[test]
fn segunda_vez_no_hay_nada_que_hacer() {
    let (_guarda, raiz, proyecto) = escenario("segunda");
    let binfake = raiz.join("bin");
    let (_e1, log_c) = agente_falso(&binfake, "claude");
    let (_e2, log_x) = agente_falso(&binfake, "codex");
    let dirs = vec![binfake.clone(), bin_real()];

    let (code, _out, err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{err}");
    let toml1 = fs::read(&proyecto.join("mcview.toml")).unwrap();
    let log_c1 = fs::read_to_string(&log_c).unwrap();
    let log_x1 = fs::read_to_string(&log_x).unwrap();

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(
        out.contains("Everything is already set up. Nothing to do."),
        "{out}"
    );
    assert_eq!(fs::read(&proyecto.join("mcview.toml")).unwrap(), toml1);
    assert_eq!(fs::read_to_string(&log_c).unwrap(), log_c1, "sin nuevo mcp add");
    assert_eq!(fs::read_to_string(&log_x).unwrap(), log_x1, "sin nuevo mcp add");
}

#[test]
fn agente_que_falla_no_detiene_a_los_demas_e_imprime_el_bloque() {
    let (_guarda, raiz, proyecto) = escenario("falla");
    let binfake = raiz.join("bin");
    let (_e1, _log_c) = agente_falso(&binfake, "claude");
    let (_e2, log_x) = agente_falso(&binfake, "codex");
    fs::write(binfake.join("claude.fail-add"), "").unwrap();
    let dirs = vec![binfake.clone(), bin_real()];

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 1, "algo falló: {out} {err}");
    assert!(proyecto.join("mcview.toml").is_file(), "el proyecto igual aplicó");
    assert!(
        raiz.join("home/.claude/skills/mcview/SKILL.md").is_file(),
        "la skill de claude igual se instaló"
    );
    let log_codex = fs::read_to_string(&log_x).unwrap_or_default();
    assert!(
        log_codex.contains(&bin().display().to_string()),
        "codex sí se registró: {log_codex}"
    );
    // El bloque para pegar va en el detalle del paso fallido.
    assert!(
        out.contains("claude mcp add -s user mcview --"),
        "bloque para pegar: {out}"
    );
    assert!(
        out.contains(&bin().display().to_string()),
        "el bloque nombra a este binario: {out}"
    );
}

#[test]
fn rutas_con_espacios_aplican() {
    let raiz = fixture("setup-onb09-con espacios");
    let home = raiz.join("home");
    let proyecto = raiz.join("proyecto con espacios");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(proyecto.join(".git")).unwrap();
    write(&proyecto, "pyproject.toml", "[project]\nname = \"shop\"\n");
    write(
        &proyecto,
        "app/main.py",
        "def create_app():\n    return 1\n\nif __name__ == \"__main__\":\n    create_app()\n",
    );
    let binfake = raiz.join("bin con espacios");
    let (_e, log_c) = agente_falso(&binfake, "claude");
    // El binario que corre vive en una ruta con espacios: debe llegar como
    // UN argumento al registrar el MCP.
    let exe_espaciado = binfake.join("mcview");
    fs::copy(bin(), &exe_espaciado).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&exe_espaciado, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let dirs = vec![binfake.clone()];

    let (code, out, err) =
        ejecutar_exe(&exe_espaciado, &raiz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(proyecto.join("mcview.toml").is_file(), "{out}");
    let log = fs::read_to_string(&log_c).unwrap();
    assert!(
        log.contains(&exe_espaciado.display().to_string()),
        "la ruta con espacios llegó entera: {log}"
    );
    #[cfg(unix)]
    assert!(
        log.contains(&format!("arg:{}", exe_espaciado.display())),
        "un solo argumento, sin partir: {log}"
    );
}

#[test]
fn skill_intacta_de_otra_version_se_actualiza() {
    let (_guarda, raiz, proyecto) = escenario("vieja");
    write(&proyecto, "mcview.toml", "[project]\nname = \"shop\"\nroot = \".\"\n\n[roots]\ndirs = [\"app/\"]\n");
    let binfake = raiz.join("bin");
    let (estado_c, log_c) = agente_falso(&binfake, "claude");
    registrar_como_hecho(&estado_c, &bin());
    let dirs = vec![binfake.clone(), bin_real()];
    let dest = raiz.join("home/.claude/skills/mcview");

    let (code, _out, err) =
        ejecutar(&raiz, &proyecto, &["skill", "--setup", "claude"], &[]);
    assert_eq!(code, 0, "{err}");
    // Vieja pero intacta: otra versión anotada y manifiesto que calza con
    // el contenido (la línea de la versión sale del manifiesto, como en una
    // copia de antes de que la versión viajara en él).
    fs::write(dest.join(".mcview-version"), "0.0.1\n").unwrap();
    let manifiesto = dest.join(".mcview-manifest.txt");
    let texto = fs::read_to_string(&manifiesto).unwrap();
    let sin_version: String = texto
        .lines()
        .filter(|l| !l.ends_with(".mcview-version"))
        .map(|l| format!("{l}\n"))
        .collect();
    fs::write(&manifiesto, sin_version).unwrap();

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("skill updated"), "{out}");
    let version = fs::read_to_string(dest.join(".mcview-version")).unwrap();
    assert_ne!(version.trim(), "0.0.1", "la versión quedó al día: {version}");
    assert!(
        !log_c.exists() || fs::read_to_string(&log_c).unwrap_or_default().is_empty(),
        "el MCP ya estaba: sin mcp add"
    );
}

#[test]
fn skill_modificada_a_mano_no_se_pisa() {
    let (_guarda, raiz, proyecto) = escenario("modificada");
    write(&proyecto, "mcview.toml", "[project]\nname = \"shop\"\nroot = \".\"\n\n[roots]\ndirs = [\"app/\"]\n");
    let binfake = raiz.join("bin");
    let (estado_c, _log_c) = agente_falso(&binfake, "claude");
    registrar_como_hecho(&estado_c, &bin());
    let dirs = vec![binfake.clone(), bin_real()];
    let dest = raiz.join("home/.claude/skills/mcview");

    let (code, _out, err) =
        ejecutar(&raiz, &proyecto, &["skill", "--setup", "claude"], &[]);
    assert_eq!(code, 0, "{err}");
    let skill_md = dest.join("SKILL.md");
    let tocada = format!("{}\n// a mano\n", fs::read_to_string(&skill_md).unwrap());
    fs::write(&skill_md, &tocada).unwrap();

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 1, "la skill tocada es un fallo: {out} {err}");
    assert!(out.contains("modified by hand"), "{out}");
    assert!(out.contains("not overwritten"), "{out}");
    assert_eq!(fs::read_to_string(&skill_md).unwrap(), tocada, "intacta");
}

#[test]
fn home_como_repositorio_git_no_es_el_proyecto() {
    let raiz = fixture("setup-onb09-hogar");
    let hogar = raiz.join("home");
    let cwd = hogar.join("sub");
    fs::create_dir_all(hogar.join(".git")).unwrap();
    fs::create_dir_all(&cwd).unwrap();
    let dirs = vec![bin_real()];

    let (code, out, err) = ejecutar(&raiz, &cwd, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(!hogar.join("mcview.toml").exists(), "no escribió en el HOME");
    assert!(out.contains("is your HOME"), "{out}");
    assert!(out.contains("not in a project"), "{out}");

    let (code, out, err) = ejecutar(&raiz, &cwd, &["setup", "--json", "--dry-run"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    let v = json_de(&out);
    assert!(v["project"].is_null(), "{v}");
    assert_eq!(v["project_is_home"], hogar.display().to_string(), "{v}");
}

#[test]
fn otro_mcview_en_el_path_avisa_y_registra_este() {
    let (_guarda, raiz, proyecto) = escenario("otro-binario");
    let binfake = raiz.join("bin");
    let (_e, log_c) = agente_falso(&binfake, "claude");
    // Otro `mcview` en el PATH (distinto del que corre setup).
    agente_falso(&binfake, "mcview");
    let dirs = vec![binfake.clone()];

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("different binary"), "avisa: {out}");
    let log = fs::read_to_string(&log_c).unwrap();
    assert!(
        log.contains(&bin().display().to_string()),
        "registra el que corre: {log}"
    );
}

#[test]
fn codex_con_copia_vieja_y_nueva_avisa_y_no_borra_la_vieja() {
    let (_guarda, raiz, proyecto) = escenario("codex-doble");
    write(&proyecto, "mcview.toml", "[project]\nname = \"shop\"\nroot = \".\"\n\n[roots]\ndirs = [\"app/\"]\n");
    let binfake = raiz.join("bin");
    let (_e, _log_x) = agente_falso(&binfake, "codex");
    let dirs = vec![binfake.clone(), bin_real()];

    // Copia vigente instalada, y una vieja modificada en la ruta legada.
    let (code, _out, err) =
        ejecutar(&raiz, &proyecto, &["skill", "--setup", "codex"], &[]);
    assert_eq!(code, 0, "{err}");
    let vigente = raiz.join("home/.agents/skills/mcview");
    let legado = raiz.join("home/.codex/skills/mcview");
    copiar_dir(&vigente, &legado);
    let legada_md = legado.join("SKILL.md");
    let tocada = format!("{}\n// vieja a mano\n", fs::read_to_string(&legada_md).unwrap());
    fs::write(&legada_md, &tocada).unwrap();

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("older skill copy"), "avisa de la doble: {out}");
    assert!(out.replace('\\', "/").contains(".codex/skills/mcview"), "nombra la vieja: {out}");
    assert_eq!(
        fs::read_to_string(&legada_md).unwrap(),
        tocada,
        "la vieja modificada no se borró ni se tocó"
    );
}

#[test]
fn opencode_ya_registrado_no_se_registra_de_nuevo() {
    let (_guarda, raiz, proyecto) = escenario("opencode-hecho");
    write(&proyecto, "mcview.toml", "[project]\nname = \"shop\"\nroot = \".\"\n\n[roots]\ndirs = [\"app/\"]\n");
    let binfake = raiz.join("bin");
    let (_e, log_o) = agente_falso(&binfake, "opencode");
    let dirs = vec![binfake.clone(), bin_real()];
    // Registro vigente, en la forma mcp.servers que escribe opencode hoy.
    let cfg_dir = raiz.join("home/.config/opencode");
    fs::create_dir_all(&cfg_dir).unwrap();
    fs::write(
        cfg_dir.join("opencode.json"),
        format!(
            "{{\"mcp\":{{\"servers\":{{\"mcview\":{{\"type\":\"local\",\"command\":[\"{}\",\"--mcp\"]}}}}}}}}",
            en_json(&bin())
        ),
    )
    .unwrap();

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("already registered"), "{out}");
    let log = fs::read_to_string(&log_o).unwrap_or_default();
    assert!(log.is_empty(), "sin mcp add (ya estaba): {log}");
    assert!(
        cfg_dir.join("skills/mcview/SKILL.md").is_file(),
        "la skill igual se instaló"
    );
}

/// Registro nuevo de opencode sin archivo de config previo (T-ONB-16): el
/// agente falso no escribe la config, así que la entrada no se encuentra
/// después de registrar y eso es una nota con la línea que falta y el
/// archivo donde va, no una falla; no se crea ningún archivo.
#[test]
fn opencode_registrado_nuevo_avisa_donde_va_codemode() {
    let (_guarda, raiz, proyecto) = escenario("opencode-codemode-nuevo");
    write(&proyecto, "mcview.toml", "[project]\nname = \"shop\"\nroot = \".\"\n\n[roots]\ndirs = [\"app/\"]\n");
    let binfake = raiz.join("bin");
    let (_e, log_o) = agente_falso(&binfake, "opencode");
    let dirs = vec![binfake.clone(), bin_real()];
    let cfg = raiz.join("home/.config/opencode/opencode.json");
    assert!(!cfg.exists());

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "sin entrada en la config es nota, no falla: {out} {err}");
    assert!(out.contains("MCP server registered with"), "{out}");
    assert!(out.contains("\"codemode\": false"), "{out}");
    assert!(
        out.replace('\\', "/").contains("opencode.json"),
        "nombra el archivo de opencode: {out}"
    );
    let log = fs::read_to_string(&log_o).unwrap_or_default();
    assert!(log.contains("add"), "el registro se pidió igual: {log}");
    assert!(!cfg.exists(), "sin config previa no se crea ninguna: {out}");
}

#[test]
fn opencode_con_config_ilegible_no_se_toca_y_sale_el_bloque() {
    let (_guarda, raiz, proyecto) = escenario("opencode-ilegible");
    write(&proyecto, "mcview.toml", "[project]\nname = \"shop\"\nroot = \".\"\n\n[roots]\ndirs = [\"app/\"]\n");
    let binfake = raiz.join("bin");
    let (_e, _log_o) = agente_falso(&binfake, "opencode");
    let dirs = vec![binfake.clone(), bin_real()];
    let cfg_dir = raiz.join("home/.config/opencode");
    fs::create_dir_all(&cfg_dir).unwrap();
    let ilegible = cfg_dir.join("opencode.jsonc");
    fs::write(&ilegible, "{ esto no es json [[[\n").unwrap();
    let antes = fs::read(&ilegible).unwrap();

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 1, "ilegible es un fallo: {out} {err}");
    assert_eq!(fs::read(&ilegible).unwrap(), antes, "el archivo quedó intacto");
    assert!(out.contains("could not be read as JSON"), "{out}");
    assert!(
        out.contains(&en_json(&bin())),
        "el bloque para pegar nombra a este binario: {out}"
    );
}

#[test]
fn json_con_yes_aplica_y_reporta() {
    let (_guarda, raiz, proyecto) = escenario("json-yes");
    let binfake = raiz.join("bin");
    let (_e, _log_c) = agente_falso(&binfake, "claude");
    let dirs = vec![binfake.clone(), bin_real()];

    let (code, out, err) =
        ejecutar(&raiz, &proyecto, &["setup", "--yes", "--json"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    let v = json_de(&out);
    assert_eq!(v["applied"], true, "{v}");
    assert_eq!(v["nothing_written"], false, "{v}");
    assert_eq!(v["nothing_to_do"], false, "{v}");
    assert!(proyecto.join("mcview.toml").is_file(), "{v}");
    let resultados = v["results"].as_array().unwrap();
    assert!(
        resultados
            .iter()
            .any(|r| r["area"] == "project" && r["status"] == "ok"),
        "{resultados:?}"
    );
    let raices: Vec<&str> = v["roots"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r.as_str())
        .collect();
    assert!(raices.contains(&"app/main.py:create_app"), "{raices:?}");
    assert!(
        v["first_answer"]["symbols"].as_u64().unwrap_or(0) >= 1,
        "{v}"
    );
}

/// El README registra `mcview -- mcview --mcp`, sin ruta: si el `mcview` del
/// `PATH` es este binario, ya está hecho y no es «otro binario».
#[test]
fn registrado_como_en_el_readme_ya_esta_hecho() {
    let (_guarda, raiz, proyecto) = escenario("readme");
    let binfake = raiz.join("bin");
    let (estado, log) = agente_falso(&binfake, "claude");
    agente_falso(&binfake, "opencode");
    fs::write(&estado, "mcview\n").unwrap();
    let config = raiz.join("home/.config/opencode/opencode.json");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    let entrada = r#"{"mcp":{"servers":{"mcview":{"type":"local","command":["mcview","--mcp"]}}}}"#;
    fs::write(&config, entrada).unwrap();

    let dirs = vec![binfake.clone(), bin_real()];
    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &dirs);
    assert_eq!(code, 0, "{out} {err}");
    assert_eq!(out.matches("MCP server already registered with").count(), 2, "{out}");
    assert!(!log.exists(), "sin mcp add: {out}");
    assert_eq!(fs::read_to_string(&config).unwrap(), entrada);

    // Si el del PATH es otro, el registro sí apunta a otro binario.
    agente_falso(&binfake, "mcview");
    let (code, out, _err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &[binfake]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("points to mcview, not this binary"), "{out}");
}

/// Con la copia vieja de Codex intacta el aviso no puede mandar a
/// `mcview skill --remove codex`: ese comando borra las dos.
#[test]
fn codex_con_copia_vieja_intacta_no_sugiere_borrar_ambas() {
    let (_guarda, raiz, proyecto) = escenario("codex-intacta");
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "codex");
    let (code, _out, err) = ejecutar(&raiz, &proyecto, &["skill", "--setup", "codex"], &[]);
    assert_eq!(code, 0, "{err}");
    copiar_dir(
        &raiz.join("home/.agents/skills/mcview"),
        &raiz.join("home/.codex/skills/mcview"),
    );
    let (_code, out, _err) =
        ejecutar(&raiz, &proyecto, &["setup", "--dry-run"], &[binfake, bin_real()]);
    assert!(out.contains("Delete the old folder"), "{out}");
    assert!(!out.contains("--remove codex"), "{out}");
}

/// `doctor` comparte la detección con `setup`, pero no ejecuta a ningún
/// agente: la consulta del registro MCP es solo de `setup`.
#[test]
fn doctor_no_ejecuta_a_los_agentes_y_setup_si() {
    let (_guarda, raiz, proyecto) = escenario("doctor-no-ejecuta");
    let binfake = raiz.join("bin");
    fs::create_dir_all(&binfake).unwrap();
    let marca = raiz.join("ejecutado");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let ruta = binfake.join("claude");
        fs::write(&ruta, format!("#!/bin/sh\necho x > \"{}\"\n", marca.display())).unwrap();
        fs::set_permissions(&ruta, fs::Permissions::from_mode(0o755)).unwrap();
    }
    #[cfg(not(unix))]
    fs::write(
        binfake.join("claude.cmd"),
        format!("@echo off\r\necho x > \"{}\"\r\n", marca.display()),
    )
    .unwrap();
    let dirs = vec![binfake, bin_real()];

    let (_code, out, err) = ejecutar(&raiz, &proyecto, &["doctor"], &dirs);
    assert!(out.contains("Claude Code"), "lo detecta: {out} {err}");
    assert!(!marca.exists(), "doctor ejecutó al agente: {out}");
    ejecutar(&raiz, &proyecto, &["setup", "--dry-run"], &dirs);
    assert!(marca.exists(), "setup sí consulta");
}
