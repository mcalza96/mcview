//! Candados de T-ONB-13 (`mcview doctor`): solo lee, una línea por
//! revisión con el comando que la arregla, `--json`, y sale con 1 si hay
//! problemas. Reusa la detección de `setup`: proyecto, agentes en el
//! `PATH` (agentes falsos; en Windows, `.exe`/`.cmd`), copia de la skill y
//! `mcview` en el `PATH`. Todo contra carpetas temporales y un HOME
//! aislado: ningún caso toca la configuración real ni escribe archivos.

mod common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Corre el binario con HOME aislado bajo `raiz`, sin las variables de cada
/// agente (los destinos salen de HOME), stdin en `/dev/null` y el `PATH`
/// reducido a `path_dirs`: así ningún agente real de esta máquina aparece.
fn ejecutar(
    raiz: &Path,
    cwd: &Path,
    args: &[&str],
    path_dirs: &[PathBuf],
) -> (i32, String, String) {
    let home = raiz.join("home");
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

/// Un ejecutable falso en `dir`: ejecutable de verdad en Unix; en Windows,
/// el archivo con la extensión que npm dejaría (`codex` va como `.cmd` y el
/// resto como `.exe`).
fn agente_falso(dir: &Path, nombre: &str) {
    fs::create_dir_all(dir).unwrap();
    #[cfg(unix)]
    {
        let ruta = dir.join(nombre);
        fs::write(&ruta, "#!/bin/sh\nexit 0\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&ruta, fs::Permissions::from_mode(0o755)).unwrap();
    }
    #[cfg(windows)]
    {
        let ext = if nombre == "codex" { ".cmd" } else { ".exe" };
        fs::write(dir.join(format!("{nombre}{ext}")), b"").unwrap();
    }
    #[cfg(not(any(unix, windows)))]
    {
        fs::write(dir.join(nombre), b"").unwrap();
    }
}

fn json_de(s: &str) -> serde_json::Value {
    serde_json::from_str(s).unwrap_or_else(|_| panic!("no es JSON: {s}"))
}

/// Raíz temporal con HOME y proyecto; el proyecto es una raíz git mínima
/// (carpeta `.git`), sin `mcview.toml` salvo que el caso lo escriba.
fn escenario(nombre: &str) -> (Dir, PathBuf, PathBuf) {
    let guarda = fixture(&format!("doctor-onb13-{nombre}"));
    let raiz = guarda.0.clone();
    let home = raiz.join("home");
    let proyecto = raiz.join("proyecto");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(proyecto.join(".git")).unwrap();
    (guarda, raiz, proyecto)
}

fn revision(v: &serde_json::Value, area: &str) -> Option<serde_json::Value> {
    v["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["area"] == area)
        .cloned()
}

/// Las rutas relativas (con `/`) de todo archivo bajo `dir`, ordenadas: la
/// foto del antes/después que prueba que `doctor` no escribió nada.
fn lista_archivos(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut pila: Vec<PathBuf> = vec![dir.to_path_buf()];
    while let Some(d) = pila.pop() {
        let Ok(entradas) = fs::read_dir(&d) else {
            continue;
        };
        for e in entradas.flatten() {
            let p = e.path();
            if p.is_dir() {
                pila.push(p);
            } else {
                let rel = p.strip_prefix(dir).unwrap_or(&p);
                out.push(
                    rel.to_string_lossy().replace('\\', "/"),
                );
            }
        }
    }
    out.sort();
    out
}

fn mcp_json(comando: &str) -> String {
    serde_json::json!({"mcpServers": {"mcview": {"command": comando, "args": ["--mcp"]}}})
        .to_string()
}

/// Un equipo sano: proyecto configurado con un `mcview.toml` legible,
/// `mcview` y `claude` falsos en el `PATH`, la skill de claude instalada e
/// intacta y su servidor MCP registrado. Devuelve la raíz, el proyecto y el `bin/` falso.
fn equipo_sano(nombre: &str) -> (PathBuf, PathBuf, PathBuf, Dir) {
    let (guarda, raiz, proyecto) = escenario(nombre);
    write(&proyecto, "mcview.toml", "[project]\nroot = \".\"\n");
    write(&proyecto, "pyproject.toml", "[project]\nname = \"x\"\n");
    let (code, _out, err) = ejecutar(&raiz, &proyecto, &["skill", "--setup", "claude"], &[]);
    assert_eq!(code, 0, "la skill se instala: {err}");
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "claude");
    agente_falso(&binfake, "mcview");
    write(&raiz, "home/.claude.json", &mcp_json("mcview"));
    (raiz, proyecto, binfake, guarda)
}

#[test]
fn equipo_sano_sale_0_una_linea_por_revision_y_no_escribe() {
    let (raiz, proyecto, binfake, _guarda) = equipo_sano("sano");
    let home = raiz.join("home");
    let antes_proy = lista_archivos(&proyecto);
    let antes_home = lista_archivos(&home);

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["doctor"], &[binfake.clone()]);
    assert_eq!(code, 0, "sin problemas sale 0: {out} {err}");
    for esperado in [
        "ok",
        "project",
        "mcview.toml at",
        "PATH",
        "mcview found at",
        "Claude Code",
        "skill installed at",
        "doctor: no problems found",
    ] {
        assert!(out.contains(esperado), "falta {esperado:?}: {out}");
    }
    // Una línea por revisión: seis revisiones y ninguna línea `problem`.
    let lineas: Vec<&str> = out.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(lineas.len(), 8, "encabezado, seis revisiones y cierre: {out:?}");
    assert!(lineas.iter().all(|l| !l.starts_with("problem")), "{out}");

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["doctor", "--json"], &[binfake]);
    assert_eq!(code, 0, "{err}");
    let v = json_de(&out);
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["problems"], 0, "{v}");
    assert_eq!(v["nothing_written"], true, "{v}");
    assert_eq!(v["checks"].as_array().unwrap().len(), 6, "{v}");
    for area in ["project", "PATH", "Claude Code", "Claude Code MCP"] {
        let c = revision(&v, area).expect("revisión presente");
        assert_eq!(c["status"], "ok", "{c}");
        assert!(c["fix"].is_null(), "{c}");
    }

    // Doctor solo lee: ni el proyecto ni el HOME cambiaron.
    assert_eq!(lista_archivos(&proyecto), antes_proy);
    assert_eq!(lista_archivos(&home), antes_home);
    assert!(!proyecto.join(".mcview").exists(), "sin índice creado");
}

