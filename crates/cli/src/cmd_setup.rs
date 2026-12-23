//! `mcview setup [--yes] [--dry-run] [--json]` (T-ONB-08, parte 1): detecta
//! el proyecto, los agentes instalados, si `mcview` está en el `PATH` y qué
//! está ya hecho (config del proyecto, copia de la skill), y muestra el
//! plan. En esta parte nada se escribe: aplicar el plan es la parte 2.
//!
//! - Proyecto: el ancestro más cercano con `mcview.toml` o, si no hay, la
//!   raíz git (ancestro con `.git`). Fuera de proyecto no hay paso de proyecto.
//! - Agentes: se busca el ejecutable en el `PATH` (en Windows, con las
//!   extensiones de `PATHEXT`: un agente npm suele ser `.exe`/`.cmd`). No se
//!   ejecuta ningún agente para detectar: la presencia en el `PATH` basta.
//! - La carpeta de la skill de cada agente es la de `cmd_skill::destino_en`
//!   (personal), con las variables del entorno ya aplicadas vía
//!   `EntornoAgentes`.
//! - Sin terminal y sin `--yes` se muestra el plan y se sale con 2, sin
//!   esperar (INFORME 4.4). La decisión es una función pura (`decidir`) que
//!   recibe si hay terminal, para probarla sin una terminal real.

use crate::cmd_skill::{
    copia_intacta, destino_en, hay_copia, home_dir, version, EntornoAgentes, AGENTES,
};
use serde_json::{json, Value};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

const AYUDA: &str = "usage: mcview setup [--yes] [--dry-run] [--json]\n\
     detect the project, the installed agents and whether mcview is on PATH,\n\
     and show the plan; nothing is written (applying comes in a later step)\n\
     without a terminal and without --yes it shows the plan and exits 2;\n\
     --dry-run shows the plan and exits 0; --json prints the plan as one object.";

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

/// Un agente detectado y el estado de su copia personal de la skill:
/// `absent`, `intact` (calza con su manifiesto), `present` (hay copia, no
/// verificada intacta) o `unknown` (sin HOME no hay destino que mirar).
pub(crate) struct AgenteDet {
    pub(crate) id: &'static str,
    pub(crate) found: bool,
    pub(crate) path: Option<PathBuf>,
    pub(crate) skill_dest: Option<PathBuf>,
    pub(crate) skill: &'static str,
}

/// Un paso del plan. `done` es lo que la detección alcanza a saber sin
/// ejecutar a nadie: el registro MCP de un agente no se comprueba acá.
pub(crate) struct Paso {
    pub(crate) area: String,
    pub(crate) action: String,
    pub(crate) done: bool,
}

pub(crate) struct Plan {
    pub(crate) project: Option<Proyecto>,
    pub(crate) agents: Vec<AgenteDet>,
    pub(crate) mcview_on_path: bool,
    pub(crate) mcview_path: Option<PathBuf>,
    pub(crate) exe_dir: PathBuf,
    pub(crate) steps: Vec<Paso>,
}

/// La decisión de salida, como función pura: código de salida y nota que
/// cierra el plan. `--dry-run` siempre sale 0; sin terminal y sin `--yes`
/// sale 2 (no hay con quién confirmar); en el resto, 0.
fn decidir(terminal: bool, dry_run: bool, yes: bool) -> (i32, &'static str) {
    if dry_run {
        (0, "Dry run: nothing was written.")
    } else if !terminal && !yes {
        (
            2,
            "Nothing was written: no terminal to confirm. \
             Re-run with --yes to apply the plan.",
        )
    } else {
        (0, "Nothing was written: this step only shows the plan.")
    }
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

/// El proyecto de `cwd`: el ancestro más cercano con `mcview.toml`, que es el
/// que usan los demás comandos (en un monorepo puede estar bajo la raíz git);
/// si no hay, la raíz git. Los lenguajes salen de los manifiestos de la raíz, sin
/// recorrer el árbol (eso es `--init`).
fn detectar_proyecto(cwd: &Path) -> Option<Proyecto> {
    let con_toml = cwd
        .ancestors()
        .find(|a| a.join("mcview.toml").is_file());
    let git = cwd.ancestors().find(|a| a.join(".git").exists());
    let root = con_toml.or(git)?.to_path_buf();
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
    Some(Proyecto {
        root,
        configured,
        languages,
    })
}

/// Detecta proyecto, agentes, `PATH` y qué está ya hecho, y arma los pasos
/// del plan. Solo lee: ningún directorio se crea ni se modifica.
pub(crate) fn detectar(
    cwd: &Path,
    home: Option<&Path>,
    entorno: &EntornoAgentes,
    path_dirs: &[PathBuf],
    extensiones: &[String],
    exe: &Path,
) -> Plan {
    let project = detectar_proyecto(cwd);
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
            AgenteDet {
                id,
                found: found.is_some(),
                path: found,
                skill_dest: dest,
                skill,
            }
        })
        .collect();
    let mcview_path = en_path("mcview", path_dirs, extensiones);
    let mcview_on_path = mcview_path.is_some();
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
    let accion_path = match &mcview_path {
        Some(ruta) => format!("mcview already on PATH at {}", ruta.display()),
        None => format!("add {} to PATH", exe_dir.display()),
    };
    steps.push(Paso {
        area: "PATH".to_owned(),
        action: accion_path,
        done: mcview_on_path,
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
        let action = match a.skill {
            "intact" => format!(
                "skill already installed at {dest_txt}; register the MCP server"
            ),
            "present" => format!(
                "skill copy present at {dest_txt} (check it before overwriting); \
                 register the MCP server"
            ),
            _ => format!("install the skill at {dest_txt}, register the MCP server"),
        };
        steps.push(Paso {
            area: nombre_agente(a.id).to_owned(),
            action,
            done: false,
        });
    }

    Plan {
        project,
        agents,
        mcview_on_path,
        mcview_path,
        exe_dir,
        steps,
    }
}

