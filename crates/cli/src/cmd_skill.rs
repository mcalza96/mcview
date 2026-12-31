//! `mcview skill --setup claude|codex|opencode|grok [--project] [--force] [--json]`
//! y `mcview skill --remove <agente> [--project] [--json]`: escribe en la carpeta
//! de un agente la skill que viaja dentro del binario (`skills/mcview/`,
//! incrustada con `include_str!`), o borra de una copia solo los archivos
//! intactos según su manifiesto.
//!
//! - La versión queda anotada en `.mcview-version` dentro de la copia.
//! - Cada copia lleva `.mcview-manifest.txt` (sha256 por archivo): una copia
//!   cuyo manifiesto ya no calza fue modificada a mano y no se pisa sin
//!   `--force`. Sin manifiesto, se compara contra el contenido incrustado.
//! - Las carpetas personales honran `CLAUDE_CONFIG_DIR` (claude),
//!   `XDG_CONFIG_HOME` (opencode) y `GROK_HOME` (grok). Codex instala en la
//!   vigente `~/.agents/skills`; la vieja `$CODEX_HOME/skills` (defecto
//!   `~/.codex/skills`) sigue siendo leída por Codex, así que refresco y
//!   `--remove` también la miran cuando hay una copia ahí.
//! - `--refresh-installed` (interno, sin ayuda): lo invoca el binario nuevo
//!   tras un `update` para refrescar las copias intactas, renovar el plugin
//!   global de opencode si es de una versión publicada anterior (con
//!   respaldo) y nombrar lo que no tocó (copias modificadas y plugin ajeno).

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

pub(crate) const AGENTES: [&str; 4] = ["claude", "codex", "opencode", "grok"];

const SKILL_MD: &str = include_str!("../../../skills/mcview/SKILL.md");
const CARD_MD: &str = include_str!("../../../skills/mcview/references/card.md");
const CLI_MD: &str = include_str!("../../../skills/mcview/references/cli.md");
const COPIAS_MD: &str =
    include_str!("../../../skills/mcview/references/copias-que-derivaron.md");
const DIAGRAMAS_MD: &str = include_str!("../../../skills/mcview/references/diagramas.md");
const INSTALAR_MD: &str = include_str!("../../../skills/mcview/references/instalar.md");
const MCP_MD: &str = include_str!("../../../skills/mcview/references/mcp.md");
const PRIMERA_VEZ_MD: &str = include_str!("../../../skills/mcview/references/primera-vez.md");
const PROCESOS_MD: &str = include_str!("../../../skills/mcview/references/procesos.md");

/// Los archivos de la skill, con ruta relativa a su carpeta (con `/`).
pub(crate) const EMBEBIDOS: &[(&str, &str)] = &[
    ("SKILL.md", SKILL_MD),
    ("references/card.md", CARD_MD),
    ("references/cli.md", CLI_MD),
    ("references/copias-que-derivaron.md", COPIAS_MD),
    ("references/diagramas.md", DIAGRAMAS_MD),
    ("references/instalar.md", INSTALAR_MD),
    ("references/mcp.md", MCP_MD),
    ("references/primera-vez.md", PRIMERA_VEZ_MD),
    ("references/procesos.md", PROCESOS_MD),
];

const VERSION_FILE: &str = ".mcview-version";
const MANIFEST_FILE: &str = ".mcview-manifest.txt";

const AYUDA: &str = "usage: mcview skill --setup claude|codex|opencode|grok [--project] [--force] [--json]\n\
     mcview skill --remove claude|codex|opencode|grok [--project] [--json]\n\
     writes the skill that travels inside the binary into that agent's folder\n\
     (personal by default; --project writes <project>/.claude|.../skills/mcview)\n\
     personal folders honor CLAUDE_CONFIG_DIR (claude), XDG_CONFIG_HOME (opencode)\n\
     and GROK_HOME (grok); codex uses ~/.agents/skills (the deprecated\n\
     $CODEX_HOME/skills, default ~/.codex/skills, is still read by Codex and is\n\
     refreshed/removed too when a copy sits there)\n\
     a copy modified by hand is not overwritten without --force; --json prints one object.\n\
     --remove deletes only files intact under the manifest and names the rest.";

pub(crate) fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub(crate) fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
}

/// Variables que mueven la carpeta personal de cada agente, ya leídas del
/// entorno (vacías = ausentes). Se pasan como parámetro para probar los
/// destinos sin tocar el entorno del proceso.
#[derive(Debug, Clone, Default)]
pub(crate) struct EntornoAgentes {
    pub claude_config_dir: Option<PathBuf>,
    pub codex_home: Option<PathBuf>,
    pub xdg_config_home: Option<PathBuf>,
    pub grok_home: Option<PathBuf>,
}