#[test]
fn cuatro_problemas_distintos_salen_1_con_su_arreglo() {
    let (_guarda, raiz, proyecto) = escenario("tres");
    write(&proyecto, "pyproject.toml", "[project]\nname = \"x\"\n");
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "claude");
    // Sin `mcview.toml`, sin skill ni MCP de claude y sin `mcview` en el PATH.
    let home = raiz.join("home");
    let antes_proy = lista_archivos(&proyecto);
    let antes_home = lista_archivos(&home);

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["doctor"], &[binfake.clone()]);
    assert_eq!(code, 1, "con problemas sale 1: {out} {err}");
    let de_problema: Vec<&str> = out
        .lines()
        .filter(|l| l.starts_with("problem"))
        .collect();
    assert_eq!(de_problema.len(), 4, "una línea por problema: {out}");
    for esperado in [
        "no mcview.toml at",
        "fix: cd ",
        "mcview --init",
        "mcview not on PATH",
        "fix: add ",
        "to PATH",
        "no skill copy at",
        "fix: mcview skill --setup claude",
        "server not registered",
        "fix: claude mcp add -s user mcview -- ",
        "doctor: 4 problems found",
    ] {
        assert!(out.contains(esperado), "falta {esperado:?}: {out}");
    }

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["doctor", "--json"], &[binfake]);
    assert_eq!(code, 1, "{err}");
    let v = json_de(&out);
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["problems"], 4, "{v}");
    let proyecto_rev = revision(&v, "project").expect("revisión de proyecto");
    assert_eq!(proyecto_rev["status"], "problem", "{proyecto_rev}");
    assert!(
        proyecto_rev["fix"].as_str().unwrap().contains("mcview --init"),
        "{proyecto_rev}"
    );
    let path_rev = revision(&v, "PATH").expect("revisión de PATH");
    assert_eq!(path_rev["status"], "problem", "{path_rev}");
    assert!(
        path_rev["fix"].as_str().unwrap().contains("to PATH"),
        "{path_rev}"
    );
    let claude = revision(&v, "Claude Code").expect("revisión de Claude");
    assert_eq!(claude["status"], "problem", "{claude}");
    assert_eq!(
        claude["fix"].as_str().unwrap(),
        "mcview skill --setup claude",
        "{claude}"
    );

    // Nada de lo que falta se creó al diagnosticar.
    assert_eq!(lista_archivos(&proyecto), antes_proy);
    assert_eq!(lista_archivos(&home), antes_home);
    assert!(!proyecto.join("mcview.toml").exists(), "sin mcview.toml");
    assert!(
        !home.join(".claude/skills/mcview").exists(),
        "sin skill instalada"
    );
}

#[test]
fn toml_que_no_se_lee_es_problema_con_su_arreglo() {
    let (_guarda, raiz, proyecto) = escenario("toml-roto");
    write(&proyecto, "mcview.toml", "esto no es = [\n");
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "mcview");

    let (code, out, err) =
        ejecutar(&raiz, &proyecto, &["doctor", "--json"], &[binfake]);
    assert_eq!(code, 1, "{err}");
    let v = json_de(&out);
    assert_eq!(v["problems"], 1, "{v}");
    let c = revision(&v, "project").expect("revisión de proyecto");
    assert_eq!(c["status"], "problem", "{c}");
    assert!(
        c["detail"].as_str().unwrap().contains("does not parse"),
        "{c}"
    );
    assert!(
        c["fix"].as_str().unwrap().contains("mcview --init --force"),
        "{c}"
    );

    // En texto sigue siendo una sola línea por revisión.
    let binfake = raiz.join("bin");
    let (code, out, err) = ejecutar(&raiz, &proyecto, &["doctor"], &[binfake]);
    assert_eq!(code, 1, "{err}");
    let de_problema: Vec<&str> = out
        .lines()
        .filter(|l| l.starts_with("problem"))
        .collect();
    assert_eq!(de_problema.len(), 1, "una sola línea de problema: {out}");
}

#[test]
fn skill_no_intacta_sugiere_force_en_el_arreglo() {
    let (raiz, proyecto, binfake, _guarda) = equipo_sano("no-intacta");
    let copia = raiz.join("home/.claude/skills/mcview/SKILL.md");
    fs::write(&copia, "editada a mano\n").unwrap();

    let (code, out, err) =
        ejecutar(&raiz, &proyecto, &["doctor", "--json"], &[binfake]);
    assert_eq!(code, 1, "{err}");
    let v = json_de(&out);
    assert_eq!(v["problems"], 1, "{v}");
    let claude = revision(&v, "Claude Code").expect("revisión de Claude");
    assert_eq!(claude["status"], "problem", "{claude}");
    assert!(
        claude["detail"].as_str().unwrap().contains("not intact"),
        "{claude}"
    );
    assert_eq!(
        claude["fix"].as_str().unwrap(),
        "mcview skill --setup claude --force",
        "{claude}"
    );
}

#[test]
fn fuera_de_proyecto_omite_el_proyecto_y_revisa_la_maquina() {
    let raiz = fixture("doctor-onb13-fuera");
    fs::create_dir_all(raiz.join("home")).unwrap();
    let cwd = raiz.join("suelto");
    fs::create_dir_all(&cwd).unwrap();
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "mcview");

    let (code, out, err) =
        ejecutar(&raiz, &cwd, &["doctor", "--json"], &[binfake]);
    assert_eq!(code, 0, "fuera de proyecto no es un problema: {err}");
    let v = json_de(&out);
    let c = revision(&v, "project").expect("revisión de proyecto");
    assert_eq!(c["status"], "skip", "{c}");
    // Sin agentes en el PATH, no hay líneas de agentes: no usarlos no falla.
    assert!(revision(&v, "Claude Code").is_none(), "{v}");
    assert_eq!(revision(&v, "PATH").unwrap()["status"], "ok", "{v}");
}

