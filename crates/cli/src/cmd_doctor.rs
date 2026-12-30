//! `mcview doctor [--json]` (T-ONB-13): qué falta y cómo arreglarlo.
//! Solo lee: no escribe ningún archivo (ni siquiera abre el índice, así que
//! tampoco toca su caché) y no ejecuta a ningún agente.
//!
//! - Reusa la detección de `setup` (`cmd_setup::detectar_actual`): proyecto,
//!   agentes instalados en el `PATH`, estado de la copia de la skill de cada
//!   agente presente y si `mcview` está en el `PATH`. El registro MCP lo lee
//!   de la config de cada agente (`cmd_doctor_mcp`), sin ejecutar su CLI.
//! - Una línea por revisión, en inglés (la salida visible va en inglés): el
//!   estado (`ok`, `problem`, `advice`, `skip`), el área, el detalle y, si hay
//!   un comando que lo arregla, `fix: <comando>`. Un agente que no está en el
//!   `PATH` no es un problema (puede no usarse) y no tiene línea.
//! - Los hooks de cada agente detectado (`<Agente> hooks`) y la regla del
//!   proyecto (`agent rules`: `AGENTS.md`, y `CLAUDE.md` si hay Claude Code)
//!   salen `advice` —con `fix: mcview setup`— cuando faltan o son distintas:
//!   no cuentan como problema ni cambian el código de salida, porque se
//!   pueden haber dejado fuera a propósito; el cierre cuenta los consejos.
//!   Un archivo que no se puede leer sí es `problem`, como en las demás
//!   revisiones. En Codex, con los hooks instalados, la línea recuerda que
//!   se aprueban con `/hooks` (doctor no puede saber si ya se aprobaron), y
//!   los hooks de Grok valen si están los de Claude Code (Grok los lee).
//! - Los archivos con sintaxis que mcview no leyó entera salen en una línea
//!   `advice` (`files`), con la primera línea de cada uno; si no hay, nada.
//! - Fuera de un proyecto, la revisión del proyecto sale `skip` y no cuenta
//!   como problema: `doctor` igual revisa la máquina. La de `agent rules`
//!   también se salta (`skip`): sin raíz no hay archivo que revisar.
//! - Sale con 1 si hay algún `problem` y con 0 si no; un argumento
//!   desconocido sale con 2 (1 con `--json`, que imprime el error), como en
//!   `setup` y `skill`.

use crate::cmd_common::json_for_display;
use crate::cmd_setup::{args_registro, detectar_actual, nombre_agente, AgenteDet, McpEstado, Plan};
use crate::cmd_skill::{home_dir, version, EntornoAgentes};
use crate::cmd_doctor_mcp::estado_leido;
use crate::cmd_setup_agents_md::{EstadoAgentsMd, PlanAgentsMd};
use crate::cmd_setup_hooks::EstadoHooks;
use serde_json::{json, Value};
use std::path::Path;

const AYUDA: &str = "usage: mcview doctor [--json]\n\
     read-only checks, reusing the detection of `mcview setup`: one line per\n\
     check, with the command that fixes it; exits 1 when there are problems.\n\
     --json prints the checks as one object. Nothing is written.";

/// Una revisión: un área, su estado y el detalle en una sola línea.
struct Revision {
    area: String,
    status: &'static str,
    detail: String,
    fix: Option<String>,
}

fn ok(area: impl Into<String>, detail: String) -> Revision {
    Revision {
        area: area.into(),
        status: "ok",
        detail,
        fix: None,
    }
}

fn problem(area: impl Into<String>, detail: String, fix: String) -> Revision {
    Revision {
        area: area.into(),
        status: "problem",
        detail,
        fix: Some(fix),
    }
}

/// Un consejo: falta o es distinto, pero pudo dejarse fuera a propósito, así
/// que no cuenta como problema ni cambia el código de salida (T-RUST-19FV).
/// El arreglo es siempre `mcview setup`, la misma detección que se leyó acá.
fn advice(area: impl Into<String>, detail: String) -> Revision {
    Revision {
        area: area.into(),
        status: "advice",
        detail,
        fix: Some("mcview setup".to_owned()),
    }
}