impl EntornoAgentes {
    pub(crate) fn desde_entorno() -> Self {
        fn var_no_vacia(nombre: &str) -> Option<PathBuf> {
            std::env::var_os(nombre)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        }
        Self {
            claude_config_dir: var_no_vacia("CLAUDE_CONFIG_DIR"),
            codex_home: var_no_vacia("CODEX_HOME"),
            xdg_config_home: var_no_vacia("XDG_CONFIG_HOME"),
            grok_home: var_no_vacia("GROK_HOME"),
        }
    }
}

/// La carpeta `skills/mcview` de un agente, personal o de proyecto, con las
/// variables de `entorno` ya aplicadas a las carpetas personales:
///
/// - claude: `$CLAUDE_CONFIG_DIR` o `~/.claude`;
/// - codex: la vigente `~/.agents/skills` (documentación de Codex, scope
///   USER); `$CODEX_HOME/skills` es la ruta vieja, en `destino_legado_codex`;
/// - opencode: `$XDG_CONFIG_HOME/opencode` o `~/.config/opencode`;
/// - grok: `$GROK_HOME` o `~/.grok` (la documentación de Grok Build lista
///   `~/.grok/skills/` y `./.grok/skills/`).
///
/// De proyecto, la carpeta es `<proyecto>/.<agente>` y ninguna variable aplica.
pub(crate) fn destino_en(
    agente: &str,
    proyecto: bool,
    cwd: &Path,
    home: &Path,
    entorno: &EntornoAgentes,
) -> PathBuf {
    if proyecto {
        return cwd
            .join(format!(".{agente}"))
            .join("skills")
            .join("mcview");
    }
    let raiz = match agente {
        "claude" => entorno
            .claude_config_dir
            .clone()
            .unwrap_or_else(|| home.join(".claude")),
        "codex" => home.join(".agents"),
        "opencode" => entorno
            .xdg_config_home
            .clone()
            .unwrap_or_else(|| home.join(".config"))
            .join("opencode"),
        "grok" => entorno
            .grok_home
            .clone()
            .unwrap_or_else(|| home.join(".grok")),
        otro => home.join(format!(".{otro}")),
    };
    raiz.join("skills").join("mcview")
}

/// La carpeta `skills/mcview` de un agente, personal o de proyecto, sin
/// variables de entorno (los destinos por defecto de `destino_en`). Solo lo
/// usan los tests de destinos; en producción manda `destino_en`.
#[cfg(test)]
pub(crate) fn destino(agente: &str, proyecto: bool, cwd: &Path, home: &Path) -> PathBuf {
    destino_en(agente, proyecto, cwd, home, &EntornoAgentes::default())
}

/// La ruta vieja de la copia personal de Codex, `$CODEX_HOME/skills/mcview`
/// (defecto `~/.codex/skills/mcview`). Codex todavía la lee ahí — su fuente
/// la marca deprecated y «kept for backward compatibility» —, así que una
/// copia instalada por una versión anterior sigue llegando al agente: por
/// eso el refresco y `--remove` la miran, y `--setup` nunca escribe ahí.
pub(crate) fn destino_legado_codex(home: &Path, entorno: &EntornoAgentes) -> PathBuf {
    entorno
        .codex_home
        .clone()
        .unwrap_or_else(|| home.join(".codex"))
        .join("skills")
        .join("mcview")
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn leer_manifiesto(dest: &Path) -> Option<BTreeMap<String, String>> {
    let texto = std::fs::read_to_string(dest.join(MANIFEST_FILE)).ok()?;
    let mut m = BTreeMap::new();
    for linea in texto.lines() {
        let mut partes = linea.splitn(2, "  ");
        let hash = partes.next()?;
        let rel = partes.next()?;
        if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            m.insert(rel.trim().to_owned(), hash.trim().to_owned());
        }
    }
    Some(m)
}

/// ¿La copia calza con su manifiesto, archivo por archivo?
pub(crate) fn copia_intacta(dest: &Path) -> bool {
    let Some(m) = leer_manifiesto(dest) else {
        return false;
    };
    !m.is_empty()
        && m.iter().all(|(rel, hash)| {
            std::fs::read(dest.join(rel))
                .map(|b| sha256_hex(&b) == *hash)
                .unwrap_or(false)
        })
}

/// La versión anotada en la copia de `dest` (`.mcview-version`), si la hay.
/// Sirve para distinguir «intacta y al día» de «intacta de una versión
/// anterior» sin ejecutar nada.
pub(crate) fn version_en(dest: &Path) -> Option<String> {
    let texto = std::fs::read_to_string(dest.join(VERSION_FILE)).ok()?;
    let v = texto.trim();
    if v.is_empty() {
        None
    } else {
        Some(v.to_owned())
    }
}