#[test]
fn flag_desconocido_sale_2_con_el_uso() {
    let (_guarda, raiz, proyecto) = escenario("flag");
    let (code, _out, err) = ejecutar(&raiz, &proyecto, &["doctor", "--nope"], &[]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("unrecognized arguments: --nope"), "{err}");
    assert!(err.contains("usage: mcview doctor"), "{err}");

    let (code, out, _err) =
        ejecutar(&raiz, &proyecto, &["doctor", "--json", "--nope"], &[]);
    assert_eq!(code, 1, "con --json el error sale 1: {out}");
    let v = json_de(&out);
    assert!(
        v["error"].as_str().unwrap().contains("unrecognized arguments"),
        "{v}"
    );
}

#[test]
fn la_ayuda_nombra_doctor() {
    let dir = fixture("doctor-onb13-ayuda");
    let (code, out, err) = run(&dir, &["--help"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("mcview doctor"), "la ayuda nombra el comando: {out}");
}

/// El estado, el detalle y el arreglo de la línea MCP de `area` con `archivos`
/// (rutas relativas a la raíz temporal) puestos sobre un equipo con `agente`.
fn mcp_de(nombre: &str, agente: &str, area: &str, archivos: &[(&str, &str)]) -> [String; 3] {
    let (_guarda, raiz, proyecto) = escenario(nombre);
    let binfake = raiz.join("bin");
    agente_falso(&binfake, agente);
    agente_falso(&binfake, "mcview");
    for (ruta, texto) in archivos {
        write(&raiz, ruta, texto);
    }
    let (_code, out, err) = ejecutar(&raiz, &proyecto, &["doctor", "--json"], &[binfake]);
    let c = revision(&json_de(&out), area).unwrap_or_else(|| panic!("sin {area}: {out} {err}"));
    ["status", "detail", "fix"].map(|k| c[k].as_str().unwrap_or("").to_owned())
}

#[test]
fn el_mcp_se_lee_de_la_config_de_cada_agente() {
    let codex = "[mcp_servers.mcview]\ncommand = \"mcview\"\nargs = [\"--mcp\"]\n";
    let opencode = "{ // nota\n \"mcp\": {\"mcview\": {\"command\": [\"mcview\", \"--mcp\"],}}}\n";
    let claude = mcp_json("mcview");
    for (nombre, agente, area, ruta, texto) in [
        ("mcp-claude", "claude", "Claude Code MCP", "home/.claude.json", claude.as_str()),
        ("mcp-claude-repo", "claude", "Claude Code MCP", "proyecto/.mcp.json", &claude),
        ("mcp-opencode", "opencode", "opencode MCP", "home/.config/opencode/opencode.jsonc", opencode),
        ("mcp-opencode-repo", "opencode", "opencode MCP", "proyecto/opencode.json", opencode),
        ("mcp-codex", "codex", "Codex MCP", "home/.codex/config.toml", codex),
    ] {
        let [estado, detalle, _] = mcp_de(nombre, agente, area, &[(ruta, texto)]);
        assert_eq!(estado, "ok", "{nombre}: {detalle}");
        // El mismo equipo sin ese archivo: falta, y el arreglo es del agente.
        let [estado, detalle, fix] = mcp_de(&format!("{nombre}-no"), agente, area, &[]);
        assert_eq!(estado, "problem", "{nombre}: {detalle}");
        assert!(fix.starts_with(&format!("{agente} mcp add ")), "{fix}");
    }
}

/// La entrada vigente de opencode sin `codemode` (T-ONB-16): doctor lo
/// dice con la línea y el archivo, pero sigue `ok` (es un consejo). Con
/// `codemode: true` no se comenta (elección de la persona) y la forma
/// anterior `mcp.mcview` tampoco lleva el consejo.
#[test]
fn el_mcp_de_opencode_sin_codemode_es_consejo_ok() {
    let sin_codemode = "{\"mcp\":{\"servers\":{\"mcview\":{\"type\":\"local\",\"command\":[\"mcview\",\"--mcp\"]}}}}";
    let con_true = "{\"mcp\":{\"servers\":{\"mcview\":{\"type\":\"local\",\"command\":[\"mcview\",\"--mcp\"],\"codemode\":true}}}}";
    let heredada = "{\"mcp\":{\"mcview\":{\"command\":[\"mcview\",\"--mcp\"]}}}";

    let [estado, detalle, fix] = mcp_de(
        "mcp-opencode-codemode",
        "opencode",
        "opencode MCP",
        &[("home/.config/opencode/opencode.json", sin_codemode)],
    );
    assert_eq!(estado, "ok", "{detalle}");
    assert!(detalle.contains("\"codemode\": false"), "{detalle}");
    assert!(
        detalle.replace('\\', "/").contains("opencode.json"),
        "nombra el archivo: {detalle}"
    );
    assert!(fix.is_empty(), "sin arreglo de problema: {fix}");

    let [estado, detalle, _] = mcp_de(
        "mcp-opencode-codemode-true",
        "opencode",
        "opencode MCP",
        &[("home/.config/opencode/opencode.json", con_true)],
    );
    assert_eq!(estado, "ok", "{detalle}");
    assert!(!detalle.contains("codemode"), "con true no se comenta: {detalle}");

    let [estado, detalle, _] = mcp_de(
        "mcp-opencode-codemode-heredada",
        "opencode",
        "opencode MCP",
        &[("home/.config/opencode/opencode.json", heredada)],
    );
    assert_eq!(estado, "ok", "{detalle}");
    assert!(!detalle.contains("codemode"), "la forma vieja no lleva consejo: {detalle}");
}

/// El consejo no cambia el código de salida: con todo lo demás sano y la
/// entrada de opencode sin `codemode`, doctor sale 0 y sin problemas.
#[test]
fn opencode_sin_codemode_no_cambia_el_codigo_de_salida() {
    let (_guarda, raiz, proyecto) = escenario("opencode-codemode-salud");
    write(&proyecto, "mcview.toml", "[project]\nroot = \".\"\n");
    write(&proyecto, "pyproject.toml", "[project]\nname = \"x\"\n");
    let (code, _out, err) = ejecutar(&raiz, &proyecto, &["skill", "--setup", "opencode"], &[]);
    assert_eq!(code, 0, "la skill se instala: {err}");
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "opencode");
    agente_falso(&binfake, "mcview");
    write(
        &raiz,
        "home/.config/opencode/opencode.json",
        "{\"mcp\":{\"servers\":{\"mcview\":{\"type\":\"local\",\"command\":[\"mcview\",\"--mcp\"]}}}}",
    );

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["doctor", "--json"], &[binfake]);
    assert_eq!(code, 0, "el consejo no es problema: {out} {err}");
    let v = json_de(&out);
    assert_eq!(v["problems"], 0, "{v}");
    let c = revision(&v, "opencode MCP").expect("revisión de opencode");
    assert_eq!(c["status"], "ok", "{c}");
    assert!(
        c["detail"].as_str().unwrap().contains("codemode"),
        "{c}"
    );
}

