//! `mcview setup --hooks` (T-ONB-11): fusiona las entradas de hooks de
//! mcview en la configuración de cada agente detectado, con copia previa
//! y sin tocar las ajenas. La lógica y sus tests unitarios viven acá; en
//! `cmd_setup.rs` solo se enchufa (detectar, pasos del plan y aplicación).
//!
//! - Claude Code: el bloque `hooks` de `bloque_claude` va a
//!   `$CLAUDE_CONFIG_DIR/settings.json` (defecto `~/.claude/settings.json`).
//!   Grok lee ese mismo archivo, así que si Claude Code está detectado
//!   y sus hooks quedan instalados (o ya lo estaban) el archivo propio
//!   de Grok (`$GROK_HOME/hooks/mcview.json`, defecto
//!   `~/.grok/hooks/mcview.json`) no se escribe: Grok usa los de Claude
//!   Code. Si los de Claude fallan al aplicar o su archivo es ilegible,
//!   sí se instala el de Grok. El aviso de doble ejecución queda solo
//!   para cuando ambos archivos ya existían de antes (no se borra
//!   ninguno), como advierte `hook --setup grok`.
//! - Codex: `$CODEX_HOME/hooks.json` (defecto `~/.codex/hooks.json`), el
//!   archivo independiente que su documentación lista como fuente de
//!   hooks de usuario. Su formato es el mismo objeto `hooks` y
//!   `mcview hook` ya responde en la forma que Codex lee. Codex no corre
//!   hooks nuevos hasta que se aprueban con `/hooks`: instalarlos acá lo
//!   dice en el plan y en el resultado. Si `config.toml` ya declara hooks
//!   en línea, Codex carga ambas fuentes y avisa al arrancar: el plan lo
//!   advierte y no toca ese archivo.
//! - opencode: no tiene JSON de hooks que fusionar; su plugin va entero a
//!   `$XDG_CONFIG_HOME/opencode/plugin/mcview.js` (defecto
//!   `~/.config/opencode/plugin/mcview.js`). Si el archivo existe y no es
//!   el nuestro, se reemplaza con copia previa (`.mcview-bak`).
//!
//! Reglas de la fusión JSON: un archivo vacío parte como `{}`; un JSON
//! inválido (o con la estructura que no calza) no se toca y el paso falla
//! imprimiendo el bloque para pegar; las entradas ajenas quedan intactas
//! (aunque un grupo nuestro comparta `matcher` con uno ajeno, va como
//! grupo aparte); la segunda vez no cambia nada ni pisa la copia previa.

use crate::cmd_hook::{
    bloque_claude, bloque_codex, bloque_grok, OPENCODE_PLUGIN, OPENCODE_PLUGIN_HEADER,
};
use crate::cmd_skill::EntornoAgentes;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// El estado de los hooks de un agente, tal como se alcanzó a comprobar
/// sin escribir nada.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum EstadoHooks {
    /// Ya están todas nuestras entradas.
    Instalado,
    /// Falta el archivo, está vacío o falta alguna entrada nuestra.
    Ausente,
    /// opencode: hay un plugin distinto del nuestro en el destino.
    Distinto,
    /// opencode: el plugin es de una versión publicada anterior a la
    /// incrustada (reconocido por su huella): se puede renovar sin
    /// tratarlo como ajeno.
    VersionAnterior,
    /// El archivo existe pero no se puede interpretar como JSON con la
    /// estructura esperada: no se toca.
    Ilegible,
    /// Sin HOME no hay destino que mirar.
    SinDestino,
    /// No se pidieron (`setup` sin `--hooks`, o `doctor`).
    NoPedido,
}

impl EstadoHooks {
    pub(crate) fn etiqueta(&self) -> &'static str {
        match self {
            EstadoHooks::Instalado => "installed",
            EstadoHooks::Ausente => "absent",
            EstadoHooks::Distinto => "different",
            EstadoHooks::VersionAnterior => "previous-version",
            EstadoHooks::Ilegible => "unparseable",
            EstadoHooks::SinDestino => "unknown",
            EstadoHooks::NoPedido => "not-requested",
        }
    }
}

/// El destino de los hooks de un agente y su estado.
#[derive(Clone, Debug)]
pub(crate) struct HooksAgente {
    pub dest: Option<PathBuf>,
    pub estado: EstadoHooks,
}

impl HooksAgente {
    pub(crate) fn no_pedido() -> Self {
        HooksAgente {
            dest: None,
            estado: EstadoHooks::NoPedido,
        }
    }
}

/// El archivo donde van los hooks de `id`, con las variables del entorno
/// ya aplicadas (las mismas carpetas de las que sale la skill):
///
/// - claude: `$CLAUDE_CONFIG_DIR/settings.json` o `~/.claude/settings.json`;
/// - codex: `$CODEX_HOME/hooks.json` o `~/.codex/hooks.json`;
/// - grok: `$GROK_HOME/hooks/mcview.json` o `~/.grok/hooks/mcview.json`;
/// - opencode: `$XDG_CONFIG_HOME/opencode/plugin/mcview.js` o
///   `~/.config/opencode/plugin/mcview.js`.
pub(crate) fn destino_hooks(
    id: &str,
    home: &Path,
    entorno: &EntornoAgentes,
) -> PathBuf {
    match id {
        "claude" => entorno
            .claude_config_dir
            .clone()
            .unwrap_or_else(|| home.join(".claude"))
            .join("settings.json"),
        "codex" => entorno
            .codex_home
            .clone()
            .unwrap_or_else(|| home.join(".codex"))
            .join("hooks.json"),
        "grok" => entorno
            .grok_home
            .clone()
            .unwrap_or_else(|| home.join(".grok"))
            .join("hooks")
            .join("mcview.json"),
        _ => entorno
            .xdg_config_home
            .clone()
            .unwrap_or_else(|| home.join(".config"))
            .join("opencode")
            .join("plugin")
            .join("mcview.js"),
    }
}

/// El bloque `hooks` que va en el JSON de `id` (opencode no tiene: su
/// plugin va entero). La única fuente de cada bloque es `cmd_hook`.
fn bloque(id: &str) -> Option<Value> {
    match id {
        "claude" => Some(bloque_claude()),
        "codex" => Some(bloque_codex()),
        "grok" => Some(bloque_grok()),
        _ => None,
    }
}

/// El bloque para pegar a mano cuando el archivo no se puede interpretar:
/// el mismo JSON que `mcview hook --setup <agente>` imprime (sin las
/// líneas de comentario). Para opencode, el comando que lo imprime.
pub(crate) fn bloque_para_pegar(id: &str) -> String {
    match bloque(id) {
        Some(b) => serde_json::to_string_pretty(&b).unwrap_or_default(),
        None => "mcview hook --setup opencode".to_owned(),
    }
}

/// Lee un documento JSON de hooks: vacío (o solo espacios) parte como
/// `{}`; cualquier otra cosa que no sea un objeto JSON es error y el
/// archivo no se toca.
fn documento_desde_texto(texto: &str) -> Result<Value, String> {
    if texto.trim().is_empty() {
        return Ok(json!({}));
    }
    let doc: Value = serde_json::from_str(texto)
        .map_err(|e| format!("could not be read as JSON ({e})"))?;
    if !doc.is_object() {
        return Err("could not be read as JSON (top level is not an object)".to_owned());
    }
    Ok(doc)
}

/// ¿Ya está presente nuestro grupo `nuestro` entre `actuales`? Lo está
/// si hay un grupo con el mismo `matcher` (o sin él, si el nuestro no
/// lleva) que ya contiene un handler con `command` igual a
/// `mcview hook`, con cualquier `timeout` y junto a otros handlers: si
/// el usuario ya lo puso a mano dentro de un grupo suyo, no se agrega
/// otro (correría dos veces) y lo existente no se modifica. Si nuestro
/// grupo no trae ese handler, solo calza entero.
fn grupo_ya_presente(actuales: &[Value], nuestro: &Value) -> bool {
    fn trae_mcview_hook(grupo: &Value) -> bool {
        grupo
            .get("hooks")
            .and_then(Value::as_array)
            .is_some_and(|hs| {
                hs.iter().any(|h| {
                    h.get("command").and_then(Value::as_str) == Some("mcview hook")
                })
            })
    }
    if !trae_mcview_hook(nuestro) {
        return actuales.contains(nuestro);
    }
    let matcher_nuestro = nuestro.get("matcher").and_then(Value::as_str);
    actuales.iter().any(|g| {
        g.get("matcher").and_then(Value::as_str) == matcher_nuestro && trae_mcview_hook(g)
    })
}

