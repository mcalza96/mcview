//! `mcview setup --remove` (T-ONB-12): deshace solo lo que `setup`
//! puso, con el mismo plan, la misma confirmación (`Remove? [Y/n]`,
//! `--yes`, `--dry-run`, `--json`; sin terminal ni `--yes` sale con 2)
//! y las mismas salidas que `setup`. Nunca restaura desde una copia
//! previa: edita lo actual y lo que el usuario cambió después de
//! `setup` queda; las copias previas (`.mcview-bak`) se nombran y se
//! dejan. `mcview.toml` es del proyecto y se conserva siempre.
//!
//! Qué quita, pieza a pieza:
//!
//! - Proyecto: el índice `<raíz>/.mcview` que construye la primera
//!   respuesta. `mcview.toml` no se toca.
//! - `AGENTS.md` y `CLAUDE.md`: solo el bloque entre marcas en la raíz
//!   (T-ONB-17 y T-RUST-19FU); si el archivo quedó vacío porque solo
//!   tenía el bloque, se borra (un enlace se conserva y su destino
//!   queda vacío). Marcas rotas o un enlace hacia fuera del proyecto no
//!   se tocan y se nombran. Un `CLAUDE.md` enlazado al `AGENTS.md` o que
//!   lo importa con `@AGENTS.md` no tiene bloque propio que quitar.
//! - `PATH`: solo el bloque entre marcas, en cualquiera de los
//!   perfiles que `setup` puede elegir (la terminal pudo cambiar
//!   desde entonces); una línea `PATH` escrita a mano, fuera del
//!   bloque, no se toca. Un bloque con una sola marca o editado a
//!   mano no se toca y se nombra (`cmd_setup_path`).
//! - Skill: con el código de `mcview skill --remove`
//!   (`cmd_skill::quitar`), también la copia vieja de Codex; lo
//!   modificado a mano queda y se nombra.
//! - MCP: con el comando del propio agente, igual que se registra
//!   (`args_quitar_mcp`), y solo el servidor `mcview` si apunta a
//!   este binario. Si el agente no está o el comando falla, se dice
//!   cuál correr a mano y el resto sigue.
//! - Hooks: solo las entradas cuyo comando es `mcview hook`
//!   (`cmd_setup_hooks::quitar_hooks`); un JSON que no se puede
//!   interpretar no se toca y se dice cómo hacerlo a mano.
//!
//! Un archivo que creó `setup` y queda sin contenido se borra; uno
//! del usuario queda, aunque quede vacío (la copia previa que
//! `setup` dejó al tocarlo es la señal de que existía).

use crate::cmd_common::json_for_display;
use crate::cmd_setup::{
    args_quitar_mcp, comando_quitar_mcp, confirmar, correr, detectar_actual, estado_opencode,
    nombre_agente, texto_resultado, McpEstado, Paso, PasoResultado, Plan, Proyecto,
    SalidaAplicar,
};
use crate::cmd_setup_agents_md::{EstadoAgentsMd, PlanAgentsMd};
use crate::cmd_setup_hooks::{detectar_quitar_hooks, quitar_hooks, EstadoQuitarHooks};
use crate::cmd_setup_path::{perfiles_candidatos, quitar_de_perfil, sin_bloque, CambioQuitar};
use crate::cmd_skill::{hay_copia, home_dir, quitar, version, EntornoAgentes};
use mcview_views::display_message;
use serde_json::{json, Value};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

/// Lo que hay que hacer al quitar: mostrar el plan y salir con un
/// código (y la nota de cierre), o aplicar —con pregunta si hay
/// terminal y no se pidió `--yes`—, como en `setup`.
#[derive(Debug)]
enum DestinoQuitar {
    Plan(i32, &'static str),
    Aplicar { preguntar: bool },
}

fn decidir_quitar(terminal: bool, dry_run: bool, yes: bool, json: bool) -> DestinoQuitar {
    let sin_terminal = "Nothing was removed: no terminal to confirm. \
                        Re-run with --yes to remove.";
    if dry_run {
        DestinoQuitar::Plan(0, "Dry run: nothing was removed.")
    } else if yes {
        DestinoQuitar::Aplicar { preguntar: false }
    } else if json {
        if terminal {
            DestinoQuitar::Plan(
                0,
                "Nothing was written: --json shows the plan; add --yes to remove it.",
            )
        } else {
            DestinoQuitar::Plan(2, sin_terminal)
        }
    } else if !terminal {
        DestinoQuitar::Plan(2, sin_terminal)
    } else {
        DestinoQuitar::Aplicar { preguntar: true }
    }
}

/// El estado del bloque de `PATH` en un perfil candidato.
enum EstadoPerfilQuitar {
    /// Hay un bloque nuestro tal cual: se quita al aplicar.
    Presente,
    /// Hay marcas pero el bloque no es el nuestro (una sola marca,
    /// duplicadas, editado a mano) o no se pudo leer: no se toca.
    Malo(String),
}

struct PerfilQuitar {
    perfil: PathBuf,
    estado: EstadoPerfilQuitar,
}

/// Qué hay con el índice `.mcview` del proyecto.
enum Indice {
    /// No hay proyecto o no hay índice.
    Ninguno,
    /// Es el directorio que `setup` construye: se borra al aplicar.
    Borrar(PathBuf),
    /// Hay algo en esa ruta que no es ese directorio: no se toca.
    Intocable(PathBuf),
}

/// El estado del registro MCP `mcview` de un agente, para quitarlo.
#[derive(Clone)]
enum McpQuitar {
    /// Registrado con este binario: se quita con la CLI del agente.
    Quitar,
    /// Registrado, pero apuntando a otro comando: no es lo que
    /// `setup` puso, no se toca.
    Otro(String),
    /// La config existe pero no se puede interpretar como JSON
    /// (opencode): se intenta el comando del agente igual.
    Ilegible(String),
    /// Sin registro (o sin evidencia de que lo haya).
    Ausente,
    /// No se pudo comprobar (la consulta a la CLI falló): se intenta
    /// quitar igual, como `setup` intenta registrar.
    Intentar,
}

impl McpQuitar {
    fn etiqueta(&self) -> &'static str {
        match self {
            McpQuitar::Quitar => "registered",
            McpQuitar::Otro(_) => "other-binary",
            McpQuitar::Ilegible(_) => "unparseable",
            McpQuitar::Ausente => "absent",
            McpQuitar::Intentar => "unverified",
        }
    }
}