/// Un registro que corre otro programa no pasa por bueno: es el caso del
/// servidor antiguo de Python. El del proyecto manda sobre el personal.
#[test]
fn el_mcp_que_corre_otro_programa_es_problema() {
    let claude = |c: &str| mcp_json(c);
    let [estado, detalle, fix] = mcp_de(
        "mcp-otro",
        "claude",
        "Claude Code MCP",
        &[
            ("home/.claude.json", &claude("mcview")),
            ("proyecto/.mcp.json", &claude("python3")),
        ],
    );
    assert_eq!(estado, "problem", "{detalle}");
    assert!(detalle.contains("python3") && detalle.contains(".mcp.json"), "{detalle}");
    assert!(fix.contains("--mcp"), "{fix}");
}

/// `claude mcp add` sin `-s` deja el servidor en la entrada del proyecto.
#[test]
fn el_mcp_local_de_claude_vale_solo_en_su_proyecto() {
    let (_guarda, raiz, proyecto) = escenario("mcp-local");
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "claude");
    agente_falso(&binfake, "mcview");
    let mut proyectos = serde_json::Map::new();
    proyectos.insert(
        proyecto.display().to_string(),
        json_de(&mcp_json("mcview")),
    );
    let config = serde_json::json!({ "projects": proyectos }).to_string();
    write(&raiz, "home/.claude.json", &config);
    let otro = raiz.join("otro");
    fs::create_dir_all(otro.join(".git")).unwrap();
    for (cwd, esperado) in [(&proyecto, "ok"), (&otro, "problem")] {
        let (_c, out, _e) = ejecutar(&raiz, cwd, &["doctor", "--json"], &[binfake.clone()]);
        let c = revision(&json_de(&out), "Claude Code MCP").expect("línea MCP");
        assert_eq!(c["status"], esperado, "{c}");
    }
}

#[test]
fn el_mcp_que_no_se_puede_saber_no_se_da_por_bueno() {
    let [estado, detalle, _] = mcp_de(
        "mcp-roto",
        "claude",
        "Claude Code MCP",
        &[("home/.claude.json", "{roto")],
    );
    assert_eq!(estado, "problem", "{detalle}");
    assert!(detalle.contains(".claude.json"), "{detalle}");
    let [estado, detalle, _] = mcp_de("mcp-grok", "grok", "Grok MCP", &[]);
    assert_eq!(estado, "skip", "{detalle}");
}

/// El bloque de reglas tal cual lo imprime `setup --dry-run --json`: para
/// escribir un `AGENTS.md`/`CLAUDE.md` ya correcto sin duplicar el texto.
fn bloque_agents_md(raiz: &Path, proyecto: &Path) -> String {
    let (code, out, err) = ejecutar(raiz, proyecto, &["setup", "--dry-run", "--json"], &[]);
    assert_eq!(code, 0, "el plan de setup corre: {err} {out}");
    json_de(&out)["agents_md"]["block"]
        .as_str()
        .expect("el plan trae el bloque de AGENTS.md")
        .to_owned()
}

fn reglas_presentes(proyecto: &Path, bloque: &str) {
    write(proyecto, "AGENTS.md", bloque);
    write(proyecto, "CLAUDE.md", bloque);
}

/// Instala los hooks de `agente` en `rel_destino` (relativo a `raiz`) con el
/// bloque que imprime `mcview hook --setup <agente>`: el mismo texto que
/// `setup` fusionaría, sin ejecutar el instalador completo.
fn instalar_hooks(raiz: &Path, proyecto: &Path, agente: &str, rel_destino: &str) {
    let (code, out, err) = ejecutar(raiz, proyecto, &["hook", "--setup", agente], &[]);
    assert_eq!(code, 0, "hook --setup {agente}: {err}");
    let inicio = out.find('{').expect("el bloque trae JSON");
    let texto = &out[inicio..];
    let _: serde_json::Value =
        serde_json::from_str(texto.trim()).expect("el bloque es JSON válido");
    write(raiz, rel_destino, texto);
}

/// Lo mismo para el plugin entero de opencode (sin las dos líneas de
/// encabezado que imprime `hook --setup opencode`).
fn instalar_plugin_opencode(raiz: &Path, proyecto: &Path) {
    let (code, out, err) = ejecutar(raiz, proyecto, &["hook", "--setup", "opencode"], &[]);
    assert_eq!(code, 0, "hook --setup opencode: {err}");
    let corte = out
        .match_indices('\n')
        .nth(1)
        .expect("el encabezado tiene dos líneas")
        .0;
    write(
        raiz,
        "home/.config/opencode/plugin/mcview.js",
        &out[corte + 1..],
    );
}