/// ¿La copia ya trae lo de este binario, o es intacta y de uno más nuevo?
/// Ahí no hay nada que refrescar ni que nombrar.
fn al_dia(dest: &Path) -> bool {
    use std::cmp::Ordering;
    let contra_esta = version_en(dest).map(|v| crate::cmd_update::cmp_version(&v, version()));
    match contra_esta {
        Some(Ordering::Less) => false,
        Some(Ordering::Greater) => copia_intacta(dest),
        // Sin versión anotada, la copiaron a mano: vale por su contenido.
        Some(Ordering::Equal) | None => EMBEBIDOS.iter().all(|(rel, contenido)| {
            std::fs::read(dest.join(rel)).is_ok_and(|b| b == contenido.as_bytes())
        }),
    }
}

/// ¿Hay una copia de la skill en `dest` (con o sin manifiesto)?
pub(crate) fn hay_copia(dest: &Path) -> bool {
    dest.join("SKILL.md").is_file() || dest.join(MANIFEST_FILE).is_file()
}

/// Modificada a mano: con manifiesto, si ya no calza; sin manifiesto, si
/// algún archivo incrustado existe con otro contenido.
fn modificada(dest: &Path) -> bool {
    if dest.join(MANIFEST_FILE).is_file() {
        return !copia_intacta(dest);
    }
    EMBEBIDOS.iter().any(|(rel, contenido)| {
        std::fs::read(dest.join(rel))
            .map(|b| b != contenido.as_bytes())
            .unwrap_or(false)
    })
}

fn escribir(dest: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dest.join("references"))
        .map_err(|e| format!("could not create {}: {e}", dest.display()))?;
    let mut hashes: BTreeMap<String, String> = BTreeMap::new();
    let mut escribir_tmp = |rel: &str, contenido: &[u8]| -> Result<(), String> {
        let destino = dest.join(rel);
        if let Some(padre) = destino.parent() {
            std::fs::create_dir_all(padre)
                .map_err(|e| format!("could not create {}: {e}", padre.display()))?;
        }
        let tmp = destino.with_extension(format!("tmp{}", std::process::id()));
        let mut f = std::fs::File::create(&tmp)
            .map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
        f.write_all(contenido)
            .map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
        drop(f);
        std::fs::rename(&tmp, &destino)
            .map_err(|e| format!("could not put {} in place: {e}", destino.display()))?;
        hashes.insert(rel.replace('\\', "/"), sha256_hex(contenido));
        Ok(())
    };
    for (rel, contenido) in EMBEBIDOS {
        escribir_tmp(rel, contenido.as_bytes())?;
    }
    escribir_tmp(VERSION_FILE, format!("{}\n", version()).as_bytes())?;
    drop(escribir_tmp);
    // El manifiesto va último: una escritura interrumpida deja la copia
    // marcada como modificada, nunca como intacta a medias.
    let manifiesto: String = hashes
        .iter()
        .map(|(rel, h)| format!("{h}  {rel}\n"))
        .collect();
    {
        let destino = dest.join(MANIFEST_FILE);
        let tmp = destino.with_extension(format!("tmp{}", std::process::id()));
        std::fs::write(&tmp, manifiesto.as_bytes())
            .map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, &destino)
            .map_err(|e| format!("could not put {} in place: {e}", destino.display()))?;
    }
    Ok(())
}

#[derive(Debug)]
pub(crate) enum Resultado {
    Instalada,
    OmitidaModificada,
}

/// Instala la skill en `dest`, salvo copia modificada sin `force`.
pub(crate) fn instalar(dest: &Path, force: bool) -> Result<Resultado, String> {
    if !force && hay_copia(dest) && modificada(dest) {
        return Ok(Resultado::OmitidaModificada);
    }
    instalar_forzado(dest).map(|()| Resultado::Instalada)
}

pub(crate) fn instalar_forzado(dest: &Path) -> Result<(), String> {
    escribir(dest)
}

