//! `mcview skill --setup claude|codex|opencode [--project] [--force] [--json]`:
//! escribe en la carpeta de un agente la skill que viaja dentro del binario
//! (`skills/mcview/`, incrustada con `include_str!`).
//!
//! - La versión queda anotada en `.mcview-version` dentro de la copia.
//! - Cada copia lleva `.mcview-manifest.txt` (sha256 por archivo): una copia
//!   cuyo manifiesto ya no calza fue modificada a mano y no se pisa sin
//!   `--force`. Sin manifiesto, se compara contra el contenido incrustado.
//! - `--refresh-installed` (interno, sin ayuda): lo invoca el binario nuevo
//!   tras un `update` para refrescar las copias intactas y nombrar las demás.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

pub(crate) const AGENTES: [&str; 3] = ["claude", "codex", "opencode"];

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

const AYUDA: &str = "usage: mcview skill --setup claude|codex|opencode [--project] [--force] [--json]\n\
     writes the skill that travels inside the binary into that agent's folder\n\
     (personal by default; --project writes <project>/.claude|.../skills/mcview)\n\
     a copy modified by hand is not overwritten without --force; --json prints one object.";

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

/// La carpeta `skills/mcview` de un agente, personal o de proyecto.
pub(crate) fn destino(agente: &str, proyecto: bool, cwd: &Path, home: &Path) -> PathBuf {
    let raiz = if proyecto {
        cwd.join(format!(".{agente}"))
    } else if agente == "opencode" {
        home.join(".config").join("opencode")
    } else {
        home.join(format!(".{agente}"))
    };
    raiz.join("skills").join("mcview")
}

fn sha256_hex(bytes: &[u8]) -> String {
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

/// Refresca las copias instaladas e intactas (personales y del proyecto
/// actual) y nombra las que no tocó. Lo usa el binario nuevo tras `update`.
pub(crate) fn refrescar_instaladas(cwd: &Path, home: &Path) -> (Vec<String>, Vec<String>) {
    let mut vistos: Vec<PathBuf> = Vec::new();
    let mut refrescadas = Vec::new();
    let mut pendientes = Vec::new();
    for agente in AGENTES {
        for proyecto in [false, true] {
            let dest = destino(agente, proyecto, cwd, home);
            if vistos.contains(&dest) || !hay_copia(&dest) {
                continue;
            }
            vistos.push(dest.clone());
            let s = dest.display().to_string();
            // El consejo tiene que funcionar al copiarlo: `--project` si la
            // copia es la del proyecto, y `--force` cuando sin él el comando
            // respondería «looks modified by hand» (copia con manifiesto
            // tocada, o sin manifiesto pero distinta de la incrustada).
            let proj = if proyecto { " --project" } else { "" };
            if dest.join(MANIFEST_FILE).is_file() && copia_intacta(&dest) {
                match escribir(&dest) {
                    Ok(()) => refrescadas.push(s),
                    Err(e) => pendientes.push(format!("{s} (could not refresh: {e})")),
                }
            } else if dest.join(MANIFEST_FILE).is_file() {
                pendientes.push(format!(
                    "{s} (modified by hand; not touched — overwrite it with \
                     `mcview skill --setup {agente}{proj} --force` if you mean to)"
                ));
            } else {
                let force = if modificada(&dest) { " --force" } else { "" };
                pendientes.push(format!(
                    "{s} (no mcview manifest; not touched — install it with \
                     `mcview skill --setup {agente}{proj}{force}`)"
                ));
            }
        }
    }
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

pub(crate) fn run(args: &[String]) -> i32 {
    let mut agente: Option<String> = None;
    let mut proyecto = false;
    let mut force = false;
    let mut json = false;
    let mut refresh = false;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if let Some(v) = a.strip_prefix("--setup=") {
            agente = Some(v.to_owned());
        } else {
            match a {
                "--setup" => {
                    i += 1;
                    let Some(v) = args.get(i) else {
                        return json_error("--setup needs an agent: claude|codex|opencode", json);
                    };
                    agente = Some(v.clone());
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

    if refresh {
        let Some(home) = home_dir() else {
            return json_error("HOME is not set; cannot locate the agent folders", json);
        };
        let (refrescadas, pendientes) = refrescar_instaladas(&cwd, &home);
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

    let Some(agente) = agente else {
        return json_error("missing --setup claude|codex|opencode", json);
    };
    if !AGENTES.contains(&agente.as_str()) {
        return json_error(
            &format!("unknown agent '{agente}'; valid agents: claude, codex, opencode"),
            json,
        );
    }
    let Some(home) = home_dir() else {
        return json_error("HOME is not set; cannot locate the agent folders", json);
    };
    let dest = destino(&agente, proyecto, &cwd, &home);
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

    fn temporal(nombre: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "mcview-skill-{}-{nombre}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn instalar_y_refrescar_notoquen_una_copia_tocada_a_mano() {
        let dest = temporal("copia").join("mcview");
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
    }
}