/// Corre doctor en texto y en `--json` contra el mismo equipo, sin tocarlo.
fn doctor_texto_y_json(
    raiz: &Path,
    cwd: &Path,
    binfake: &Path,
) -> (i32, String, i32, serde_json::Value) {
    let (code, out, _err) = ejecutar(raiz, cwd, &["doctor"], &[binfake.to_path_buf()]);
    let (code_json, out_json, _err) = ejecutar(
        raiz,
        cwd,
        &["doctor", "--json"],
        &[binfake.to_path_buf()],
    );
    (code, out, code_json, json_de(&out_json))
}

fn lineas_con(out: &str, area: &str) -> Vec<String> {
    out.lines()
        .filter(|l| l.contains(area))
        .map(|l| l.to_owned())
        .collect()
}

/// Proyecto git configurado sin agentes montados (cada caso instala lo suyo).
fn proyecto_configurado(nombre: &str) -> (Dir, PathBuf, PathBuf) {
    let (guarda, raiz, proyecto) = escenario(nombre);
    write(&proyecto, "mcview.toml", "[project]\nroot = \".\"\n");
    write(&proyecto, "pyproject.toml", "[project]\nname = \"x\"\n");
    (guarda, raiz, proyecto)
}

fn instalar_skill(raiz: &Path, proyecto: &Path, agente: &str) {
    let (code, _out, err) = ejecutar(raiz, proyecto, &["skill", "--setup", agente], &[]);
    assert_eq!(code, 0, "la skill de {agente} se instala: {err}");
}

/// Doctor no ejecuta a ningún agente: preguntarle a su CLI podría arrancar
/// los servidores que declara el repo.
#[cfg(unix)]
#[test]
fn doctor_no_ejecuta_al_agente() {
    let (raiz, proyecto, binfake, _guarda) = equipo_sano("no-ejecuta");
    let marca = raiz.join("ejecutado");
    write(&binfake, "claude", &format!("#!/bin/sh\n: > '{}'\n", marca.display()));
    let (code, out, err) = ejecutar(&raiz, &proyecto, &["doctor"], &[binfake]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(!marca.exists(), "doctor corrió el agente");
}

/// T-RUST-19FV: sin hooks ni bloque de reglas, ambas líneas son `advice`
/// con `fix: mcview setup` —no cuentan como problema, no cambian el código
/// de salida y el cierre cuenta los dos consejos. En texto y en `--json`.
#[test]
fn hooks_y_reglas_ausentes_son_consejo_que_no_es_problema() {
    let (raiz, proyecto, binfake, _guarda) = equipo_sano("hooks-reglas-ausentes");
    let (code, out, code_json, v) = doctor_texto_y_json(&raiz, &proyecto, &binfake);
    assert_eq!(code, 0, "el consejo no sale 1: {out}");
    assert_eq!(code_json, 0, "{v}");
    assert!(out.contains("advice"), "{out}");
    assert!(out.contains("Claude Code hooks"), "{out}");
    assert!(out.contains("fix: mcview setup"), "{out}");
    assert!(
        out.contains("doctor: no problems found; 2 advice"),
        "el cierre cuenta los consejos: {out}"
    );
    let de_problema: Vec<&str> = out.lines().filter(|l| l.starts_with("problem")).collect();
    assert!(de_problema.is_empty(), "{out}");

    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["problems"], 0, "{v}");
    assert_eq!(v["advice"], 2, "{v}");
    let hooks = revision(&v, "Claude Code hooks").expect("revisión de hooks");
    assert_eq!(hooks["status"], "advice", "{hooks}");
    assert_eq!(hooks["fix"], "mcview setup", "{hooks}");
    assert!(
        hooks["detail"].as_str().unwrap().contains("settings.json"),
        "{hooks}"
    );
    let reglas = revision(&v, "agent rules").expect("revisión de reglas");
    assert_eq!(reglas["status"], "advice", "{reglas}");
    assert_eq!(reglas["fix"], "mcview setup", "{reglas}");
    let detalle = reglas["detail"].as_str().unwrap();
    assert!(detalle.contains("AGENTS.md"), "{reglas}");
    assert!(detalle.contains("CLAUDE.md"), "{reglas}");
}

/// Con los hooks instalados y el bloque ya presente, ambas líneas salen
/// `ok` y sin arreglo, en texto y en `--json`.
#[test]
fn hooks_instalados_y_reglas_presentes_salen_ok() {
    let (raiz, proyecto, binfake, _guarda) = equipo_sano("hooks-reglas-ok");
    instalar_hooks(&raiz, &proyecto, "claude", "home/.claude/settings.json");
    let bloque = bloque_agents_md(&raiz, &proyecto);
    reglas_presentes(&proyecto, &bloque);

    let (code, out, code_json, v) = doctor_texto_y_json(&raiz, &proyecto, &binfake);
    assert_eq!(code, 0, "{out}");
    assert_eq!(code_json, 0, "{v}");
    assert_eq!(v["problems"], 0, "{v}");
    assert_eq!(v["advice"], 0, "{v}");
    assert!(out.contains("hooks installed at"), "{out}");
    assert!(out.contains("mcview block already present in"), "{out}");
    assert!(!out.lines().any(|l| l.starts_with("advice")), "{out}");

    for area in ["Claude Code hooks", "agent rules"] {
        let c = revision(&v, area).expect("revisión presente");
        assert_eq!(c["status"], "ok", "{c}");
        assert!(c["fix"].is_null(), "{c}");
    }
    let reglas = revision(&v, "agent rules").unwrap();
    let detalle = reglas["detail"].as_str().unwrap();
    assert!(detalle.contains("AGENTS.md"), "{reglas}");
    assert!(detalle.contains("CLAUDE.md"), "{reglas}");
}

