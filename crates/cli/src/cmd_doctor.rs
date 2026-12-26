//! `mcview doctor [--json]` (T-ONB-13): qué falta y cómo arreglarlo.
//! Solo lee: no escribe ningún archivo (ni siquiera abre el índice, así que
//! tampoco toca su caché) y no ejecuta a ningún agente.
//!
//! - Reusa la detección de `setup` (`cmd_setup::detectar_actual`): proyecto,
//!   agentes instalados en el `PATH`, estado de la copia de la skill de cada
//!   agente presente y si `mcview` está en el `PATH`. El registro MCP lo lee
//!   de la config de cada agente (`cmd_doctor_mcp`), sin ejecutar su CLI.
//! - Una línea por revisión, en inglés (la salida visible va en inglés): el
//!   estado (`ok`, `problem`, `skip`), el área, el detalle y, si hay un
//!   comando que lo arregla, `fix: <comando>`. Un agente que no está en el
//!   `PATH` no es un problema (puede no usarse) y no tiene línea.
//! - Fuera de un proyecto, la revisión del proyecto sale `skip` y no cuenta
//!   como problema: `doctor` igual revisa la máquina.
//! - Sale con 1 si hay algún `problem` y con 0 si no; un argumento
//!   desconocido sale con 2 (1 con `--json`, que imprime el error), como en
//!   `setup` y `skill`.

use crate::cmd_common::json_for_display;
use crate::cmd_setup::{args_registro, detectar_actual, nombre_agente, AgenteDet, McpEstado, Plan};
use crate::cmd_skill::{home_dir, version, EntornoAgentes};
use crate::cmd_doctor_mcp::estado_leido;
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
    }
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

fn texto(rev: &[Revision], problemas: usize) -> String {
    let mut s = format!("mcview {} doctor\n", version());
    for r in rev {
        s.push_str(&format!("{}\n", linea(r)));
    }
    if problemas == 0 {
        s.push_str("doctor: no problems found\n");
    } else if problemas == 1 {
        s.push_str("doctor: 1 problem found\n");
    } else {
        s.push_str(&format!("doctor: {problemas} problems found\n"));
    }
    s
}

fn json_salida(rev: &[Revision], problemas: usize) -> Value {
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

    // doctor no pide hooks: su revisión no los cubre (T-ONB-13); la
    // detección compartida solo los mira cuando `setup` pasa --hooks.
    let mut plan = detectar_actual(false, false, false, false);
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
    if json {
        println!("{}", json_for_display(json_salida(&rev, problemas)));
    } else {
        print!("{}", texto(&rev, problemas));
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