/// Un agente y lo que `setup` dejó en él que se puede quitar.
struct AgenteQuitar {
    id: &'static str,
    found: bool,
    path: Option<PathBuf>,
    /// Copias de la skill presentes (la vigente y, en Codex, la vieja).
    skill_dests: Vec<PathBuf>,
    mcp: McpQuitar,
    hooks_dest: Option<PathBuf>,
    hooks: EstadoQuitarHooks,
}

/// El plan de `--remove`: solo se lee (y se consulta el registro MCP,
/// como en `setup`); ningún archivo se modifica hasta aplicar.
struct PlanQuitar {
    project: Option<Proyecto>,
    indice: Indice,
    /// El `AGENTS.md` de la raíz y su bloque (T-ONB-17), tal como se
    /// leyó en la detección compartida de `setup`.
    agents_md: PlanAgentsMd,
    /// El `CLAUDE.md` de la raíz y su bloque (T-RUST-19FU), tal como se
    /// leyó en la detección compartida de `setup`.
    claude_md: PlanAgentsMd,
    perfiles: Vec<PerfilQuitar>,
    agents: Vec<AgenteQuitar>,
    mcview_path: Option<PathBuf>,
    exe: PathBuf,
    exe_dir: PathBuf,
    steps: Vec<Paso>,
    warnings: Vec<String>,
    /// ¿Hay algo de `setup` presente (para quitar, intentar quitar o
    /// nombrar como no tocable)? Sin nada de eso, una corrida dice que
    /// no hay nada que quitar y sale 0.
    hay_algo: bool,
}

/// Lo que mcview escribe dentro de `.mcview/`, además de su `.gitignore`.
/// Lo demás es del usuario: `docs/runtime-census.md` le pide dejar ahí los
/// censos de ejecución, que no se pueden volver a calcular.
const PARTES_INDICE: [&str; 5] = ["cache", "diff-base", "exists", "hooks", "tree.meta"];

fn hay_indice(dir: &Path) -> bool {
    PARTES_INDICE
        .iter()
        .any(|n| std::fs::symlink_metadata(dir.join(n)).is_ok())
}