/// Un plugin distinto del de mcview también es `advice` (lo distinto cuenta
/// como el faltante), y el nuestro instalado sale `ok`.
#[test]
fn hooks_distintos_son_consejo_y_los_propios_ok() {
    let (_guarda, raiz, proyecto) = proyecto_configurado("hooks-distinto");
    instalar_skill(&raiz, &proyecto, "opencode");
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "opencode");
    agente_falso(&binfake, "mcview");
    write(
        &raiz,
        "home/.config/opencode/opencode.json",
        "{\"mcp\":{\"servers\":{\"mcview\":{\"type\":\"local\",\"command\":[\"mcview\",\"--mcp\"],\"codemode\":false}}}}",
    );
    let bloque = bloque_agents_md(&raiz, &proyecto);
    reglas_presentes(&proyecto, &bloque);
    write(
        &raiz,
        "home/.config/opencode/plugin/mcview.js",
        "// otro plugin\n",
    );

    let (code, out, code_json, v) = doctor_texto_y_json(&raiz, &proyecto, &binfake);
    assert_eq!(code, 0, "lo distinto es consejo, no problema: {out}");
    assert_eq!(code_json, 0, "{v}");
    assert_eq!(v["problems"], 0, "{v}");
    assert_eq!(v["advice"], 1, "{v}");
    let hooks = revision(&v, "opencode hooks").expect("revisión de hooks");
    assert_eq!(hooks["status"], "advice", "{hooks}");
    assert_eq!(hooks["fix"], "mcview setup", "{hooks}");
    assert!(
        hooks["detail"].as_str().unwrap().contains("different plugin"),
        "{hooks}"
    );
    assert!(out.contains("opencode hooks"), "{out}");

    instalar_plugin_opencode(&raiz, &proyecto);
    let (code, out, code_json, v) = doctor_texto_y_json(&raiz, &proyecto, &binfake);
    assert_eq!(code, 0, "{out}");
    assert_eq!(code_json, 0, "{v}");
    let hooks = revision(&v, "opencode hooks").expect("revisión de hooks");
    assert_eq!(hooks["status"], "ok", "{hooks}");
    assert!(hooks["fix"].is_null(), "{hooks}");
}

/// Un archivo de hooks que no se puede leer es `problem` (sale 1), no
/// `advice`: `setup` no lo toca, hay que arreglarlo a mano.
#[test]
fn hooks_que_no_se_pueden_leer_son_problema() {
    let (raiz, proyecto, binfake, _guarda) = equipo_sano("hooks-ilegible");
    write(&raiz, "home/.claude/settings.json", "{roto");
    let bloque = bloque_agents_md(&raiz, &proyecto);
    reglas_presentes(&proyecto, &bloque);

    let (code, out, code_json, v) = doctor_texto_y_json(&raiz, &proyecto, &binfake);
    assert_eq!(code, 1, "lo ilegible sí es problema: {out}");
    assert_eq!(code_json, 1, "{v}");
    assert_eq!(v["problems"], 1, "{v}");
    assert_eq!(v["advice"], 0, "{v}");
    let de_problema: Vec<&str> = out.lines().filter(|l| l.starts_with("problem")).collect();
    assert_eq!(de_problema.len(), 1, "{out}");
    assert!(de_problema[0].contains("Claude Code hooks"), "{out}");

    let hooks = revision(&v, "Claude Code hooks").expect("revisión de hooks");
    assert_eq!(hooks["status"], "problem", "{hooks}");
    assert!(
        hooks["detail"].as_str().unwrap().contains("cannot read"),
        "{hooks}"
    );
    assert!(
        hooks["detail"].as_str().unwrap().contains("settings.json"),
        "{hooks}"
    );
    assert!(
        hooks["fix"].as_str().unwrap().contains("by hand"),
        "{hooks}"
    );
}

/// Un `AGENTS.md` que no se puede leer (bytes que no son texto) es
/// `problem` en `agent rules`, aunque el `CLAUDE.md` esté correcto.
#[test]
fn reglas_que_no_se_pueden_leer_son_problema() {
    let (raiz, proyecto, binfake, _guarda) = equipo_sano("reglas-ilegible");
    instalar_hooks(&raiz, &proyecto, "claude", "home/.claude/settings.json");
    let bloque = bloque_agents_md(&raiz, &proyecto);
    write(&proyecto, "CLAUDE.md", &bloque);
    fs::write(proyecto.join("AGENTS.md"), [0xff_u8, 0xfe, 0xfd]).unwrap();

    let (code, out, code_json, v) = doctor_texto_y_json(&raiz, &proyecto, &binfake);
    assert_eq!(code, 1, "lo ilegible sí es problema: {out}");
    assert_eq!(code_json, 1, "{v}");
    assert_eq!(v["problems"], 1, "{v}");
    assert_eq!(v["advice"], 0, "{v}");
    let lineas = lineas_con(&out, "agent rules");
    assert_eq!(lineas.len(), 1, "{out}");
    assert!(lineas[0].starts_with("problem"), "{out}");

    let reglas = revision(&v, "agent rules").expect("revisión de reglas");
    assert_eq!(reglas["status"], "problem", "{reglas}");
    let detalle = reglas["detail"].as_str().unwrap();
    assert!(detalle.contains("AGENTS.md"), "{reglas}");
    assert!(detalle.contains("could not be read"), "{reglas}");
    assert!(
        reglas["fix"].as_str().unwrap().contains("by hand"),
        "{reglas}"
    );
}