/// ¿Están ya todas las entradas de `bloque` en `doc`? Un grupo nuestro
/// se da por presente según `grupo_ya_presente`.
fn contiene_bloque(doc: &Value, bloque: &Value) -> bool {
    let Some(nuestros) = bloque.get("hooks").and_then(Value::as_object) else {
        return true;
    };
    nuestros.iter().all(|(evento, grupos)| {
        let actuales = doc
            .get("hooks")
            .and_then(|h| h.get(evento))
            .and_then(Value::as_array);
        match (actuales, grupos.as_array()) {
            (Some(actuales), Some(grupos)) => {
                grupos.iter().all(|g| grupo_ya_presente(actuales, g))
            }
            _ => grupos.as_array().is_none_or(|g| g.is_empty()),
        }
    })
}

/// Fusiona `bloque` en `doc` sin tocar lo ajeno: agrega los grupos que
/// faltan (uno nuestro con el mismo `matcher` que uno ajeno va como
/// grupo aparte) y devuelve si cambió algo. Error si la estructura no
/// calza (`hooks` no es un objeto o un evento no es una lista): en ese
/// caso no se fusionó nada.
fn fusionar(doc: &mut Value, bloque: &Value) -> Result<bool, String> {
    let Some(nuestros) = bloque.get("hooks").and_then(Value::as_object) else {
        return Ok(false);
    };
    // Validar todo antes de tocar nada.
    for (evento, grupos) in nuestros {
        if let Some(existente) = doc.get("hooks").and_then(|h| h.get(evento)) {
            if !existente.is_array() {
                return Err(format!(
                    "the \"hooks\" entry for {evento} is not a list; it was not touched"
                ));
            }
        }
        if !grupos.is_array() {
            return Err(format!("our \"hooks\" entry for {evento} is not a list"));
        }
    }
    if let Some(h) = doc.get("hooks") {
        if !h.is_object() {
            return Err("the \"hooks\" entry is not an object; it was not touched".to_owned());
        }
    }
    let hooks = doc
        .as_object_mut()
        .expect("validado por documento_desde_texto: es un objeto")
        .entry("hooks")
        .or_insert_with(|| json!({}));
    let hooks = hooks
        .as_object_mut()
        .expect("validado arriba: hooks es un objeto");
    let mut cambio = false;
    for (evento, grupos) in nuestros {
        let lista = hooks
            .entry(evento.clone())
            .or_insert_with(|| json!([]));
        let lista = lista.as_array_mut().expect("validado arriba");
        for g in grupos.as_array().expect("validado arriba") {
            if !lista.contains(g) && !grupo_ya_presente(lista, g) {
                lista.push(g.clone());
                cambio = true;
            }
        }
    }
    Ok(cambio)
}

/// Huellas sha256 del plugin de opencode publicado, sin cabecera y con
/// LF (el contenido de `hook_opencode.js` en cada versión): el archivo
/// no cambia en cada release, así que varias versiones comparten huella.
const HUELLAS_PLUGIN_PUBLICADO: &[&str] = &[
    // 0.3.0
    "b724242670f0c3b861480eed61a70a2c317cd115fda31d79949422fb42e8ab82",
    // 0.4.0 a 0.6.x
    "bed6ada8730ec7da3e80948f8d525f88304aa57ddffe2b3aee0e1245d8d0dbdf",
    // 0.7.0 a 0.7.7
    "d5d56810d2b5cc236dfb195cfb39368d6f9b29b3b2b236940c7eba12afb1de9a",
    // 0.7.8 a 0.7.13
    "8809ad81e807cbfc07e467b9340541bd74138a39e5781d73a1c6a52f6aaa2e87",
    // Desde la siguiente: el plugin incrustado actual también está en la lista.
    "f05257e242a0e97c600ddf5099d06b69450f65fa50dd6b5ede55ad1b344a7db3",
];

/// Lo que es un texto leído como plugin de opencode, según el único
/// reconocedor (`reconocer_plugin_opencode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClasePluginOpencode {
    /// El incrustado, con o sin cabecera y con LF o CRLF.
    Actual,
    /// Una versión publicada anterior (su huella está en la lista).
    VersionAnterior,
    /// Modificado a mano o ajeno: no calza con ninguna huella publicada.
    Ajeno,
}

/// El cuerpo de `texto` como plugin: CRLF normalizados a LF y, si traía
/// la cabecera exacta de `hook --setup opencode` al principio, fuera.
fn cuerpo_plugin_opencode(texto: &str) -> String {
    let normalizado = texto.replace("\r\n", "\n");
    match normalizado.strip_prefix(OPENCODE_PLUGIN_HEADER) {
        Some(cuerpo) => cuerpo.to_owned(),
        None => normalizado,
    }
}

/// Clasifica el contenido de un plugin de opencode: actual (el
/// incrustado, con o sin cabecera), de una versión publicada anterior
/// (por su huella) o ajeno/modificado. Es el único lugar que compara el
/// plugin: lo usan la detección, el refresco tras `update` y, a través
/// de `detectar_hooks`, `setup` y `doctor`.
pub(crate) fn reconocer_plugin_opencode(texto: &str) -> ClasePluginOpencode {
    let huella = crate::cmd_skill::sha256_hex(cuerpo_plugin_opencode(texto).as_bytes());
    let huella_actual =
        crate::cmd_skill::sha256_hex(cuerpo_plugin_opencode(OPENCODE_PLUGIN).as_bytes());
    if huella == huella_actual {
        ClasePluginOpencode::Actual
    } else if HUELLAS_PLUGIN_PUBLICADO.contains(&huella.as_str()) {
        ClasePluginOpencode::VersionAnterior
    } else {
        ClasePluginOpencode::Ajeno
    }
}

/// El estado de los hooks de un agente: solo lee el destino (para JSON,
/// lo interpreta; para opencode, clasifica el plugin con
/// `reconocer_plugin_opencode`).
pub(crate) fn detectar_hooks(
    id: &str,
    home: Option<&Path>,
    entorno: &EntornoAgentes,
) -> HooksAgente {
    let Some(home) = home else {
        return HooksAgente {
            dest: None,
            estado: EstadoHooks::SinDestino,
        };
    };
    let dest = destino_hooks(id, home, entorno);
    if id == "opencode" {
        return HooksAgente {
            estado: match std::fs::read_to_string(&dest) {
                Err(_) if !dest.exists() => EstadoHooks::Ausente,
                Ok(t) => match reconocer_plugin_opencode(&t) {
                    ClasePluginOpencode::Actual => EstadoHooks::Instalado,
                    ClasePluginOpencode::VersionAnterior => EstadoHooks::VersionAnterior,
                    ClasePluginOpencode::Ajeno => EstadoHooks::Distinto,
                },
                Err(_) => EstadoHooks::Ilegible,
            },
            dest: Some(dest),
        };
    }
    if !dest.is_file() {
        return HooksAgente {
            dest: Some(dest),
            estado: EstadoHooks::Ausente,
        };
    }
    let estado = match std::fs::read_to_string(&dest) {
        Err(_) => EstadoHooks::Ilegible,
        Ok(texto) => match documento_desde_texto(&texto) {
            Err(_) => EstadoHooks::Ilegible,
            Ok(doc) => {
                // Una estructura que no calza también es ilegible para la
                // fusión: se comprueba fusionando en una copia.
                let mut copia = doc.clone();
                match fusionar(&mut copia, &bloque(id).unwrap_or_else(|| json!({}))) {
                    Err(_) => EstadoHooks::Ilegible,
                    Ok(_) if contiene_bloque(&doc, &bloque(id).unwrap_or_else(|| json!({}))) => {
                        EstadoHooks::Instalado
                    }
                    Ok(_) => EstadoHooks::Ausente,
                }
            }
        },
    };
    HooksAgente {
        dest: Some(dest),
        estado,
    }
}

/// ¿Declara Codex hooks en línea en su `config.toml`
/// (`<CODEX_HOME>/config.toml`)? Codex carga a la vez el `hooks.json`
/// independiente y los de `config.toml` de la misma capa, y avisa al
/// arrancar: el plan lo nombra y `setup` no toca ese archivo. Solo se
/// miran los encabezados de tabla, nunca se imprime el contenido.
pub(crate) fn codex_con_hooks_inline(home: &Path, entorno: &EntornoAgentes) -> bool {
    let ruta = entorno
        .codex_home
        .clone()
        .unwrap_or_else(|| home.join(".codex"))
        .join("config.toml");
    let Ok(texto) = std::fs::read_to_string(&ruta) else {
        return false;
    };
    texto.lines().any(|l| {
        let t = l.trim();
        t == "[hooks]" || t.starts_with("[[hooks.") || t.starts_with("[[hooks]")
    })
}