/// Borra de `.mcview/` solo lo que escribió mcview y devuelve, ordenados,
/// los nombres de lo que queda. Si no queda nada ajeno, se va la carpeta;
/// si queda, su `.gitignore` también, para que siga fuera de git.
fn borrar_indice(dir: &Path) -> std::io::Result<Vec<String>> {
    for nombre in PARTES_INDICE {
        let ruta = dir.join(nombre);
        // T-SEG-04: una parte alcanzada por un enlace no se borra ni se
        // sigue; queda nombrada entre lo que resta.
        if !mcview_facts::state_path_ok(&ruta) {
            continue;
        }
        match std::fs::symlink_metadata(&ruta) {
            Ok(m) if m.is_dir() => std::fs::remove_dir_all(&ruta)?,
            Ok(_) => std::fs::remove_file(&ruta)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    let mut quedan: Vec<String> = Vec::new();
    for entrada in std::fs::read_dir(dir)? {
        let nombre = entrada?.file_name().to_string_lossy().into_owned();
        if nombre != ".gitignore" {
            quedan.push(nombre);
        }
    }
    quedan.sort();
    if quedan.is_empty() {
        let _ = std::fs::remove_file(dir.join(".gitignore"));
        std::fs::remove_dir(dir)?;
    }
    Ok(quedan)
}

fn detectar_quitar(
    base: &Plan,
    home: Option<&Path>,
    entorno: &EntornoAgentes,
    zdotdir: Option<&Path>,
) -> PlanQuitar {
    let indice = match &base.project {
        None => Indice::Ninguno,
        Some(p) => {
            let ruta = p.root.join(".mcview");
            match std::fs::symlink_metadata(&ruta) {
                Ok(m) if m.is_dir() && !m.file_type().is_symlink() => {
                    if hay_indice(&ruta) {
                        Indice::Borrar(ruta)
                    } else {
                        Indice::Ninguno
                    }
                }
                Ok(_) => Indice::Intocable(ruta),
                Err(_) => Indice::Ninguno,
            }
        }
    };

    // PATH: todos los perfiles que `setup` puede elegir, no solo el de
    // la terminal actual (`$SHELL` pudo cambiar desde entonces). En
    // Windows `setup` nunca escribió un perfil.
    let mut perfiles: Vec<PerfilQuitar> = Vec::new();
    if cfg!(unix) {
        if let Some(h) = home {
            for cand in perfiles_candidatos(
                h,
                entorno.xdg_config_home.as_deref(),
                zdotdir,
                cfg!(target_os = "macos"),
            ) {
                match std::fs::read_to_string(&cand.perfil) {
                    Ok(texto) => match sin_bloque(&texto) {
                        Ok(Some(_)) => perfiles.push(PerfilQuitar {
                            perfil: cand.perfil,
                            estado: EstadoPerfilQuitar::Presente,
                        }),
                        Ok(None) => {}
                        Err(e) => perfiles.push(PerfilQuitar {
                            perfil: cand.perfil,
                            estado: EstadoPerfilQuitar::Malo(e),
                        }),
                    },
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => perfiles.push(PerfilQuitar {
                        perfil: cand.perfil,
                        estado: EstadoPerfilQuitar::Malo(format!(
                            "could not be read ({e})"
                        )),
                    }),
                }
            }
        }
    }

    let agents: Vec<AgenteQuitar> = base
        .agents
        .iter()
        .map(|a| {
            let mut skill_dests: Vec<PathBuf> = Vec::new();
            if let Some(d) = &a.skill_dest {
                if hay_copia(d) {
                    skill_dests.push(d.clone());
                }
            }
            if let Some(l) = &a.legacy {
                if hay_copia(&l.dest) && !skill_dests.contains(&l.dest) {
                    skill_dests.push(l.dest.clone());
                }
            }
            // opencode sin binario en el PATH: su registro se lee de
            // la config igual; si está, queda nombrado para quitarlo
            // a mano (el comando del agente no se puede correr).
            let mcp_base = if a.id == "opencode" && !a.found {
                match home {
                    Some(h) => estado_opencode(
                        h,
                        entorno,
                        &base.exe,
                        base.mcview_path.as_deref(),
                    ),
                    None => a.mcp.clone(),
                }
            } else {
                a.mcp.clone()
            };
            let mcp = match mcp_base {
                McpEstado::Registrado | McpEstado::RegistradoSinCodemode(_) => {
                    McpQuitar::Quitar
                }
                McpEstado::Otro(cmd) => McpQuitar::Otro(cmd),
                McpEstado::ConfigIlegible(r) => McpQuitar::Ilegible(r),
                McpEstado::Ausente => McpQuitar::Ausente,
                McpEstado::ConsultaFallida => McpQuitar::Intentar,
            };
            let hooks = match &a.hooks.dest {
                Some(d) => detectar_quitar_hooks(a.id, d),
                None => EstadoQuitarHooks::Ausente,
            };
            AgenteQuitar {
                id: a.id,
                found: a.found,
                path: a.path.clone(),
                skill_dests,
                mcp,
                hooks_dest: a.hooks.dest.clone(),
                hooks,
            }
        })
        .collect();

    let agents_md = base.agents_md_plan.clone();
    let claude_md = base.claude_md_plan.clone();
    let hay_algo = matches!(indice, Indice::Borrar(_) | Indice::Intocable(_))
        || matches!(
            agents_md.estado,
            EstadoAgentsMd::YaEsta
                | EstadoAgentsMd::Actualizable
                | EstadoAgentsMd::Malo(_)
        )
        || matches!(
            claude_md.estado,
            EstadoAgentsMd::YaEsta
                | EstadoAgentsMd::Actualizable
                | EstadoAgentsMd::Malo(_)
        )
        || !perfiles.is_empty()
        || agents.iter().any(|a| {
            !a.skill_dests.is_empty()
                || matches!(
                    a.mcp,
                    McpQuitar::Quitar
                        | McpQuitar::Ilegible(_)
                        | McpQuitar::Intentar
                        | McpQuitar::Otro(_)
                )
                || matches!(
                    a.hooks,
                    EstadoQuitarHooks::Presente
                        | EstadoQuitarHooks::PluginNuestro
                        | EstadoQuitarHooks::PluginDistinto
                        | EstadoQuitarHooks::Ilegible
                )
        });

    let mut warnings: Vec<String> = Vec::new();
    if let Some(h) = &base.hogar {
        warnings.push(format!(
            "{} is your HOME (a git repository): it is not taken as the project. \
             Run setup inside your project folder instead.",
            h.display()
        ));
    }

    let mut steps: Vec<Paso> = Vec::new();
    if let Some(p) = &base.project {
        let (action, done) = match &indice {
            Indice::Borrar(ruta) => (
                format!(
                    "remove the index at {} (mcview.toml at {} is kept)",
                    ruta.display(),
                    p.root.join("mcview.toml").display()
                ),
                false,
            ),
            Indice::Intocable(ruta) => (
                format!(
                    "{} is not the .mcview directory setup builds; it will \
                     not be touched",
                    ruta.display()
                ),
                true,
            ),
            Indice::Ninguno => (
                format!(
                    "mcview.toml at {} is kept (no .mcview index found)",
                    p.root.join("mcview.toml").display()
                ),
                true,
            ),
        };
        steps.push(Paso {
            area: "project".to_owned(),
            action,
            done,
        });
    }
    // AGENTS.md (T-ONB-17): sin bloque no hay paso; con marcas rotas o
    // un enlace fuera del proyecto, el paso dice que no se toca.
    if let Some(ruta) = agents_md.ruta.as_ref() {
        let ruta_txt = ruta.display();
        let paso_agents = match &agents_md.estado {
            EstadoAgentsMd::YaEsta | EstadoAgentsMd::Actualizable => Some((
                format!("remove the mcview block from {ruta_txt}"),
                false,
            )),
            EstadoAgentsMd::Malo(msg) => Some((
                format!(
                    "the mcview block in {ruta_txt} ({msg}) will not be touched"
                ),
                true,
            )),
            _ => None,
        };
        if let Some((action, done)) = paso_agents {
            steps.push(Paso {
                area: "AGENTS.md".to_owned(),
                action,
                done,
            });
        }
    }
    // CLAUDE.md (T-RUST-19FU): igual que AGENTS.md; enlazado a ese
    // archivo o importándolo no tiene bloque propio y no hay paso.
    if let Some(ruta) = claude_md.ruta.as_ref() {
        let ruta_txt = ruta.display();
        let paso_claude = match &claude_md.estado {
            EstadoAgentsMd::YaEsta | EstadoAgentsMd::Actualizable => Some((
                format!("remove the mcview block from {ruta_txt}"),
                false,
            )),
            EstadoAgentsMd::Malo(msg) => Some((
                format!(
                    "the mcview block in {ruta_txt} ({msg}) will not be touched"
                ),
                true,
            )),
            _ => None,
        };
        if let Some((action, done)) = paso_claude {
            steps.push(Paso {
                area: "CLAUDE.md".to_owned(),
                action,
                done,
            });
        }
    }
    for p in &perfiles {
        let perfil_txt = p.perfil.display();
        let (action, done) = match &p.estado {
            EstadoPerfilQuitar::Presente => (
                format!("remove the mcview PATH block from {perfil_txt}"),
                false,
            ),
            EstadoPerfilQuitar::Malo(msg) => (
                format!(
                    "the mcview PATH block in {perfil_txt} ({msg}) will not \
                     be touched"
                ),
                true,
            ),
        };
        steps.push(Paso {
            area: "PATH".to_owned(),
            action,
            done,
        });
    }
    for a in &agents {
        let nombre = nombre_agente(a.id);
        for d in &a.skill_dests {
            steps.push(Paso {
                area: nombre.to_owned(),
                action: format!(
                    "remove the skill at {} (only files intact under its \
                     manifest)",
                    d.display()
                ),
                done: false,
            });
        }
        let comando = comando_quitar_mcp(a.id);
        let paso_mcp = match &a.mcp {
            McpQuitar::Quitar if a.found => Some((
                format!("unregister the MCP server \"mcview\" from {nombre}"),
                false,
            )),
            McpQuitar::Quitar => Some((
                format!(
                    "unregister the MCP server \"mcview\" from {nombre} \
                     (run by hand: {comando})"
                ),
                true,
            )),
            McpQuitar::Intentar if a.found => Some((
                format!(
                    "unregister the MCP server \"mcview\" from {nombre} \
                     (its registration could not be checked; the agent's \
                     own command will be tried)"
                ),
                false,
            )),
            McpQuitar::Ilegible(ruta) if a.found => Some((
                format!(
                    "unregister the MCP server \"mcview\" from {nombre} \
                     (the config at {ruta} could not be read as JSON; the \
                     agent's own command will be tried)"
                ),
                false,
            )),
            McpQuitar::Ilegible(ruta) => Some((
                format!(
                    "unregister the MCP server \"mcview\" from {nombre} \
                     (the config at {ruta} could not be read as JSON and \
                     the agent is not on PATH; run by hand: {comando})"
                ),
                true,
            )),
            McpQuitar::Otro(cmd) => Some((
                format!(
                    "MCP server \"mcview\" in {nombre} points to {cmd}, not \
                     this binary; it will not be removed (run by hand to \
                     remove it: {comando})"
                ),
                true,
            )),
            McpQuitar::Ausente => None,
            McpQuitar::Intentar => None,
        };
        if let Some((action, done)) = paso_mcp {
            steps.push(Paso {
                area: nombre.to_owned(),
                action,
                done,
            });
        }
        if let Some(dest) = &a.hooks_dest {
            let dest_txt = dest.display();
            let paso_hooks = match &a.hooks {
                EstadoQuitarHooks::Presente => Some((
                    format!("remove the mcview hook entries from {dest_txt}"),
                    false,
                )),
                EstadoQuitarHooks::PluginNuestro => Some((
                    format!("remove the mcview plugin at {dest_txt}"),
                    false,
                )),
                EstadoQuitarHooks::PluginDistinto => Some((
                    format!(
                        "the plugin at {dest_txt} looks modified by hand; \
                         it will not be removed"
                    ),
                    true,
                )),
                EstadoQuitarHooks::Ilegible => Some((
                    format!(
                        "the config at {dest_txt} could not be read as \
                         JSON; the mcview hooks in it will not be touched"
                    ),
                    true,
                )),
                EstadoQuitarHooks::Ausente => None,
            };
            if let Some((action, done)) = paso_hooks {
                steps.push(Paso {
                    area: format!("{nombre} hooks"),
                    action,
                    done,
                });
            }
        }
    }

    PlanQuitar {
        project: base.project.as_ref().map(|p| Proyecto {
            root: p.root.clone(),
            configured: p.configured,
            languages: p.languages.clone(),
        }),
        indice,
        agents_md,
        claude_md,
        perfiles,
        agents,
        mcview_path: base.mcview_path.clone(),
        exe: base.exe.clone(),
        exe_dir: base.exe_dir.clone(),
        steps,
        warnings,
        hay_algo,
    }
}

/// El texto del plan de `--remove`: lo encontrado y los pasos a
/// deshacer. La nota de cierre va vacía cuando el plan precede a la
/// pregunta o al resultado.
fn texto_plan_quitar(plan: &PlanQuitar, nota: &str) -> String {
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
    s.push_str("\n  Plan (remove)\n");
    for paso in &plan.steps {
        s.push_str(&format!(
            "    {:<13} {}\n",
            paso.area,
            display_message(&paso.action)
        ));
    }
    if matches!(
        plan.agents_md.estado,
        EstadoAgentsMd::YaEsta | EstadoAgentsMd::Actualizable
    ) {
        let ruta_txt = plan
            .agents_md
            .ruta
            .as_ref()
            .map(|r| r.display().to_string())
            .unwrap_or_else(|| "AGENTS.md".to_owned());
        s.push_str(&format!(
            "\n  AGENTS.md block in {}\n",
            display_message(&ruta_txt)
        ));
        for linea in crate::cmd_setup_agents_md::bloque_para_mostrar().lines() {
            s.push_str(&format!("    {linea}\n"));
        }
    }
    if matches!(
        plan.claude_md.estado,
        EstadoAgentsMd::YaEsta | EstadoAgentsMd::Actualizable
    ) {
        let ruta_txt = plan
            .claude_md
            .ruta
            .as_ref()
            .map(|r| r.display().to_string())
            .unwrap_or_else(|| "CLAUDE.md".to_owned());
        s.push_str(&format!(
            "\n  CLAUDE.md block in {}\n",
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

fn json_plan_quitar(plan: &PlanQuitar, dry_run: bool, yes: bool, terminal: bool) -> Value {
    let project = plan.project.as_ref().map(|p| {
        json!({
            "root": p.root.display().to_string(),
            "configured": p.configured,
            "languages": p.languages,
            "kept": p.root.join("mcview.toml").display().to_string(),
            "index": match &plan.indice {
                Indice::Borrar(ruta) => json!(ruta.display().to_string()),
                _ => Value::Null,
            },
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
                "skill_dests": a.skill_dests.iter().map(|d| d.display().to_string()).collect::<Vec<_>>(),
                "mcp_status": a.mcp.etiqueta(),
                "hooks_dest": a.hooks_dest.as_ref().map(|d| d.display().to_string()),
                "hooks_status": a.hooks.etiqueta(),
            })
        })
        .collect();
    let profiles: Vec<Value> = plan
        .perfiles
        .iter()
        .map(|p| {
            json!({
                "profile": p.perfil.display().to_string(),
                "state": match &p.estado {
                    EstadoPerfilQuitar::Presente => "block-present",
                    EstadoPerfilQuitar::Malo(_) => "malformed-block",
                },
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
    let agents_md = json!({
        "path": plan
            .agents_md
            .ruta
            .as_ref()
            .map(|r| r.display().to_string()),
        "state": plan.agents_md.estado.etiqueta(),
        "block": if matches!(
            plan.agents_md.estado,
            EstadoAgentsMd::YaEsta | EstadoAgentsMd::Actualizable
        ) {
            Value::String(crate::cmd_setup_agents_md::bloque_para_mostrar())
        } else {
            Value::Null
        },
    });
    let claude_md = json!({
        "detected": !matches!(plan.claude_md.estado, EstadoAgentsMd::SinClaude),
        "path": plan
            .claude_md
            .ruta
            .as_ref()
            .map(|r| r.display().to_string()),
        "state": plan.claude_md.estado.etiqueta(),
        "detail": match &plan.claude_md.estado {
            EstadoAgentsMd::Malo(msg) => Some(msg.clone()),
            _ => None,
        },
        "block": if matches!(
            plan.claude_md.estado,
            EstadoAgentsMd::YaEsta | EstadoAgentsMd::Actualizable
        ) {
            Value::String(crate::cmd_setup_agents_md::bloque_para_mostrar())
        } else {
            Value::Null
        },
    });
    json!({
        "version": version(),
        "remove": true,
        "project": project,
        "agents": agents,
        "agents_md": agents_md,
        "claude_md": claude_md,
        "path": {
            "exe": plan.exe.display().to_string(),
            "exe_dir": plan.exe_dir.display().to_string(),
            "profiles": profiles,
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

fn json_resultado_quitar(plan: &PlanQuitar, salida: &SalidaAplicar, nada: bool) -> Value {
    let mut v = json_plan_quitar(plan, false, true, false);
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
    v
}

/// ¿La salida del comando de quita dice que el servidor no estaba?
fn ya_ausente(texto: &str) -> bool {
    let t = texto.to_ascii_lowercase();
    t.contains("no mcp server")
        || t.contains("not found")
        || t.contains("does not exist")
        || t.contains("no such")
}

/// Quita el registro `mcview` de un agente con su propia CLI (con el
/// reintento vía `cmd /c` de `correr` en Windows). Si el comando
/// falla, el detalle nombra el comando a correr a mano; quien llama
/// sigue con el resto de los agentes.
fn aplicar_mcp_quitar(id: &str, programa: &Path) -> PasoResultado {
    let nombre = nombre_agente(id);
    let comando = comando_quitar_mcp(id);
    let args_owned = args_quitar_mcp(id);
    let args: Vec<&str> = args_owned.iter().map(String::as_str).collect();
    let resultado = |estado: &'static str, detalle: String| PasoResultado {
        area: nombre.to_owned(),
        estado,
        detalle,
    };
    match correr(programa, &args) {
        Ok((true, _)) => resultado(
            "ok",
            format!("MCP server \"mcview\" removed from {nombre}"),
        ),
        Ok((false, texto)) if ya_ausente(&texto) => resultado(
            "already",
            format!("MCP server \"mcview\" was already absent in {nombre}"),
        ),
        Ok((false, texto)) => resultado(
            "failed",
            format!(
                "MCP: removing the \"mcview\" server with {} failed: {}. \
                 To remove it by hand:\n{comando}",
                programa.display(),
                texto.trim()
            ),
        ),
        Err(e) => resultado(
            "failed",
            format!("MCP: {e}. To remove it by hand:\n{comando}"),
        ),
    }
}

/// Aplica el plan de `--remove`, pieza por pieza, siguiendo aunque
/// una falle (como `setup`); el código de salida cuenta los fallos.
fn aplicar_quitar(plan: &PlanQuitar) -> SalidaAplicar {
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

    // Proyecto: solo el índice; `mcview.toml` se conserva siempre.
    match &plan.indice {
        Indice::Borrar(ruta) => match borrar_indice(ruta) {
            Ok(quedan) if !quedan.is_empty() => paso(
                "project",
                "ok",
                format!(
                    "removed the index at {} (mcview.toml is kept); kept \
                     what mcview did not write there: {}",
                    ruta.display(),
                    quedan.join(", ")
                ),
            ),
            Ok(_) => paso(
                "project",
                "ok",
                format!(
                    "removed the index at {} (mcview.toml is kept)",
                    ruta.display()
                ),
            ),
            Err(e) => paso(
                "project",
                "failed",
                format!(
                    "project: could not remove the index at {} ({e}); \
                     mcview.toml is kept",
                    ruta.display()
                ),
            ),
        },
        Indice::Intocable(ruta) => paso(
            "project",
            "failed",
            format!(
                "{} is not a directory created by setup; it was not touched",
                ruta.display()
            ),
        ),
        Indice::Ninguno => {
            if let Some(p) = &plan.project {
                paso(
                    "project",
                    "already",
                    format!(
                        "mcview.toml kept at {} (no .mcview index found)",
                        p.root.join("mcview.toml").display()
                    ),
                );
            }
        }
    }

    // AGENTS.md (T-ONB-17): solo el bloque entre marcas en la raíz; un
    // bloque de otra versión se quita igual (las marcas son nuestras).
    if let Some(ruta) = plan.agents_md.ruta.as_ref() {
        let ruta_txt = ruta.display();
        match &plan.agents_md.estado {
            EstadoAgentsMd::YaEsta | EstadoAgentsMd::Actualizable => {
                match crate::cmd_setup_agents_md::quitar(ruta) {
                    Ok(CambioQuitar::Quitado { borrado: true }) => paso(
                        "AGENTS.md",
                        "ok",
                        format!(
                            "removed the mcview block from {ruta_txt} and \
                             deleted the file, which only held that block"
                        ),
                    ),
                    Ok(CambioQuitar::Quitado { borrado: false }) => paso(
                        "AGENTS.md",
                        "ok",
                        format!("removed the mcview block from {ruta_txt}"),
                    ),
                    Ok(CambioQuitar::SinBloque) => paso(
                        "AGENTS.md",
                        "already",
                        format!("no mcview block in {ruta_txt}"),
                    ),
                    Err(e) => paso(
                        "AGENTS.md",
                        "failed",
                        format!(
                            "{e}. To remove it by hand, delete the lines \
                             between the mcview markers in {ruta_txt}."
                        ),
                    ),
                }
            }
            EstadoAgentsMd::Malo(msg) => paso(
                "AGENTS.md",
                "failed",
                format!(
                    "{ruta_txt}: {msg}; it was not touched. To remove it \
                     by hand, delete the lines between the mcview markers \
                     in {ruta_txt}."
                ),
            ),
            _ => {}
        }
    }

    // CLAUDE.md (T-RUST-19FU): solo su bloque entre marcas, igual que
    // AGENTS.md; deja el archivo como estaba y, si solo tenía el
    // bloque, lo borra.
    if let Some(ruta) = plan.claude_md.ruta.as_ref() {
        let ruta_txt = ruta.display();
        match &plan.claude_md.estado {
            EstadoAgentsMd::YaEsta | EstadoAgentsMd::Actualizable => {
                match crate::cmd_setup_agents_md::quitar(ruta) {
                    Ok(CambioQuitar::Quitado { borrado: true }) => paso(
                        "CLAUDE.md",
                        "ok",
                        format!(
                            "removed the mcview block from {ruta_txt} and \
                             deleted the file, which only held that block"
                        ),
                    ),
                    Ok(CambioQuitar::Quitado { borrado: false }) => paso(
                        "CLAUDE.md",
                        "ok",
                        format!("removed the mcview block from {ruta_txt}"),
                    ),
                    Ok(CambioQuitar::SinBloque) => paso(
                        "CLAUDE.md",
                        "already",
                        format!("no mcview block in {ruta_txt}"),
                    ),
                    Err(e) => paso(
                        "CLAUDE.md",
                        "failed",
                        format!(
                            "{e}. To remove it by hand, delete the lines \
                             between the mcview markers in {ruta_txt}."
                        ),
                    ),
                }
            }
            EstadoAgentsMd::Malo(msg) => paso(
                "CLAUDE.md",
                "failed",
                format!(
                    "{ruta_txt}: {msg}; it was not touched. To remove it \
                     by hand, delete the lines between the mcview markers \
                     in {ruta_txt}."
                ),
            ),
            _ => {}
        }
    }

    // PATH: solo el bloque entre marcas, en cada perfil que lo tenga.
    for p in &plan.perfiles {
        match &p.estado {
            EstadoPerfilQuitar::Presente => match quitar_de_perfil(&p.perfil) {
                Ok(CambioQuitar::Quitado { borrado: true }) => paso(
                    "PATH",
                    "ok",
                    format!(
                        "removed the mcview PATH block from {} and deleted \
                         the file, which setup created",
                        p.perfil.display()
                    ),
                ),
                Ok(CambioQuitar::Quitado { borrado: false }) => paso(
                    "PATH",
                    "ok",
                    format!(
                        "removed the mcview PATH block from {}",
                        p.perfil.display()
                    ),
                ),
                Ok(CambioQuitar::SinBloque) => paso(
                    "PATH",
                    "already",
                    format!("no mcview PATH block in {}", p.perfil.display()),
                ),
                Err(e) => paso(
                    "PATH",
                    "failed",
                    format!(
                        "{e}. To remove it by hand, delete the lines \
                         between the mcview PATH markers in {}.",
                        p.perfil.display()
                    ),
                ),
            },
            EstadoPerfilQuitar::Malo(msg) => paso(
                "PATH",
                "failed",
                format!(
                    "{}: {msg}; it was not touched. To remove it by hand, \
                     delete the lines between the mcview PATH markers in {}.",
                    p.perfil.display(),
                    p.perfil.display()
                ),
            ),
        }
    }

    for a in &plan.agents {
        let nombre = nombre_agente(a.id);
        // Skill: solo los archivos intactos según el manifiesto (el
        // mismo código que `mcview skill --remove`, que también mira
        // la copia vieja de Codex porque ya viene en `skill_dests`).
        for dest in &a.skill_dests {
            let r = quitar(dest);
            if r.restos {
                let detalle = r
                    .kept
                    .iter()
                    .map(|k| format!("kept: {k}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                paso(
                    nombre,
                    "failed",
                    format!(
                        "skill: {} was partly removed; kept:\n{detalle}",
                        dest.display()
                    ),
                );
            } else {
                paso(
                    nombre,
                    "ok",
                    format!("skill removed from {}", dest.display()),
                );
            }
        }
        // MCP: con el comando del propio agente, solo el servidor
        // `mcview` registrado con este binario.
        match &a.mcp {
            McpQuitar::Ausente => {}
            McpQuitar::Otro(cmd) => paso(
                nombre,
                "skipped",
                format!(
                    "MCP server \"mcview\" points to {cmd}, not this binary \
                     ({}); it was not removed. To remove it by hand:\n{}",
                    plan.exe.display(),
                    comando_quitar_mcp(a.id)
                ),
            ),
            McpQuitar::Quitar | McpQuitar::Intentar | McpQuitar::Ilegible(_) => {
                match &a.path {
                    Some(programa) => {
                        let r = aplicar_mcp_quitar(a.id, programa);
                        paso(nombre, r.estado, r.detalle);
                    }
                    None => paso(
                        nombre,
                        "failed",
                        format!(
                            "MCP: {nombre} is not on PATH; the \"mcview\" \
                             server was not removed. To remove it by hand:\n{}",
                            comando_quitar_mcp(a.id)
                        ),
                    ),
                }
            }
        }
        // Hooks: solo las entradas `mcview hook` (la lógica vive en
        // `cmd_setup_hooks`).
        if let Some(dest) = &a.hooks_dest {
            if matches!(
                a.hooks,
                EstadoQuitarHooks::Presente
                    | EstadoQuitarHooks::PluginNuestro
                    | EstadoQuitarHooks::PluginDistinto
                    | EstadoQuitarHooks::Ilegible
            ) {
                let r = quitar_hooks(a.id, dest);
                paso(&format!("{nombre} hooks"), r.estado, r.detalle);
            }
        }
    }
    out
}

pub(crate) fn run(yes: bool, dry_run: bool, json: bool) -> i32 {
    let base = detectar_actual(true, true, false, false);
    let home = home_dir();
    let entorno = EntornoAgentes::desde_entorno();
    let zdotdir = std::env::var_os("ZDOTDIR").map(PathBuf::from);
    let plan = detectar_quitar(&base, home.as_deref(), &entorno, zdotdir.as_deref());
    let terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();

    match decidir_quitar(terminal, dry_run, yes, json) {
        DestinoQuitar::Plan(code, nota) => {
            if json {
                println!(
                    "{}",
                    json_for_display(json_plan_quitar(&plan, dry_run, yes, terminal))
                );
            } else {
                print!("{}", texto_plan_quitar(&plan, nota));
            }
            code
        }
        DestinoQuitar::Aplicar { preguntar } => {
            if !plan.hay_algo {
                if json {
                    let salida = SalidaAplicar {
                        resultados: Vec::new(),
                        raices: Vec::new(),
                        primera: None,
                        warnings: Vec::new(),
                    };
                    println!(
                        "{}",
                        json_for_display(json_resultado_quitar(&plan, &salida, true))
                    );
                } else {
                    print!(
                        "{}  Nothing to remove.\n",
                        texto_plan_quitar(&plan, "")
                    );
                }
                return 0;
            }
            if !json {
                print!("{}", texto_plan_quitar(&plan, ""));
            }
            if preguntar {
                print!("  Remove? [Y/n] ");
                let _ = std::io::stdout().flush();
                let mut linea = String::new();
                match std::io::stdin().read_line(&mut linea) {
                    Ok(0) | Err(_) => {
                        if json {
                            println!(
                                "{}",
                                json!({"error": "no answer (end of input); nothing was removed"})
                            );
                        } else {
                            println!("Nothing was removed: no answer (end of input).");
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
                                println!("Nothing was removed.");
                            }
                            return 0;
                        }
                    }
                }
            }
            let salida = aplicar_quitar(&plan);
            let code = if salida.fallos() > 0 { 1 } else { 0 };
            if json {
                println!(
                    "{}",
                    json_for_display(json_resultado_quitar(&plan, &salida, false))
                );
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
    fn decidir_quitar_segun_terminal_dry_run_y_yes() {
        // --dry-run siempre muestra el plan y sale 0, sin quitar nada.
        assert!(matches!(
            decidir_quitar(false, true, false, false),
            DestinoQuitar::Plan(0, _)
        ));
        assert!(matches!(
            decidir_quitar(true, true, false, false),
            DestinoQuitar::Plan(0, _)
        ));
        // Sin terminal y sin --yes: el plan se muestra y se sale con 2.
        match decidir_quitar(false, false, false, false) {
            DestinoQuitar::Plan(2, nota) => {
                assert!(nota.contains("no terminal"), "{nota}")
            }
            otro => panic!("sin terminal no se quita: {otro:?}"),
        }
        // Con terminal se quita preguntando una sola vez.
        assert!(matches!(
            decidir_quitar(true, false, false, false),
            DestinoQuitar::Aplicar { preguntar: true }
        ));
        // --yes quita sin preguntar, haya terminal o no.
        assert!(matches!(
            decidir_quitar(false, false, true, false),
            DestinoQuitar::Aplicar { preguntar: false }
        ));
        // --json nunca pregunta: sin --yes muestra el plan (2 sin terminal).
        assert!(matches!(
            decidir_quitar(false, false, false, true),
            DestinoQuitar::Plan(2, _)
        ));
        assert!(matches!(
            decidir_quitar(true, false, false, true),
            DestinoQuitar::Plan(0, _)
        ));
    }

    #[test]
    fn el_comando_para_quitar_el_mcp_espeja_al_de_registro() {
        assert_eq!(
            args_quitar_mcp("claude"),
            ["mcp", "remove", "-s", "user", "mcview"]
        );
        assert_eq!(
            args_quitar_mcp("opencode"),
            ["mcp", "remove", "--global", "mcview"]
        );
        assert_eq!(args_quitar_mcp("codex"), ["mcp", "remove", "mcview"]);
        assert_eq!(args_quitar_mcp("grok"), ["mcp", "remove", "mcview"]);
        assert_eq!(
            comando_quitar_mcp("claude"),
            "claude mcp remove -s user mcview"
        );
        assert_eq!(
            comando_quitar_mcp("opencode"),
            "opencode mcp remove --global mcview"
        );
        assert_eq!(comando_quitar_mcp("codex"), "codex mcp remove mcview");
    }
}