/// Bloque desactualizado en un archivo y sin bloque en el otro: un solo
/// `advice` de `agent rules` que nombra a los dos.
#[test]
fn reglas_desactualizadas_o_sin_bloque_son_consejo() {
    let (raiz, proyecto, binfake, _guarda) = equipo_sano("reglas-distinguidas");
    instalar_hooks(&raiz, &proyecto, "claude", "home/.claude/settings.json");
    write(
        &proyecto,
        "AGENTS.md",
        "<!-- mcview:start -->\ntexto viejo\n<!-- mcview:end -->\n",
    );
    write(&proyecto, "CLAUDE.md", "# Claude\n");

    let (code, out, code_json, v) = doctor_texto_y_json(&raiz, &proyecto, &binfake);
    assert_eq!(code, 0, "{out}");
    assert_eq!(code_json, 0, "{v}");
    assert_eq!(v["problems"], 0, "{v}");
    assert_eq!(v["advice"], 1, "{v}");
    assert!(out.contains("doctor: no problems found; 1 advice"), "{out}");

    let reglas = revision(&v, "agent rules").expect("revisión de reglas");
    assert_eq!(reglas["status"], "advice", "{reglas}");
    assert_eq!(reglas["fix"], "mcview setup", "{reglas}");
    let detalle = reglas["detail"].as_str().unwrap();
    assert!(detalle.contains("outdated"), "{reglas}");
    assert!(detalle.contains("no mcview block"), "{reglas}");
}

/// Codex instalado: la línea sale `ok` y recuerda que los hooks se aprueban
/// con `/hooks`, que doctor no puede saber si ya se hizo. Sin Claude Code,
/// `CLAUDE.md` no aparece en `agent rules`.
#[test]
fn codex_instalado_recuerda_aprobar_con_hooks() {
    let (_guarda, raiz, proyecto) = proyecto_configurado("codex-hooks");
    instalar_skill(&raiz, &proyecto, "codex");
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "codex");
    agente_falso(&binfake, "mcview");
    write(
        &raiz,
        "home/.codex/config.toml",
        "[mcp_servers.mcview]\ncommand = \"mcview\"\nargs = [\"--mcp\"]\n",
    );
    instalar_hooks(&raiz, &proyecto, "codex", "home/.codex/hooks.json");
    let bloque = bloque_agents_md(&raiz, &proyecto);
    write(&proyecto, "AGENTS.md", &bloque);

    let (code, out, code_json, v) = doctor_texto_y_json(&raiz, &proyecto, &binfake);
    assert_eq!(code, 0, "{out}");
    assert_eq!(code_json, 0, "{v}");
    assert_eq!(v["problems"], 0, "{v}");
    assert_eq!(v["advice"], 0, "{v}");

    let hooks = revision(&v, "Codex hooks").expect("revisión de hooks de Codex");
    assert_eq!(hooks["status"], "ok", "{hooks}");
    assert!(hooks["fix"].is_null(), "{hooks}");
    let detalle = hooks["detail"].as_str().unwrap();
    assert!(detalle.contains("/hooks"), "{hooks}");
    assert!(detalle.contains("cannot tell"), "{hooks}");
    let lineas = lineas_con(&out, "Codex hooks");
    assert_eq!(lineas.len(), 1, "{out}");
    assert!(lineas[0].contains("/hooks"), "{out}");

    let reglas = revision(&v, "agent rules").expect("revisión de reglas");
    assert_eq!(reglas["status"], "ok", "{reglas}");
    assert!(
        !reglas["detail"].as_str().unwrap().contains("CLAUDE.md"),
        "sin Claude Code no hay CLAUDE.md: {reglas}"
    );
}

/// Con los hooks de Claude Code instalados, los de Grok valen sin su archivo
/// propio; sin los de Claude, Grok vuelve a pedir los suyos (`advice`).
#[test]
fn grok_vale_con_los_hooks_de_claude_code() {
    let (_guarda, raiz, proyecto) = proyecto_configurado("grok-cubre");
    instalar_skill(&raiz, &proyecto, "claude");
    instalar_skill(&raiz, &proyecto, "grok");
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "claude");
    agente_falso(&binfake, "grok");
    agente_falso(&binfake, "mcview");
    write(&raiz, "home/.claude.json", &mcp_json("mcview"));
    instalar_hooks(&raiz, &proyecto, "claude", "home/.claude/settings.json");
    let bloque = bloque_agents_md(&raiz, &proyecto);
    reglas_presentes(&proyecto, &bloque);

    let (code, out, code_json, v) = doctor_texto_y_json(&raiz, &proyecto, &binfake);
    assert_eq!(code, 0, "{out}");
    assert_eq!(code_json, 0, "{v}");
    assert_eq!(v["problems"], 0, "{v}");
    assert_eq!(v["advice"], 0, "{v}");
    let grok = revision(&v, "Grok hooks").expect("revisión de hooks de Grok");
    assert_eq!(grok["status"], "ok", "{grok}");
    assert!(grok["fix"].is_null(), "{grok}");
    assert!(
        grok["detail"].as_str().unwrap().contains("Claude Code hooks"),
        "{grok}"
    );
    let claude = revision(&v, "Claude Code hooks").expect("revisión de Claude");
    assert_eq!(claude["status"], "ok", "{claude}");

    fs::remove_file(raiz.join("home/.claude/settings.json")).unwrap();
    let (code, out, code_json, v) = doctor_texto_y_json(&raiz, &proyecto, &binfake);
    assert_eq!(code, 0, "siguen siendo consejos: {out}");
    assert_eq!(code_json, 0, "{v}");
    assert_eq!(v["problems"], 0, "{v}");
    assert_eq!(v["advice"], 2, "{v}");
    let grok = revision(&v, "Grok hooks").expect("revisión de Grok sin Claude");
    assert_eq!(grok["status"], "advice", "{grok}");
    assert_eq!(grok["fix"], "mcview setup", "{grok}");
    let claude = revision(&v, "Claude Code hooks").expect("revisión de Claude");
    assert_eq!(claude["status"], "advice", "{claude}");
}

