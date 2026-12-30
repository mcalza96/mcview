//! `mcview setup [--yes] [--dry-run] [--json] [--hooks]` (T-ONB-08/09/11;
//! `--remove` vive en `cmd_setup_remove`, T-ONB-12): detecta el
//! proyecto, los agentes instalados, si `mcview` está en el `PATH` y qué está
//! ya hecho, muestra el plan y —con una sola pregunta `Apply? [Y/n]`, o sin
//! ella con `--yes`— lo aplica: escribe el `mcview.toml` del proyecto, instala
//! o actualiza la skill de cada agente detectado y registra el servidor MCP
//! con la CLI del propio agente, con la ruta completa de este binario.
//!
//! - Proyecto: el ancestro más cercano con `mcview.toml` o, si no hay, la
//!   raíz git (ancestro con `.git`). Fuera de proyecto no hay paso de proyecto.
//!   Si esa raíz es a su vez el HOME, no se toma como proyecto sin preguntar:
//!   queda fuera del plan y se avisa.
//! - Agentes: se busca el ejecutable en el `PATH` (en Windows, con las
//!   extensiones de `PATHEXT`: un agente npm suele ser `.exe`/`.cmd`).
//! - La carpeta de la skill de cada agente es la de `cmd_skill::destino_en`
//!   (personal), con las variables del entorno ya aplicadas vía
//!   `EntornoAgentes`. Una copia intacta de otra versión se actualiza; una
//!   modificada a mano no se pisa. La copia vieja de Codex
//!   (`destino_legado_codex`) nunca se borra acá: si existe, se avisa.
//! - MCP: primero se comprueba el registro existente (con la CLI del agente;
//!   para opencode, leyendo su config —`mcp.servers.mcview`—, porque
//!   `opencode mcp list` necesita el servicio corriendo). «Ya existe» con este
//!   mismo binario cuenta como hecho; con otro, no se pisa: se imprime el
//!   bloque para pegar. Un archivo que no se puede interpretar no se toca.
//! - El `PATH` sí se edita (T-ONB-10, en `cmd_setup_path`): en Linux y
//!   macOS, una línea entre marcas en el perfil de la terminal en uso
//!   (`$SHELL`), con copia previa del perfil; `--no-path` lo salta y si el
//!   directorio ya está en el perfil no se agrega nada. Si el `mcview` del
//!   `PATH` es otro binario, se avisa y se registra este.
//! - El bloque de `AGENTS.md` entra por defecto (T-ONB-17, en
//!   `cmd_setup_agents_md`; `--no-agents-md` lo deja fuera y el plan lo
//!   dice): entre marcas en la raíz del proyecto, con el plan mostrando
//!   el archivo y el texto completo. Con Claude Code detectado, el
//!   mismo bloque va también en el `CLAUDE.md` de la raíz, salvo que
//!   ese archivo enlace al `AGENTS.md` del proyecto o ya lo importe con
//!   una línea `@AGENTS.md`; fuera de un proyecto no se escribe ninguno
//!   de los dos.
//! - Los hooks entran por defecto (actúan en cada sesión;
//!   `--no-hooks` los deja fuera y el plan lo dice): se fusionan en la
//!   configuración de cada agente detectado, con copia previa y sin
//!   tocar las ajenas; un archivo ilegible no se toca y se imprime el
//!   bloque para pegar. La lógica vive en `cmd_setup_hooks.rs`; acá solo
//!   se enchufa. Codex además pide aprobar los hooks nuevos con
//!   `/hooks`, y el plan y el resultado lo avisan.
//! - La decisión de salida es una función pura (`decidir`) que recibe si hay
//!   terminal, y la respuesta a la pregunta otra (`confirmar`), para probarlas
//!   sin una terminal real. Sin terminal y sin `--yes` se muestra el plan y se
//!   sale con 2, sin esperar (INFORME 4.4). La segunda vez, con todo hecho,
//!   dice que no hay nada que hacer.

use crate::cmd_common::json_for_display;
use crate::cmd_setup_agents_md::{EstadoAgentsMd, PlanAgentsMd};
use crate::cmd_setup_path::{asegurar_en_perfil, EstadoPath, PathPlan};
use crate::cmd_skill::{
    copia_intacta, destino_en, destino_legado_codex, hay_copia, home_dir, instalar, version,
    version_en, EntornoAgentes, Resultado, AGENTES,
};
use mcview_facts::sin_comentarios_jsonc;
use mcview_views::display_message;
use serde_json::{json, Value};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

const AYUDA: &str = "usage: mcview setup [--yes] [--dry-run] [--json] [--hooks] [--no-path] [--remove] [--agents-md] [--no-hooks] [--no-agents-md]\n\
     detect the project, the installed agents and whether mcview is on PATH,\n\
     show the plan and apply it after one confirmation (Apply? [Y/n]);\n\
     --yes applies without asking; --dry-run shows the plan and exits 0;\n\
     --json prints the plan (or the result, with --yes) as one object;\n\
     --hooks installs the agents' hooks, merged into each agent's config\n\
     with a backup (Codex hooks must be approved with /hooks); they are\n\
     included by default; --no-hooks leaves them out;\n\
     --no-path skips adding this binary's directory to your shell profile;\n\
     --agents-md also adds (or updates) the mcview block between markers in\n\
     the project's AGENTS.md, creating it if needed, and the same block in\n\
     the project's CLAUDE.md when Claude Code is detected (unless CLAUDE.md\n\
     is a link to AGENTS.md or imports it with a line @AGENTS.md); the block\n\
     is included by default; --no-agents-md leaves AGENTS.md and CLAUDE.md\n\
     untouched;\n\
     --remove removes only what setup added (the skill copies, the mcview MCP\n\
     server, the mcview hook entries, the PATH block, the AGENTS.md and\n\
     CLAUDE.md blocks and the .mcview index), keeping mcview.toml, the\n\
     backups and your own changes; it cannot be combined with --hooks or --no-path, nor with --agents-md. (--no-hooks and --no-agents-md are install options too.)\n\
     without a terminal and without --yes it shows the plan and exits 2.";

/// El nombre para mostrar de cada agente (el id es el del ejecutable).
pub(crate) fn nombre_agente(id: &str) -> &'static str {
    match id {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "opencode" => "opencode",
        "grok" => "Grok",
        _ => "agent",
    }
}

/// Un proyecto detectado: dónde está, si ya tiene `mcview.toml` y qué
/// manifiestos declara en su raíz.
pub(crate) struct Proyecto {
    pub(crate) root: PathBuf,
    pub(crate) configured: bool,
    pub(crate) languages: Vec<&'static str>,
}

/// La copia vieja de Codex (`$CODEX_HOME/skills/mcview`, defecto
/// `~/.codex/skills/mcview`): Codex la sigue leyendo, así que si convive con
/// la vigente la skill aparece dos veces.
pub(crate) struct Legado {
    pub(crate) dest: PathBuf,
    pub(crate) intacta: bool,
}

/// El estado del registro MCP `mcview` de un agente, tal como se alcanzó a
/// comprobar sin escribir nada.
#[derive(Clone)]
pub(crate) enum McpEstado {
    /// Ya registrado y apuntando a este binario.
    Registrado,
    /// Ya registrado y apuntando a este binario en la entrada vigente de
    /// opencode (`mcp.servers.mcview`), pero sin la clave `codemode`:
    /// opencode agrupa sus herramientas detrás de su buscador y el modelo
    /// no las ve. Setup no lo modifica; `doctor` lo aconseja (con la ruta
    /// del archivo) sin que cuente como problema.
    RegistradoSinCodemode(PathBuf),
    /// Sin registro (la comprobación respondió que no existe).
    Ausente,
    /// Registrado, pero apuntando a otro comando.
    Otro(String),
    /// No se sabe: la consulta a la CLI del agente falló, no respondió con un
    /// registro o no se pidió (`doctor`):
    /// al aplicar se intenta registrar igual.
    ConsultaFallida,
    /// La config del agente existe pero no se puede interpretar como JSON:
    /// no se toca y se imprime el bloque para pegar.
    ConfigIlegible(String),
}

impl McpEstado {
    fn etiqueta(&self) -> &'static str {
        match self {
            McpEstado::Registrado | McpEstado::RegistradoSinCodemode(_) => "registered",
            McpEstado::Ausente => "absent",
            McpEstado::Otro(_) => "other-binary",
            McpEstado::ConsultaFallida => "unverified",
            McpEstado::ConfigIlegible(_) => "unparseable",
        }
    }
}

/// Un agente detectado y el estado de su copia personal de la skill:
/// `absent`, `intact` (calza con su manifiesto), `present` (hay copia, no
/// verificada intacta) o `unknown` (sin HOME no hay destino que mirar).
pub(crate) struct AgenteDet {
    pub(crate) id: &'static str,
    pub(crate) found: bool,
    pub(crate) path: Option<PathBuf>,
    pub(crate) skill_dest: Option<PathBuf>,
    pub(crate) skill: &'static str,
    pub(crate) skill_version: Option<String>,
    pub(crate) mcp: McpEstado,
    pub(crate) hooks: crate::cmd_setup_hooks::HooksAgente,
    pub(crate) legacy: Option<Legado>,
}

/// Un paso del plan.
pub(crate) struct Paso {
    pub(crate) area: String,
    pub(crate) action: String,
    pub(crate) done: bool,
}

pub(crate) struct Plan {
    pub(crate) project: Option<Proyecto>,
    /// La raíz candidata era el propio HOME: fuera del plan, con aviso.
    pub(crate) hogar: Option<PathBuf>,
    pub(crate) agents: Vec<AgenteDet>,
    /// Entran los hooks: por defecto sí (`--no-hooks` los deja fuera y
    /// no cuentan para «nada que hacer»).
    pub(crate) hooks: bool,
    /// Entra el bloque de `AGENTS.md` (y el de `CLAUDE.md` con Claude
    /// Code detectado): por defecto sí (`--no-agents-md` lo deja fuera
    /// y no cuenta para «nada que hacer»).
    pub(crate) agents_md: bool,
    /// El estado del `AGENTS.md` de la raíz (se lee siempre, también
    /// para que `--remove` sepa qué hay que quitar).
    pub(crate) agents_md_plan: PlanAgentsMd,
    /// El estado del `CLAUDE.md` de la raíz (T-RUST-19FU): se lee
    /// siempre que hay proyecto, también para `--remove`.
    pub(crate) claude_md_plan: PlanAgentsMd,
    pub(crate) mcview_on_path: bool,
    pub(crate) mcview_path: Option<PathBuf>,
    /// El paso `PATH` en Linux/macOS (T-ONB-10): perfil de la terminal en
    /// uso y si el directorio del ejecutable ya está ahí, falta, se omitió
    /// con `--no-path` o no aplica.
    pub(crate) path_plan: PathPlan,
    /// El directorio de config de opencode (`dir_config_opencode`):
    /// al registrar recién el servidor, ahí vive el archivo que lleva
    /// `codemode: false` (T-ONB-16). Sin HOME no hay directorio.
    pub(crate) dir_opencode: Option<PathBuf>,
    pub(crate) exe: PathBuf,
    pub(crate) exe_dir: PathBuf,
    pub(crate) steps: Vec<Paso>,
    pub(crate) warnings: Vec<String>,
}

/// Lo que hay que hacer: mostrar el plan y salir con un código (y la nota de
/// cierre), o aplicar —con pregunta si hay terminal y no se pidió `--yes`.
/// `--json` nunca pregunta: sin `--yes` muestra el plan.
#[derive(Debug)]
enum Destino {
    Plan(i32, &'static str),
    Aplicar { preguntar: bool },
}

fn decidir(terminal: bool, dry_run: bool, yes: bool, json: bool) -> Destino {
    let sin_terminal = "Nothing was written: no terminal to confirm. \
                        Re-run with --yes to apply the plan.";
    if dry_run {
        Destino::Plan(0, "Dry run: nothing was written.")
    } else if yes {
        Destino::Aplicar { preguntar: false }
    } else if json {
        if terminal {
            Destino::Plan(
                0,
                "Nothing was written: --json shows the plan; add --yes to apply it.",
            )
        } else {
            Destino::Plan(2, sin_terminal)
        }
    } else if !terminal {
        Destino::Plan(2, sin_terminal)
    } else {
        Destino::Aplicar { preguntar: true }
    }
}

/// La respuesta a la única pregunta (`Apply? [Y/n]`): vacío, `y` o `yes`
/// (sin distinción de mayúsculas) aplican; cualquier otra cosa, no.
pub(crate) fn confirmar(respuesta: &str) -> bool {
    matches!(
        respuesta.trim().to_ascii_lowercase().as_str(),
        "" | "y" | "yes"
    )
}

#[cfg(unix)]
fn es_ejecutable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.is_file()
        && std::fs::metadata(p)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
}

