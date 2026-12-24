//! El registro MCP `mcview` de cada agente, para `mcview doctor`: leído de
//! los archivos de config, porque doctor promete no ejecutar a nadie (`setup`
//! le pregunta a la CLI del agente, `cmd_setup::estado_mcp_cli`).
//!
//! Se miran los archivos del proyecto y los personales, en el orden en que el
//! agente les da prioridad: la primera entrada `mcview` es la que corre.

use crate::cmd_setup::{
    comando_en_json, dir_config_opencode, es_este_binario, leer_jsonc, misma_ruta,
    sin_codemode_opencode, McpEstado,
};
use crate::cmd_skill::EntornoAgentes;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Lo que dice un archivo: sin entrada, su comando, o que no se pudo leer.
/// El comando trae si a la entrada vigente de opencode le falta `codemode`
/// (solo lo mira la lectura de opencode; en los demás es `false`).
enum Lectura {
    Nada,
    Comando(String, bool),
    Ilegible,
}

fn de_entrada(entrada: Option<Option<String>>, sin_codemode: bool) -> Lectura {
    match entrada {
        None => Lectura::Nada,
        Some(cmd) => Lectura::Comando(
            cmd.unwrap_or_else(|| "no command".to_owned()),
            sin_codemode,
        ),
    }
}

fn leer_json(
    ruta: &Path,
    buscar: impl Fn(&Value) -> Option<Option<String>>,
    mirar_codemode: bool,
) -> Lectura {
    match leer_jsonc(ruta) {
        None => Lectura::Nada,
        Some(Err(_)) => Lectura::Ilegible,
        Some(Ok(doc)) => {
            let sin_codemode = mirar_codemode && sin_codemode_opencode(&doc);
            de_entrada(buscar(&doc), sin_codemode)
        }
    }
}

/// La entrada de Claude Code propia de este proyecto (`-s local`, el alcance
/// por defecto de `claude mcp add`): `projects.<raíz>` de su config personal.
fn comando_local_claude(doc: &Value, raiz: &Path) -> Option<Option<String>> {
    doc.get("projects")?
        .as_object()?
        .iter()
        .filter(|(ruta, _)| misma_ruta(Path::new(ruta), raiz))
        .find_map(|(_, proyecto)| comando_en_json(proyecto))
}

fn leer_codex(ruta: &Path) -> Lectura {
    if !ruta.is_file() {
        return Lectura::Nada;
    }
    let doc = std::fs::read_to_string(ruta)
        .ok()
        .and_then(|t| toml::from_str::<toml::Value>(&t).ok());
    match doc {
        None => Lectura::Ilegible,
        Some(d) => de_entrada(
            d.get("mcp_servers")
                .and_then(|s| s.get("mcview"))
                .and_then(|e| e.get("command"))
                .map(|c| c.as_str().map(str::to_owned)),
            false,
        ),
    }
}

/// El estado del registro de `id`. `Otro` lleva el comando y el archivo que
/// lo nombra. Vale tanto este binario como el `mcview` del `PATH`: quien
/// corre doctor desde una compilación propia no tiene nada que arreglar.
pub(crate) fn estado_leido(
    id: &str,
    raiz: Option<&Path>,
    home: Option<&Path>,
    entorno: &EntornoAgentes,
    exe: &Path,
    en_el_path: Option<&Path>,
) -> McpEstado {
    let Some(home) = home else {
        return McpEstado::ConsultaFallida;
    };
    let mut lecturas: Vec<(PathBuf, Lectura)> = Vec::new();
    match id {
        "claude" => {
            let personal = entorno
                .claude_config_dir
                .as_deref()
                .unwrap_or(home)
                .join(".claude.json");
            if let Some(r) = raiz {
                let local = leer_json(&personal, |d| comando_local_claude(d, r), false);
                lecturas.push((personal.clone(), local));
                let compartida = r.join(".mcp.json");
                let lectura = leer_json(&compartida, comando_en_json, false);
                lecturas.push((compartida, lectura));
            }
            let lectura = leer_json(&personal, comando_en_json, false);
            lecturas.push((personal, lectura));
        }
        "opencode" => {
            let carpetas = raiz
                .map(Path::to_path_buf)
                .into_iter()
                .chain([dir_config_opencode(home, entorno)]);
            for dir in carpetas {
                for nombre in ["opencode.jsonc", "opencode.json"] {
                    let ruta = dir.join(nombre);
                    let lectura = leer_json(&ruta, comando_en_json, true);
                    lecturas.push((ruta, lectura));
                }
            }
        }
        "codex" => {
            let personal = entorno
                .codex_home
                .clone()
                .unwrap_or_else(|| home.join(".codex"));
            let carpetas = raiz.map(|r| r.join(".codex")).into_iter().chain([personal]);
            for dir in carpetas {
                let ruta = dir.join("config.toml");
                let lectura = leer_codex(&ruta);
                lecturas.push((ruta, lectura));
            }
        }
        // El formato de la config de los demás no está comprobado: se dice.
        _ => return McpEstado::ConsultaFallida,
    }
    let mut ilegible: Option<PathBuf> = None;
    for (ruta, lectura) in lecturas {
        match lectura {
            Lectura::Nada => {}
            Lectura::Ilegible => ilegible = ilegible.or(Some(ruta)),
            Lectura::Comando(cmd, sin_codemode) => {
                let vale = es_este_binario(&cmd, exe, en_el_path)
                    || en_el_path.is_some_and(|p| es_este_binario(&cmd, p, Some(p)));
                return if vale && sin_codemode {
                    McpEstado::RegistradoSinCodemode(ruta)
                } else if vale {
                    McpEstado::Registrado
                } else {
                    McpEstado::Otro(format!("{cmd} (in {})", ruta.display()))
                };
            }
        }
    }
    match ilegible {
        Some(ruta) => McpEstado::ConfigIlegible(ruta.display().to_string()),
        None => McpEstado::Ausente,
    }
}