/// Fuera de un proyecto, `agent rules` se salta (`skip`): no es consejo ni
/// problema, y el resto de la máquina se revisa igual.
#[test]
fn fuera_de_proyecto_agent_rules_se_salta() {
    let raiz = fixture("doctor-onb13-fuera-reglas");
    fs::create_dir_all(raiz.join("home")).unwrap();
    let cwd = raiz.join("suelto");
    fs::create_dir_all(&cwd).unwrap();
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "mcview");

    let (code, out, code_json, v) = doctor_texto_y_json(&raiz, &cwd, &binfake);
    assert_eq!(code, 0, "{out}");
    assert_eq!(code_json, 0, "{v}");
    assert_eq!(v["problems"], 0, "{v}");
    assert_eq!(v["advice"], 0, "{v}");
    let lineas = lineas_con(&out, "agent rules");
    assert_eq!(lineas.len(), 1, "{out}");
    assert!(lineas[0].starts_with("skip"), "{out}");

    let reglas = revision(&v, "agent rules").expect("revisión de reglas");
    assert_eq!(reglas["status"], "skip", "{reglas}");
    assert!(
        reglas["detail"].as_str().unwrap().contains("not in a project"),
        "{reglas}"
    );
    assert!(reglas["fix"].is_null(), "{reglas}");
}

/// Trampa: con las revisiones nuevas, doctor sigue solo leyendo —ni crea
/// `.mcview`, ni escribe archivos, ni ejecuta al agente— en texto y `--json`.
#[test]
fn doctor_solo_lee_aunque_revisa_hooks_y_reglas() {
    let (raiz, proyecto, binfake, _guarda) = equipo_sano("solo-lee-hooks");
    instalar_hooks(&raiz, &proyecto, "claude", "home/.claude/settings.json");
    let marca = raiz.join("ejecutado");
    if cfg!(unix) {
        write(
            &binfake,
            "claude",
            &format!("#!/bin/sh\n: > '{}'\n", marca.display()),
        );
    }
    let home = raiz.join("home");
    let antes_proy = lista_archivos(&proyecto);
    let antes_home = lista_archivos(&home);

    let (code, out, code_json, v) = doctor_texto_y_json(&raiz, &proyecto, &binfake);
    assert_eq!(code, 0, "{out}");
    assert_eq!(code_json, 0, "{v}");
    assert!(revision(&v, "Claude Code hooks").is_some(), "{v}");
    assert!(revision(&v, "agent rules").is_some(), "{v}");
    assert_eq!(lista_archivos(&proyecto), antes_proy);
    assert_eq!(lista_archivos(&home), antes_home);
    assert!(!proyecto.join(".mcview").exists(), "sin índice creado");
    if cfg!(unix) {
        assert!(!marca.exists(), "doctor corrió el agente");
    }
}

/// Un `CLAUDE.md` que ya importa `AGENTS.md` no pide bloque propio: Claude
/// Code ya lee ese archivo.
#[test]
fn claude_que_importa_agents_no_pide_bloque_propio() {
    let (raiz, proyecto, binfake, _guarda) = equipo_sano("claude-importa");
    instalar_hooks(&raiz, &proyecto, "claude", "home/.claude/settings.json");
    let bloque = bloque_agents_md(&raiz, &proyecto);
    write(&proyecto, "AGENTS.md", &bloque);
    write(&proyecto, "CLAUDE.md", "# Claude\n\n@AGENTS.md\n");

    let (code, out, code_json, v) = doctor_texto_y_json(&raiz, &proyecto, &binfake);
    assert_eq!(code, 0, "{out}");
    assert_eq!(code_json, 0, "{v}");
    assert_eq!(v["advice"], 0, "{v}");
    let reglas = revision(&v, "agent rules").expect("revisión de reglas");
    assert_eq!(reglas["status"], "ok", "{reglas}");
    assert!(
        reglas["detail"].as_str().unwrap().contains("imports AGENTS.md"),
        "{reglas}"
    );
}

/// Un `CLAUDE.md` enlazado al `AGENTS.md` del proyecto tampoco pide bloque
/// propio (en Windows sin permiso para enlaces, el caso se salta y lo dice).
#[test]
fn claude_enlazado_a_agents_no_pide_bloque_propio() {
    let (raiz, proyecto, binfake, _guarda) = equipo_sano("claude-enlace");
    instalar_hooks(&raiz, &proyecto, "claude", "home/.claude/settings.json");
    let bloque = bloque_agents_md(&raiz, &proyecto);
    let agents = proyecto.join("AGENTS.md");
    write(&proyecto, "AGENTS.md", &bloque);
    if let Err(e) = enlace(&agents, &proyecto.join("CLAUDE.md")) {
        eprintln!("skipped: cannot create a symbolic link on this system ({e})");
        return;
    }

    let (code, out, code_json, v) = doctor_texto_y_json(&raiz, &proyecto, &binfake);
    assert_eq!(code, 0, "{out}");
    assert_eq!(code_json, 0, "{v}");
    assert_eq!(v["advice"], 0, "{v}");
    let reglas = revision(&v, "agent rules").expect("revisión de reglas");
    assert_eq!(reglas["status"], "ok", "{reglas}");
    assert!(
        reglas["detail"].as_str().unwrap().contains("link to AGENTS.md"),
        "{reglas}"
    );
}

#[test]
fn un_archivo_leido_a_medias_es_consejo_con_su_linea() {
    let (raiz, proyecto, binfake, _guarda) = equipo_sano("a-medias");
    write(&proyecto, "src/sano.py", "def uno():\n    return 1\n");
    write(&proyecto, "src/roto.py", "def dos():\n    return 2\n\n\ndef tres():\n    x = = 3\n");
    let (code, out, err) = ejecutar(&raiz, &proyecto, &["doctor", "--json"], &[binfake]);
    assert_eq!(code, 0, "un consejo no cambia la salida: {err}");
    let c = revision(&json_de(&out), "files").expect("la revisión de los archivos");
    assert_eq!(c["status"], "advice", "{c}");
    let detalle = c["detail"].as_str().unwrap();
    assert!(detalle.starts_with("1 file with"), "{detalle}");
    assert!(detalle.ends_with("src/roto.py:6"), "{detalle}");
}