/// El aviso de Codex: hay que aprobar los hooks nuevos con `/hooks`.
fn nota_codex(id: &str) -> &'static str {
    if id == "codex" {
        "; approve them with /hooks in Codex before they run"
    } else {
        ""
    }
}

/// La nota de Codex junto al bloque para pegar: en su propia línea,
/// antes del JSON, para que quien copia el bloque no se lleve un JSON
/// roto con la nota pegada detrás de la última `}`.
fn nota_codex_antes_del_bloque(id: &str) -> &'static str {
    if id == "codex" {
        "Approve them with /hooks in Codex after pasting:\n"
    } else {
        ""
    }
}

/// La copia previa de `dest`: el mismo nombre con `.mcview-bak` al final
/// (`settings.json.mcview-bak`).
fn respaldo(dest: &Path) -> PathBuf {
    PathBuf::from(format!("{}.mcview-bak", dest.display()))
}

/// Copia `dest` a su respaldo. Error = no se escribe nada. Lo comparte
/// `cmd_setup::codemode_tras_registrar` (T-ONB-16) para reescribir la
/// config plana de opencode con la misma copia previa.
pub(crate) fn respaldar(dest: &Path) -> Result<PathBuf, String> {
    let bak = respaldo(dest);
    std::fs::copy(dest, &bak)
        .map_err(|e| format!("could not back up {} to {} ({e})", dest.display(), bak.display()))?;
    Ok(bak)
}

/// Lo que aplicar los hooks produjo para un agente: el estado del paso
/// (`ok`, `already`, `failed`, los mismos que el resto de `setup`) y su
/// detalle. La relectura al aplicar manda: si el archivo cambió entre la
/// detección y la aplicación, se fusiona sobre lo que haya ahora.
pub(crate) struct ResultadoHooks {
    pub estado: &'static str,
    pub detalle: String,
}

pub(crate) fn aplicar_hooks(id: &str, hooks: &HooksAgente) -> ResultadoHooks {
    let nombre = crate::cmd_setup::nombre_agente(id);
    let fallo = |msg: String| ResultadoHooks {
        estado: "failed",
        detalle: msg,
    };
    let Some(dest) = &hooks.dest else {
        return fallo(format!(
            "hooks: HOME is not set; the {nombre} hooks cannot be located"
        ));
    };
    let ruta = dest.display().to_string();
    match &hooks.estado {
        EstadoHooks::Instalado => {
            return ResultadoHooks {
                estado: "already",
                detalle: format!("hooks already installed at {ruta}{}", nota_codex(id)),
            };
        }
        EstadoHooks::Ilegible => {
            return fallo(format!(
                "hooks: the config at {ruta} could not be read as JSON; it was not \
                 touched. To install the hooks by hand:\n{}{}",
                nota_codex_antes_del_bloque(id),
                bloque_para_pegar(id)
            ));
        }
        EstadoHooks::SinDestino | EstadoHooks::NoPedido => {
            return fallo(format!(
                "hooks: HOME is not set; the {nombre} hooks cannot be located"
            ));
        }
        EstadoHooks::Ausente | EstadoHooks::Distinto | EstadoHooks::VersionAnterior => {}
    }

    if id == "opencode" {
        return aplicar_plugin_opencode(dest);
    }
    let bloque = bloque(id).expect("opencode ya salió arriba");
    // Releer ahora: vacío o ausente parte de {}; inválido, intacto.
    let (mut doc, existia) = if dest.is_file() {
        let texto = match std::fs::read_to_string(dest) {
            Ok(t) => t,
            Err(e) => {
                return fallo(format!(
                    "hooks: the config at {ruta} could not be read ({e}); it was \
                     not touched. To install the hooks by hand:\n{}{}",
                    nota_codex_antes_del_bloque(id),
                    bloque_para_pegar(id)
                ));
            }
        };
        match documento_desde_texto(&texto) {
            Ok(d) => (d, true),
            Err(e) => {
                return fallo(format!(
                    "hooks: the config at {ruta} {e}; it was not touched. To \
                     install the hooks by hand:\n{}{}",
                    nota_codex_antes_del_bloque(id),
                    bloque_para_pegar(id)
                ));
            }
        }
    } else {
        (json!({}), false)
    };
    match fusionar(&mut doc, &bloque) {
        Err(e) => fallo(format!(
            "hooks: {e}. To install the hooks by hand:\n{}{}",
            nota_codex_antes_del_bloque(id),
            bloque_para_pegar(id)
        )),
        Ok(false) => ResultadoHooks {
            estado: "already",
            detalle: format!("hooks already installed at {ruta}{}", nota_codex(id)),
        },
        Ok(true) => {
            if let Some(dir) = dest.parent() {
                if let Err(e) = std::fs::create_dir_all(dir) {
                    return fallo(format!("hooks: could not create {} ({e})", dir.display()));
                }
            }
            let bak_txt = if existia {
                match respaldar(dest) {
                    Ok(bak) => format!(" (backup: {})", bak.display()),
                    Err(e) => return fallo(format!("hooks: {e}; nothing was written")),
                }
            } else {
                String::new()
            };
            let texto = format!(
                "{}\n",
                serde_json::to_string_pretty(&doc).unwrap_or_default()
            );
            match std::fs::write(dest, texto) {
                Ok(()) => ResultadoHooks {
                    estado: "ok",
                    detalle: format!(
                        "hooks installed at {ruta}{bak_txt}{}",
                        nota_codex(id)
                    ),
                },
                Err(e) => fallo(format!("hooks: could not write {ruta} ({e})")),
            }
        }
    }
}

/// opencode: el plugin va entero. Idéntico, `already`; distinto o
/// ausente, se escribe con copia previa si existía.
fn aplicar_plugin_opencode(dest: &Path) -> ResultadoHooks {
    let ruta = dest.display().to_string();
    if let Ok(actual) = std::fs::read_to_string(dest) {
        if reconocer_plugin_opencode(&actual) == ClasePluginOpencode::Actual {
            return ResultadoHooks {
                estado: "already",
                detalle: format!("hooks already installed at {ruta}"),
            };
        }
    }
    if let Some(dir) = dest.parent() {
        if let Err(e) = std::fs::create_dir_all(dir) {
            return ResultadoHooks {
                estado: "failed",
                detalle: format!("hooks: could not create {} ({e})", dir.display()),
            };
        }
    }
    let bak_txt = if dest.is_file() {
        match respaldar(dest) {
            Ok(bak) => format!(" (backup: {})", bak.display()),
            Err(e) => {
                return ResultadoHooks {
                    estado: "failed",
                    detalle: format!("hooks: {e}; nothing was written"),
                };
            }
        }
    } else {
        String::new()
    };
    match std::fs::write(dest, OPENCODE_PLUGIN) {
        Ok(()) => ResultadoHooks {
            estado: "ok",
            detalle: format!("hooks installed at {ruta}{bak_txt}"),
        },
        Err(e) => ResultadoHooks {
            estado: "failed",
            detalle: format!("hooks: could not write {ruta} ({e})"),
        },
    }
}

/// Como `respaldar`, pero conserva un respaldo que ya exista y no sea un
/// plugin publicado: puede ser la única copia de uno modificado a mano. Lo
/// que se reemplaza aquí es una versión publicada, así que no se pierde.
fn respaldar_sin_pisar_ajeno(dest: &Path) -> Result<PathBuf, String> {
    let bak = respaldo(dest);
    if bak.is_file() {
        let publicado = std::fs::read_to_string(&bak)
            .is_ok_and(|t| reconocer_plugin_opencode(&t) != ClasePluginOpencode::Ajeno);
        if !publicado {
            return Ok(bak);
        }
    }
    respaldar(dest)
}