/// Archivos bajo `dest`, con ruta relativa a `dest` y `/` como separador.
fn archivos_bajo(dest: &Path) -> Vec<String> {
    fn rec(dir: &Path, base: &Path, out: &mut Vec<String>) {
        let Ok(entradas) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entradas.flatten() {
            let p = e.path();
            if p.is_dir() {
                rec(&p, base, out);
            } else if p.is_file() {
                out.push(
                    p.strip_prefix(base)
                        .unwrap_or(&p)
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    let mut out = Vec::new();
    rec(dest, dest, &mut out);
    out.sort();
    out
}

/// Lo que `--remove` hizo en una copia: rutas borradas, rutas que dejó (con
/// el motivo entre paréntesis) y si quedó algún archivo en disco.
#[derive(Debug, Default)]
pub(crate) struct ResultadoQuitado {
    pub removed: Vec<String>,
    pub kept: Vec<String>,
    pub restos: bool,
}

/// Quita de `dest` solo los archivos intactos según el manifiesto, y nombra
/// los que deja: modificados a mano, fuera del manifiesto, o todos si la
/// copia no tiene manifiesto (sin él no hay con qué probar que estén
/// intactos, y no se borra nada). Si no queda ningún archivo, también quita
/// el manifiesto y las carpetas vacías.
pub(crate) fn quitar(dest: &Path) -> ResultadoQuitado {
    let mut r = ResultadoQuitado::default();
    let Some(manifiesto) = leer_manifiesto(dest) else {
        for rel in archivos_bajo(dest) {
            r.kept.push(format!(
                "{} (no mcview manifest; left untouched)",
                dest.join(&rel).display()
            ));
            r.restos = true;
        }
        return r;
    };
    for (rel, hash) in &manifiesto {
        let p = dest.join(rel);
        let s = p.display().to_string();
        // El manifiesto es un archivo editable: una ruta absoluta o con
        // `..` saldría de la copia, y ahí no se borra nada.
        if !Path::new(rel)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            r.kept
                .push(format!("{s} (outside the skill folder; left untouched)"));
            r.restos = true;
            continue;
        }
        match std::fs::read(&p) {
            Ok(bytes) if sha256_hex(&bytes) == *hash => match std::fs::remove_file(&p) {
                Ok(()) => r.removed.push(s),
                Err(e) => {
                    r.kept.push(format!("{s} (could not remove: {e})"));
                    r.restos = true;
                }
            },
            Ok(_) => {
                r.kept.push(format!("{s} (modified by hand; left untouched)"));
                r.restos = true;
            }
            Err(_) if !p.exists() => r.kept.push(format!("{s} (already missing)")),
            Err(e) => {
                r.kept.push(format!("{s} (could not read: {e})"));
                r.restos = true;
            }
        }
    }
    for rel in archivos_bajo(dest) {
        if rel == MANIFEST_FILE || manifiesto.contains_key(&rel) {
            continue;
        }
        r.kept.push(format!(
            "{} (not in the mcview manifest; left untouched)",
            dest.join(&rel).display()
        ));
        r.restos = true;
    }
    if !r.restos {
        let manifiesto_ruta = dest.join(MANIFEST_FILE);
        if manifiesto_ruta.is_file() {
            match std::fs::remove_file(&manifiesto_ruta) {
                Ok(()) => r.removed.push(manifiesto_ruta.display().to_string()),
                Err(e) => r.kept.push(format!(
                    "{} (could not remove: {e})",
                    manifiesto_ruta.display()
                )),
            }
        }
        let _ = std::fs::remove_dir(dest.join("references"));
        let _ = std::fs::remove_dir(dest);
    }
    r
}

/// Refresca las copias instaladas e intactas (personales y del proyecto
/// actual), renueva el plugin global de opencode si es de una versión
/// publicada anterior y nombra las que no tocó. Lo usa el binario nuevo
/// tras `update`.
///
/// Además de los destinos vigentes mira la ruta vieja de Codex
/// (`$CODEX_HOME/skills/mcview`): una copia instalada ahí por una versión
/// anterior todavía llega a Codex, y dejarla sin refrescar era dejar una
/// copia viva y vieja sin nombrar.
pub(crate) fn refrescar_instaladas(
    cwd: &Path,
    home: &Path,
    entorno: &EntornoAgentes,
) -> (Vec<String>, Vec<String>) {
    refrescar(cwd, home, entorno, false)
}

/// Como [`refrescar_instaladas`], pero sin escribir ni nombrar las copias
/// que ya están al día. Lo usa `update` cuando el binario es el de la
/// última release: ahí lo normal es que no haya nada que refrescar.
pub(crate) fn refrescar_atrasadas(
    cwd: &Path,
    home: &Path,
    entorno: &EntornoAgentes,
) -> (Vec<String>, Vec<String>) {
    refrescar(cwd, home, entorno, true)
}

fn refrescar(
    cwd: &Path,
    home: &Path,
    entorno: &EntornoAgentes,
    solo_atrasadas: bool,
) -> (Vec<String>, Vec<String>) {
    let mut vistos: Vec<PathBuf> = Vec::new();
    let mut refrescadas = Vec::new();
    let mut pendientes = Vec::new();
    // (agente, es de proyecto, destino, es la ruta vieja de codex)
    let mut destinos: Vec<(&str, bool, PathBuf, bool)> = Vec::new();
    for agente in AGENTES {
        for proyecto in [false, true] {
            destinos.push((
                agente,
                proyecto,
                destino_en(agente, proyecto, cwd, home, entorno),
                false,
            ));
        }
    }
    destinos.push(("codex", false, destino_legado_codex(home, entorno), true));
    for (agente, proyecto, dest, legado) in destinos {
        if vistos.contains(&dest) || !hay_copia(&dest) {
            continue;
        }
        vistos.push(dest.clone());
        if solo_atrasadas && al_dia(&dest) {
            continue;
        }
        let s = dest.display().to_string();
        // El consejo tiene que funcionar al copiarlo: `--project` si la
        // copia es la del proyecto, y `--force` cuando sin él el comando
        // respondería «looks modified by hand» (copia con manifiesto
        // tocada, o sin manifiesto pero distinta de la incrustada). En la
        // ruta vieja de codex el consejo instala en la vigente: `--setup
        // codex` nunca escribe en la vieja.
        let proj = if proyecto { " --project" } else { "" };
        if dest.join(MANIFEST_FILE).is_file() && copia_intacta(&dest) {
            match escribir(&dest) {
                Ok(()) => refrescadas.push(s),
                Err(e) => pendientes.push(format!("{s} (could not refresh: {e})")),
            }
        } else if dest.join(MANIFEST_FILE).is_file() {
            let consejo = if legado {
                format!(
                    "{s} (deprecated location; modified by hand; not touched — \
                     install the current copy with `mcview skill --setup codex` \
                     and remove this copy by hand if you mean to)"
                )
            } else {
                format!(
                    "{s} (modified by hand; not touched — overwrite it with \
                     `mcview skill --setup {agente}{proj} --force` if you mean to)"
                )
            };
            pendientes.push(consejo);
        } else {
            let consejo = if legado {
                format!(
                    "{s} (deprecated location; no mcview manifest; not touched — \
                     install the current copy with `mcview skill --setup codex`)"
                )
            } else {
                let force = if modificada(&dest) { " --force" } else { "" };
                format!(
                    "{s} (no mcview manifest; not touched — install it with \
                     `mcview skill --setup {agente}{proj}{force}`)"
                )
            };
            pendientes.push(consejo);
        }
    }
    // El plugin global de opencode viaja con el refresco: un `update`
    // deja la skill nueva pero, hasta ahora, el plugin viejo sin decirlo.
    let (plugin_refrescado, plugin_pendiente) =
        crate::cmd_setup_hooks::renovar_plugin_opencode(home, entorno);
    refrescadas.extend(plugin_refrescado);
    pendientes.extend(plugin_pendiente);
    (refrescadas, pendientes)
}

fn json_error(msg: &str, json: bool) -> i32 {
    if json {
        println!("{}", json!({"error": msg}));
    } else {
        eprintln!("mcview skill: {msg}");
        eprintln!("{AYUDA}");
    }
    if json {
        1
    } else {
        2
    }
}

/// `--remove <agente>`: quita la copia de `dest` y, para codex personal, la
/// copia que pueda quedar en la ruta vieja `$CODEX_HOME/skills` (sigue
/// llegando a Codex: quitar solo la vigente dejaría la skill instalada).
/// Sale 0 si no queda ningún archivo, 1 si no había copia o si quedó algo.
fn quitar_corrida(
    agente: &str,
    dest: &Path,
    home: &Path,
    entorno: &EntornoAgentes,
    proyecto: bool,
    json: bool,
) -> i32 {
    let mut destinos: Vec<PathBuf> = vec![dest.to_path_buf()];
    if agente == "codex" && !proyecto {
        let legado = destino_legado_codex(home, entorno);
        if legado != dest {
            destinos.push(legado);
        }
    }
    let presentes: Vec<PathBuf> = destinos
        .into_iter()
        .filter(|d| hay_copia(d))
        .collect();
    if presentes.is_empty() {
        let msg = format!("no mcview skill copy found at {}", dest.display());
        if json {
            println!(
                "{}",
                json!({
                    "agent": agente,
                    "dest": dest.display().to_string(),
                    "status": "not-found",
                    "project": proyecto,
                    "removed": [],
                    "kept": [],
                    "error": msg,
                })
            );
        } else {
            eprintln!("mcview skill: {msg}");
        }
        return 1;
    }
    let mut por_destino: Vec<(PathBuf, ResultadoQuitado)> = Vec::new();
    let mut removed_all: Vec<String> = Vec::new();
    let mut kept_all: Vec<String> = Vec::new();
    let mut restos = false;
    for d in &presentes {
        let r = quitar(d);
        restos |= r.restos;
        removed_all.extend(r.removed.iter().cloned());
        kept_all.extend(r.kept.iter().cloned());
        por_destino.push((d.clone(), r));
    }
    let status = if restos { "partial" } else { "removed" };
    if json {
        println!(
            "{}",
            json!({
                "agent": agente,
                "dest": dest.display().to_string(),
                "version": version(),
                "status": status,
                "project": proyecto,
                "removed": removed_all,
                "kept": kept_all,
            })
        );
    } else {
        for (d, r) in &por_destino {
            println!(
                "mcview skill {} from {}",
                if r.restos { "partly removed" } else { "removed" },
                d.display()
            );
            for x in &r.removed {
                println!("removed: {x}");
            }
            for x in &r.kept {
                println!("kept: {x}");
            }
        }
    }
    if restos {
        1
    } else {
        0
    }
}

pub(crate) fn run(args: &[String]) -> i32 {
    let mut agente: Option<String> = None;
    let mut quitar_agente: Option<String> = None;
    let mut proyecto = false;
    let mut force = false;
    let mut json = false;
    let mut refresh = false;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if let Some(v) = a.strip_prefix("--setup=") {
            agente = Some(v.to_owned());
        } else if let Some(v) = a.strip_prefix("--remove=") {
            quitar_agente = Some(v.to_owned());
        } else {
            match a {
                "--setup" => {
                    i += 1;
                    let Some(v) = args.get(i) else {
                        return json_error(
                            "--setup needs an agent: claude|codex|opencode|grok",
                            json,
                        );
                    };
                    agente = Some(v.clone());
                }
                "--remove" => {
                    i += 1;
                    let Some(v) = args.get(i) else {
                        return json_error(
                            "--remove needs an agent: claude|codex|opencode|grok",
                            json,
                        );
                    };
                    quitar_agente = Some(v.clone());
                }
                "--project" => proyecto = true,
                "--force" => force = true,
                "--json" => json = true,
                "--refresh-installed" => refresh = true,
                "-h" | "--help" => {
                    println!("{AYUDA}");
                    return 0;
                }
                otro => return json_error(&format!("unrecognized arguments: {otro}"), json),
            }
        }
        i += 1;
    }

    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let entorno = EntornoAgentes::desde_entorno();

    if refresh {
        let Some(home) = home_dir() else {
            return json_error("HOME is not set; cannot locate the agent folders", json);
        };
        let (refrescadas, pendientes) = refrescar_instaladas(&cwd, &home, &entorno);
        if json {
            println!(
                "{}",
                json!({"refreshed": refrescadas, "pending": pendientes})
            );
        } else {
            for r in &refrescadas {
                println!("skill refreshed: {r}");
            }
            for p in &pendientes {
                println!("skill not touched: {p}");
            }
        }
        return 0;
    }

    if agente.is_some() && quitar_agente.is_some() {
        return json_error("--setup and --remove cannot be combined", json);
    }
    let (agente, eliminar) = match (agente, quitar_agente) {
        (Some(a), None) => (a, false),
        (None, Some(a)) => (a, true),
        (Some(_), Some(_)) => unreachable!("--setup and --remove rejected above"),
        (None, None) => {
            return json_error(
                "missing --setup claude|codex|opencode|grok or \
                 --remove claude|codex|opencode|grok",
                json,
            );
        }
    };
    if !AGENTES.contains(&agente.as_str()) {
        return json_error(
            &format!(
                "unknown agent '{agente}'; valid agents: {}",
                AGENTES.join(", ")
            ),
            json,
        );
    }
    let Some(home) = home_dir() else {
        return json_error("HOME is not set; cannot locate the agent folders", json);
    };
    let dest = destino_en(&agente, proyecto, &cwd, &home, &entorno);
    if eliminar {
        return quitar_corrida(&agente, &dest, &home, &entorno, proyecto, json);
    }
    match instalar(&dest, force) {
        Ok(Resultado::Instalada) => {
            if json {
                println!(
                    "{}",
                    json!({
                        "agent": agente,
                        "dest": dest.display().to_string(),
                        "version": version(),
                        "status": "installed",
                        "project": proyecto,
                    })
                );
            } else {
                println!(
                    "mcview skill {} installed at {}",
                    version(),
                    dest.display()
                );
            }
            0
        }
        Ok(Resultado::OmitidaModificada) => {
            let msg = format!(
                "{} looks modified by hand; it was not overwritten. \
                 Re-run with --force to replace it.",
                dest.display()
            );
            if json {
                println!(
                    "{}",
                    json!({
                        "agent": agente,
                        "dest": dest.display().to_string(),
                        "version": version(),
                        "status": "skipped-modified",
                        "project": proyecto,
                        "error": msg,
                    })
                );
            } else {
                eprintln!("mcview skill: {msg}");
            }
            1
        }
        Err(e) => {
            if json {
                println!("{}", json!({"error": e}));
            } else {
                eprintln!("mcview skill: {e}");
            }
            1
        }
    }
}

pub(crate) fn valor_json(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporal(nombre: &str) -> crate::tmp_test::Dir {
        let p = crate::tmp_test::fixture(nombre);
        p
    }

    #[test]
    fn instalar_y_refrescar_notoquen_una_copia_tocada_a_mano() {
        let raiz_temporal = temporal("copia");
        let dest = raiz_temporal.join("mcview");
        assert!(matches!(
            instalar(&dest, false).unwrap(),
            Resultado::Instalada
        ));
        assert!(copia_intacta(&dest));
        assert_eq!(
            std::fs::read_to_string(dest.join(VERSION_FILE)).unwrap(),
            format!("{}\n", version())
        );
        // Una copia intacta se puede reinstalar sin --force.
        assert!(matches!(
            instalar(&dest, false).unwrap(),
            Resultado::Instalada
        ));
        // Tocada a mano: no se pisa sin --force.
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(dest.join("SKILL.md"))
            .unwrap();
        writeln!(f, "nota a mano").unwrap();
        drop(f);
        assert!(modificada(&dest));
        assert!(matches!(
            instalar(&dest, false).unwrap(),
            Resultado::OmitidaModificada
        ));
        assert!(matches!(
            instalar(&dest, true).unwrap(),
            Resultado::Instalada
        ));
        assert!(copia_intacta(&dest));
        let _ = std::fs::remove_dir_all(dest.parent().unwrap());
    }

    #[test]
    fn lista_embebida_calza_con_la_carpeta_de_skills() {
        fn rec(dir: &Path, base: &Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    rec(&p, base, out);
                } else if p.is_file() {
                    out.push(
                        p.strip_prefix(base)
                            .unwrap()
                            .to_string_lossy()
                            .replace('\\', "/"),
                    );
                }
            }
        }
        let raiz = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("skills")
            .join("mcview");
        let mut en_disco = Vec::new();
        rec(&raiz, &raiz, &mut en_disco);
        en_disco.sort();
        let mut embebidos: Vec<String> =
            EMBEBIDOS.iter().map(|(r, _)| r.to_string()).collect();
        embebidos.sort();
        assert_eq!(embebidos, en_disco);
    }

    #[test]
    fn destinos_por_agente_personal_y_proyecto() {
        let home = Path::new("/home-alguien");
        let cwd = Path::new("/proyecto");
        assert_eq!(
            destino("claude", false, cwd, home),
            Path::new("/home-alguien/.claude/skills/mcview")
        );
        assert_eq!(
            destino("codex", true, cwd, home),
            Path::new("/proyecto/.codex/skills/mcview")
        );
        assert_eq!(
            destino("opencode", false, cwd, home),
            Path::new("/home-alguien/.config/opencode/skills/mcview")
        );
        assert_eq!(
            destino("opencode", true, cwd, home),
            Path::new("/proyecto/.opencode/skills/mcview")
        );
        // Codex personal: la vigente ~/.agents/skills (sin variables).
        assert_eq!(
            destino("codex", false, cwd, home),
            Path::new("/home-alguien/.agents/skills/mcview")
        );
        // Grok: personal ~/.grok/skills (documentación de Grok Build) y
        // proyecto .grok/skills, como los demás.
        assert_eq!(
            destino("grok", false, cwd, home),
            Path::new("/home-alguien/.grok/skills/mcview")
        );
        assert_eq!(
            destino("grok", true, cwd, home),
            Path::new("/proyecto/.grok/skills/mcview")
        );
    }

    #[test]
    fn destinos_respetan_las_variables_de_entorno() {
        let home = Path::new("/home-alguien");
        let cwd = Path::new("/proyecto");
        let entorno = EntornoAgentes {
            claude_config_dir: Some(PathBuf::from("/tmp/ccd")),
            codex_home: Some(PathBuf::from("/tmp/codex-home")),
            xdg_config_home: Some(PathBuf::from("/tmp/xdg")),
            grok_home: Some(PathBuf::from("/tmp/grok-home")),
        };
        assert_eq!(
            destino_en("claude", false, cwd, home, &entorno),
            Path::new("/tmp/ccd/skills/mcview")
        );
        // Codex instala en la vigente bajo HOME aunque CODEX_HOME apunte a
        // otra parte: $HOME/.agents/skills es la raíz que lee Codex, y
        // $CODEX_HOME/skills queda como la ruta vieja (destino_legado_codex).
        assert_eq!(
            destino_en("codex", false, cwd, home, &entorno),
            Path::new("/home-alguien/.agents/skills/mcview")
        );
        assert_eq!(
            destino_legado_codex(home, &entorno),
            Path::new("/tmp/codex-home/skills/mcview")
        );
        assert_eq!(
            destino_en("opencode", false, cwd, home, &entorno),
            Path::new("/tmp/xdg/opencode/skills/mcview")
        );
        assert_eq!(
            destino_en("grok", false, cwd, home, &entorno),
            Path::new("/tmp/grok-home/skills/mcview")
        );
        // Las variables no aplican a los destinos de proyecto.
        assert_eq!(
            destino_en("claude", true, cwd, home, &entorno),
            Path::new("/proyecto/.claude/skills/mcview")
        );
        assert_eq!(
            destino_en("opencode", true, cwd, home, &entorno),
            Path::new("/proyecto/.opencode/skills/mcview")
        );
        assert_eq!(
            destino_en("grok", true, cwd, home, &entorno),
            Path::new("/proyecto/.grok/skills/mcview")
        );
        // Sin CODEX_HOME, la ruta vieja es ~/.codex/skills.
        assert_eq!(
            destino_legado_codex(home, &EntornoAgentes::default()),
            Path::new("/home-alguien/.codex/skills/mcview")
        );
    }

    #[test]
    fn quitar_no_sale_de_la_carpeta_de_la_skill() {
        let raiz = temporal("quitar-fuera");
        let dest = raiz.join("mcview");
        instalar_forzado(&dest).unwrap();
        let ajeno = raiz.join("ajeno.txt");
        std::fs::write(&ajeno, "no es de mcview\n").unwrap();
        let mut m = std::fs::OpenOptions::new()
            .append(true)
            .open(dest.join(MANIFEST_FILE))
            .unwrap();
        let hash = sha256_hex(b"no es de mcview\n");
        writeln!(m, "{hash}  ../ajeno.txt").unwrap();
        drop(m);

        let r = quitar(&dest);
        assert!(ajeno.is_file(), "borró fuera de la copia: {r:?}");
        assert!(
            r.kept
                .iter()
                .any(|k| k.contains("outside the skill folder")),
            "{r:?}"
        );
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn quitar_solo_borra_los_intactos_y_nombra_el_resto() {
        let raiz = temporal("quitar-tocada");
        let dest = raiz.join("mcview");
        instalar_forzado(&dest).unwrap();
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(dest.join("SKILL.md"))
            .unwrap();
        writeln!(f, "nota a mano").unwrap();
        drop(f);
        std::fs::write(dest.join("references/nota.md"), "nota propia\n").unwrap();

        let r = quitar(&dest);
        assert!(r.restos, "{r:?}");
        assert!(
            r.kept.iter().any(|k| k.contains("SKILL.md")
                && k.contains("modified by hand")),
            "{r:?}"
        );
        assert!(
            r.kept.iter().any(|k| k.contains("nota.md")
                && k.contains("not in the mcview manifest")),
            "{r:?}"
        );
        assert!(
            r.removed.iter().any(|x| x.contains("card.md")),
            "lo intacto sí se borró: {r:?}"
        );
        assert!(!dest.join("references/card.md").exists());
        assert!(dest.join("SKILL.md").is_file(), "lo tocado quedó");
        assert!(dest.join("references/nota.md").is_file());
        assert!(
            dest.join(MANIFEST_FILE).is_file(),
            "con restos el manifiesto queda"
        );
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn quitar_una_copia_intacta_borra_todo_y_sin_manifiesto_no_borra_nada() {
        let raiz = temporal("quitar-intacta");
        let dest = raiz.join("mcview");
        instalar_forzado(&dest).unwrap();
        let r = quitar(&dest);
        assert!(!r.restos, "{r:?}");
        assert!(r.kept.is_empty(), "{r:?}");
        assert!(
            r.removed.iter().any(|x| x.contains(MANIFEST_FILE)),
            "{r:?}"
        );
        assert!(!dest.exists(), "la carpeta de la copia se borró");
        let _ = std::fs::remove_dir_all(&raiz);

        let raiz = temporal("quitar-sin-manifiesto");
        let dest = raiz.join("mcview");
        instalar_forzado(&dest).unwrap();
        std::fs::remove_file(dest.join(MANIFEST_FILE)).unwrap();
        let r = quitar(&dest);
        assert!(r.restos, "{r:?}");
        assert!(r.removed.is_empty(), "sin manifiesto no se borra nada: {r:?}");
        assert!(
            r.kept.iter().all(|k| k.contains("no mcview manifest")),
            "{r:?}"
        );
        assert_eq!(
            r.kept.len(),
            EMBEBIDOS.len() + 1,
            "los EMBEBIDOS y .mcview-version, nombrados: {r:?}"
        );
        assert!(dest.join("SKILL.md").is_file());
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn refrescar_tambien_mira_la_ruta_vieja_de_codex() {
        let raiz = temporal("legado-codex");
        let home = raiz.join("home");
        let cwd = raiz.join("proyecto");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&cwd).unwrap();
        let entorno = EntornoAgentes {
            codex_home: Some(raiz.join("codex-home")),
            ..Default::default()
        };
        let legado = destino_legado_codex(&home, &entorno);
        instalar_forzado(&legado).unwrap();

        let (refrescadas, pendientes) = refrescar_instaladas(&cwd, &home, &entorno);
        assert!(
            refrescadas.iter().any(|s| s.contains("codex-home")),
            "la copia vieja intacta se refresca: {refrescadas:?} {pendientes:?}"
        );

        let mut c = std::fs::read_to_string(legado.join("SKILL.md")).unwrap();
        c.push_str("\nnota a mano\n");
        std::fs::write(legado.join("SKILL.md"), &c).unwrap();
        let (refrescadas, pendientes) = refrescar_instaladas(&cwd, &home, &entorno);
        assert!(refrescadas.is_empty(), "{refrescadas:?}");
        assert!(
            pendientes
                .iter()
                .any(|s| s.contains("codex-home") && s.contains("deprecated")),
            "la tocada se nombra como ruta vieja sin tocarla: {pendientes:?}"
        );
        assert!(std::fs::read_to_string(legado.join("SKILL.md"))
            .unwrap()
            .contains("nota a mano"));
        let _ = std::fs::remove_dir_all(&raiz);
    }
}