/// La detección de `setup` armada desde el entorno del proceso: cwd, HOME,
/// variables de cada agente, `PATH`/`PATHEXT` y este ejecutable. La comparte
/// `doctor` (T-ONB-13) para no detectar dos veces lo mismo de dos maneras.
/// Solo lee: ningún directorio se crea ni se modifica.
pub(crate) fn detectar_actual() -> Plan {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let home = home_dir();
    let entorno = EntornoAgentes::desde_entorno();
    let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default();
    let extensiones = extensiones_path();
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("mcview"));
    detectar(
        &cwd,
        home.as_deref(),
        &entorno,
        &path_dirs,
        &extensiones,
        &exe,
    )
}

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
    s.push_str(&format!("    {:<13} {}\n", "project", proyecto_txt));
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
            paso.area, paso.action
        ));
    }
    s.push_str(&format!("\n  {nota}\n"));
    s
}

fn json_plan(
    plan: &Plan,
    dry_run: bool,
    yes: bool,
    terminal: bool,
) -> Value {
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
    json!({
        "version": version(),
        "project": project,
        "agents": agents,
        "path": {
            "mcview_on_path": plan.mcview_on_path,
            "mcview_at": plan.mcview_path.as_ref().map(|r| r.display().to_string()),
            "exe_dir": plan.exe_dir.display().to_string(),
        },
        "plan": steps,
        "dry_run": dry_run,
        "yes": yes,
        "terminal": terminal,
        "nothing_written": true,
    })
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
    for a in args {
        match a.as_str() {
            "--yes" => yes = true,
            "--dry-run" => dry_run = true,
            "--json" => json = true,
            "-h" | "--help" => {
                println!("{AYUDA}");
                return 0;
            }
            otro => return json_error(&format!("unrecognized arguments: {otro}"), json),
        }
    }

    let plan = detectar_actual();
    let terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let (code, nota) = decidir(terminal, dry_run, yes);
    if json {
        println!("{}", json_plan(&plan, dry_run, yes, terminal));
    } else {
        print!("{}", texto_plan(&plan, nota));
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decidir_segun_terminal_dry_run_y_yes() {
        // --dry-run sale 0 con o sin terminal.
        assert_eq!(decidir(false, true, false).0, 0);
        assert_eq!(decidir(true, true, false).0, 0);
        // Sin terminal y sin --yes: el plan se muestra y se sale con 2.
        assert_eq!(decidir(false, false, false).0, 2);
        let (_, nota) = decidir(false, false, false);
        assert!(nota.contains("no terminal"), "{nota}");
        // Con terminal, o con --yes, sale 0 (y en esta parte nada se aplica).
        assert_eq!(decidir(true, false, false).0, 0);
        assert_eq!(decidir(false, false, true).0, 0);
    }

    #[test]
    fn en_path_acepta_las_extensiones_de_windows() {
        // La misma lista de extensiones corre en cualquier plataforma: en
        // Windows es PATHEXT (.EXE/.CMD), y acá se prueba sin depender de que
        // el test corra en Windows.
        let base = std::env::temp_dir().join(format!(
            "mcview-setup-enpath-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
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
        let dirs = vec![base.clone()];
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
}