/// Una ruta lista para pegar en la terminal: entre comillas si trae algo que
/// la shell interpretaría (un espacio, `$(…)`, `;`), tal cual si no. En
/// Windows van dobles, las únicas que entiende `cmd` (ahí `"` no puede ser
/// parte de un nombre).
fn para_pegar(ruta: &Path) -> String {
    let s = ruta.display().to_string();
    let simple = |c: char| c.is_alphanumeric() || "/\\:._-+@~".contains(c);
    if !s.is_empty() && s.chars().all(simple) {
        s
    } else if cfg!(windows) {
        format!("\"{s}\"")
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// La revisión del registro MCP de un agente. El arreglo registra el `mcview`
/// del `PATH` si lo hay: es el que `mcview update` mantiene al día.
fn revisar_mcp(a: &AgenteDet, plan: &Plan) -> Revision {
    let area = format!("{} MCP", nombre_agente(a.id));
    let exe = plan.mcview_path.as_deref().unwrap_or(&plan.exe);
    match &a.mcp {
        McpEstado::Registrado => ok(area, "server registered".to_owned()),
        // Consejo, no problema: el registro está y apunta a este binario;
        // solo falta la clave para que opencode muestre las herramientas.
        // No cambia el código de salida. Con `codemode: true` la entrada
        // llega como `Registrado` y acá no se dice nada.
        McpEstado::RegistradoSinCodemode(ruta) => ok(
            area,
            format!(
                "server registered; add \"codemode\": false to \
                 mcp.servers.mcview in {} so opencode shows the mcview \
                 tools directly",
                ruta.display()
            ),
        ),
        McpEstado::Ausente => {
            let args: Vec<String> = args_registro(a.id, exe)
                .iter()
                .map(|x| para_pegar(Path::new(x)))
                .collect();
            problem(
                area,
                "server not registered".to_owned(),
                format!("{} {}", a.id, args.join(" ")),
            )
        }
        McpEstado::Otro(cmd) => problem(
            area,
            format!("server runs another program: {cmd}"),
            format!("in that file, make its command {} --mcp", para_pegar(exe)),
        ),
        McpEstado::ConfigIlegible(ruta) => problem(
            area,
            format!("cannot read the MCP configuration: {ruta}"),
            "fix that file by hand and re-run mcview doctor".to_owned(),
        ),
        McpEstado::ConsultaFallida => Revision {
            area,
            status: "skip",
            detail: format!("server not checked; see: {} mcp list", a.id),
            fix: None,
        },
    }
}

/// Los hooks de Claude Code ya instalados, si Claude Code está detectado:
/// Grok también los lee de ese archivo, así que cubren a Grok. Es el estado
/// presente, no el plan de `setup` (allá también cuenta `Ausente`, porque
/// `setup` los va a instalar; acá «estar» es estar instalado).
fn claude_hooks_instalados(plan: &Plan) -> Option<String> {
    plan.agents
        .iter()
        .find(|a| {
            a.id == "claude"
                && a.found
                && matches!(a.hooks.estado, EstadoHooks::Instalado)
        })
        .and_then(|a| a.hooks.dest.as_ref())
        .map(|d| d.display().to_string())
}

/// La revisión de los hooks de un agente (T-RUST-19FV): la misma detección
/// de `setup --hooks`, leída sin pedirla ejecutar. Lo que falta o es
/// distinto es `advice`; lo que no se puede leer es `problem`.
fn revisar_hooks(a: &AgenteDet, plan: &Plan) -> Revision {
    let area = format!("{} hooks", nombre_agente(a.id));
    if a.id == "grok" {
        if let Some(claude_dest) = claude_hooks_instalados(plan) {
            let dest_txt = a
                .hooks
                .dest
                .as_ref()
                .map(|d| d.display().to_string())
                .unwrap_or_default();
            return ok(
                area,
                format!(
                    "Grok uses the Claude Code hooks at {claude_dest}; its own \
                     hooks file at {dest_txt} is not needed"
                ),
            );
        }
    }
    let dest_txt = a
        .hooks
        .dest
        .as_ref()
        .map(|d| d.display().to_string())
        .unwrap_or_default();
    match &a.hooks.estado {
        EstadoHooks::Instalado => {
            let mut detail = format!("hooks installed at {dest_txt}");
            if a.id == "codex" {
                // Codex no corre hooks nuevos hasta aprobarlos con /hooks y
                // doctor no puede saber si ya se aprobaron: se recuerda sin
                // darlo por problema ni por consejo pendiente.
                detail.push_str(
                    "; approve them with /hooks in Codex (doctor cannot tell \
                     whether they were approved)",
                );
            }
            ok(area, detail)
        }
        EstadoHooks::Ausente => advice(area, format!("hooks not installed at {dest_txt}")),
        EstadoHooks::VersionAnterior => advice(
            area,
            format!(
                "an earlier published version of the plugin is installed at \
                 {dest_txt}; renew it with `mcview setup`"
            ),
        ),
        EstadoHooks::Distinto => {
            advice(area, format!("a different plugin is installed at {dest_txt}"))
        }
        EstadoHooks::Ilegible => problem(
            area,
            format!("cannot read the hooks at {dest_txt}"),
            "fix that file by hand and re-run mcview doctor".to_owned(),
        ),
        EstadoHooks::SinDestino => problem(
            area,
            "cannot check the hooks: no HOME".to_owned(),
            "set HOME (or USERPROFILE) and re-run mcview doctor".to_owned(),
        ),
        EstadoHooks::NoPedido => Revision {
            area,
            status: "skip",
            detail: "hooks not checked".to_owned(),
            fix: None,
        },
    }
}

/// La frase de un archivo de reglas en el detalle de `agent rules`.
fn frase_regla(ruta_txt: &str, estado: &EstadoAgentsMd) -> String {
    match estado {
        EstadoAgentsMd::Ausente => format!("{ruta_txt} does not exist"),
        EstadoAgentsMd::SinBloque => format!("no mcview block in {ruta_txt}"),
        EstadoAgentsMd::YaEsta => format!("mcview block already present in {ruta_txt}"),
        EstadoAgentsMd::Actualizable => {
            format!("mcview block in {ruta_txt} is outdated")
        }
        // El mensaje viene del archivo (error de lectura, marcas rotas): en
        // una sola línea, como el error del `mcview.toml`.
        EstadoAgentsMd::Malo(msg) => {
            format!("cannot check {ruta_txt}: {}", msg.replace('\n', " "))
        }
        EstadoAgentsMd::EnlaceAAgents => format!(
            "{ruta_txt} is a link to AGENTS.md; the mcview block goes to \
             AGENTS.md only"
        ),
        EstadoAgentsMd::ImportaAgents => format!(
            "{ruta_txt} already imports AGENTS.md (@AGENTS.md); the mcview \
             block goes to AGENTS.md only"
        ),
        EstadoAgentsMd::SinProyecto => "skipped: not in a project".to_owned(),
        EstadoAgentsMd::SinClaude => {
            "CLAUDE.md: Claude Code is not detected".to_owned()
        }
    }
}

/// La revisión de la regla del proyecto (T-RUST-19FV): una sola línea
/// `agent rules` con el `AGENTS.md` y, si hay Claude Code, el `CLAUDE.md`,
/// en la misma detección de `setup`. Lo que falta o está desactualizado es
/// `advice`; lo que no se puede leer (`Malo`) es `problem`. Sin proyecto se
/// salta (`skip`).
fn revisar_agent_rules(plan: &Plan) -> Revision {
    let area = "agent rules";
    if plan.project.is_none()
        || matches!(plan.agents_md_plan.estado, EstadoAgentsMd::SinProyecto)
    {
        return Revision {
            area: area.to_owned(),
            status: "skip",
            detail: "skipped: not in a project".to_owned(),
            fix: None,
        };
    }
    let claude_detectado = plan
        .agents
        .iter()
        .any(|a| a.id == "claude" && a.found);
    let mut planes: Vec<(&PlanAgentsMd, &str)> =
        vec![(&plan.agents_md_plan, "AGENTS.md")];
    if claude_detectado {
        planes.push((&plan.claude_md_plan, "CLAUDE.md"));
    }
    let mut partes: Vec<String> = Vec::new();
    let mut hay_problema = false;
    let mut hay_consejo = false;
    for (archivo, nombre) in planes {
        if matches!(archivo.estado, EstadoAgentsMd::SinClaude) {
            continue;
        }
        match &archivo.estado {
            EstadoAgentsMd::Malo(_) => hay_problema = true,
            EstadoAgentsMd::Ausente
            | EstadoAgentsMd::SinBloque
            | EstadoAgentsMd::Actualizable => hay_consejo = true,
            _ => {}
        }
        let ruta_txt = archivo
            .ruta
            .as_ref()
            .map(|r| r.display().to_string())
            .unwrap_or_else(|| nombre.to_owned());
        partes.push(frase_regla(&ruta_txt, &archivo.estado));
    }
    let detail = partes.join("; ");
    if hay_problema {
        problem(
            area,
            detail,
            "fix that file by hand and re-run mcview doctor".to_owned(),
        )
    } else if hay_consejo {
        advice(area, detail)
    } else {
        ok(area, detail)
    }
}

/// Los archivos con una parte que mcview no supo leer: alrededor de esa línea
/// pueden faltar símbolos o usos. Es un consejo, y no hay comando que lo
/// arregle: suele ser sintaxis más nueva que la gramática. Sin ninguno, no
/// hay línea.
fn revisar_lectura(root: &Path) -> Option<Revision> {
    const TOPE: usize = 3;
    let cfg = mcview_facts::Config::load(&root.join("mcview.toml")).ok()?;
    let partes = mcview_index::unread_parts(&cfg).ok()?;
    if partes.is_empty() {
        return None;
    }
    let plural = if partes.len() == 1 { "" } else { "s" };
    let mut detail = format!(
        "{} file{plural} with syntax mcview could not read in full (uses near that line may be missing): ",
        partes.len()
    );
    let primeros: Vec<String> =
        partes.iter().take(TOPE).map(|(rel, linea)| format!("{rel}:{linea}")).collect();
    detail.push_str(&primeros.join(", "));
    if partes.len() > TOPE {
        detail.push_str(&format!(" and {} more", partes.len() - TOPE));
    }
    Some(Revision { area: "files".to_owned(), status: "advice", detail, fix: None })
}

/// Las revisiones de `doctor` sobre la detección de `setup`, más la lectura
/// de `mcview.toml` (solo lee el archivo) cuando el proyecto ya está
/// configurado. Función pura sobre el `Plan`: quien llama decide cómo
/// imprimirla y con qué código salir.
fn revisar(plan: &Plan) -> Vec<Revision> {
    let mut rev: Vec<Revision> = Vec::new();
    match &plan.project {
        None => rev.push(Revision {
            area: "project".to_owned(),
            status: "skip",
            detail: "not in a project (no mcview.toml or git root above)".to_owned(),
            fix: None,
        }),
        Some(p) if !p.configured => {
            let toml = p.root.join("mcview.toml");
            rev.push(problem(
                "project",
                format!("no mcview.toml at {}", toml.display()),
                format!("cd {} && mcview --init", para_pegar(&p.root)),
            ));
        }
        Some(p) => {
            let toml = p.root.join("mcview.toml");
            match mcview_facts::Config::load(&toml) {
                Ok(_) => rev.push(ok(
                    "project",
                    format!("mcview.toml at {}", toml.display()),
                )),
                Err(e) => rev.push(problem(
                    "project",
                    format!(
                        "mcview.toml does not parse: {}",
                        e.replace('\n', " ")
                    ),
                    format!(
                        "fix {} by hand, or re-derive it with: cd {} && mcview --init --force",
                        toml.display(),
                        para_pegar(&p.root)
                    ),
                )),
            }
        }
    }
    if let Some(p) = plan.project.as_ref().filter(|p| p.configured) {
        rev.extend(revisar_lectura(&p.root));
    }
    match &plan.mcview_path {
        Some(ruta) => rev.push(ok(
            "PATH",
            format!("mcview found at {}", ruta.display()),
        )),
        None => rev.push(problem(
            "PATH",
            format!(
                "mcview not on PATH (this binary: {})",
                plan.exe_dir.display()
            ),
            format!("add {} to PATH", plan.exe_dir.display()),
        )),
    }
    for a in &plan.agents {
        if !a.found {
            continue;
        }
        let area = nombre_agente(a.id);
        let dest_txt = a
            .skill_dest
            .as_ref()
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        rev.push(match a.skill {
            "intact" => ok(area, format!("skill installed at {dest_txt}")),
            "present" => problem(
                area,
                format!("skill copy at {dest_txt} is not intact"),
                format!("mcview skill --setup {} --force", a.id),
            ),
            "unknown" => problem(
                area,
                "cannot check the skill copy: no HOME".to_owned(),
                "set HOME (or USERPROFILE) and re-run mcview doctor".to_owned(),
            ),
            _ => problem(
                area,
                format!("no skill copy at {dest_txt}"),
                format!("mcview skill --setup {}", a.id),
            ),
        });
        rev.push(revisar_mcp(a, plan));
        rev.push(revisar_hooks(a, plan));
    }
    rev.push(revisar_agent_rules(plan));
    rev
}

/// El texto de una revisión, siempre en una línea: el error de lectura de
/// `mcview.toml` ya viene sin saltos (se reemplazaron al construir el
/// detalle) y ninguna ruta los trae.
fn linea(r: &Revision) -> String {
    let base = format!("{:<8} {:<15} {}", r.status, r.area, r.detail);
    // Las rutas y el error del toml vienen del repo (T-SEG-01).
    mcview_views::display_message(&match &r.fix {
        Some(fix) => format!("{base} — fix: {fix}"),
        None => base,
    })
}

fn texto(rev: &[Revision], problemas: usize, consejos: usize) -> String {
    let mut s = format!("mcview {} doctor\n", version());
    for r in rev {
        s.push_str(&format!("{}\n", linea(r)));
    }
    if problemas == 0 {
        s.push_str("doctor: no problems found");
    } else if problemas == 1 {
        s.push_str("doctor: 1 problem found");
    } else {
        s.push_str(&format!("doctor: {problemas} problems found"));
    }
    // El cierre cuenta los consejos, sin que cambien el código de salida.
    if consejos == 1 {
        s.push_str("; 1 advice\n");
    } else if consejos > 1 {
        s.push_str(&format!("; {consejos} advice\n"));
    } else {
        s.push('\n');
    }
    s
}

fn json_salida(rev: &[Revision], problemas: usize, consejos: usize) -> Value {
    let checks: Vec<Value> = rev
        .iter()
        .map(|r| {
            json!({
                "area": r.area,
                "status": r.status,
                "detail": r.detail,
                "fix": r.fix,
            })
        })
        .collect();
    json!({
        "version": version(),
        "ok": problemas == 0,
        "problems": problemas,
        "advice": consejos,
        "checks": checks,
        "nothing_written": true,
    })
}

fn json_error(msg: &str, json: bool) -> i32 {
    if json {
        println!("{}", json!({"error": msg}));
        1
    } else {
        eprintln!("mcview doctor: {msg}");
        eprintln!("{AYUDA}");
        2
    }
}

pub(crate) fn run(args: &[String]) -> i32 {
    let mut json = false;
    for a in args {
        match a.as_str() {
            "--json" => json = true,
            "-h" | "--help" => {
                println!("{AYUDA}");
                return 0;
            }
            otro => return json_error(&format!("unrecognized arguments: {otro}"), json),
        }
    }

    // La detección compartida con `setup` incluye los hooks y el bloque de
    // reglas (T-RUST-19FV), siempre solo leyendo: sin consultar el MCP por
    // CLI (doctor no ejecuta a nadie) y sin aplicar nada.
    let mut plan = detectar_actual(false, true, false, true);
    let entorno = EntornoAgentes::desde_entorno();
    let home = home_dir();
    let raiz = plan.project.as_ref().map(|p| p.root.clone());
    for a in plan.agents.iter_mut().filter(|a| a.found) {
        a.mcp = estado_leido(
            a.id,
            raiz.as_deref(),
            home.as_deref(),
            &entorno,
            &plan.exe,
            plan.mcview_path.as_deref(),
        );
    }
    let rev = revisar(&plan);
    let problemas = rev.iter().filter(|r| r.status == "problem").count();
    let consejos = rev.iter().filter(|r| r.status == "advice").count();
    if json {
        println!(
            "{}",
            json_for_display(json_salida(&rev, problemas, consejos))
        );
    } else {
        print!("{}", texto(&rev, problemas, consejos));
    }
    if problemas == 0 {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd_setup::Proyecto;
    use std::path::PathBuf;

    fn plan_base() -> Plan {
        Plan {
            project: None,
            hogar: None,
            agents: Vec::new(),
            hooks: false,
            agents_md: false,
            agents_md_plan: crate::cmd_setup_agents_md::PlanAgentsMd {
                ruta: None,
                estado: crate::cmd_setup_agents_md::EstadoAgentsMd::SinProyecto,
            },
            claude_md_plan: crate::cmd_setup_agents_md::PlanAgentsMd {
                ruta: None,
                estado: crate::cmd_setup_agents_md::EstadoAgentsMd::SinClaude,
            },
            mcview_on_path: true,
            mcview_path: Some(PathBuf::from("/bin/mcview")),
            // T-ONB-10 plumbing: `doctor` no usa el perfil, solo el
            // `Plan` compartido; este valor no se lee acá.
            path_plan: crate::cmd_setup_path::PathPlan {
                shell: crate::cmd_setup_path::Shell::Posix,
                perfil: None,
                hogar: None,
                estado: crate::cmd_setup_path::EstadoPath::NoAplica(
                    "setup does not edit your shell profile on this platform".to_owned(),
                ),
            },
            dir_opencode: None,
            exe: PathBuf::from("/bin/mcview"),
            exe_dir: PathBuf::from("/bin"),
            steps: Vec::new(),
            warnings: Vec::new(),
        }
    }

    #[test]
    fn fuera_de_proyecto_la_revision_salta_y_no_es_problema() {
        let rev = revisar(&plan_base());
        assert_eq!(rev[0].status, "skip");
        assert_eq!(rev[0].area, "project");
        assert!(rev.iter().all(|r| r.status != "problem"), "{:?}", rev.iter().map(|r| r.area.clone()).collect::<Vec<_>>());
    }

    #[test]
    fn sin_home_la_skill_no_se_puede_revisar_y_es_problema() {
        let mut plan = plan_base();
        plan.agents.push(AgenteDet {
            id: "claude",
            found: true,
            path: Some(PathBuf::from("/bin/claude")),
            skill_dest: None,
            skill: "unknown",
            skill_version: None,
            mcp: McpEstado::ConsultaFallida,
            hooks: crate::cmd_setup_hooks::HooksAgente::no_pedido(),
            legacy: None,
        });
        let rev = revisar(&plan);
        let claude = rev.iter().find(|r| r.area == "Claude Code").expect("línea de Claude");
        assert_eq!(claude.status, "problem");
        assert!(claude.detail.contains("no HOME"), "{}", claude.detail);
        let fix = claude.fix.as_deref().unwrap_or("");
        assert!(fix.contains("HOME"), "{fix}");
    }

    fn agente_con_hooks(
        id: &'static str,
        hooks: crate::cmd_setup_hooks::HooksAgente,
    ) -> AgenteDet {
        AgenteDet {
            id,
            found: true,
            path: Some(PathBuf::from("/bin/agente")),
            skill_dest: None,
            skill: "intact",
            skill_version: None,
            mcp: McpEstado::Registrado,
            hooks,
            legacy: None,
        }
    }

    fn hooks_para(estado: EstadoHooks, dest: Option<PathBuf>) -> crate::cmd_setup_hooks::HooksAgente {
        crate::cmd_setup_hooks::HooksAgente { dest, estado }
    }

    #[test]
    fn hooks_ausentes_son_consejo_con_setup_e_ilegibles_problema() {
        let mut plan = plan_base();
        plan.agents.push(agente_con_hooks(
            "claude",
            hooks_para(EstadoHooks::Ausente, Some(PathBuf::from("/inicio/.claude/settings.json"))),
        ));
        let rev = revisar(&plan);
        let linea_hooks = rev
            .iter()
            .find(|r| r.area == "Claude Code hooks")
            .expect("línea de hooks");
        assert_eq!(linea_hooks.status, "advice");
        assert_eq!(linea_hooks.fix.as_deref(), Some("mcview setup"));

        let mut plan = plan_base();
        plan.agents.push(agente_con_hooks(
            "claude",
            hooks_para(
                EstadoHooks::Ilegible,
                Some(PathBuf::from("/inicio/.claude/settings.json")),
            ),
        ));
        let rev = revisar(&plan);
        let linea_hooks = rev
            .iter()
            .find(|r| r.area == "Claude Code hooks")
            .expect("línea de hooks ilegibles");
        assert_eq!(linea_hooks.status, "problem");
        assert!(linea_hooks.detail.contains("cannot read"), "{}", linea_hooks.detail);
    }

    #[test]
    fn grok_vale_con_los_hooks_instalados_de_claude_y_falla_sin_ellos() {
        let instalados = hooks_para(
            EstadoHooks::Instalado,
            Some(PathBuf::from("/inicio/.claude/settings.json")),
        );
        let mut plan = plan_base();
        plan.agents.push(agente_con_hooks("claude", instalados));
        plan.agents.push(agente_con_hooks(
            "grok",
            hooks_para(
                EstadoHooks::Ausente,
                Some(PathBuf::from("/inicio/.grok/hooks/mcview.json")),
            ),
        ));
        let rev = revisar(&plan);
        let grok = rev
            .iter()
            .find(|r| r.area == "Grok hooks")
            .expect("línea de hooks de Grok");
        assert_eq!(grok.status, "ok", "{}", grok.detail);
        assert!(grok.detail.contains("Claude Code hooks"), "{}", grok.detail);

        let mut plan = plan_base();
        plan.agents.push(agente_con_hooks(
            "grok",
            hooks_para(
                EstadoHooks::Ausente,
                Some(PathBuf::from("/inicio/.grok/hooks/mcview.json")),
            ),
        ));
        let rev = revisar(&plan);
        let grok = rev
            .iter()
            .find(|r| r.area == "Grok hooks")
            .expect("línea de hooks de Grok sin Claude");
        assert_eq!(grok.status, "advice");
    }

    /// Los tres casos del plugin de opencode (T-RUST-19GW): el actual
    /// (también con cabecera, que `detectar_hooks` ya trae como
    /// `Instalado`) es `ok`; el de una versión publicada anterior es
    /// `advice` que dice que es anterior y cómo renovarlo; el ajeno
    /// conserva el mensaje de hoy.
    #[test]
    fn plugin_opencode_actual_ok_anterior_consejo_y_ajeno_el_mensaje_de_hoy() {
        let dest = Some(PathBuf::from("/inicio/.config/opencode/plugin/mcview.js"));

        let mut plan = plan_base();
        plan.agents.push(agente_con_hooks(
            "opencode",
            hooks_para(EstadoHooks::Instalado, dest.clone()),
        ));
        let rev = revisar(&plan);
        let linea = rev.iter().find(|r| r.area == "opencode hooks").expect("línea del plugin");
        assert_eq!(linea.status, "ok", "{}", linea.detail);
        assert!(linea.detail.contains("installed"), "{}", linea.detail);

        let mut plan = plan_base();
        plan.agents.push(agente_con_hooks(
            "opencode",
            hooks_para(EstadoHooks::VersionAnterior, dest.clone()),
        ));
        let rev = revisar(&plan);
        let linea = rev.iter().find(|r| r.area == "opencode hooks").expect("línea anterior");
        assert_eq!(linea.status, "advice", "{}", linea.detail);
        assert!(
            linea.detail.contains("earlier published version"),
            "{}",
            linea.detail
        );
        assert!(linea.detail.contains("mcview.js"), "{}", linea.detail);
        assert!(
            linea.detail.contains("renew") && linea.detail.contains("mcview setup"),
            "dice cómo renovarlo: {}",
            linea.detail
        );
        assert_eq!(linea.fix.as_deref(), Some("mcview setup"));

        let mut plan = plan_base();
        plan.agents.push(agente_con_hooks(
            "opencode",
            hooks_para(EstadoHooks::Distinto, dest),
        ));
        let rev = revisar(&plan);
        let linea = rev.iter().find(|r| r.area == "opencode hooks").expect("línea ajena");
        assert_eq!(linea.status, "advice", "{}", linea.detail);
        assert!(
            linea.detail.contains("a different plugin is installed at"),
            "el mensaje de hoy: {}",
            linea.detail
        );
    }

    #[test]
    fn reglas_malas_son_problema_y_desactualizadas_consejo() {
        let mut plan = plan_base();
        plan.project = Some(Proyecto {
            root: PathBuf::from("/repo"),
            configured: true,
            languages: Vec::new(),
        });
        plan.agents_md_plan = crate::cmd_setup_agents_md::PlanAgentsMd {
            ruta: Some(PathBuf::from("/repo/AGENTS.md")),
            estado: EstadoAgentsMd::Malo("could not be read (X)".to_owned()),
        };
        let rev = revisar(&plan);
        let reglas = rev
            .iter()
            .find(|r| r.area == "agent rules")
            .expect("línea de reglas");
        assert_eq!(reglas.status, "problem");
        assert!(reglas.detail.contains("could not be read"), "{}", reglas.detail);

        let mut plan = plan_base();
        plan.project = Some(Proyecto {
            root: PathBuf::from("/repo"),
            configured: true,
            languages: Vec::new(),
        });
        plan.agents_md_plan = crate::cmd_setup_agents_md::PlanAgentsMd {
            ruta: Some(PathBuf::from("/repo/AGENTS.md")),
            estado: EstadoAgentsMd::Actualizable,
        };
        let rev = revisar(&plan);
        let reglas = rev
            .iter()
            .find(|r| r.area == "agent rules")
            .expect("línea de reglas desactualizadas");
        assert_eq!(reglas.status, "advice");
        assert_eq!(reglas.fix.as_deref(), Some("mcview setup"));
        assert!(reglas.detail.contains("outdated"), "{}", reglas.detail);
    }

    #[test]
    fn proyecto_sin_toml_nombra_el_comando_init() {
        let mut plan = plan_base();
        plan.project = Some(Proyecto {
            root: PathBuf::from("/repo"),
            configured: false,
            languages: Vec::new(),
        });
        let rev = revisar(&plan);
        assert_eq!(rev[0].status, "problem");
        let fix = rev[0].fix.as_deref().unwrap_or("");
        assert!(fix.contains("mcview --init"), "{fix}");
        assert!(!linea(&rev[0]).contains('\n'));
    }

    /// El arreglo se pega en una terminal: un espacio no puede partir la
    /// ruta, ni el nombre de una carpeta ejecutar nada.
    #[test]
    fn la_ruta_del_arreglo_se_puede_pegar() {
        assert_eq!(para_pegar(Path::new("/repo/mi-app_1.0")), "/repo/mi-app_1.0");
        let (espacio, orden) = if cfg!(windows) {
            ("\"/mi repo\"", "\"/a$(x)\"")
        } else {
            ("'/mi repo'", "'/a$(x)'")
        };
        assert_eq!(para_pegar(Path::new("/mi repo")), espacio);
        assert_eq!(para_pegar(Path::new("/a$(x)")), orden);
        if !cfg!(windows) {
            assert_eq!(para_pegar(Path::new("/d'or")), "'/d'\\''or'");
        }
    }
}