#[cfg(not(unix))]
fn es_ejecutable(p: &Path) -> bool {
    p.is_file()
}

/// Busca `nombre` en `dirs` con cada extensión de `extensiones` (en Unix,
/// `[""]`). En Windows las extensiones vienen de `PATHEXT` (`.EXE`, `.CMD`…),
/// porque un agente instalado con npm no siempre es un `.exe`.
fn en_path(nombre: &str, dirs: &[PathBuf], extensiones: &[String]) -> Option<PathBuf> {
    for dir in dirs {
        for ext in extensiones {
            let cand = dir.join(format!("{nombre}{ext}"));
            if es_ejecutable(&cand) {
                return Some(cand);
            }
        }
    }
    None
}

#[cfg(windows)]
fn extensiones_path() -> Vec<String> {
    let v: Vec<String> = std::env::var("PATHEXT")
        .unwrap_or_default()
        .split(';')
        .filter(|e| !e.is_empty())
        .map(str::to_owned)
        .collect();
    if v.is_empty() {
        vec![".EXE".to_owned(), ".CMD".to_owned()]
    } else {
        v
    }
}

#[cfg(not(windows))]
fn extensiones_path() -> Vec<String> {
    vec![String::new()]
}

/// ¿Son la misma ruta? Igualdad literal o, si ambas se pueden resolver, el
/// mismo destino canónico (en macOS `/tmp` es `/private/tmp`).
pub(crate) fn misma_ruta(a: &Path, b: &Path) -> bool {
    a == b
        || match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
            (Ok(x), Ok(y)) => x == y,
            _ => false,
        }
}

/// ¿El comando registrado corre este binario? Con ruta, si es la misma. Un
/// `mcview` a secas (lo que registra el comando del README) corre el del
/// `PATH`: vale si ese es este.
pub(crate) fn es_este_binario(cmd: &str, exe: &Path, en_el_path: Option<&Path>) -> bool {
    match cmd {
        "mcview" | "mcview.exe" => en_el_path.is_some_and(|r| misma_ruta(r, exe)),
        _ => misma_ruta(Path::new(cmd), exe),
    }
}

/// ¿`texto` nombra la ruta completa de `exe`, y no una que solo empieza igual
/// (`…/mcview` dentro de `…/mcview-old`)?
fn nombra_ruta(texto: &str, exe: &Path) -> bool {
    let ruta = exe.display().to_string();
    texto.match_indices(&ruta).any(|(i, _)| {
        texto[i + ruta.len()..]
            .chars()
            .next()
            .is_none_or(|c| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ']'))
    })
}

/// Corre `programa` con `args` y devuelve `(éxito, stdout+stderr)`. En
/// Windows un agente npm suele ser un `.cmd`, que `CreateProcess` no ejecuta
/// directo: si el arranque falla, se reintenta vía `cmd /c`.
pub(crate) fn correr(programa: &Path, args: &[&str]) -> Result<(bool, String), String> {
    #[cfg(windows)]
    let intentar = |cmd: &mut Command| -> Result<(bool, String), String> {
        match cmd.output() {
            Ok(o) => Ok((
                o.status.success(),
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&o.stdout),
                    String::from_utf8_lossy(&o.stderr)
                ),
            )),
            Err(e) => Err(format!("could not run {}: {e}", programa.display())),
        }
    };
    let directo = Command::new(programa).args(args).output();
    match directo {
        Ok(o) => Ok((
            o.status.success(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            ),
        )),
        Err(e) => {
            #[cfg(windows)]
            {
                let es_batch = programa
                    .extension()
                    .and_then(|x| x.to_str())
                    .map(|x| x.eq_ignore_ascii_case("cmd") || x.eq_ignore_ascii_case("bat"))
                    .unwrap_or(false);
                if es_batch {
                    let mut cmd = Command::new("cmd");
                    cmd.arg("/c").arg(programa).args(args);
                    return intentar(&mut cmd);
                }
            }
            Err(format!("could not run {}: {e}", programa.display()))
        }
    }
}