/// Renueva el plugin global de opencode en el refresco tras `update`
/// (`skill --refresh-installed`, que es lo que el binario nuevo corre
/// también cuando quien actualiza es una versión ya publicada): si no
/// existe o ya es el actual (con o sin cabecera), nada y ni se menciona;
/// si es de una versión publicada anterior, lo respalda con `respaldar`
/// y escribe el incrustado (va en `refreshed`); si fue modificado a mano
/// o es ajeno, no lo toca (va en `pending`, con la ruta y el comando que
/// lo reemplaza: `mcview setup` lo pisa con respaldo vía
/// `aplicar_plugin_opencode`, y guardar ahí la salida de
/// `mcview hook --setup opencode` también lo reemplaza). Si el respaldo
/// o la escritura fallan, va en `pending` con el motivo y el archivo
/// queda como estaba. Devuelve `(refreshed, pending)`, como el resto
/// del refresco de la skill.
pub(crate) fn renovar_plugin_opencode(
    home: &Path,
    entorno: &EntornoAgentes,
) -> (Vec<String>, Vec<String>) {
    let dest = destino_hooks("opencode", home, entorno);
    let ruta = dest.display().to_string();
    let texto = match std::fs::read_to_string(&dest) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Vec::new(), Vec::new()),
        Err(e) => {
            return (
                Vec::new(),
                vec![format!(
                    "{ruta} (could not be read: {e}; not touched — replace it with \
                     `mcview setup` or save `mcview hook --setup opencode` to that path)"
                )],
            );
        }
    };
    match reconocer_plugin_opencode(&texto) {
        ClasePluginOpencode::Actual => (Vec::new(), Vec::new()),
        ClasePluginOpencode::Ajeno => (
            Vec::new(),
            vec![format!(
                "{ruta} (modified by hand or a foreign plugin; not touched — replace \
                 it with `mcview setup` or save `mcview hook --setup opencode` to \
                 that path)"
            )],
        ),
        ClasePluginOpencode::VersionAnterior => match respaldar_sin_pisar_ajeno(&dest) {
            Err(e) => (
                Vec::new(),
                vec![format!(
                    "{ruta} (an earlier published version of the plugin; {e}; \
                     not touched)"
                )],
            ),
            Ok(bak) => match std::fs::write(&dest, OPENCODE_PLUGIN) {
                Ok(()) => (vec![ruta], Vec::new()),
                Err(e) => {
                    // Una escritura a medias no puede dejarlo truncado.
                    let _ = std::fs::write(&dest, &texto);
                    (
                        Vec::new(),
                        vec![format!(
                            "{ruta} (an earlier published version of the plugin; backup \
                             at {}; could not write the plugin: {e})",
                            bak.display()
                        )],
                    )
                }
            },
        },
    }
}

/// ¿El handler es uno de los nuestros (`mcview hook` por nombre)?
fn es_handler_mcview(handler: &Value) -> bool {
    handler.get("command").and_then(Value::as_str) == Some("mcview hook")
}

/// Saca de `doc` solo los handlers cuyo comando es `mcview hook`
/// (`setup --remove`, T-ONB-12): nunca se restaura desde la copia
/// previa, se edita el documento actual, así que lo que el usuario
/// cambió después de `setup` queda. Un grupo que comparte `matcher`
/// con uno ajeno queda con sus handlers ajenos; las listas y los
/// objetos que quedan vacíos por esta quita se quitan (el grupo, el
/// evento, el objeto `hooks`), y los que ya estaban vacíos quedan.
/// Devuelve el documento nuevo y si cambió algo. Error si la
/// estructura no calza (como en `fusionar`): no se tocó nada.
fn quitar_hooks_doc(doc: &Value) -> Result<(Value, bool), String> {
    let Some(hooks) = doc.get("hooks") else {
        return Ok((doc.clone(), false));
    };
    let Some(hooks_obj) = hooks.as_object() else {
        return Err("the \"hooks\" entry is not an object; it was not touched".to_owned());
    };
    // Validar todo antes de tocar nada.
    for (evento, grupos) in hooks_obj {
        let Some(grupos) = grupos.as_array() else {
            return Err(format!(
                "the \"hooks\" entry for {evento} is not a list; it was not touched"
            ));
        };
        for g in grupos {
            let Some(g_obj) = g.as_object() else {
                return Err(format!(
                    "a hooks group for {evento} is not an object; it was not touched"
                ));
            };
            if let Some(hs) = g_obj.get("hooks") {
                if !hs.is_array() {
                    return Err(format!(
                        "the \"hooks\" entry of a group for {evento} is not a list; \
                         it was not touched"
                    ));
                }
            }
        }
    }
    let mut cambio = false;
    let mut hooks_nuevo = serde_json::Map::new();
    for (evento, grupos) in hooks_obj {
        let mut grupos_nuevos: Vec<Value> = Vec::new();
        let mut evento_cambio = false;
        for g in grupos.as_array().expect("validado arriba") {
            let Some(hs) = g.get("hooks").and_then(Value::as_array) else {
                grupos_nuevos.push(g.clone());
                continue;
            };
            let quedan: Vec<Value> =
                hs.iter().filter(|h| !es_handler_mcview(h)).cloned().collect();
            if quedan.len() == hs.len() {
                grupos_nuevos.push(g.clone());
                continue;
            }
            evento_cambio = true;
            if !quedan.is_empty() {
                let mut g2 = g.clone();
                g2.as_object_mut()
                    .expect("validado arriba")
                    .insert("hooks".to_owned(), Value::Array(quedan));
                grupos_nuevos.push(g2);
            }
            // Grupo que quedó sin handlers por esta quita: se quita.
        }
        if evento_cambio {
            cambio = true;
            if !grupos_nuevos.is_empty() {
                hooks_nuevo.insert(evento.clone(), Value::Array(grupos_nuevos));
            }
            // Evento que quedó sin grupos por esta quita: se quita.
        } else {
            hooks_nuevo.insert(evento.clone(), grupos.clone());
        }
    }
    let mut doc_nuevo = doc.clone();
    let obj = doc_nuevo.as_object_mut().expect("validado por el llamador");
    if cambio && hooks_nuevo.is_empty() {
        obj.shift_remove("hooks");
    } else if cambio {
        obj.insert("hooks".to_owned(), Value::Object(hooks_nuevo));
    }
    Ok((doc_nuevo, cambio))
}

/// Lo que hay (para quitar) en el destino de hooks de un agente, tal
/// como se alcanzó a comprobar sin escribir nada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EstadoQuitarHooks {
    /// No hay archivo o no hay ninguna entrada de `mcview hook`.
    Ausente,
    /// Hay entradas nuestras en el JSON.
    Presente,
    /// opencode: el plugin es, byte a byte, el nuestro.
    PluginNuestro,
    /// opencode: hay un plugin distinto (tocado a mano o ajeno).
    PluginDistinto,
    /// El archivo existe pero no se puede interpretar: no se toca.
    Ilegible,
}

impl EstadoQuitarHooks {
    pub(crate) fn etiqueta(&self) -> &'static str {
        match self {
            EstadoQuitarHooks::Ausente => "absent",
            EstadoQuitarHooks::Presente => "present",
            EstadoQuitarHooks::PluginNuestro => "installed",
            EstadoQuitarHooks::PluginDistinto => "different",
            EstadoQuitarHooks::Ilegible => "unparseable",
        }
    }
}

/// El estado de la quita de hooks en `dest`, solo leyendo: para JSON,
/// si queda alguna entrada de `mcview hook` al interpretar el archivo;
/// para opencode, si el plugin es el nuestro byte a byte.
pub(crate) fn detectar_quitar_hooks(id: &str, dest: &Path) -> EstadoQuitarHooks {
    if id == "opencode" {
        return match std::fs::read_to_string(dest) {
            Err(_) if !dest.exists() => EstadoQuitarHooks::Ausente,
            Ok(t) if t == OPENCODE_PLUGIN => EstadoQuitarHooks::PluginNuestro,
            Ok(_) => EstadoQuitarHooks::PluginDistinto,
            Err(_) => EstadoQuitarHooks::Ilegible,
        };
    }
    if !dest.is_file() {
        return EstadoQuitarHooks::Ausente;
    }
    match std::fs::read_to_string(dest) {
        Err(_) => EstadoQuitarHooks::Ilegible,
        Ok(texto) => match documento_desde_texto(&texto) {
            Err(_) => EstadoQuitarHooks::Ilegible,
            Ok(doc) => match quitar_hooks_doc(&doc) {
                Err(_) => EstadoQuitarHooks::Ilegible,
                Ok((_, true)) => EstadoQuitarHooks::Presente,
                Ok((_, false)) => EstadoQuitarHooks::Ausente,
            },
        },
    }
}

/// Cómo quitar las entradas de mcview a mano, para el detalle cuando
/// el archivo no se puede interpretar y no se toca.
fn nota_quitar_a_mano(ruta: &str) -> String {
    format!(
        "To remove the mcview hooks by hand, delete every entry whose \
         command is \"mcview hook\" from {ruta}."
    )
}

/// Quita de `dest` solo nuestras entradas de hooks (ver
/// `quitar_hooks_doc`): escribe el documento editado conservando el
/// orden de claves, los permisos y un enlace simbólico si lo hay
/// (`fs::write` sigue el enlace), nombra la copia previa si quedó, y
/// borra el archivo solo si `setup` lo creó (no hay copia previa
/// suya), no es un enlace y no queda nada más en él. Un JSON que no
/// se puede interpretar no se toca. Para opencode, el plugin solo se
/// borra si es byte a byte el nuestro; otro se nombra y se deja.
pub(crate) fn quitar_hooks(id: &str, dest: &Path) -> ResultadoHooks {
    let ruta = dest.display().to_string();
    let fallo = |msg: String| ResultadoHooks {
        estado: "failed",
        detalle: msg,
    };
    let ya = |msg: String| ResultadoHooks {
        estado: "already",
        detalle: msg,
    };
    if id == "opencode" {
        return match std::fs::read_to_string(dest) {
            Err(_) if !dest.exists() => {
                ya(format!("no mcview plugin at {ruta}; nothing to remove"))
            }
            Ok(t) if t == OPENCODE_PLUGIN => match std::fs::remove_file(dest) {
                Ok(()) => ResultadoHooks {
                    estado: "ok",
                    detalle: format!("removed the mcview plugin at {ruta}"),
                },
                Err(e) => fallo(format!(
                    "hooks: could not remove the mcview plugin at {ruta} ({e})"
                )),
            },
            Ok(_) => fallo(format!(
                "hooks: the plugin at {ruta} looks modified by hand; it was \
                 not removed. Remove it by hand if you mean to."
            )),
            Err(e) => fallo(format!(
                "hooks: the plugin at {ruta} could not be read ({e}); it was \
                 not touched. Remove it by hand if you mean to."
            )),
        };
    }
    // Releer ahora: el archivo pudo cambiar desde la detección.
    let texto = match std::fs::read_to_string(dest) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return ya(format!("no mcview hooks at {ruta}; nothing to remove"))
        }
        Err(e) => {
            return fallo(format!(
                "hooks: the config at {ruta} could not be read ({e}); it was \
                 not touched. {}",
                nota_quitar_a_mano(&ruta)
            ))
        }
    };
    let doc = match documento_desde_texto(&texto) {
        Ok(d) => d,
        Err(e) => {
            return fallo(format!(
                "hooks: the config at {ruta} {e}; it was not touched. {}",
                nota_quitar_a_mano(&ruta)
            ))
        }
    };
    let (nuevo, cambio) = match quitar_hooks_doc(&doc) {
        Ok(r) => r,
        Err(e) => {
            return fallo(format!(
                "hooks: {e}. {}",
                nota_quitar_a_mano(&ruta)
            ))
        }
    };
    if !cambio {
        return ya(format!(
            "no mcview hook entries at {ruta}; nothing to remove"
        ));
    }
    let bak = respaldo(dest);
    let bak_txt = if bak.exists() {
        format!(" (backup kept at {})", bak.display())
    } else {
        String::new()
    };
    let es_enlace = std::fs::symlink_metadata(dest)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    if nuevo.as_object().is_some_and(|o| o.is_empty())
        && !bak.exists()
        && !es_enlace
    {
        return match std::fs::remove_file(dest) {
            Ok(()) => ResultadoHooks {
                estado: "ok",
                detalle: format!(
                    "removed the mcview hooks from {ruta} and deleted the \
                     file, which setup created and which held nothing else"
                ),
            },
            Err(e) => fallo(format!(
                "hooks: could not remove {ruta} ({e}); remove the mcview \
                 hooks from it by hand"
            )),
        };
    }
    let texto_nuevo = format!(
        "{}\n",
        serde_json::to_string_pretty(&nuevo).unwrap_or_default()
    );
    match std::fs::write(dest, texto_nuevo) {
        Ok(()) => ResultadoHooks {
            estado: "ok",
            detalle: format!("removed the mcview hooks from {ruta}{bak_txt}"),
        },
        Err(e) => fallo(format!("hooks: could not write {ruta} ({e})")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporal(nombre: &str) -> crate::tmp_test::Dir {
        crate::tmp_test::fixture(&format!("setup-hooks-{nombre}"))
    }

    /// El JSON ajeno con el que se prueba que la fusión no toca lo suyo.
    fn ajeno() -> Value {
        json!({
            "theme": "x",
            "hooks": {
                "PreToolUse": [
                    {"matcher": "Bash", "hooks": [{"type": "command", "command": "echo ajeno"}]}
                ],
                "Stop": [{"hooks": [{"type": "command", "command": "echo fin"}]}]
            }
        })
    }

    fn grupos(doc: &Value, evento: &str) -> Vec<Value> {
        doc["hooks"][evento].as_array().cloned().unwrap_or_default()
    }

    #[test]
    fn fusionar_en_archivo_vacio_instala_todo_el_bloque() {
        let mut doc = documento_desde_texto("").unwrap();
        assert_eq!(doc, json!({}));
        assert_eq!(documento_desde_texto("  \n ").unwrap(), json!({}));
        let cambio = fusionar(&mut doc, &bloque_claude()).unwrap();
        assert!(cambio);
        assert!(contiene_bloque(&doc, &bloque_claude()));
        assert_eq!(grupos(&doc, "SessionStart").len(), 1);
        assert_eq!(grupos(&doc, "PreToolUse").len(), 3);
        assert_eq!(grupos(&doc, "PostToolUse").len(), 1);
    }

    #[test]
    fn fusionar_con_hooks_ajenos_no_los_toca() {
        let mut doc = ajeno();
        let antes = doc.clone();
        assert!(fusionar(&mut doc, &bloque_claude()).unwrap());
        // Lo ajeno queda igual, grupo a grupo y clave a clave.
        assert_eq!(doc["theme"], antes["theme"]);
        let ajenos: Vec<Value> = antes["hooks"]["PreToolUse"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|g| !bloque_claude()["hooks"]["PreToolUse"]
                .as_array()
                .unwrap()
                .contains(g))
            .cloned()
            .collect();
        for g in &ajenos {
            assert!(grupos(&doc, "PreToolUse").contains(g), "se perdió {g}");
        }
        assert_eq!(doc["hooks"]["Stop"], antes["hooks"]["Stop"]);
        // Nuestro Bash va como grupo aparte, no pisando el ajeno.
        assert_eq!(grupos(&doc, "PreToolUse").len(), 4);
        assert!(contiene_bloque(&doc, &bloque_claude()));
    }

    #[test]
    fn fusionar_dos_veces_la_segunda_no_cambia_nada() {
        let mut doc = ajeno();
        assert!(fusionar(&mut doc, &bloque_claude()).unwrap());
        let una = doc.clone();
        assert!(!fusionar(&mut doc, &bloque_claude()).unwrap());
        assert_eq!(doc, una);
    }

    #[test]
    fn fusionar_no_duplica_un_grupo_que_ya_trae_mcview_hook_a_mano() {
        // Repro de la devolución 1 (punto 1): el usuario ya puso
        // `mcview hook` a mano dentro de su grupo Bash, junto a otro
        // handler. No se agrega un segundo grupo Bash y lo suyo no
        // se modifica; el resto de nuestros grupos sí entra.
        let mut doc = documento_desde_texto(
            r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"echo mio"},{"type":"command","command":"mcview hook","timeout":10}]}]}}"#,
        )
        .unwrap();
        let bash_mio = doc["hooks"]["PreToolUse"][0].clone();
        assert!(fusionar(&mut doc, &bloque_claude()).unwrap());
        let pre = grupos(&doc, "PreToolUse");
        assert_eq!(pre[0], bash_mio, "lo del usuario, intacto: {doc}");
        assert_eq!(
            pre.iter()
                .filter(|g| g.get("matcher").and_then(Value::as_str) == Some("Bash"))
                .count(),
            1,
            "un solo grupo Bash: {doc}"
        );
        assert_eq!(pre.len(), 3, "Bash suyo + Read + Edit: {doc}");
        assert!(contiene_bloque(&doc, &bloque_claude()));
        let una = doc.clone();
        assert!(!fusionar(&mut doc, &bloque_claude()).unwrap());
        assert_eq!(doc, una);

        // Con otro timeout, y también sin matcher (SessionStart).
        let mut doc2 = json!({"hooks": {"SessionStart": [
            {"hooks": [
                {"type": "command", "command": "echo mio"},
                {"type": "command", "command": "mcview hook", "timeout": 99}
            ]}
        ]}});
        let suyo = doc2["hooks"]["SessionStart"][0].clone();
        assert!(fusionar(&mut doc2, &bloque_claude()).unwrap());
        assert_eq!(grupos(&doc2, "SessionStart").len(), 1, "{doc2}");
        assert_eq!(grupos(&doc2, "SessionStart")[0], suyo, "{doc2}");
    }

    #[test]
    fn documento_invalido_no_se_interpreta() {
        assert!(documento_desde_texto("{ esto no es json [[[ ").is_err());
        assert!(documento_desde_texto("[1, 2]").is_err());
        assert!(documento_desde_texto("\"texto\"").is_err());
        // Estructura que no calza: la fusión falla sin tocar el documento.
        let mut doc = json!({"hooks": {"PreToolUse": "no-es-lista"}});
        let antes = doc.clone();
        assert!(fusionar(&mut doc, &bloque_claude()).is_err());
        assert_eq!(doc, antes);
        let mut doc2 = json!({"hooks": 7});
        assert!(fusionar(&mut doc2, &bloque_claude()).is_err());
    }

    #[test]
    fn destinos_respetan_las_variables_de_cada_agente() {
        let home = Path::new("/tmp/x");
        let entorno = EntornoAgentes {
            claude_config_dir: Some(PathBuf::from("/ccd")),
            codex_home: Some(PathBuf::from("/ch")),
            xdg_config_home: Some(PathBuf::from("/xdg")),
            grok_home: Some(PathBuf::from("/gh")),
        };
        assert_eq!(
            destino_hooks("claude", home, &entorno),
            PathBuf::from("/ccd/settings.json")
        );
        assert_eq!(
            destino_hooks("codex", home, &entorno),
            PathBuf::from("/ch/hooks.json")
        );
        assert_eq!(
            destino_hooks("grok", home, &entorno),
            PathBuf::from("/gh/hooks/mcview.json")
        );
        assert_eq!(
            destino_hooks("opencode", home, &entorno),
            PathBuf::from("/xdg/opencode/plugin/mcview.js")
        );
        let def = EntornoAgentes::default();
        assert_eq!(
            destino_hooks("claude", home, &def),
            home.join(".claude/settings.json")
        );
        assert_eq!(
            destino_hooks("codex", home, &def),
            home.join(".codex/hooks.json")
        );
        assert_eq!(
            destino_hooks("grok", home, &def),
            home.join(".grok/hooks/mcview.json")
        );
        assert_eq!(
            destino_hooks("opencode", home, &def),
            home.join(".config/opencode/plugin/mcview.js")
        );
    }

    #[test]
    fn aplicar_dos_veces_instala_respalda_y_no_repite() {
        let raiz = temporal("aplicar");
        let home = raiz.join("home");
        let dest = home.join(".claude/settings.json");
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        let original = serde_json::to_string_pretty(&ajeno()).unwrap();
        std::fs::write(&dest, &original).unwrap();

        let det = detectar_hooks("claude", Some(&home), &EntornoAgentes::default());
        assert_eq!(det.estado, EstadoHooks::Ausente);
        let r1 = aplicar_hooks("claude", &det);
        assert_eq!(r1.estado, "ok", "{}", r1.detalle);
        assert!(r1.detalle.contains(".mcview-bak"), "{}", r1.detalle);
        let tras_una = std::fs::read(&dest).unwrap();
        // La copia previa es el archivo original, byte a byte.
        assert_eq!(
            std::fs::read(respaldo(&dest)).unwrap(),
            original.as_bytes()
        );
        let doc: Value = serde_json::from_slice(&tras_una).unwrap();
        assert!(contiene_bloque(&doc, &bloque_claude()));
        assert_eq!(doc["theme"], json!("x"));

        let det2 = detectar_hooks("claude", Some(&home), &EntornoAgentes::default());
        assert_eq!(det2.estado, EstadoHooks::Instalado);
        let r2 = aplicar_hooks("claude", &det2);
        assert_eq!(r2.estado, "already", "{}", r2.detalle);
        assert_eq!(std::fs::read(&dest).unwrap(), tras_una, "sin cambios");
        assert_eq!(
            std::fs::read(respaldo(&dest)).unwrap(),
            original.as_bytes(),
            "la copia previa tampoco se pisa"
        );
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn aplicar_con_json_invalido_deja_el_archivo_intacto() {
        let raiz = temporal("invalido");
        let home = raiz.join("home");
        let dest = home.join(".codex/hooks.json");
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        let roto = "{ esto no es json [[[\n";
        std::fs::write(&dest, roto).unwrap();

        let det = detectar_hooks("codex", Some(&home), &EntornoAgentes::default());
        assert_eq!(det.estado, EstadoHooks::Ilegible);
        let r = aplicar_hooks("codex", &det);
        assert_eq!(r.estado, "failed", "{}", r.detalle);
        assert!(r.detalle.contains("/hooks"), "avisa la aprobación: {}", r.detalle);
        // Devolución 1 (punto 3): la nota va antes del bloque, no pegada
        // detrás del JSON. Entre la primera `{` y la última `}` se lee
        // el bloque de Codex y nada sigue en esa línea.
        let ini = r.detalle.find('{').unwrap();
        let fin = r.detalle.rfind('}').unwrap();
        let pegado: Value = serde_json::from_str(&r.detalle[ini..=fin]).unwrap();
        assert_eq!(pegado, bloque_codex(), "{}", r.detalle);
        let tras_cierre = r.detalle[fin + 1..].lines().next().unwrap_or("");
        assert!(
            tras_cierre.trim().is_empty(),
            "nada sigue tras la última `}}` en su línea: {tras_cierre:?} en {}",
            r.detalle
        );
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), roto);
        assert!(!respaldo(&dest).exists(), "sin respaldo de un archivo intacto");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn aplicar_codex_avisa_que_hay_que_aprobar_con_hooks() {
        let raiz = temporal("codex");
        let home = raiz.join("home");
        let det = detectar_hooks("codex", Some(&home), &EntornoAgentes::default());
        assert_eq!(det.estado, EstadoHooks::Ausente);
        let r = aplicar_hooks("codex", &det);
        assert_eq!(r.estado, "ok", "{}", r.detalle);
        assert!(r.detalle.contains("approve them with /hooks"), "{}", r.detalle);
        let dest = home.join(".codex/hooks.json");
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&dest).unwrap()).unwrap();
        assert!(contiene_bloque(&doc, &bloque_codex()));
        // Segunda vez: ya instalado, sin crear respaldo (no existía).
        let det2 = detectar_hooks("codex", Some(&home), &EntornoAgentes::default());
        let r2 = aplicar_hooks("codex", &det2);
        assert_eq!(r2.estado, "already", "{}", r2.detalle);
        assert!(!respaldo(&dest).exists());
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn aplicar_opencode_escribe_el_plugin_y_respeta_el_ya_instalado() {
        let raiz = temporal("opencode");
        let home = raiz.join("home");
        let det = detectar_hooks("opencode", Some(&home), &EntornoAgentes::default());
        assert_eq!(det.estado, EstadoHooks::Ausente);
        let r = aplicar_hooks("opencode", &det);
        assert_eq!(r.estado, "ok", "{}", r.detalle);
        let dest = home.join(".config/opencode/plugin/mcview.js");
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), OPENCODE_PLUGIN);

        // Uno distinto (tocado a mano) se reemplaza con copia previa.
        std::fs::write(&dest, "// a mano\n").unwrap();
        let det2 = detectar_hooks("opencode", Some(&home), &EntornoAgentes::default());
        assert_eq!(det2.estado, EstadoHooks::Distinto);
        let r2 = aplicar_hooks("opencode", &det2);
        assert_eq!(r2.estado, "ok", "{}", r2.detalle);
        assert!(r2.detalle.contains(".mcview-bak"), "{}", r2.detalle);
        assert_eq!(
            std::fs::read_to_string(respaldo(&dest)).unwrap(),
            "// a mano\n"
        );
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), OPENCODE_PLUGIN);

        let det3 = detectar_hooks("opencode", Some(&home), &EntornoAgentes::default());
        let r3 = aplicar_hooks("opencode", &det3);
        assert_eq!(r3.estado, "already", "{}", r3.detalle);
        let _ = std::fs::remove_dir_all(&raiz);
    }

    /// El plugin real de v0.7.0 (`git show v0.7.0:.../hook_opencode.js`),
    /// como fixture con `eol=lf` en `.gitattributes`.
    const PLUGIN_V070: &str = include_str!("../tests/fixtures/plugin_opencode_v0.7.0.js");

    #[test]
    fn reconocer_clasifica_actual_con_y_sin_cabecera_y_con_crlf() {
        assert_eq!(
            reconocer_plugin_opencode(OPENCODE_PLUGIN),
            ClasePluginOpencode::Actual
        );
        let con_cabecera = format!("{OPENCODE_PLUGIN_HEADER}{OPENCODE_PLUGIN}");
        assert_eq!(
            reconocer_plugin_opencode(&con_cabecera),
            ClasePluginOpencode::Actual,
            "el actual con cabecera es el actual"
        );
        let con_crlf = con_cabecera.replace('\n', "\r\n");
        assert_eq!(
            reconocer_plugin_opencode(&con_crlf),
            ClasePluginOpencode::Actual,
            "CRLF no cambia la clase"
        );
        assert_eq!(
            reconocer_plugin_opencode(PLUGIN_V070),
            ClasePluginOpencode::VersionAnterior,
            "el de v0.7.0 es de una versión publicada anterior"
        );
        let anterior_crlf = PLUGIN_V070.replace('\n', "\r\n");
        assert_eq!(
            reconocer_plugin_opencode(&anterior_crlf),
            ClasePluginOpencode::VersionAnterior
        );
        let anterior_con_cabecera = format!("{OPENCODE_PLUGIN_HEADER}{PLUGIN_V070}");
        assert_eq!(
            reconocer_plugin_opencode(&anterior_con_cabecera),
            ClasePluginOpencode::VersionAnterior
        );
        assert_eq!(
            reconocer_plugin_opencode(&format!("{OPENCODE_PLUGIN}// nota a mano\n")),
            ClasePluginOpencode::Ajeno,
            "tocado a mano ya no calza con ninguna huella"
        );
        assert_eq!(
            reconocer_plugin_opencode("// ajeno\n"),
            ClasePluginOpencode::Ajeno
        );
    }

    #[test]
    fn huella_del_plugin_incrustado_esta_en_la_lista() {
        let huella =
            crate::cmd_skill::sha256_hex(cuerpo_plugin_opencode(OPENCODE_PLUGIN).as_bytes());
        assert!(
            HUELLAS_PLUGIN_PUBLICADO.contains(&huella.as_str()),
            "la huella del plugin incrustado ({huella}) no está en \
             HUELLAS_PLUGIN_PUBLICADO: agrega la nueva sin borrar las anteriores"
        );
    }

    #[test]
    fn detectar_opencode_actual_con_cabecera_es_instalado_y_anterior_no_distinto() {
        let raiz = temporal("detectar-plugin-19gw");
        let home = raiz.join("home");
        let dest = destino_hooks("opencode", &home, &EntornoAgentes::default());
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();

        std::fs::write(&dest, format!("{OPENCODE_PLUGIN_HEADER}{OPENCODE_PLUGIN}")).unwrap();
        let det = detectar_hooks("opencode", Some(&home), &EntornoAgentes::default());
        assert_eq!(det.estado, EstadoHooks::Instalado, "actual con cabecera: ya instalado");
        // Y aplicar no lo reescribe ni respalda.
        let r = aplicar_hooks("opencode", &det);
        assert_eq!(r.estado, "already", "{}", r.detalle);
        assert_eq!(
            std::fs::read_to_string(&dest).unwrap(),
            format!("{OPENCODE_PLUGIN_HEADER}{OPENCODE_PLUGIN}")
        );
        assert!(!respaldo(&dest).exists());

        std::fs::write(&dest, PLUGIN_V070).unwrap();
        let det = detectar_hooks("opencode", Some(&home), &EntornoAgentes::default());
        assert_eq!(det.estado, EstadoHooks::VersionAnterior);

        std::fs::write(&dest, "// a mano\n").unwrap();
        let det = detectar_hooks("opencode", Some(&home), &EntornoAgentes::default());
        assert_eq!(det.estado, EstadoHooks::Distinto);
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn renovar_sin_plugin_o_actual_no_menciona_nada() {
        let raiz = temporal("renovar-nada-19gw");
        let home = raiz.join("home");
        let entorno = EntornoAgentes::default();
        assert_eq!(renovar_plugin_opencode(&home, &entorno), (Vec::new(), Vec::new()));

        let dest = destino_hooks("opencode", &home, &entorno);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        for contenido in [
            OPENCODE_PLUGIN.to_owned(),
            format!("{OPENCODE_PLUGIN_HEADER}{OPENCODE_PLUGIN}"),
            format!("{OPENCODE_PLUGIN_HEADER}{OPENCODE_PLUGIN}").replace('\n', "\r\n"),
        ] {
            std::fs::write(&dest, &contenido).unwrap();
            assert_eq!(
                renovar_plugin_opencode(&home, &entorno),
                (Vec::new(), Vec::new()),
                "actual: nada"
            );
            assert_eq!(std::fs::read_to_string(&dest).unwrap(), contenido);
        }
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn renovar_conserva_el_respaldo_de_un_plugin_modificado_a_mano() {
        let raiz = temporal("renovar-bak-ajeno-19gw");
        let home = raiz.join("home");
        let entorno = EntornoAgentes::default();
        let dest = destino_hooks("opencode", &home, &entorno);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        let a_mano = format!("{PLUGIN_V070}// nota a mano\n");
        std::fs::write(&dest, PLUGIN_V070).unwrap();
        std::fs::write(respaldo(&dest), &a_mano).unwrap();

        let (refrescadas, pendientes) = renovar_plugin_opencode(&home, &entorno);
        assert_eq!(refrescadas.len(), 1, "{refrescadas:?}");
        assert!(pendientes.is_empty(), "{pendientes:?}");
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), OPENCODE_PLUGIN);
        assert_eq!(std::fs::read_to_string(respaldo(&dest)).unwrap(), a_mano);

        // Un respaldo que sí es de una versión publicada se reemplaza.
        std::fs::write(&dest, PLUGIN_V070).unwrap();
        std::fs::write(respaldo(&dest), OPENCODE_PLUGIN).unwrap();
        renovar_plugin_opencode(&home, &entorno);
        assert_eq!(std::fs::read_to_string(respaldo(&dest)).unwrap(), PLUGIN_V070);
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn renovar_falla_el_respaldo_y_el_archivo_queda_como_estaba() {
        let raiz = temporal("renovar-respaldo-19gw");
        let home = raiz.join("home");
        let entorno = EntornoAgentes::default();
        let dest = destino_hooks("opencode", &home, &entorno);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::write(&dest, PLUGIN_V070).unwrap();
        // El respaldo no se puede crear: hay una carpeta con su nombre.
        std::fs::create_dir(&respaldo(&dest)).unwrap();

        let (refrescadas, pendientes) = renovar_plugin_opencode(&home, &entorno);
        assert!(refrescadas.is_empty(), "{refrescadas:?}");
        assert_eq!(pendientes.len(), 1, "{pendientes:?}");
        assert!(pendientes[0].contains(&dest.display().to_string()), "{}", pendientes[0]);
        assert!(pendientes[0].contains("could not back up"), "{}", pendientes[0]);
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), PLUGIN_V070);
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[cfg(unix)]
    #[test]
    fn renovar_falla_la_escritura_y_el_archivo_queda_como_estaba() {
        use std::os::unix::fs::PermissionsExt;
        let raiz = temporal("renovar-escritura-19gw");
        let home = raiz.join("home");
        let entorno = EntornoAgentes::default();
        let dest = destino_hooks("opencode", &home, &entorno);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::write(&dest, PLUGIN_V070).unwrap();
        // Solo lectura: el respaldo se lee, la escritura no pasa.
        std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o444)).unwrap();

        let (refrescadas, pendientes) = renovar_plugin_opencode(&home, &entorno);
        assert!(refrescadas.is_empty(), "{refrescadas:?}");
        assert_eq!(pendientes.len(), 1, "{pendientes:?}");
        assert!(pendientes[0].contains("could not write"), "{}", pendientes[0]);
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), PLUGIN_V070);
        assert_eq!(std::fs::read_to_string(respaldo(&dest)).unwrap(), PLUGIN_V070);
        let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o644));
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn quitar_saca_solo_mcview_hook_y_conserva_lo_ajeno_y_lo_vacio_previo() {
        // Grupo compartido con mcview junto a un handler ajeno, grupo
        // solo nuestro, grupo ajeno, lista vacía preexistente y un
        // grupo con hooks vacíos preexistente.
        let doc = json!({
            "theme": "x",
            "hooks": {
                "PreToolUse": [
                    {"matcher": "Bash", "hooks": [
                        {"type": "command", "command": "echo ajeno"},
                        {"type": "command", "command": "mcview hook", "timeout": 5}
                    ]},
                    {"hooks": [{"type": "command", "command": "mcview hook"}]}
                ],
                "Stop": [
                    {"matcher": "Bash", "hooks": []},
                    {"hooks": [{"type": "command", "command": "echo fin"}]}
                ],
                "UserPromptSubmit": []
            }
        });
        let (nuevo, cambio) = quitar_hooks_doc(&doc).unwrap();
        assert!(cambio);
        assert_eq!(
            nuevo,
            json!({
                "theme": "x",
                "hooks": {
                    "PreToolUse": [
                        {"matcher": "Bash", "hooks": [
                            {"type": "command", "command": "echo ajeno"}
                        ]}
                    ],
                    "Stop": [
                        {"matcher": "Bash", "hooks": []},
                        {"hooks": [{"type": "command", "command": "echo fin"}]}
                    ],
                    "UserPromptSubmit": []
                }
            })
        );
        // Sin mcview: no cambia nada. Estructura que no calza: error.
        let ajeno = json!({"hooks": {"Stop": [{"hooks": [{"command": "echo fin"}]}]}});
        assert_eq!(quitar_hooks_doc(&ajeno).unwrap(), (ajeno.clone(), false));
        assert!(quitar_hooks_doc(&json!({"hooks": 7})).is_err());
        assert!(quitar_hooks_doc(&json!({"hooks": {"Stop": "no"}})).is_err());
    }

    #[test]
    fn quitar_borra_el_archivo_creado_por_setup_y_conserva_el_del_usuario() {
        let raiz = temporal("quitar");
        let home = raiz.join("home");
        // Creado por setup (sin copia previa): al quitar lo que queda
        // es un objeto vacío y el archivo se borra.
        let det = detectar_hooks("codex", Some(&home), &EntornoAgentes::default());
        assert_eq!(aplicar_hooks("codex", &det).estado, "ok");
        let dest = home.join(".codex/hooks.json");
        assert!(dest.is_file());
        assert_eq!(detectar_quitar_hooks("codex", &dest), EstadoQuitarHooks::Presente);
        let r = quitar_hooks("codex", &dest);
        assert_eq!(r.estado, "ok", "{}", r.detalle);
        assert!(!dest.exists(), "el archivo creado por setup se borró");
        // Del usuario (con copia previa): queda, con lo suyo, y la
        // copia previa se nombra y se deja.
        let dest = home.join(".claude/settings.json");
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        let original = serde_json::to_string_pretty(&ajeno()).unwrap();
        std::fs::write(&dest, format!("{original}\n")).unwrap();
        let det = detectar_hooks("claude", Some(&home), &EntornoAgentes::default());
        assert_eq!(aplicar_hooks("claude", &det).estado, "ok");
        let r = quitar_hooks("claude", &dest);
        assert_eq!(r.estado, "ok", "{}", r.detalle);
        assert!(r.detalle.contains(".mcview-bak"), "{}", r.detalle);
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&dest).unwrap()).unwrap();
        assert_eq!(doc, ajeno(), "lo del usuario vuelve, sin lo nuestro");
        assert_eq!(
            std::fs::read_to_string(respaldo(&dest)).unwrap(),
            format!("{original}\n"),
            "la copia previa se deja"
        );
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn quitar_con_json_invalido_no_toca_y_opencode_solo_borra_el_nuestro() {
        let raiz = temporal("quitar-invalido");
        let home = raiz.join("home");
        let dest = home.join(".claude/settings.json");
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        let roto = "{ esto no es json [[[\n";
        std::fs::write(&dest, roto).unwrap();
        assert_eq!(detectar_quitar_hooks("claude", &dest), EstadoQuitarHooks::Ilegible);
        let r = quitar_hooks("claude", &dest);
        assert_eq!(r.estado, "failed", "{}", r.detalle);
        assert!(r.detalle.contains("delete every entry"), "{}", r.detalle);
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), roto);
        // opencode: el nuestro se borra; otro se nombra y se deja.
        let plugin = home.join(".config/opencode/plugin/mcview.js");
        let det = detectar_hooks("opencode", Some(&home), &EntornoAgentes::default());
        assert_eq!(aplicar_hooks("opencode", &det).estado, "ok");
        assert_eq!(
            detectar_quitar_hooks("opencode", &plugin),
            EstadoQuitarHooks::PluginNuestro
        );
        assert_eq!(quitar_hooks("opencode", &plugin).estado, "ok");
        assert!(!plugin.exists());
        std::fs::create_dir_all(plugin.parent().unwrap()).unwrap();
        std::fs::write(&plugin, "// a mano\n").unwrap();
        let r = quitar_hooks("opencode", &plugin);
        assert_eq!(r.estado, "failed", "{}", r.detalle);
        assert!(r.detalle.contains("modified by hand"), "{}", r.detalle);
        assert_eq!(std::fs::read_to_string(&plugin).unwrap(), "// a mano\n");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn quitar_conserva_el_orden_de_claves_y_los_numeros_largos() {
        // Un número que no cabe en un f64 se conserva tal cual, y el
        // orden de claves del documento no se reordena al quitar.
        let texto = r#"{"z": 123456789012345678901234567890, "hooks": {"Stop": [{"hooks": [{"command": "mcview hook"}, {"command": "echo fin"}]}]}, "m": 1}"#;
        let doc = documento_desde_texto(texto).unwrap();
        let (nuevo, cambio) = quitar_hooks_doc(&doc).unwrap();
        assert!(cambio);
        let salida = serde_json::to_string_pretty(&nuevo).unwrap();
        assert!(
            salida.contains("123456789012345678901234567890"),
            "el número largo quedó tal cual: {salida}"
        );
        let claves: Vec<&str> = nuevo.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(claves, ["z", "hooks", "m"], "orden de claves: {salida}");
        assert!(salida.contains("echo fin"), "lo ajeno quedó: {salida}");
        assert!(!salida.contains("mcview hook"), "lo nuestro salió: {salida}");
    }

    #[cfg(unix)]
    #[test]
    fn quitar_a_traves_de_un_enlace_conserva_el_enlace_y_edita_el_destino() {
        let raiz = temporal("quitar-enlace");
        let real = raiz.join("real/settings.json");
        std::fs::create_dir_all(real.parent().unwrap()).unwrap();
        let doc = json!({
            "theme": "x",
            "hooks": {"Stop": [{"hooks": [{"command": "mcview hook"}]}]}
        });
        std::fs::write(&real, format!("{}\n", serde_json::to_string_pretty(&doc).unwrap())).unwrap();
        let enlace_dir = raiz.join("home/.claude");
        std::fs::create_dir_all(&enlace_dir).unwrap();
        let enlace = enlace_dir.join("settings.json");
        std::os::unix::fs::symlink(&real, &enlace).unwrap();
        let r = quitar_hooks("claude", &enlace);
        assert_eq!(r.estado, "ok", "{}", r.detalle);
        assert!(
            std::fs::symlink_metadata(&enlace).unwrap().file_type().is_symlink(),
            "el enlace se conserva"
        );
        let tras: Value = serde_json::from_str(&std::fs::read_to_string(&real).unwrap()).unwrap();
        assert_eq!(tras, json!({"theme": "x"}), "el destino se editó");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn codex_inline_en_config_toml_se_reconoce_sin_mostrar_el_contenido() {
        let raiz = temporal("inline");
        let home = raiz.join("home");
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        let cfg = home.join(".codex/config.toml");
        std::fs::write(&cfg, "model = \"x\"\n\n[[hooks.PreToolUse]]\nmatcher = \"Bash\"\n").unwrap();
        assert!(codex_con_hooks_inline(&home, &EntornoAgentes::default()));
        std::fs::write(&cfg, "model = \"x\"\n").unwrap();
        assert!(!codex_con_hooks_inline(&home, &EntornoAgentes::default()));
        let _ = std::fs::remove_dir_all(&raiz);
    }
}