/// Los argumentos con los que cada agente registra `mcview` apuntando a este
/// binario (`exe`), completo. Verificado contra `claude mcp add --help` y
/// `opencode mcp add --help` (T-ONB-09): claude lleva `-s user` para que el
/// registro valga en todo proyecto, opencode `--global` por la misma razón.
pub(crate) fn args_registro(id: &str, exe: &Path) -> Vec<String> {
    let exe = exe.display().to_string();
    match id {
        "claude" => vec!["mcp", "add", "-s", "user", "mcview", "--", &exe, "--mcp"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        "opencode" => vec!["mcp", "add", "--global", "mcview", "--", &exe, "--mcp"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        _ => vec!["mcp", "add", "mcview", "--", &exe, "--mcp"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
    }
}

/// Los argumentos con los que cada agente quita su registro `mcview`
/// (`setup --remove`, T-ONB-12): el espejo de `args_registro`, con el
/// comando del propio agente y solo el servidor `mcview`. Claude lleva
/// `-s user` y opencode `--global`, como al registrar.
pub(crate) fn args_quitar_mcp(id: &str) -> Vec<String> {
    match id {
        "claude" => vec!["mcp", "remove", "-s", "user", "mcview"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        "opencode" => vec!["mcp", "remove", "--global", "mcview"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        _ => vec!["mcp", "remove", "mcview"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
    }
}

/// El comando para quitar el registro `mcview` de `id`, listo para
/// copiar: lo que se nombra cuando el agente no está o el comando falla
/// (`setup --remove` sigue con el resto).
pub(crate) fn comando_quitar_mcp(id: &str) -> String {
    let mut partes: Vec<String> = vec![id.to_owned()];
    partes.extend(args_quitar_mcp(id));
    partes.join(" ")
}

/// El bloque listo para pegar a mano cuando el registro automático no se
/// pudo hacer (otro binario ya registrado, config ilegible, CLI que falla):
/// las formas de `references/instalar.md`, con la ruta completa de este
/// binario. Nunca se escribe en un archivo ajeno desde acá.
fn bloque_para_pegar(id: &str, exe: &Path) -> String {
    let exe_s = exe.display().to_string();
    match id {
        "claude" => format!(
            "claude mcp add -s user mcview -- \"{exe_s}\" --mcp\n{}",
            serde_json::to_string_pretty(&json!({
                "mcpServers": {"mcview": {"command": exe_s, "args": ["--mcp"]}}
            }))
            .unwrap_or_default()
        ),
        "codex" => format!(
            "[mcp_servers.mcview]\ncommand = {}\nargs = [\"--mcp\"]",
            serde_json::to_string(&exe_s).unwrap_or_else(|_| format!("\"{exe_s}\""))
        ),
        "opencode" => serde_json::to_string_pretty(&json!({
            "mcp": {"servers": {"mcview": {
                "type": "local", "command": [exe_s, "--mcp"], "enabled": true,
                "codemode": false
            }}}
        }))
        .unwrap_or_default(),
        _ => format!("grok mcp add mcview -- \"{exe_s}\" --mcp"),
    }
}

/// El directorio de config de opencode (`$XDG_CONFIG_HOME/opencode`, defecto
/// `~/.config/opencode`): el mismo del que sale su carpeta de skill.
pub(crate) fn dir_config_opencode(home: &Path, entorno: &EntornoAgentes) -> PathBuf {
    entorno
        .xdg_config_home
        .clone()
        .unwrap_or_else(|| home.join(".config"))
        .join("opencode")
}

/// El comando de la entrada `mcview` en una config JSON ya parseada: las
/// formas de opencode (`mcp.servers.mcview` y la anterior `mcp.mcview`) y la
/// de Claude Code (`mcpServers.mcview`).
pub(crate) fn comando_en_json(doc: &Value) -> Option<Option<String>> {
    let entrada = doc
        .get("mcp")
        .and_then(|m| m.get("servers"))
        .and_then(|s| s.get("mcview"))
        .or_else(|| doc.get("mcp").and_then(|m| m.get("mcview")))
        .or_else(|| doc.get("mcpServers").and_then(|m| m.get("mcview")))?;
    let cmd = entrada.get("command")?;
    match cmd {
        Value::Array(a) => Some(a.first().and_then(Value::as_str).map(str::to_owned)),
        Value::String(s) => Some(Some(s.clone())),
        _ => Some(None),
    }
}

/// ¿La entrada vigente de opencode (`mcp.servers.mcview`) no trae la clave
/// `codemode`? La forma anterior (`mcp.mcview`, de opencode 1) nunca cuenta:
/// ahí no va la clave ni el consejo. La leen igual los dos caminos que
/// miran la config: `estado_opencode` (setup y remove) y `estado_leido`
/// de `doctor` (`cmd_doctor_mcp`).
pub(crate) fn sin_codemode_opencode(doc: &Value) -> bool {
    match doc
        .get("mcp")
        .and_then(|m| m.get("servers"))
        .and_then(|s| s.get("mcview"))
    {
        Some(entrada) => entrada.is_object() && entrada.get("codemode").is_none(),
        None => false,
    }
}

/// La línea que falta en `ruta`: `codemode: false` bajo `mcp.servers.mcview`,
/// para que opencode exponga las herramientas de mcview directamente en vez
/// de agruparlas detrás de su buscador (Code Mode).
fn linea_codemode(ruta: &Path) -> String {
    format!(
        "add \"codemode\": false to mcp.servers.mcview in {}",
        ruta.display()
    )
}

/// Después de registrar recién el servidor de opencode con su CLI
/// (`opencode mcp add` no tiene opción para `codemode`), deja la clave en
/// la entrada `mcp.servers.mcview` y devuelve el sufijo para el detalle
/// del paso. El registro ya quedó hecho: lo que no se pueda agregar acá
/// es una nota, no una falla del paso.
///
/// - Un JSON plano se reescribe con la clave (conservando las demás claves
///   y servidores), previa copia de respaldo (`cmd_setup_hooks::respaldar`).
/// - Un JSONC con comentarios no se reescribe: se perderían los comentarios.
///   Queda intacto y la nota dice la línea que falta. Igual si la ruta
///   pasa por un enlace dentro de `.mcview` (`state_path_ok`).
/// - Si no hay archivo, o la entrada no está (un agente que no escribe la
///   config, por ejemplo), no se crea nada: la nota nombra el archivo donde
///   va la línea.
pub(crate) fn codemode_tras_registrar(dir: Option<&Path>) -> String {
    let Some(dir) = dir else {
        return "; add \"codemode\": false to mcp.servers.mcview in your opencode \
                config so its tools are shown directly"
            .to_owned();
    };
    let preferida = dir.join("opencode.json");
    let ruta = [preferida.clone(), dir.join("opencode.jsonc")]
        .into_iter()
        .find(|r| r.is_file());
    let Some(ruta) = ruta else {
        return format!(
            "; the mcview entry was not found in {}; {}",
            preferida.display(),
            linea_codemode(&preferida)
        );
    };
    let nota = |que: &str| format!("; {}; add \"codemode\": false to mcp.servers.mcview in {} by hand", que, ruta.display());
    let texto = match std::fs::read_to_string(&ruta) {
        Ok(t) => t,
        Err(_) => return nota("the opencode config could not be read and was not touched"),
    };
    // Plano: se parsea tal cual y se puede reescribir. Con comentarios (o
    // comas finales): solo se lee con el criterio de `leer_jsonc`, pero no
    // se reescribe.
    let (mut doc, plano) = match serde_json::from_str::<Value>(&texto) {
        Ok(d) => (d, true),
        Err(_) => match serde_json::from_str::<Value>(&sin_comentarios_jsonc(&texto)) {
            Ok(d) => (d, false),
            Err(_) => {
                return nota("the opencode config could not be read as JSON and was not touched")
            }
        },
    };
    let entrada = doc
        .get_mut("mcp")
        .and_then(|m| m.get_mut("servers"))
        .and_then(|s| s.get_mut("mcview"));
    let Some(entrada) = entrada else {
        return format!(
            "; the mcview entry was not found in {}; {}",
            ruta.display(),
            linea_codemode(&ruta)
        );
    };
    let Some(entrada) = entrada.as_object_mut() else {
        return nota("the mcview entry is not an object and was not touched");
    };
    if entrada.contains_key("codemode") {
        return String::new();
    }
    if !plano {
        return format!(
            "; {}; the file was not rewritten, so its comments stay",
            linea_codemode(&ruta)
        );
    }
    // La única regla de estado manda también acá: fuera de `.mcview/`
    // no mira, y dentro no se escribe tras un enlace.
    if !mcview_facts::state_path_ok(&ruta) {
        return format!(
            "; the opencode config at {} goes through a symbolic link inside \
             .mcview and was not touched; {}",
            ruta.display(),
            linea_codemode(&ruta)
        );
    }
    entrada.insert("codemode".to_owned(), Value::Bool(false));
    let bak = match crate::cmd_setup_hooks::respaldar(&ruta) {
        Ok(b) => b,
        Err(e) => {
            return format!(
                "; could not add \"codemode\": false to mcp.servers.mcview in {} ({e})",
                ruta.display()
            )
        }
    };
    let nuevo = format!("{}\n", serde_json::to_string_pretty(&doc).unwrap_or_default());
    match std::fs::write(&ruta, nuevo) {
        Ok(()) => format!(
            "; added \"codemode\": false to mcp.servers.mcview in {} (backup: {})",
            ruta.display(),
            bak.display()
        ),
        Err(e) => format!(
            "; could not add \"codemode\": false to mcp.servers.mcview in {} ({e})",
            ruta.display()
        ),
    }
}

/// Un archivo JSON o JSONC ya parseado: `None` si no existe, y el porqué si
/// no se puede leer o interpretar.
pub(crate) fn leer_jsonc(ruta: &Path) -> Option<Result<Value, String>> {
    if !ruta.is_file() {
        return None;
    }
    Some(match std::fs::read_to_string(ruta) {
        Err(e) => Err(format!("{} could not be read ({e})", ruta.display())),
        Ok(texto) => serde_json::from_str::<Value>(&texto)
            .or_else(|_| serde_json::from_str::<Value>(&sin_comentarios_jsonc(&texto)))
            .map_err(|_| ruta.display().to_string()),
    })
}

/// El estado del registro MCP de opencode, leyendo su config sin tocarla.
pub(crate) fn estado_opencode(
    home: &Path,
    entorno: &EntornoAgentes,
    exe: &Path,
    en_el_path: Option<&Path>,
) -> McpEstado {
    let dir = dir_config_opencode(home, entorno);
    for nombre in ["opencode.json", "opencode.jsonc"] {
        let Some(doc) = leer_jsonc(&dir.join(nombre)) else {
            continue;
        };
        return match doc {
            Ok(d) => match comando_en_json(&d) {
                None => McpEstado::Ausente,
                Some(Some(cmd)) if es_este_binario(&cmd, exe, en_el_path) => {
                    if sin_codemode_opencode(&d) {
                        McpEstado::RegistradoSinCodemode(dir.join(nombre))
                    } else {
                        McpEstado::Registrado
                    }
                }
                Some(Some(cmd)) => McpEstado::Otro(cmd),
                Some(None) => {
                    McpEstado::Otro("mcview entry without a command".to_owned())
                }
            },
            Err(porque) => McpEstado::ConfigIlegible(porque),
        };
    }
    McpEstado::Ausente
}

/// El estado del registro MCP de un agente consultándole a su propia CLI
/// (`<agente> mcp get mcview`). opencode no entra acá: su `mcp list` necesita
/// el servicio corriendo y en una máquina sin él falla (verificado en
/// T-ONB-09); su estado se lee de la config.
fn estado_mcp_cli(programa: &Path, exe: &Path, en_el_path: Option<&Path>) -> McpEstado {
    match correr(programa, &["mcp", "get", "mcview"]) {
        Err(_) => McpEstado::ConsultaFallida,
        Ok((_, texto)) => {
            if nombra_ruta(&texto, exe) {
                McpEstado::Registrado
            } else if texto.to_ascii_lowercase().contains("no mcp server named") {
                McpEstado::Ausente
            } else if texto.lines().any(|l| {
                l.trim_start().to_ascii_lowercase().starts_with("command:")
            }) {
                let cmd = texto
                    .lines()
                    .filter_map(|l| {
                        let t = l.trim_start();
                        t.strip_prefix("Command:")
                            .or_else(|| t.strip_prefix("command:"))
                    })
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                if es_este_binario(&cmd, exe, en_el_path) {
                    McpEstado::Registrado
                } else {
                    McpEstado::Otro(cmd)
                }
            } else if texto.contains("mcview") {
                McpEstado::Otro(
                    texto
                        .lines()
                        .find(|l| !l.trim().is_empty())
                        .unwrap_or("mcview")
                        .trim()
                        .to_owned(),
                )
            } else {
                McpEstado::ConsultaFallida
            }
        }
    }
}

/// La raíz candidata del proyecto de `cwd`: el ancestro más cercano con
/// `mcview.toml`, que es el que usan los demás comandos (en un monorepo
/// puede estar bajo la raíz git); si no hay, la raíz git.
fn raiz_candidata(cwd: &Path) -> Option<PathBuf> {
    cwd.ancestors()
        .find(|a| a.join("mcview.toml").is_file())
        .or_else(|| cwd.ancestors().find(|a| a.join(".git").exists()))
        .map(Path::to_path_buf)
}

/// El proyecto de una raíz ya elegida, con sus lenguajes salidos de los
/// manifiestos de la raíz, sin recorrer el árbol (eso es `--init`).
fn proyecto_en(root: PathBuf) -> Proyecto {
    let configured = root.join("mcview.toml").is_file();
    let mut languages: Vec<&'static str> = Vec::new();
    let mut ver = |marcador: &str, etiqueta: &'static str| {
        if root.join(marcador).is_file() && !languages.contains(&etiqueta) {
            languages.push(etiqueta);
        }
    };
    ver("Cargo.toml", "Rust");
    ver("go.mod", "Go");
    ver("pyproject.toml", "Python");
    ver("setup.py", "Python");
    ver("package.json", "JavaScript/TypeScript");
    Proyecto {
        root,
        configured,
        languages,
    }
}

/// Detecta proyecto, agentes, `PATH` y qué está ya hecho, y arma los pasos
/// (y avisos) del plan. Solo lee: ningún directorio se crea ni se modifica.
/// La única ejecución es la consulta del registro MCP de cada agente, y solo
/// con `consultar_mcp`: sin ella el registro queda sin verificar.
fn detectar(
    cwd: &Path,
    home: Option<&Path>,
    entorno: &EntornoAgentes,
    path_dirs: &[PathBuf],
    extensiones: &[String],
    exe: &Path,
    consultar_mcp: bool,
    con_hooks: bool,
    shell_env: Option<&str>,
    no_path: bool,
    con_agents_md: bool,
) -> Plan {
    let candidata = raiz_candidata(cwd);
    let en_home = match (&candidata, home) {
        (Some(r), Some(h)) if misma_ruta(r, h) => Some(r.clone()),
        _ => None,
    };
    let project = if en_home.is_some() {
        None
    } else {
        candidata.map(proyecto_en)
    };

    let mut warnings: Vec<String> = Vec::new();
    if let Some(h) = &en_home {
        warnings.push(format!(
            "{} is your HOME (a git repository): it is not taken as the project. \
             Run setup inside your project folder instead.",
            h.display()
        ));
    }

    let mcview_path = en_path("mcview", path_dirs, extensiones);
    let agents: Vec<AgenteDet> = AGENTES
        .iter()
        .map(|id| {
            let found = en_path(id, path_dirs, extensiones);
            let dest = home.map(|h| destino_en(id, false, cwd, h, entorno));
            let skill = match &dest {
                None => "unknown",
                Some(d) if !hay_copia(d) => "absent",
                Some(d) if copia_intacta(d) => "intact",
                Some(_) => "present",
            };
            let skill_version = dest.as_ref().and_then(|d| version_en(d));
            let mcp = match &found {
                None => McpEstado::Ausente,
                Some(_) if !consultar_mcp => McpEstado::ConsultaFallida,
                Some(_) if *id == "opencode" => match home {
                    Some(h) => estado_opencode(h, entorno, exe, mcview_path.as_deref()),
                    None => McpEstado::ConsultaFallida,
                },
                Some(programa) => estado_mcp_cli(programa, exe, mcview_path.as_deref()),
            };
            let legacy = if *id == "codex" {
                home.and_then(|h| {
                    let d = destino_legado_codex(h, entorno);
                    let mismo = dest.as_ref().is_some_and(|x| misma_ruta(x, &d));
                    if !mismo && hay_copia(&d) {
                        Some(Legado {
                            intacta: copia_intacta(&d),
                            dest: d,
                        })
                    } else {
                        None
                    }
                })
            } else {
                None
            };
            let hooks = if con_hooks {
                crate::cmd_setup_hooks::detectar_hooks(id, home, entorno)
            } else {
                crate::cmd_setup_hooks::HooksAgente::no_pedido()
            };
            AgenteDet {
                id,
                found: found.is_some(),
                path: found,
                skill_dest: dest,
                skill,
                skill_version,
                mcp,
                hooks,
                legacy,
            }
        })
        .collect();

    let mcview_on_path = mcview_path.is_some();
    if let Some(r) = &mcview_path {
        if !misma_ruta(r, exe) {
            warnings.push(format!(
                "the mcview on PATH ({}) is a different binary than this one ({}); \
                 the agents will be registered with this one",
                r.display(),
                exe.display()
            ));
        }
    }
    for a in &agents {
        if let Some(l) = &a.legacy {
            if a.found {
                warnings.push(if l.intacta {
                    format!(
                        "Codex also reads an older skill copy at {} (intact): with a \
                         copy at {} the skill appears twice. Delete the old folder to \
                         keep only the current one.",
                        l.dest.display(),
                        a.skill_dest
                            .as_ref()
                            .map(|d| d.display().to_string())
                            .unwrap_or_default()
                    )
                } else {
                    format!(
                        "Codex also reads an older skill copy at {} (modified by hand): \
                         it will not be touched. The skill appears twice until you \
                         remove it by hand.",
                        l.dest.display()
                    )
                });
            }
        }
    }

    if con_hooks {
        // Codex carga a la vez los hooks de hooks.json y los que este
        // config.toml declara en línea; no se toca este último.
        if let Some(h) = home {
            if agents.iter().any(|a| a.id == "codex" && a.found)
                && crate::cmd_setup_hooks::codex_con_hooks_inline(h, entorno)
            {
                warnings.push(format!(
                    "{} already declares hooks inline ([hooks] in TOML): Codex loads \
                     both that and hooks.json and warns at startup. setup writes \
                     hooks.json only and does not touch that file.",
                    entorno
                        .codex_home
                        .clone()
                        .unwrap_or_else(|| h.join(".codex"))
                        .join("config.toml")
                        .display()
                ));
            }
        }
        // Grok también lee los hooks de Claude en settings.json. Si
        // Claude Code está detectado y sus hooks quedan instalados (o
        // ya lo estaban), el archivo propio de Grok no se escribe: el
        // paso de Grok lo dice y cuenta como hecho. Si los de Claude
        // son ilegibles, el de Grok sí se instala. El aviso de doble
        // ejecución queda solo para cuando ambos archivos ya existían
        // de antes; no se borra ninguno.
        let grok_instalado = agents.iter().any(|a| {
            a.id == "grok"
                && a.found
                && matches!(
                    a.hooks.estado,
                    crate::cmd_setup_hooks::EstadoHooks::Instalado
                )
        });
        if claude_cubre_a_grok(&agents) && grok_instalado {
            warnings.push(
                "Grok also reads the mcview hooks in Claude Code's settings.json: \
                 with hooks installed for both agents (Claude Code's and the \
                 pre-existing Grok file) they may run twice in Grok. Keep only \
                 one set (remove the hooks from settings.json or the \
                 ~/.grok/hooks file); setup deletes neither."
                    .to_owned(),
            );
        }
    }

    let exe_dir = exe
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    let mut steps: Vec<Paso> = Vec::new();
    if let Some(p) = &project {
        let action = if p.configured {
            format!(
                "mcview.toml already present at {}",
                p.root.join("mcview.toml").display()
            )
        } else {
            format!(
                "write {} and build the index in {}",
                p.root.join("mcview.toml").display(),
                p.root.join(".mcview").display()
            )
        };
        steps.push(Paso {
            area: "project".to_owned(),
            action,
            done: p.configured,
        });
    }
    // AGENTS.md (T-ONB-17): el estado se lee siempre; el bloque entra
    // por defecto y con --no-agents-md el plan dice que no entra sin
    // tocar el archivo (como el paso de hooks con --no-hooks).
    let agents_md_plan = crate::cmd_setup_agents_md::plan_agents_md(
        project.as_ref().map(|p| p.root.as_path()),
    );
    {
        let ruta_txt = agents_md_plan
            .ruta
            .as_ref()
            .map(|r| r.display().to_string())
            .unwrap_or_else(|| "AGENTS.md".to_owned());
        let (action, done) = if !con_agents_md {
            ("not included (--no-agents-md)".to_owned(), false)
        } else {
            match &agents_md_plan.estado {
                EstadoAgentsMd::Ausente => {
                    (format!("create {ruta_txt} with the mcview block"), false)
                }
                EstadoAgentsMd::SinBloque => {
                    (format!("add the mcview block to {ruta_txt}"), false)
                }
                EstadoAgentsMd::Actualizable => (
                    format!("update the mcview block in {ruta_txt}"),
                    false,
                ),
                EstadoAgentsMd::YaEsta => (
                    format!("mcview block already present in {ruta_txt}"),
                    true,
                ),
                EstadoAgentsMd::Malo(msg) => (
                    format!(
                        "the mcview block in {ruta_txt} ({msg}) will not be touched"
                    ),
                    false,
                ),
                EstadoAgentsMd::SinProyecto => (
                    "could not add the mcview block: not in a project".to_owned(),
                    false,
                ),
                // Los estados propios de CLAUDE.md no salen del plan de
                // AGENTS.md; quedan acá para que el match sea exhaustivo.
                EstadoAgentsMd::SinClaude
                | EstadoAgentsMd::EnlaceAAgents
                | EstadoAgentsMd::ImportaAgents => (
                    format!("the mcview block in {ruta_txt} will not be touched"),
                    false,
                ),
            }
        };
        steps.push(Paso {
            area: "AGENTS.md".to_owned(),
            action,
            done,
        });
    }
    // CLAUDE.md (T-RUST-19FU): con Claude Code detectado, el mismo
    // bloque va también en el CLAUDE.md de la raíz, con las reglas de
    // cmd_setup_agents_md —salvo que enlace al AGENTS.md del proyecto o
    // ya lo importe con @AGENTS.md, casos en los que el bloque queda
    // solo en AGENTS.md. Sin Claude Code no hay paso.
    let claude_detectado = agents.iter().any(|a| a.id == "claude" && a.found);
    let claude_md_plan = crate::cmd_setup_agents_md::plan_claude_md(
        project.as_ref().map(|p| p.root.as_path()),
        claude_detectado,
    );
    if claude_detectado {
        let ruta_txt = claude_md_plan
            .ruta
            .as_ref()
            .map(|r| r.display().to_string())
            .unwrap_or_else(|| "CLAUDE.md".to_owned());
        let (action, done) = if !con_agents_md {
            ("not included (--no-agents-md)".to_owned(), false)
        } else {
            match &claude_md_plan.estado {
                EstadoAgentsMd::Ausente => {
                    (format!("create {ruta_txt} with the mcview block"), false)
                }
                EstadoAgentsMd::SinBloque => {
                    (format!("add the mcview block to {ruta_txt}"), false)
                }
                EstadoAgentsMd::Actualizable => (
                    format!("update the mcview block in {ruta_txt}"),
                    false,
                ),
                EstadoAgentsMd::YaEsta => (
                    format!("mcview block already present in {ruta_txt}"),
                    true,
                ),
                EstadoAgentsMd::EnlaceAAgents => (
                    "`CLAUDE.md` is a link to AGENTS.md; the mcview block goes \
                     to AGENTS.md only"
                        .to_owned(),
                    true,
                ),
                EstadoAgentsMd::ImportaAgents => (
                    "`CLAUDE.md` already imports AGENTS.md (@AGENTS.md); the \
                     mcview block goes to AGENTS.md only"
                        .to_owned(),
                    true,
                ),
                EstadoAgentsMd::Malo(msg) => (
                    format!(
                        "the mcview block in {ruta_txt} ({msg}) will not be touched"
                    ),
                    false,
                ),
                EstadoAgentsMd::SinProyecto => (
                    "could not add the mcview block to CLAUDE.md: not in a project"
                        .to_owned(),
                    false,
                ),
                EstadoAgentsMd::SinClaude => (
                    "CLAUDE.md: Claude Code is not detected".to_owned(),
                    true,
                ),
            }
        };
        steps.push(Paso {
            area: "CLAUDE.md".to_owned(),
            action,
            done,
        });
    }
    // PATH (T-ONB-10): el perfil de la terminal en uso y si el directorio
    // de este binario ya está ahí. Solo lee el perfil (`cmd_setup_path`).
    let zdotdir = std::env::var_os("ZDOTDIR").map(PathBuf::from);
    let path_plan = crate::cmd_setup_path::plan_path(
        home,
        entorno.xdg_config_home.as_deref(),
        zdotdir.as_deref(),
        shell_env,
        cfg!(target_os = "macos"),
        cfg!(unix),
        no_path,
        &exe_dir,
    );
    // Los hooks llaman a `mcview hook` por nombre: sin mcview en el PATH
    // fallan. Si el perfil ya lo agrega, o lo va a agregar este plan, basta
    // con una terminal nueva; si no, fallan en cada sesión.
    if con_hooks && !mcview_on_path {
        let hasta = match &path_plan.estado {
            EstadoPath::YaEsta | EstadoPath::Falta => {
                "until you restart your agents from a new terminal"
            }
            _ => "in every session until mcview is on PATH",
        };
        warnings.push(format!(
            "mcview is not on PATH: the installed hooks run mcview hook by \
             name, so they will fail {hasta}."
        ));
    }
    if let EstadoPath::Error(e) = &path_plan.estado {
        warnings.push(e.clone());
    }
    let perfil_txt = path_plan
        .perfil
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let (accion_path, path_done) = match &mcview_path {
        Some(ruta) if misma_ruta(ruta, exe) => (
            format!("mcview already on PATH at {}", ruta.display()),
            true,
        ),
        Some(ruta) => (
            format!(
                "mcview already on PATH at {} (a different binary than this one, {}; \
                 the agents will be registered with this one)",
                ruta.display(),
                exe.display()
            ),
            true,
        ),
        None => match &path_plan.estado {
            EstadoPath::YaEsta => (
                format!("{perfil_txt} already adds {} to PATH", exe_dir.display()),
                true,
            ),
            EstadoPath::Falta | EstadoPath::Error(_) => (
                format!("add {} to PATH in {perfil_txt}", exe_dir.display()),
                false,
            ),
            EstadoPath::Omitido => (
                format!(
                    "add {} to PATH in {perfil_txt} (skipped: --no-path)",
                    exe_dir.display()
                ),
                false,
            ),
            EstadoPath::NoAplica(r) => {
                (format!("add {} to PATH ({r})", exe_dir.display()), false)
            }
        },
    };
    steps.push(Paso {
        area: "PATH".to_owned(),
        action: accion_path,
        done: path_done,
    });
    for a in &agents {
        if !a.found {
            continue;
        }
        let dest_txt = a
            .skill_dest
            .as_ref()
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        let mcp_txt = match &a.mcp {
            McpEstado::Registrado | McpEstado::RegistradoSinCodemode(_) => {
                "MCP server already registered"
            }
            McpEstado::Otro(_) => {
                "MCP server registered to another binary (fix it before registering)"
            }
            _ => "register the MCP server",
        };
        let action = match a.skill {
            "intact"
                if a.skill_version.as_deref() == Some(version()) =>
            {
                format!("skill already installed at {dest_txt}; {mcp_txt}")
            }
            "intact" => format!(
                "skill {} already installed at {dest_txt} (this binary carries {}; \
                 it will be updated); {mcp_txt}",
                a.skill_version.as_deref().unwrap_or("?"),
                version(),
                mcp_txt = mcp_txt
            ),
            "present" => format!(
                "skill copy present at {dest_txt} (check it before overwriting); \
                 {mcp_txt}"
            ),
            _ => format!("install the skill at {dest_txt}, {mcp_txt}"),
        };
        steps.push(Paso {
            area: nombre_agente(a.id).to_owned(),
            action,
            done: false,
        });
    }

    if con_hooks {
        // Grok cubierto por Claude Code: su paso dice que usa los de
        // Claude y cuenta como hecho (salvo que su archivo ya trajera
        // los suyos de antes: ese caso queda como ya instalado y el
        // aviso de doble ejecución va en `warnings`).
        let grok_cubierto = claude_cubre_a_grok(&agents);
        let claude_dest_txt = agents
            .iter()
            .find(|a| a.id == "claude")
            .and_then(|a| a.hooks.dest.as_ref())
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        for a in &agents {
            if !a.found {
                continue;
            }
            let nombre = nombre_agente(a.id);
            let dest_txt = a
                .hooks
                .dest
                .as_ref()
                .map(|d| d.display().to_string())
                .unwrap_or_default();
            if a.id == "grok"
                && grok_cubierto
                && !matches!(
                    a.hooks.estado,
                    crate::cmd_setup_hooks::EstadoHooks::Instalado
                )
            {
                steps.push(Paso {
                    area: format!("{nombre} hooks"),
                    action: format!(
                        "Grok uses the Claude Code hooks at {claude_dest_txt}; \
                         its own hooks file at {dest_txt} is not written"
                    ),
                    done: true,
                });
                continue;
            }
            let nota = if a.id == "codex" {
                " (then approve them with /hooks in Codex)"
            } else {
                ""
            };
            let (action, done) =
                match &a.hooks.estado {
                    crate::cmd_setup_hooks::EstadoHooks::Instalado => (
                        format!("hooks already installed in {nombre} at {dest_txt}{nota}"),
                        true,
                    ),
                    crate::cmd_setup_hooks::EstadoHooks::Distinto
                    | crate::cmd_setup_hooks::EstadoHooks::VersionAnterior => (
                        format!(
                            "replace the hooks plugin for {nombre} at {dest_txt} \
                             (with a backup){nota}"
                        ),
                        false,
                    ),
                    crate::cmd_setup_hooks::EstadoHooks::Ilegible => (
                        format!(
                            "hooks for {nombre}: the config at {dest_txt} could not \
                             be read as JSON; setup will not touch it{nota}"
                        ),
                        false,
                    ),
                    crate::cmd_setup_hooks::EstadoHooks::SinDestino => (
                        format!(
                            "hooks for {nombre}: HOME is not set; the hooks cannot \
                             be located{nota}"
                        ),
                        false,
                    ),
                    _ => (
                        format!("install the hooks for {nombre} in {dest_txt}{nota}"),
                        false,
                    ),
                };
            steps.push(Paso {
                area: format!("{nombre} hooks"),
                action,
                done,
            });
        }
    } else {
        steps.push(Paso {
            area: "hooks".to_owned(),
            action: "not included (--no-hooks)".to_owned(),
            done: false,
        });
    }

    Plan {
        project,
        hogar: en_home,
        agents,
        hooks: con_hooks,
        agents_md: con_agents_md,
        agents_md_plan,
        claude_md_plan,
        mcview_on_path,
        mcview_path,
        path_plan,
        dir_opencode: home.map(|h| dir_config_opencode(h, entorno)),
        exe: exe.to_path_buf(),
        exe_dir,
        steps,
        warnings,
    }
}

/// La detección de `setup` armada desde el entorno del proceso: cwd, HOME,
/// variables de cada agente, `PATH`/`PATHEXT` y este ejecutable. La comparte
/// `doctor` (T-ONB-13) para no detectar dos veces lo mismo de dos maneras.
/// Solo lee: ningún directorio se crea ni se modifica. Con `consultar_mcp`
/// además pregunta a la CLI de cada agente por su registro MCP; `doctor` no
/// lo pide porque promete no ejecutar a nadie. `con_hooks`, `no_path` y
/// `con_agents_md` dicen si entran los hooks, no el `PATH` y el bloque:
/// en `setup` quedan en verdadero salvo `--no-hooks`/`--no-path`/
/// `--no-agents-md` (con el segundo el perfil de la terminal se mira
/// igual, pero el paso queda omitido en el plan); el `AGENTS.md` y el
/// `CLAUDE.md` se miran siempre (solo lectura) para que el paso y
/// `--remove` sepan su estado.
pub(crate) fn detectar_actual(
    consultar_mcp: bool,
    con_hooks: bool,
    no_path: bool,
    con_agents_md: bool,
) -> Plan {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let home = home_dir();
    let entorno = EntornoAgentes::desde_entorno();
    let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default();
    let extensiones = extensiones_path();
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("mcview"));
    let shell_env = std::env::var_os("SHELL")
        .map(|v| v.to_string_lossy().into_owned());
    detectar(
        &cwd,
        home.as_deref(),
        &entorno,
        &path_dirs,
        &extensiones,
        &exe,
        consultar_mcp,
        con_hooks,
        shell_env.as_deref(),
        no_path,
        con_agents_md,
    )
}

/// El texto del plan: lo encontrado, los pasos y los avisos. La nota de
/// cierre va vacía cuando el plan precede a la pregunta o al resultado.
fn texto_plan(plan: &Plan, nota: &str) -> String {
    let mut s = format!("\n  mcview {}\n\n  Found\n", version());
    let proyecto_txt = match &plan.project {
        None => "not in a project".to_owned(),
        Some(p) => {
            let mut partes: Vec<String> = Vec::new();
            if p.root.join(".git").exists() {
                partes.push("git root".to_owned());
            }
            if p.configured {
                partes.push("mcview.toml".to_owned());
            }
            partes.extend(p.languages.iter().map(|l| l.to_string()));
            if partes.is_empty() {
                p.root.display().to_string()
            } else {
                format!("{} ({})", p.root.display(), partes.join(" + "))
            }
        }
    };
    s.push_str(&format!("    {:<13} {}\n", "project", display_message(&proyecto_txt)));
    for a in &plan.agents {
        let valor = match &a.path {
            Some(ruta) => format!("found at {}", ruta.display()),
            None => "not found".to_owned(),
        };
        s.push_str(&format!(
            "    {:<13} {}\n",
            nombre_agente(a.id),
            valor
        ));
    }
    let path_txt = match &plan.mcview_path {
        Some(ruta) => format!("mcview found at {}", ruta.display()),
        None => format!("mcview not on PATH (this binary: {})", plan.exe_dir.display()),
    };
    s.push_str(&format!("    {:<13} {}\n", "PATH", path_txt));
    s.push_str("\n  Plan\n");
    for paso in &plan.steps {
        s.push_str(&format!(
            "    {:<13} {}\n",
            paso.area,
            display_message(&paso.action)
        ));
    }
    if plan.agents_md {
        // El archivo y el texto completo antes de confirmar (T-ONB-17):
        // el bloque es constante de mcview, se muestra tal cual.
        let ruta_txt = plan
            .agents_md_plan
            .ruta
            .as_ref()
            .map(|r| r.display().to_string())
            .unwrap_or_else(|| "AGENTS.md".to_owned());
        s.push_str(&format!(
            "\n  AGENTS.md block for {}\n",
            display_message(&ruta_txt)
        ));
        for linea in crate::cmd_setup_agents_md::bloque_para_mostrar().lines() {
            s.push_str(&format!("    {linea}\n"));
        }
    }
    if plan.agents_md
        && matches!(
            plan.claude_md_plan.estado,
            EstadoAgentsMd::Ausente
                | EstadoAgentsMd::SinBloque
                | EstadoAgentsMd::YaEsta
                | EstadoAgentsMd::Actualizable
        )
    {
        // El mismo bloque, también en CLAUDE.md con Claude Code
        // detectado (T-RUST-19FU). Con enlace a AGENTS.md o con
        // @AGENTS.md no va: el paso de CLAUDE.md ya lo dice.
        let ruta_txt = plan
            .claude_md_plan
            .ruta
            .as_ref()
            .map(|r| r.display().to_string())
            .unwrap_or_else(|| "CLAUDE.md".to_owned());
        s.push_str(&format!(
            "\n  CLAUDE.md block for {}\n",
            display_message(&ruta_txt)
        ));
        for linea in crate::cmd_setup_agents_md::bloque_para_mostrar().lines() {
            s.push_str(&format!("    {linea}\n"));
        }
    }
    for w in &plan.warnings {
        s.push_str(&format!("\n  warning: {}", display_message(w)));
    }
    if !nota.is_empty() {
        s.push_str(&format!("\n  {nota}\n"));
    }
    s
}

fn json_plan(plan: &Plan, dry_run: bool, yes: bool, terminal: bool) -> Value {
    let project = plan.project.as_ref().map(|p| {
        json!({
            "root": p.root.display().to_string(),
            "configured": p.configured,
            "languages": p.languages,
        })
    });
    let agents: Vec<Value> = plan
        .agents
        .iter()
        .map(|a| {
            json!({
                "id": a.id,
                "name": nombre_agente(a.id),
                "found": a.found,
                "path": a.path.as_ref().map(|r| r.display().to_string()),
                "skill_dest": a.skill_dest.as_ref().map(|d| d.display().to_string()),
                "skill": a.skill,
                "skill_version": a.skill_version,
                "mcp_status": a.mcp.etiqueta(),
                "hooks_dest": a.hooks.dest.as_ref().map(|d| d.display().to_string()),
                "hooks_status": a.hooks.estado.etiqueta(),
                "legacy_skill_dest": a.legacy.as_ref().map(|l| l.dest.display().to_string()),
            })
        })
        .collect();
    let steps: Vec<Value> = plan
        .steps
        .iter()
        .map(|paso| {
            json!({
                "area": paso.area,
                "action": paso.action,
                "done": paso.done,
            })
        })
        .collect();
    let claude_md = {
        let estado = &plan.claude_md_plan.estado;
        json!({
            "detected": !matches!(estado, EstadoAgentsMd::SinClaude),
            "path": plan
                .claude_md_plan
                .ruta
                .as_ref()
                .map(|r| r.display().to_string()),
            "state": estado.etiqueta(),
            "detail": match estado {
                EstadoAgentsMd::Malo(msg) => Some(msg.clone()),
                _ => None,
            },
            "block": if plan.agents_md
                && matches!(
                    estado,
                    EstadoAgentsMd::Ausente
                        | EstadoAgentsMd::SinBloque
                        | EstadoAgentsMd::YaEsta
                        | EstadoAgentsMd::Actualizable
                ) {
                Value::String(crate::cmd_setup_agents_md::bloque_para_mostrar())
            } else {
                Value::Null
            },
        })
    };
    let agents_md = json!({
        "requested": plan.agents_md,
        "path": plan
            .agents_md_plan
            .ruta
            .as_ref()
            .map(|r| r.display().to_string()),
        "state": plan.agents_md_plan.estado.etiqueta(),
        "detail": match &plan.agents_md_plan.estado {
            EstadoAgentsMd::Malo(msg) => Some(msg.clone()),
            _ => None,
        },
        "block": if plan.agents_md {
            Value::String(crate::cmd_setup_agents_md::bloque_para_mostrar())
        } else {
            Value::Null
        },
        "claude_md": claude_md,
    });
    json!({
        "version": version(),
        "project": project,
        "project_is_home": plan.hogar.as_ref().map(|h| h.display().to_string()),
        "agents": agents,
        "hooks": plan.hooks,
        "agents_md": agents_md,
        "path": {
            "mcview_on_path": plan.mcview_on_path,
            "mcview_at": plan.mcview_path.as_ref().map(|r| r.display().to_string()),
            "exe": plan.exe.display().to_string(),
            "exe_dir": plan.exe_dir.display().to_string(),
            "shell": if plan.path_plan.perfil.is_some() {
                Value::String(plan.path_plan.shell.nombre().to_owned())
            } else {
                Value::Null
            },
            "profile": plan.path_plan.perfil.as_ref().map(|r| r.display().to_string()),
            "profile_state": plan.path_plan.estado.etiqueta(),
        },
        "plan": steps,
        "warnings": plan.warnings,
        "dry_run": dry_run,
        "yes": yes,
        "terminal": terminal,
        "applied": false,
        "nothing_written": true,
    })
}

/// Un paso aplicado (o ya hecho, o no aplicable) y su detalle.
pub(crate) struct PasoResultado {
    pub(crate) area: String,
    pub(crate) estado: &'static str,
    pub(crate) detalle: String,
}

/// Lo que la aplicación produjo: resultados por paso, las raíces del
/// proyecto, la primera respuesta (símbolos, alcanzables desde producto,
/// candidatos muertos) y los avisos que la aplicación agregó.
pub(crate) struct SalidaAplicar {
    pub(crate) resultados: Vec<PasoResultado>,
    pub(crate) raices: Vec<String>,
    pub(crate) primera: Option<(u64, u64, u64)>,
    pub(crate) warnings: Vec<String>,
}

impl SalidaAplicar {
    pub(crate) fn fallos(&self) -> usize {
        self.resultados.iter().filter(|r| r.estado == "failed").count()
    }
}

/// Las raíces que el `mcview.toml` declara: primero las superficies (las
/// llamadas de los procesos que arrancan) y después `dirs`/`product_dirs` de
/// `[roots]`, sin repetir.
fn raices_de(texto: &str) -> Vec<String> {
    let Ok(doc) = toml::from_str::<toml::Value>(texto) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    fn empujar(v: &toml::Value, out: &mut Vec<String>) {
        match v {
            toml::Value::String(s) => {
                if !out.contains(s) {
                    out.push(s.clone());
                }
            }
            toml::Value::Array(items) => {
                for i in items {
                    empujar(i, out);
                }
            }
            _ => {}
        }
    }
    if let Some(t) = doc.get("surfaces").and_then(|v| v.as_table()) {
        for v in t.values() {
            empujar(v, &mut out);
        }
    }
    if let Some(roots) = doc.get("roots") {
        for clave in ["dirs", "product_dirs"] {
            if let Some(v) = roots.get(clave) {
                empujar(v, &mut out);
            }
        }
    }
    out
}

/// La primera respuesta: el censo (`exe --json` en la raíz del proyecto) en
/// tres números. Corre este mismo binario como subproceso, en la raíz: el
/// índice se construye ahí (`<root>/.mcview/`).
fn primera_respuesta(exe: &Path, root: &Path) -> Option<(u64, u64, u64)> {
    let o = Command::new(exe)
        .arg("--json")
        .current_dir(root)
        .output()
        .ok()?;
    if !o.status.success() {
        return None;
    }
    let v: Value = serde_json::from_slice(&o.stdout).ok()?;
    let symbols = v.get("symbols")?.as_u64()?;
    let niveles = v.get("levels")?;
    let n = |k: &str| {
        niveles
            .get(k)
            .and_then(|l| l.get("n"))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    Some((
        symbols,
        n("ALIVE_PRODUCT") + n("ALIVE_PRODUCT_WEAK"),
        n("DEAD_CANDIDATE"),
    ))
}

/// Aplica el paso del bloque entre marcas de un archivo de la raíz
/// (`AGENTS.md`, y `CLAUDE.md` con Claude Code detectado): ya puesto,
/// creado, agregado o actualizado; bloqueado o sin proyecto queda
/// nombrado sin escribir nada. Sin proyecto no es un fallo: fuera de un
/// proyecto no hay raíz donde escribirlo y el resto del plan sigue.
fn aplicar_bloque(area: &str, plan: &PlanAgentsMd) -> PasoResultado {
    use crate::cmd_setup_path::Cambio;
    let resultado = |estado: &'static str, detalle: String| PasoResultado {
        area: area.to_owned(),
        estado,
        detalle,
    };
    let ruta_txt = plan
        .ruta
        .as_ref()
        .map(|r| r.display().to_string())
        .unwrap_or_default();
    match &plan.estado {
        EstadoAgentsMd::YaEsta => resultado(
            "already",
            format!("mcview block already present in {ruta_txt}"),
        ),
        EstadoAgentsMd::EnlaceAAgents => resultado(
            "skipped",
            format!(
                "{ruta_txt}: `CLAUDE.md` is a link to AGENTS.md; the mcview \
                 block goes to AGENTS.md only"
            ),
        ),
        EstadoAgentsMd::ImportaAgents => resultado(
            "skipped",
            format!(
                "{ruta_txt}: `CLAUDE.md` already imports AGENTS.md \
                 (@AGENTS.md); the mcview block goes to AGENTS.md only"
            ),
        ),
        EstadoAgentsMd::Malo(msg) => resultado(
            "failed",
            format!("{ruta_txt}: {msg}; it was not touched"),
        ),
        EstadoAgentsMd::SinProyecto | EstadoAgentsMd::SinClaude => resultado(
            "skipped",
            format!("{area}: not in a project; nothing was written"),
        ),
        EstadoAgentsMd::Ausente
        | EstadoAgentsMd::SinBloque
        | EstadoAgentsMd::Actualizable => match plan.ruta.as_deref() {
            // Sin ruta no hay estado de estos tres: solo puede pasar si
            // el plan se armó a mano (tests).
            None => resultado(
                "failed",
                format!("{area}: not in a project; nothing was written"),
            ),
            Some(ruta) => match crate::cmd_setup_agents_md::asegurar(ruta) {
                Ok(Cambio::YaEstaba) => resultado(
                    "already",
                    format!("mcview block already present in {ruta_txt}"),
                ),
                Ok(Cambio::Agregado)
                    if matches!(plan.estado, EstadoAgentsMd::Ausente) =>
                {
                    resultado(
                        "ok",
                        format!("created {ruta_txt} with the mcview block"),
                    )
                }
                Ok(Cambio::Agregado) => resultado(
                    "ok",
                    format!("mcview block added to {ruta_txt}"),
                ),
                Ok(Cambio::Actualizado) => resultado(
                    "ok",
                    format!("mcview block updated in {ruta_txt}"),
                ),
                Err(e) => resultado("failed", e),
            },
        },
    }
}

/// Aplica el plan: proyecto (si falta su config), el directorio del
/// ejecutable en el perfil de la terminal (T-ONB-10; se salta con
/// `--no-path`, en otra plataforma o si ya está), skill de cada agente
/// detectado y registro MCP con la CLI del agente.
/// Sigue aunque un paso falle; el código de salida lo cuenta al final.
fn aplicar(plan: &Plan) -> SalidaAplicar {
    let mut out = SalidaAplicar {
        resultados: Vec::new(),
        raices: Vec::new(),
        primera: None,
        warnings: Vec::new(),
    };
    let mut paso = |area: &str, estado: &'static str, detalle: String| {
        out.resultados.push(PasoResultado {
            area: area.to_owned(),
            estado,
            detalle,
        });
    };

    // Proyecto: escribir el mcview.toml propuesto (y, con la primera
    // respuesta, construir el índice en .mcview/).
    let mut proyecto_ok = false;
    if let Some(p) = &plan.project {
        if p.configured {
            proyecto_ok = true;
            paso(
                "project",
                "already",
                format!(
                    "mcview.toml already present at {}",
                    p.root.join("mcview.toml").display()
                ),
            );
            if let Ok(texto) = std::fs::read_to_string(p.root.join("mcview.toml")) {
                out.raices = raices_de(&texto);
            }
        } else {
            match crate::init::proponer(&p.root) {
                Ok(texto) => {
                    proyecto_ok = true;
                    out.raices = raices_de(&texto);
                    paso(
                        "project",
                        "ok",
                        format!(
                            "mcview.toml written at {}; review its roots",
                            p.root.join("mcview.toml").display()
                        ),
                    );
                }
                Err(e) => paso("project", "failed", e),
            }
        }
    }

    // AGENTS.md (T-ONB-17) y CLAUDE.md (T-RUST-19FU): el bloque entre
    // marcas en la raíz, salvo --no-agents-md; la lógica de archivo vive
    // en `cmd_setup_agents_md`. CLAUDE.md solo con Claude Code
    // detectado (su plan queda SinClaude sin él).
    if plan.agents_md {
        let r = aplicar_bloque("AGENTS.md", &plan.agents_md_plan);
        paso(&r.area.clone(), r.estado, r.detalle);
        if !matches!(
            plan.claude_md_plan.estado,
            EstadoAgentsMd::SinClaude
        ) {
            let r = aplicar_bloque("CLAUDE.md", &plan.claude_md_plan);
            paso(&r.area.clone(), r.estado, r.detalle);
        }
    }

    // PATH (T-ONB-10): una línea entre marcas en el perfil de la terminal
    // en uso, con copia previa (`cmd_setup_path`). Si `mcview` ya está en
    // el `PATH` del entorno no hace falta tocar el perfil; si el perfil
    // ya agrega este directorio, tampoco. `--no-path`, otra plataforma o
    // un error dejan el paso indicado (con el bloque para pegar si falló).
    if plan.mcview_on_path {
        paso(
            "PATH",
            "already",
            format!(
                "mcview on PATH at {}",
                plan.mcview_path
                    .as_ref()
                    .map(|r| r.display().to_string())
                    .unwrap_or_default()
            ),
        );
    } else {
        match &plan.path_plan.estado {
            EstadoPath::YaEsta => paso(
                "PATH",
                "already",
                format!(
                    "{} already adds {} to PATH",
                    plan.path_plan
                        .perfil
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                    plan.exe_dir.display()
                ),
            ),
            EstadoPath::Omitido => paso(
                "PATH",
                "skipped",
                format!(
                    "skipped (--no-path); add {} to PATH yourself",
                    plan.exe_dir.display()
                ),
            ),
            EstadoPath::NoAplica(r) => paso(
                "PATH",
                "skipped",
                format!("{r}; add {} to PATH yourself", plan.exe_dir.display()),
            ),
            EstadoPath::Falta | EstadoPath::Error(_) => {
                match &plan.path_plan.perfil {
                    None => paso(
                        "PATH",
                        "skipped",
                        format!(
                            "add {} to PATH yourself",
                            plan.exe_dir.display()
                        ),
                    ),
                    Some(perfil) => {
                        match asegurar_en_perfil(
                            perfil,
                            plan.path_plan.shell,
                            &plan.exe_dir,
                            plan.path_plan.hogar.as_deref(),
                        ) {
                            Ok(r) => {
                                use crate::cmd_setup_path::Cambio;
                                match r.cambio {
                                    Cambio::YaEstaba => paso(
                                        "PATH",
                                        "already",
                                        format!(
                                            "{} already adds {} to PATH",
                                            perfil.display(),
                                            plan.exe_dir.display()
                                        ),
                                    ),
                                    Cambio::Agregado => paso(
                                        "PATH",
                                        "ok",
                                        match &r.backup {
                                            Some(b) => format!(
                                                "added {} to PATH in {} (backup: {})",
                                                plan.exe_dir.display(),
                                                perfil.display(),
                                                b.display()
                                            ),
                                            None => format!(
                                                "added {} to PATH in {}",
                                                plan.exe_dir.display(),
                                                perfil.display()
                                            ),
                                        },
                                    ),
                                    Cambio::Actualizado => paso(
                                        "PATH",
                                        "ok",
                                        match &r.backup {
                                            Some(b) => format!(
                                                "updated the mcview PATH block in {} (backup: {})",
                                                perfil.display(),
                                                b.display()
                                            ),
                                            None => format!(
                                                "updated the mcview PATH block in {}",
                                                perfil.display()
                                            ),
                                        },
                                    ),
                                }
                            }
                            Err(e) => paso(
                                "PATH",
                                "failed",
                                format!(
                                    "{e}. To add it by hand:\n{}",
                                    crate::cmd_setup_path::bloque_para(
                                        plan.path_plan.shell,
                                        &plan.exe_dir,
                                    )
                                ),
                            ),
                        }
                    }
                }
            }
        }
    }

    // Grok cubierto por Claude Code (devolución 1, punto 2): si los
    // hooks de Claude quedan instalados, el archivo propio de Grok no
    // se escribe; si fallan al aplicar, el de Grok sí se instala. El
    // orden de AGENTES pone a Claude antes que a Grok, así que al
    // llegar a Grok ya se conoce el resultado de Claude.
    let grok_cubierto = plan.hooks && claude_cubre_a_grok(&plan.agents);
    let claude_hooks_dest = plan
        .agents
        .iter()
        .find(|a| a.id == "claude")
        .and_then(|a| a.hooks.dest.clone())
        .map(|d| d.display().to_string())
        .unwrap_or_default();
    let mut claude_hooks_ok = false;

    for a in &plan.agents {
        if !a.found {
            continue;
        }
        let nombre = nombre_agente(a.id);
        // Skill: intacta y al día, hecho; intacta vieja, se actualiza;
        // modificada a mano, no se pisa.
        match &a.skill_dest {
            None => paso(
                nombre,
                "failed",
                "skill: HOME is not set; the skill folder cannot be located".to_owned(),
            ),
            Some(dest) => {
                if a.skill == "intact" && a.skill_version.as_deref() == Some(version()) {
                    paso(
                        nombre,
                        "already",
                        format!("skill already installed at {}", dest.display()),
                    );
                } else {
                    match instalar(dest, false) {
                        Ok(Resultado::Instalada) => {
                            let detalle = if a.skill == "intact" {
                                format!(
                                    "skill updated {} -> {} at {}",
                                    a.skill_version.as_deref().unwrap_or("?"),
                                    version(),
                                    dest.display()
                                )
                            } else {
                                format!("skill installed at {}", dest.display())
                            };
                            paso(nombre, "ok", detalle);
                        }
                        Ok(Resultado::OmitidaModificada) => paso(
                            nombre,
                            "failed",
                            format!(
                                "skill: {} looks modified by hand; it was not overwritten. \
                                 Re-run with `mcview skill --setup {} --force` to replace it.",
                                dest.display(),
                                a.id
                            ),
                        ),
                        Err(e) => paso(nombre, "failed", format!("skill: {e}")),
                    }
                }
            }
        }

        // MCP: ya registrado con este binario es éxito; con otro, o con la
        // config ilegible, no se toca nada y se imprime el bloque para pegar.
        let bloque = bloque_para_pegar(a.id, &plan.exe);
        match &a.mcp {
            // Ya registrado no se modifica: ni siquiera para agregar
            // `codemode` (eso lo aconseja `doctor`; T-ONB-16, punto 2).
            McpEstado::Registrado | McpEstado::RegistradoSinCodemode(_) => paso(
                nombre,
                "already",
                format!(
                    "MCP server already registered with {}",
                    plan.exe.display()
                ),
            ),
            McpEstado::Otro(cmd) => paso(
                nombre,
                "failed",
                format!(
                    "MCP server \"mcview\" points to {cmd}, not this binary ({}); \
                     it was not overwritten. To register this binary:\n{bloque}",
                    plan.exe.display()
                ),
            ),
            McpEstado::ConfigIlegible(ruta) => paso(
                nombre,
                "failed",
                format!(
                    "MCP: the config at {ruta} could not be read as JSON; it was not \
                     touched. To register by hand:\n{bloque}"
                ),
            ),
            McpEstado::Ausente | McpEstado::ConsultaFallida => {
                let programa = a.path.as_deref().unwrap_or_else(|| Path::new(a.id));
                let args_owned = args_registro(a.id, &plan.exe);
                let args: Vec<&str> = args_owned.iter().map(String::as_str).collect();
                match correr(programa, &args) {
                    Ok((true, _)) => {
                        // Registro recién hecho: en opencode la entrada
                        // queda con `codemode: false`, o la nota de dónde
                        // va la línea (el registro ya quedó hecho igual).
                        let nota_codemode = if a.id == "opencode" {
                            codemode_tras_registrar(plan.dir_opencode.as_deref())
                        } else {
                            String::new()
                        };
                        paso(
                            nombre,
                            "ok",
                            format!(
                                "MCP server registered with {}{nota_codemode}",
                                plan.exe.display()
                            ),
                        )
                    }
                    Ok((false, texto))
                        if texto.to_ascii_lowercase().contains("already exists") =>
                    {
                        match estado_mcp_cli(programa, &plan.exe, plan.mcview_path.as_deref()) {
                            McpEstado::Registrado => paso(
                                nombre,
                                "already",
                                format!(
                                    "MCP server already registered with {}",
                                    plan.exe.display()
                                ),
                            ),
                            _ => paso(
                                nombre,
                                "failed",
                                format!(
                                    "MCP server \"mcview\" already exists but does not \
                                     point to this binary ({}); it was not overwritten. \
                                     To register this binary:\n{bloque}",
                                    plan.exe.display()
                                ),
                            ),
                        }
                    }
                    Ok((false, texto)) => paso(
                        nombre,
                        "failed",
                        format!(
                            "MCP: {} failed: {}. To register by hand:\n{bloque}",
                            programa.display(),
                            texto.trim()
                        ),
                    ),
                    Err(e) => paso(
                        nombre,
                        "failed",
                        format!("MCP: {e}. To register by hand:\n{bloque}"),
                    ),
                }
            }
        }

        // Hooks: solo con --hooks; la fusión vive en cmd_setup_hooks.
        if plan.hooks {
            if a.id == "grok"
                && grok_cubierto
                && claude_hooks_ok
                && !matches!(
                    a.hooks.estado,
                    crate::cmd_setup_hooks::EstadoHooks::Instalado
                )
            {
                let grok_dest_txt = a
                    .hooks
                    .dest
                    .as_ref()
                    .map(|d| d.display().to_string())
                    .unwrap_or_default();
                paso(
                    &format!("{nombre} hooks"),
                    "already",
                    format!(
                        "Grok uses the Claude Code hooks at {claude_hooks_dest}; \
                         its own hooks file at {grok_dest_txt} was not written"
                    ),
                );
            } else {
                let r = crate::cmd_setup_hooks::aplicar_hooks(a.id, &a.hooks);
                if a.id == "claude" {
                    claude_hooks_ok = matches!(r.estado, "ok" | "already");
                }
                paso(&format!("{nombre} hooks"), r.estado, r.detalle);
            }
        }
    }

    if proyecto_ok {
        if let Some(p) = &plan.project {
            match primera_respuesta(&plan.exe, &p.root) {
                Some(r) => out.primera = Some(r),
                None => out.warnings.push(format!(
                    "the first answer (the census at {}) could not be computed; \
                     run `mcview` there",
                    p.root.display()
                )),
            }
        }
    }
    out
}

/// ¿Los hooks de Claude Code cubren a Grok (que también lee
/// `settings.json`)? Solo si Claude Code está detectado y sus hooks
/// quedan instalados o ya lo estaban (`Ausente` = se van a instalar,
/// `Instalado` = ya están); si su archivo es ilegible o no hay destino,
/// el archivo propio de Grok sí se instala.
fn claude_cubre_a_grok(agents: &[AgenteDet]) -> bool {
    agents.iter().any(|a| {
        a.id == "claude"
            && a.found
            && matches!(
                a.hooks.estado,
                crate::cmd_setup_hooks::EstadoHooks::Ausente
                    | crate::cmd_setup_hooks::EstadoHooks::Instalado
            )
    })
}

/// ¿No queda nada por aplicar? Proyecto configurado (o ninguno), el
/// `PATH` cubierto (`mcview` en el entorno, su directorio ya en el perfil
/// de la terminal, omitido con `--no-path` o no aplicable en esta
/// plataforma), y en cada agente detectado la skill intacta y al día y el
/// MCP ya registrado con este binario. El bloque de `AGENTS.md` también
/// cuenta (debe estar ya tal cual; sin proyecto no hay dónde ponerlo y
/// no bloquea), y el de `CLAUDE.md` cuando Claude Code está detectado
/// (tal cual, enlazado a ese `AGENTS.md` o importándolo). Los hooks de
/// cada agente detectado también cuentan; los de Grok, además, cuando
/// los cubre Claude Code (su archivo no se escribe).
fn nada_que_hacer(plan: &Plan) -> bool {
    if plan.project.as_ref().is_some_and(|p| !p.configured) {
        return false;
    }
    if plan.agents_md
        && !matches!(
            plan.agents_md_plan.estado,
            EstadoAgentsMd::YaEsta | EstadoAgentsMd::SinProyecto
        )
    {
        return false;
    }
    if plan.agents_md
        && matches!(
            plan.claude_md_plan.estado,
            EstadoAgentsMd::Ausente
                | EstadoAgentsMd::SinBloque
                | EstadoAgentsMd::Actualizable
                | EstadoAgentsMd::Malo(_)
        )
    {
        return false;
    }
    if !plan.mcview_on_path && !plan.path_plan.estado.cubierto() {
        return false;
    }
    let grok_cubierto = claude_cubre_a_grok(&plan.agents);
    plan.agents.iter().filter(|a| a.found).all(|a| {
        a.skill == "intact"
            && a.skill_version.as_deref() == Some(version())
            && matches!(
                a.mcp,
                McpEstado::Registrado | McpEstado::RegistradoSinCodemode(_)
            )
            && (!plan.hooks
                || matches!(
                    a.hooks.estado,
                    crate::cmd_setup_hooks::EstadoHooks::Instalado
                )
                || (a.id == "grok" && grok_cubierto))
    })
}

pub(crate) fn texto_resultado(salida: &SalidaAplicar) -> String {
    let mut s = String::from("\n  Result\n");
    for r in &salida.resultados {
        // El detalle del proyecto, `AGENTS.md` y `CLAUDE.md` lleva la ruta
        // del proyecto y el error de su toml, que vienen del repo; el de un
        // agente trae el bloque para pegar a mano, que son varias líneas de
        // mcview.
        let detalle = if matches!(r.area.as_str(), "project" | "AGENTS.md" | "CLAUDE.md") {
            display_message(&r.detalle)
        } else {
            r.detalle.replace('\n', "\n    ")
        };
        s.push_str(&format!(
            "    {:<8} {:<13} {}\n",
            r.estado, r.area, detalle
        ));
    }
    if !salida.raices.is_empty() {
        s.push_str("\n  Your product starts at\n");
        for raiz in &salida.raices {
            s.push_str(&format!("    {}\n", mcview_views::display(raiz)));
        }
    }
    if let Some((symbols, reachable, dead)) = salida.primera {
        s.push_str(&format!(
            "\n  First answer\n    {symbols} symbols · {reachable} reachable from product · {dead} dead candidates\n"
        ));
    }
    for w in &salida.warnings {
        s.push_str(&format!("\n  warning: {}\n", display_message(w)));
    }
    s.push_str("\n  Next: open a new terminal and restart your agents.\n");
    s
}

fn json_resultado(plan: &Plan, salida: &SalidaAplicar, nada: bool) -> Value {
    let mut v = json_plan(plan, false, true, false);
    let obj = v.as_object_mut().expect("objeto");
    obj.insert("applied".to_owned(), json!(true));
    obj.insert("nothing_written".to_owned(), json!(false));
    obj.insert("nothing_to_do".to_owned(), json!(nada));
    obj.insert(
        "results".to_owned(),
        Value::Array(
            salida
                .resultados
                .iter()
                .map(|r| {
                    json!({
                        "area": r.area,
                        "status": r.estado,
                        "detail": r.detalle,
                    })
                })
                .collect(),
        ),
    );
    let mut warnings = plan.warnings.clone();
    warnings.extend(salida.warnings.iter().cloned());
    obj.insert("warnings".to_owned(), json!(warnings));
    obj.insert("roots".to_owned(), json!(salida.raices));
    obj.insert(
        "first_answer".to_owned(),
        salida.primera.map(|(symbols, reachable, dead)| {
            json!({
                "symbols": symbols,
                "reachable_from_product": reachable,
                "dead_candidates": dead,
            })
        }).map_or(Value::Null, |x| x),
    );
    v
}

fn json_error(msg: &str, json: bool) -> i32 {
    if json {
        println!("{}", json!({"error": msg}));
        1
    } else {
        eprintln!("mcview setup: {msg}");
        eprintln!("{AYUDA}");
        2
    }
}

pub(crate) fn run(args: &[String]) -> i32 {
    let mut yes = false;
    let mut dry_run = false;
    let mut json = false;
    // T-RUST-19FU: hooks y bloque entran por defecto; `--hooks` y
    // `--agents-md` se siguen aceptando y no cambian nada, y las
    // opciones `--no-*` los dejan fuera (gana la última que se escribe).
    let mut hooks = true;
    let mut no_path = false;
    let mut remove = false;
    let mut agents_md = true;
    // Qué opciones de instalar se escribieron, así `--remove` las
    // rechaza aunque el valor final coincida con el defecto.
    let mut pidio_hooks = false;
    let mut pidio_agents_md = false;
    for a in args {
        match a.as_str() {
            "--yes" => yes = true,
            "--dry-run" => dry_run = true,
            "--json" => json = true,
            "--hooks" => {
                hooks = true;
                pidio_hooks = true;
            }
            "--no-hooks" => {
                hooks = false;
                pidio_hooks = true;
            }
            "--no-path" => no_path = true,
            "--remove" => remove = true,
            "--agents-md" => {
                agents_md = true;
                pidio_agents_md = true;
            }
            "--no-agents-md" => {
                agents_md = false;
                pidio_agents_md = true;
            }
            "-h" | "--help" => {
                println!("{AYUDA}");
                return 0;
            }
            otro => return json_error(&format!("unrecognized arguments: {otro}"), json),
        }
    }

    // `--remove` (T-ONB-12): deshacer solo lo que `setup` puso, con el
    // mismo plan/pregunta/salidas; no se combina con ninguna opción de
    // instalar (`--hooks`, `--no-path`, `--agents-md` y sus `--no-*`:
    // quitar no filtra por lo que se pidió al instalar).
    if remove {
        if pidio_hooks || no_path || pidio_agents_md {
            return json_error(
                "--remove cannot be combined with --hooks or --no-path, \
                 nor with --agents-md, --no-hooks or --no-agents-md",
                json,
            );
        }
        return crate::cmd_setup_remove::run(yes, dry_run, json);
    }

    let plan = detectar_actual(true, hooks, no_path, agents_md);
    let terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();

    match decidir(terminal, dry_run, yes, json) {
        Destino::Plan(code, nota) => {
            if json {
                println!("{}", json_for_display(json_plan(&plan, dry_run, yes, terminal)));
            } else {
                print!("{}", texto_plan(&plan, nota));
            }
            code
        }
        Destino::Aplicar { preguntar } => {
            if nada_que_hacer(&plan) {
                if json {
                    let salida = SalidaAplicar {
                        resultados: Vec::new(),
                        raices: Vec::new(),
                        primera: None,
                        warnings: Vec::new(),
                    };
                    println!("{}", json_for_display(json_resultado(&plan, &salida, true)));
                } else {
                    print!(
                        "{}  Everything is already set up. Nothing to do.\n",
                        texto_plan(&plan, "")
                    );
                    match &plan.path_plan.estado {
                        EstadoPath::YaEsta if !plan.mcview_on_path => println!(
                            "  (mcview is not on PATH in this terminal yet; {} already adds {} for new terminals)",
                            plan.path_plan
                                .perfil
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_default(),
                            plan.exe_dir.display()
                        ),
                        EstadoPath::Omitido => {
                            println!("  (PATH skipped: --no-path)");
                        }
                        EstadoPath::NoAplica(_) if !plan.mcview_on_path => println!(
                            "  (mcview is still not on PATH: add {} yourself)",
                            plan.exe_dir.display()
                        ),
                        _ => {}
                    }
                }
                return 0;
            }
            if !json {
                print!("{}", texto_plan(&plan, ""));
            }
            if preguntar {
                print!("  Apply? [Y/n] ");
                let _ = std::io::stdout().flush();
                let mut linea = String::new();
                match std::io::stdin().read_line(&mut linea) {
                    Ok(0) | Err(_) => {
                        if json {
                            println!(
                                "{}",
                                json!({"error": "no answer (end of input); nothing was written"})
                            );
                        } else {
                            println!("Nothing was written: no answer (end of input).");
                        }
                        return 2;
                    }
                    Ok(_) => {
                        if !confirmar(&linea) {
                            if json {
                                println!(
                                    "{}",
                                    json!({"applied": false, "nothing_written": true})
                                );
                            } else {
                                println!("Nothing was written.");
                            }
                            return 0;
                        }
                    }
                }
            }
            let salida = aplicar(&plan);
            let code = if salida.fallos() > 0 { 1 } else { 0 };
            if json {
                println!("{}", json_for_display(json_resultado(&plan, &salida, false)));
            } else {
                print!("{}", texto_resultado(&salida));
            }
            code
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_ruta_de_otro_binario_que_empieza_igual_no_es_esta() {
        let exe = Path::new("/bin/mcview");
        assert!(nombra_ruta("Command: /bin/mcview", exe));
        assert!(nombra_ruta("Command: /bin/mcview --mcp", exe));
        assert!(!nombra_ruta("Command: /bin/mcview-old", exe));
    }

    #[test]
    fn decidir_segun_terminal_dry_run_y_yes() {
        // --dry-run siempre muestra el plan y sale 0.
        assert!(matches!(
            decidir(false, true, false, false),
            Destino::Plan(0, _)
        ));
        assert!(matches!(
            decidir(true, true, false, false),
            Destino::Plan(0, _)
        ));
        // Sin terminal y sin --yes: el plan se muestra y se sale con 2.
        match decidir(false, false, false, false) {
            Destino::Plan(2, nota) => assert!(nota.contains("no terminal"), "{nota}"),
            otro => panic!("sin terminal no se aplica: {otro:?}"),
        }
        // Con terminal se aplica preguntando una sola vez.
        assert!(matches!(
            decidir(true, false, false, false),
            Destino::Aplicar { preguntar: true }
        ));
        // --yes aplica sin preguntar, haya terminal o no.
        assert!(matches!(
            decidir(true, false, true, false),
            Destino::Aplicar { preguntar: false }
        ));
        assert!(matches!(
            decidir(false, false, true, false),
            Destino::Aplicar { preguntar: false }
        ));
        // --json nunca pregunta: sin --yes muestra el plan (2 sin terminal).
        assert!(matches!(
            decidir(false, false, false, true),
            Destino::Plan(2, _)
        ));
        assert!(matches!(
            decidir(true, false, false, true),
            Destino::Plan(0, _)
        ));
    }

    #[test]
    fn confirmar_acepta_vacio_y_si_y_rechaza_el_resto() {
        for si in ["", "\n", "y", "Y", "yes", "YES", "  y  \n"] {
            assert!(confirmar(si), "{si:?} debe aplicar");
        }
        for no in ["n", "no", "N", "x", "quit"] {
            assert!(!confirmar(no), "{no:?} no debe aplicar");
        }
    }

    #[test]
    fn en_path_acepta_las_extensiones_de_windows() {
        // La misma lista de extensiones corre en cualquier plataforma: en
        // Windows es PATHEXT (.EXE/.CMD), y acá se prueba sin depender de que
        // el test corra en Windows.
        let base = crate::tmp_test::fixture("setup-enpath");
        std::fs::create_dir_all(&base).unwrap();
        for nombre in ["claude.exe", "codex.cmd"] {
            let ruta = base.join(nombre);
            std::fs::write(&ruta, b"").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o755))
                    .unwrap();
            }
        }
        let exts: Vec<String> = [".exe", ".cmd"].iter().map(|e| e.to_string()).collect();
        let dirs = vec![base.to_path_buf()];
        assert_eq!(
            en_path("claude", &dirs, &exts),
            Some(base.join("claude.exe"))
        );
        assert_eq!(
            en_path("codex", &dirs, &exts),
            Some(base.join("codex.cmd"))
        );
        assert_eq!(en_path("opencode", &dirs, &exts), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn el_jsonc_de_opencode_se_lee_sin_tocar_el_archivo() {
        let texto = "{\n  // comentario\n  \"mcp\": {\n    \"servers\": {\n      \"mcview\": {\n        \"type\": \"local\",\n        \"command\": [\"/opt/mcview\", \"--mcp\",],\n      },\n    },\n  },\n}\n";
        let v: Value = serde_json::from_str(&sin_comentarios_jsonc(texto)).unwrap();
        assert_eq!(
            comando_en_json(&v),
            Some(Some("/opt/mcview".to_owned()))
        );
        // La forma mcp.servers manda sobre la vieja mcp.mcview.
        let v2: Value = serde_json::from_str(
            "{\"mcp\":{\"mcview\":{\"command\":\"viejo\"},\"servers\":{\"mcview\":{\"command\":[\"nuevo\"]}}}}",
        )
        .unwrap();
        assert_eq!(comando_en_json(&v2), Some(Some("nuevo".to_owned())));
    }

    #[test]
    fn sin_codemode_solo_cuenta_la_entrada_vigente_de_opencode() {
        let doc = |t: &str| serde_json::from_str::<Value>(t).unwrap();
        // La forma anterior (opencode 1) no lleva la clave ni el consejo.
        assert!(!sin_codemode_opencode(&doc(
            "{\"mcp\":{\"mcview\":{\"command\":[\"mcview\",\"--mcp\"]}}}"
        )));
        // Vigente sin la clave: falta. Con `false` o con `true`: no se dice
        // nada (el `true` es elección de la persona).
        assert!(sin_codemode_opencode(&doc(
            "{\"mcp\":{\"servers\":{\"mcview\":{\"command\":[\"mcview\"]}}}}"
        )));
        assert!(!sin_codemode_opencode(&doc(
            "{\"mcp\":{\"servers\":{\"mcview\":{\"command\":[\"mcview\"],\"codemode\":false}}}}"
        )));
        assert!(!sin_codemode_opencode(&doc(
            "{\"mcp\":{\"servers\":{\"mcview\":{\"command\":[\"mcview\"],\"codemode\":true}}}}"
        )));
        assert!(!sin_codemode_opencode(&doc("{\"theme\":\"x\"}")));
    }

    /// Carpeta de config de opencode bajo la raíz temporal del caso, con
    /// `archivos` escritos (rutas relativas con `/`).
    fn dir_opencode_caso(
        raiz: &Path,
        caso: &str,
        archivos: &[(&str, &str)],
    ) -> PathBuf {
        let dir = raiz.join(caso).join("opencode");
        std::fs::create_dir_all(&dir).unwrap();
        for (nombre, texto) in archivos {
            std::fs::write(dir.join(nombre), texto).unwrap();
        }
        dir
    }

    #[test]
    fn codemode_en_json_plano_se_agrega_con_respaldo_y_conserva_lo_demas() {
        let raiz = crate::tmp_test::fixture("setup-codemode-json");
        let original = "{\"theme\":\"x\",\"mcp\":{\"servers\":{\
            \"mcview\":{\"type\":\"local\",\"command\":[\"/opt/mcview\",\"--mcp\"],\"enabled\":true},\
            \"otro\":{\"type\":\"local\",\"command\":[\"otrobin\",\"--mcp\"]}}}}";
        let dir = dir_opencode_caso(&raiz, "plano", &[("opencode.json", original)]);
        let ruta = dir.join("opencode.json");

        let nota = codemode_tras_registrar(Some(&dir));

        assert!(nota.contains("added \"codemode\": false"), "{nota}");
        assert!(nota.contains("backup:"), "{nota}");
        let doc: Value =
            serde_json::from_str(&std::fs::read_to_string(&ruta).unwrap()).unwrap();
        assert_eq!(doc["mcp"]["servers"]["mcview"]["codemode"], false, "{doc}");
        assert_eq!(doc["theme"], "x", "las claves ajenas quedan: {doc}");
        assert_eq!(
            doc["mcp"]["servers"]["otro"]["command"][0], "otrobin",
            "{doc}"
        );
        // La copia previa es el archivo tal cual estaba.
        let bak = dir.join("opencode.json.mcview-bak");
        assert_eq!(std::fs::read_to_string(&bak).unwrap(), original);
    }

    #[test]
    fn codemode_en_jsonc_con_comentarios_no_reescribe_el_archivo() {
        let raiz = crate::tmp_test::fixture("setup-codemode-jsonc");
        let original = "{\n  // nota a mano\n  \"mcp\": {\n    \"servers\": {\n      \"mcview\": {\n        \"type\": \"local\",\n        \"command\": [\"/opt/mcview\", \"--mcp\",],\n      },\n    },\n  },\n}\n";
        let dir = dir_opencode_caso(&raiz, "comentado", &[("opencode.jsonc", original)]);
        let ruta = dir.join("opencode.jsonc");

        let nota = codemode_tras_registrar(Some(&dir));

        assert_eq!(
            std::fs::read_to_string(&ruta).unwrap(),
            original,
            "byte a byte: los comentarios quedan"
        );
        assert!(!dir.join("opencode.jsonc.mcview-bak").exists());
        assert!(nota.contains("\"codemode\": false"), "{nota}");
        assert!(nota.contains("opencode.jsonc"), "{nota}");
        assert!(nota.contains("not rewritten"), "{nota}");
    }

    #[test]
    fn codemode_sin_archivo_o_sin_entrada_es_nota_y_no_crea_nada() {
        let raiz = crate::tmp_test::fixture("setup-codemode-sin");
        let dir = dir_opencode_caso(&raiz, "vacio", &[]);

        let nota = codemode_tras_registrar(Some(&dir));
        assert!(nota.contains("not found"), "{nota}");
        assert!(nota.contains("\"codemode\": false"), "{nota}");
        assert!(nota.contains("opencode.json"), "{nota}");
        assert!(!dir.join("opencode.json").exists(), "no se creó archivo");

        // Un archivo sin la entrada viva tampoco se toca.
        let otro = "{\"theme\":\"x\"}\n";
        std::fs::write(dir.join("opencode.json"), otro).unwrap();
        let nota = codemode_tras_registrar(Some(&dir));
        assert!(nota.contains("not found"), "{nota}");
        assert_eq!(std::fs::read_to_string(dir.join("opencode.json")).unwrap(), otro);

        // Ya con la clave: nada que agregar y nada que reescribir.
        let con = "{\"mcp\":{\"servers\":{\"mcview\":{\"codemode\":false,\"command\":[\"mcview\"]}}}}";
        std::fs::write(dir.join("opencode.json"), con).unwrap();
        let nota = codemode_tras_registrar(Some(&dir));
        assert!(nota.is_empty(), "{nota}");
        assert_eq!(std::fs::read_to_string(dir.join("opencode.json")).unwrap(), con);
    }

    #[test]
    fn el_bloque_para_pegar_de_opencode_trae_codemode() {
        let bloque = bloque_para_pegar("opencode", Path::new("/opt/mcview"));
        assert!(bloque.contains("\"codemode\": false"), "{bloque}");
        assert!(bloque.contains("\"mcp\""), "{bloque}");
    }

    #[test]
    fn las_raices_salen_de_surfaces_y_de_roots() {
        let texto = "[roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n\n[surfaces]\nmain = [\"app/main.py:create_app\"]\n";
        assert_eq!(
            raices_de(texto),
            vec!["app/main.py:create_app".to_owned(), "src/".to_owned()]
        );
        assert!(raices_de("no es toml {{{").is_empty());
    }
}
