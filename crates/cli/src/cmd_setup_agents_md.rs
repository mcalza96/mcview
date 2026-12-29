//! `mcview setup --agents-md` (T-ONB-17): un bloque corto entre marcas
//! (`<!-- mcview:start -->` / `<!-- mcview:end -->`) en el `AGENTS.md` de
//! la raíz del proyecto, siempre presente para un agente que no abre la
//! skill. El mismo patrón de marcas que `cmd_setup_path` usa para el
//! perfil de la terminal, con dos diferencias de este archivo:
//!
//! - Todo lo que está fuera de las marcas queda byte a byte igual, con
//!   sus finales de línea (CRLF incluido): el bloque nuevo usa el final
//!   de línea del archivo y el reemplazo toca solo lo de adentro.
//! - `AGENTS.md` puede ser un enlace (por ejemplo a `CLAUDE.md`): se
//!   conserva el enlace y se edita el destino solo si queda dentro del
//!   proyecto, con la única regla de `enlace_archivo_dentro`
//!   (`crates/facts/src/config.rs`); un enlace hacia fuera o roto no se
//!   toca y se nombra.
//!
//! Marcas rotas (una sola, repetidas o en orden inverso) son error: no
//! se escribe nada y se dice. Poner y quitar un bloque que `setup`
//! agregó deja el archivo original idéntico: al agregar, deja una línea
//! en blanco de separación antes de la marca de inicio (dos si el
//! archivo no terminaba en salto de línea o ya terminaba en blanco) y
//! al quitar se va esa separación con el bloque.
//!
//! El mismo bloque va en el `CLAUDE.md` de la raíz cuando Claude Code
//! está detectado (T-RUST-19FU), con las mismas reglas —salvo dos casos
//! en los que no se agrega nada porque Claude Code ya lee el `AGENTS.md`
//! del proyecto: `CLAUDE.md` es un enlace al `AGENTS.md` del proyecto, o
//! ya lo importa con una línea `@AGENTS.md`.

use crate::cmd_setup_path::{Cambio, CambioQuitar};
use std::path::{Path, PathBuf};

pub(crate) const MARCA_INICIO: &str = "<!-- mcview:start -->";
pub(crate) const MARCA_FIN: &str = "<!-- mcview:end -->";

/// El texto entre las marcas, tal cual va en el archivo.
pub(crate) const TEXTO_BLOQUE: &str = "## mcview: structure of this repository\n\
\n\
This repository is indexed by `mcview`. It answers from today's code who uses what and what already exists; text search does not.\n\
\n\
- Before you change a file or function: `mcview --orient <file or symbol>` shows who uses it and what may break.\n\
- Before you write a new function or module: `mcview --exists <file|name>` shows whether something like it — or that name — already exists.\n\
- Before you commit: `mcview --diff HEAD`, and look at what it flags.";

/// El bloque completo (marcas y texto) con un final de línea dado.
fn bloque_lineas(eol: &str) -> String {
    let mut out = String::new();
    out.push_str(MARCA_INICIO);
    out.push_str(eol);
    for linea in TEXTO_BLOQUE.split('\n') {
        out.push_str(linea);
        out.push_str(eol);
    }
    out.push_str(MARCA_FIN);
    out.push_str(eol);
    out
}

/// El bloque completo con finales `\n`, para mostrarlo en el plan (el
/// archivo real usa el final del archivo, CRLF incluido).
pub(crate) fn bloque_para_mostrar() -> String {
    bloque_lineas("\n")
}

/// El estado del `AGENTS.md` del proyecto, tal como se alcanzó a
/// comprobar sin escribir nada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EstadoAgentsMd {
    /// No hay archivo: al aplicar se crea solo con el bloque.
    Ausente,
    /// Hay archivo, sin marcas nuestras: el bloque se agrega al final.
    SinBloque,
    /// El bloque ya está tal cual: no se escribe nada.
    YaEsta,
    /// Hay bloque entre marcas, pero de otra versión: se reemplaza solo
    /// lo de adentro.
    Actualizable,
    /// No se toca: marcas rotas, error de lectura, enlace hacia fuera
    /// del proyecto o roto, o no es un archivo.
    Malo(String),
    /// Sin proyecto detectado no hay raíz donde buscar el archivo.
    SinProyecto,
    /// Solo `CLAUDE.md`: Claude Code no está detectado, así que el
    /// archivo no es asunto de `setup`.
    SinClaude,
    /// Solo `CLAUDE.md`: es un enlace al `AGENTS.md` del proyecto; el
    /// bloque va solo a ese archivo (es el mismo al final del enlace).
    EnlaceAAgents,
    /// Solo `CLAUDE.md`: ya importa el `AGENTS.md` del proyecto con una
    /// línea `@AGENTS.md`; el bloque va solo a ese archivo.
    ImportaAgents,
}

impl EstadoAgentsMd {
    pub(crate) fn etiqueta(&self) -> &'static str {
        match self {
            EstadoAgentsMd::Ausente => "absent",
            EstadoAgentsMd::SinBloque => "no-block",
            EstadoAgentsMd::YaEsta => "present",
            EstadoAgentsMd::Actualizable => "outdated",
            EstadoAgentsMd::Malo(_) => "blocked",
            EstadoAgentsMd::SinProyecto => "no-project",
            EstadoAgentsMd::SinClaude => "not-detected",
            EstadoAgentsMd::EnlaceAAgents => "linked-to-agents-md",
            EstadoAgentsMd::ImportaAgents => "imports-agents-md",
        }
    }
}

/// El destino del bloque y su estado, para el plan.
#[derive(Clone, Debug)]
pub(crate) struct PlanAgentsMd {
    pub(crate) ruta: Option<PathBuf>,
    pub(crate) estado: EstadoAgentsMd,
}

/// El final de línea del archivo: el del primer `\n` que encuentre
/// (`\r\n` si lo precede un `\r`); sin ningún salto, `\n`.
fn eol_de(texto: &str) -> &'static str {
    match texto.find('\n') {
        Some(i) if i > 0 && texto.as_bytes()[i - 1] == b'\r' => "\r\n",
        _ => "\n",
    }
}

fn es_marca(linea: &str, marca: &str) -> bool {
    linea.trim() == marca
}

/// Las posiciones (índices de `trozos`) de las marcas: `None` si no hay
/// ninguna; error si hay una sola, repetidas o en orden inverso (el
/// texto no se toca y quien llama lo nombra).
fn marcas(trozos: &[&str]) -> Result<Option<(usize, usize)>, String> {
    let inicios: Vec<usize> = trozos
        .iter()
        .enumerate()
        .filter(|(_, t)| es_marca(t, MARCA_INICIO))
        .map(|(i, _)| i)
        .collect();
    let fines: Vec<usize> = trozos
        .iter()
        .enumerate()
        .filter(|(_, t)| es_marca(t, MARCA_FIN))
        .map(|(i, _)| i)
        .collect();
    match (inicios.as_slice(), fines.as_slice()) {
        ([], []) => Ok(None),
        ([b], [e]) if b < e => Ok(Some((*b, *e))),
        _ => Err("unbalanced or duplicated mcview block markers".to_owned()),
    }
}

/// Asegura en `texto` el bloque entre marcas: si ya está tal cual, sale
/// intacto (`YaEstaba`); si hay un bloque de otra versión, se reemplaza
/// solo lo de adentro (`Actualizado`); si no hay bloque, se agrega al
/// final, con una línea en blanco de separación (`Agregado`). Lo de
/// fuera de las marcas queda byte a byte, con sus finales de línea.
/// Las marcas rotas son error: el texto no se toca.
pub(crate) fn con_bloque(texto: &str) -> Result<(String, Cambio), String> {
    let trozos: Vec<&str> = texto.split_inclusive('\n').collect();
    let bloque = marcas(&trozos)?;
    let eol = eol_de(texto);
    match bloque {
        Some((b, e)) => {
            let adentro: Vec<&str> = trozos[b + 1..e]
                .iter()
                .map(|t| t.trim())
                .collect();
            let esperado: Vec<&str> =
                TEXTO_BLOQUE.split('\n').collect();
            if adentro == esperado {
                return Ok((texto.to_owned(), Cambio::YaEstaba));
            }
            let mut out = String::new();
            for t in &trozos[..=b] {
                out.push_str(t);
            }
            for linea in TEXTO_BLOQUE.split('\n') {
                out.push_str(linea);
                out.push_str(eol);
            }
            for t in &trozos[e..] {
                out.push_str(t);
            }
            Ok((out, Cambio::Actualizado))
        }
        None => {
            if texto.is_empty() {
                return Ok((bloque_lineas("\n"), Cambio::Agregado));
            }
            // Separación antes de la marca: una línea en blanco si el
            // archivo termina en una línea con contenido y salto; dos
            // si termina en blanco o sin salto (al quitar, `sin_bloque`
            // reconoce cuántas dejó `setup` y restaura el original).
            let mut out = texto.to_owned();
            let separacion = if !texto.ends_with('\n') {
                out.push_str(eol);
                2
            } else if trozos.last().is_some_and(|t| t.trim().is_empty()) {
                2
            } else {
                1
            };
            for _ in 0..separacion {
                out.push_str(eol);
            }
            out.push_str(&bloque_lineas(eol));
            Ok((out, Cambio::Agregado))
        }
    }
}

/// Quita de `texto` el bloque entre marcas, y solo ese bloque (más la
/// línea en blanco de separación que `con_bloque` dejó al agregarlo):
/// lo de afuera queda byte a byte. `Ok(None)` = no hay bloque. Error =
/// marcas rotas: el texto no se toca y quien llama lo nombra.
pub(crate) fn sin_bloque(texto: &str) -> Result<Option<String>, String> {
    let trozos: Vec<&str> = texto.split_inclusive('\n').collect();
    let (b, e) = match marcas(&trozos)? {
        None => return Ok(None),
        Some(par) => par,
    };
    // Las líneas en blanco (exactamente un final de línea) pegadas a la
    // marca de inicio: las que `setup` agregó al poner el bloque se van
    // con él; ver el conteo en `con_bloque`.
    let mut blancas = 0;
    while blancas < b && (trozos[b - blancas - 1] == "\n" || trozos[b - blancas - 1] == "\r\n") {
        blancas += 1;
    }
    let quitar = match blancas {
        0 => 0,
        1 => 1,
        _ => 2,
    };
    let inicio_blancas = b - blancas;
    // Con dos blancas seguidas de una línea con contenido, la primera
    // era el salto que cerraba esa línea (el archivo no terminaba en
    // salto): también se va, para restaurar el original tal cual.
    // Si hay texto debajo del bloque, ese salto ahora separa dos líneas.
    let recortar = blancas == 2
        && e + 1 == trozos.len()
        && inicio_blancas > 0
        && !trozos[inicio_blancas - 1].trim().is_empty();
    let mut out = String::new();
    let prefijo = &trozos[..inicio_blancas];
    match (recortar, prefijo.split_last()) {
        (true, Some((ultimo, resto))) => {
            for t in resto {
                out.push_str(t);
            }
            out.push_str(
                ultimo
                    .strip_suffix("\r\n")
                    .or_else(|| ultimo.strip_suffix('\n'))
                    .unwrap_or(ultimo),
            );
        }
        _ => {
            for t in prefijo {
                out.push_str(t);
            }
        }
    }
    for t in &trozos[inicio_blancas + quitar..b] {
        out.push_str(t);
    }
    for t in &trozos[e + 1..] {
        out.push_str(t);
    }
    Ok(Some(out))
}

/// ¿`texto` importa el `AGENTS.md` del proyecto con una línea
/// `@AGENTS.md` (con espacios alrededor, como en el ejemplo de Claude
/// Code)? Es la línea completa recortada, no un `@AGENTS.md` en medio de
/// una frase.
fn importa_agents_md(texto: &str) -> bool {
    texto.lines().any(|l| l.trim() == "@AGENTS.md")
}

/// Normaliza una ruta sin tocar el disco: saca los `.` y resuelve los
/// `..` contra el componente normal anterior. Sirve para comparar el
/// destino de un enlace con `<raíz>/AGENTS.md` aunque el destino todavía
/// no exista (el enlace puede apuntar a un `AGENTS.md` que `setup` va a
/// crear).
fn normalizar(ruta: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in ruta.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            otro => out.push(otro.as_os_str()),
        }
    }
    out
}

/// ¿El enlace `ruta` apunta al `<raíz>/AGENTS.md`? Compara el destino
/// resuelto (relativo a la carpeta del enlace) normalizado, y también
/// las rutas canónicas cuando ambos archivos existen.
fn enlace_a_agents_md(root: &Path, ruta: &Path) -> bool {
    let agents = root.join("AGENTS.md");
    if let (Some(a), Some(b)) = (
        mcview_facts::worktree::canon(ruta),
        mcview_facts::worktree::canon(&agents),
    ) {
        if a == b {
            return true;
        }
    }
    let Ok(target) = std::fs::read_link(ruta) else {
        return false;
    };
    let resuelto = if target.is_absolute() {
        target
    } else {
        ruta.parent()
            .map(|p| p.join(&target))
            .unwrap_or_else(|| target.clone())
    };
    normalizar(&resuelto) == normalizar(&agents)
}

/// El estado de `<root>/<nombre>` sin escribir nada: un enlace se sigue
/// solo si su destino real queda dentro de la raíz
/// (`enlace_archivo_dentro`); hacia fuera o roto es `Malo` y no se toca.
/// Con `es_claude`, un enlace al `AGENTS.md` del proyecto es
/// `EnlaceAAgents` y un archivo sin bloque que ya importa `AGENTS.md`
/// con `@AGENTS.md` es `ImportaAgents`: en ambos casos no se agrega el
/// bloque porque Claude Code ya lee ese archivo.
fn plan_archivo(root: Option<&Path>, nombre: &str, es_claude: bool) -> PlanAgentsMd {
    let Some(root) = root else {
        return PlanAgentsMd {
            ruta: None,
            estado: EstadoAgentsMd::SinProyecto,
        };
    };
    let ruta = root.join(nombre);
    let sin = |estado| PlanAgentsMd {
        ruta: Some(ruta.clone()),
        estado,
    };
    let meta = match std::fs::symlink_metadata(&ruta) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return sin(EstadoAgentsMd::Ausente);
        }
        Err(e) => return sin(EstadoAgentsMd::Malo(format!("could not be read ({e})"))),
    };
    if meta.file_type().is_symlink() {
        if es_claude && enlace_a_agents_md(root, &ruta) {
            return sin(EstadoAgentsMd::EnlaceAAgents);
        }
        let root_canon = mcview_facts::worktree::canon(root);
        if !mcview_facts::enlace_archivo_dentro(root_canon.as_deref(), &ruta, true) {
            return sin(EstadoAgentsMd::Malo(
                format!(
                    "`{nombre}` is a symbolic link whose target is outside the \
                     project (or does not exist); it will not be touched"
                ),
            ));
        }
    }
    if meta.is_dir() {
        return sin(EstadoAgentsMd::Malo(
            format!("`{nombre}` is a directory; it will not be touched"),
        ));
    }
    match std::fs::read_to_string(&ruta) {
        Ok(texto) => sin(match con_bloque(&texto) {
            Ok((_, Cambio::YaEstaba)) => EstadoAgentsMd::YaEsta,
            Ok((_, Cambio::Agregado)) => {
                if es_claude && importa_agents_md(&texto) {
                    EstadoAgentsMd::ImportaAgents
                } else {
                    EstadoAgentsMd::SinBloque
                }
            }
            Ok((_, Cambio::Actualizado)) => EstadoAgentsMd::Actualizable,
            Err(e) => EstadoAgentsMd::Malo(e),
        }),
        Err(e) => sin(EstadoAgentsMd::Malo(format!("could not be read ({e})"))),
    }
}

/// El estado del `AGENTS.md` de `root` (la raíz del proyecto), sin
/// escribir nada.
pub(crate) fn plan_agents_md(root: Option<&Path>) -> PlanAgentsMd {
    plan_archivo(root, "AGENTS.md", false)
}

/// El estado del `CLAUDE.md` de `root`, sin escribir nada. Sin Claude
/// Code detectado el estado es `SinClaude` (el archivo no es asunto de
/// `setup`, y `--remove` tampoco lo mira como propio).
pub(crate) fn plan_claude_md(root: Option<&Path>, claude_detectado: bool) -> PlanAgentsMd {
    if !claude_detectado {
        return PlanAgentsMd {
            ruta: root.map(|r| r.join("CLAUDE.md")),
            estado: EstadoAgentsMd::SinClaude,
        };
    }
    plan_archivo(root, "CLAUDE.md", true)
}

/// Aplica `con_bloque` sobre el `AGENTS.md` de disco: si el archivo es
/// un enlace, `fs::write` sigue el enlace (se conserva) y edita el
/// destino —que `plan_agents_md` ya comprobó dentro del proyecto—; si
/// no existe, lo crea solo con el bloque. Sin copia previa: es un
/// archivo del repositorio y el bloque se quita igual de fácil.
pub(crate) fn asegurar(ruta: &Path) -> Result<Cambio, String> {
    let texto = match std::fs::read_to_string(ruta) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            return Err(format!(
                "could not read {}: {e}; it was not touched",
                ruta.display()
            ));
        }
    };
    let (nuevo, cambio) = con_bloque(&texto)
        .map_err(|e| format!("{}: {e}; it was not touched", ruta.display()))?;
    if cambio == Cambio::YaEstaba {
        return Ok(cambio);
    }
    std::fs::write(ruta, &nuevo)
        .map_err(|e| format!("could not write {}: {e}", ruta.display()))?;
    Ok(cambio)
}

/// Quita el bloque del `AGENTS.md` de disco: si el archivo quedó vacío
/// porque solo tenía el bloque, se borra el archivo; si es un enlace,
/// se conserva el enlace y el destino queda vacío (borrarlo dejaría el
/// enlace roto). Sin bloque no se escribe nada.
pub(crate) fn quitar(ruta: &Path) -> Result<CambioQuitar, String> {
    crate::cmd_setup_path::quitar_bloque_de(ruta, sin_bloque, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_bloque_en_un_archivo_vacio_no_se_duplica() {
        let (uno, cambio) = con_bloque("").unwrap();
        assert_eq!(cambio, Cambio::Agregado);
        assert!(uno.starts_with("<!-- mcview:start -->\n## mcview"), "{uno}");
        assert!(uno.ends_with("<!-- mcview:end -->\n"), "{uno}");
        let (dos, cambio) = con_bloque(&uno).unwrap();
        assert_eq!(cambio, Cambio::YaEstaba);
        assert_eq!(uno, dos, "repetirlo no cambia nada ni duplica");
    }

    #[test]
    fn actualizar_reemplaza_solo_lo_de_adentro() {
        let antes = "antes\n<!-- mcview:start -->\ntexto viejo\n<!-- mcview:end -->\ndespues\n";
        let (nuevo, cambio) = con_bloque(antes).unwrap();
        assert_eq!(cambio, Cambio::Actualizado);
        assert!(
            nuevo.starts_with("antes\n<!-- mcview:start -->\n## mcview"),
            "{nuevo}"
        );
        assert!(nuevo.ends_with("<!-- mcview:end -->\ndespues\n"), "{nuevo}");
        assert!(!nuevo.contains("texto viejo"), "{nuevo}");
    }

    #[test]
    fn el_crlf_se_conserva_fuera_y_dentro_del_bloque() {
        let antes = "uno\r\n<!-- mcview:start -->\r\nviejo\r\n<!-- mcview:end -->\r\ndos\r\n";
        let (nuevo, cambio) = con_bloque(antes).unwrap();
        assert_eq!(cambio, Cambio::Actualizado);
        assert!(
            nuevo.starts_with("uno\r\n<!-- mcview:start -->\r\n## mcview: structure"),
            "{nuevo:?}"
        );
        assert!(
            nuevo.ends_with("<!-- mcview:end -->\r\ndos\r\n"),
            "{nuevo:?}"
        );
        assert!(
            nuevo
                .match_indices('\n')
                .all(|(i, _)| i > 0 && nuevo.as_bytes()[i - 1] == b'\r'),
            "ninguna línea quedó solo con LF: {nuevo:?}"
        );
        // Y al agregarlo a un archivo CRLF, el bloque nace con CRLF.
        let (agregado, cambio) = con_bloque("uno\r\ndos\r\n").unwrap();
        assert_eq!(cambio, Cambio::Agregado);
        assert!(agregado.starts_with("uno\r\ndos\r\n\r\n<!-- mcview:start -->\r\n"), "{agregado:?}");
    }

    #[test]
    fn poner_y_quitar_deja_el_original_identico() {
        for original in ["", "hola\n", "hola\n\n", "hola", "# T\n\ntexto\n", "\n"] {
            let (puesto, cambio) = con_bloque(original).unwrap();
            assert_eq!(cambio, Cambio::Agregado, "{original:?}");
            let quitado = sin_bloque(&puesto).unwrap().expect("hay bloque");
            assert_eq!(quitado, original, "original: {original:?}");
        }
    }

    #[test]
    fn las_marcas_rotas_no_dejan_tocar_el_texto() {
        for roto in [
            "<!-- mcview:start -->\n## mcview\n",
            "## mcview\n<!-- mcview:end -->\n",
            "<!-- mcview:start -->\n<!-- mcview:start -->\n<!-- mcview:end -->\n",
            "<!-- mcview:end -->\n<!-- mcview:start -->\n",
            "<!-- mcview:start -->\n<!-- mcview:end -->\n<!-- mcview:end -->\n",
        ] {
            let e1 = con_bloque(roto).unwrap_err();
            assert!(e1.contains("markers"), "{roto:?}: {e1}");
            let e2 = sin_bloque(roto).unwrap_err();
            assert!(e2.contains("markers"), "{roto:?}: {e2}");
        }
    }

    #[test]
    fn quitar_solo_el_bloque_deja_el_texto_vacio() {
        let (puesto, _) = con_bloque("").unwrap();
        assert_eq!(sin_bloque(&puesto).unwrap(), Some(String::new()));
        assert_eq!(sin_bloque("sin bloque\n").unwrap(), None);
    }

    #[test]
    fn asegurar_y_quitar_en_disco_crean_y_borran_el_archivo() {
        let raiz = crate::tmp_test::fixture("setup-agents-md-disco");
        std::fs::create_dir_all(&raiz).unwrap();
        let ruta = raiz.join("AGENTS.md");
        assert_eq!(asegurar(&ruta).unwrap(), Cambio::Agregado);
        assert!(ruta.is_file());
        assert_eq!(asegurar(&ruta).unwrap(), Cambio::YaEstaba);
        // Un archivo del usuario con contenido: poner y quitar lo
        // restaura byte a byte.
        std::fs::write(&ruta, "hola\n").unwrap();
        asegurar(&ruta).unwrap();
        assert_eq!(quitar(&ruta).unwrap(), CambioQuitar::Quitado { borrado: false });
        assert_eq!(std::fs::read_to_string(&ruta).unwrap(), "hola\n");
        // Solo el bloque: al quitar, el archivo se borra.
        asegurar(&ruta).unwrap();
        std::fs::write(&ruta, bloque_para_mostrar()).unwrap();
        assert_eq!(quitar(&ruta).unwrap(), CambioQuitar::Quitado { borrado: true });
        assert!(!ruta.exists());
    }

    #[cfg(unix)]
    #[test]
    fn el_enlace_adentro_se_conserva_y_el_de_afuera_no_se_toca() {
        let raiz = crate::tmp_test::fixture("setup-agents-md-enlace");
        let proyecto = raiz.join("proyecto");
        let fuera = raiz.join("fuera");
        std::fs::create_dir_all(&proyecto).unwrap();
        std::fs::create_dir_all(&fuera).unwrap();
        // Destino dentro del proyecto (CLAUDE.md enlazado, como en la
        // práctica habitual): el bloque va al destino y el enlace queda.
        let destino_dentro = proyecto.join("CLAUDE.md");
        std::fs::write(&destino_dentro, "hola\n").unwrap();
        std::os::unix::fs::symlink(&destino_dentro, proyecto.join("AGENTS.md")).unwrap();
        let plan = plan_agents_md(Some(&proyecto));
        assert_eq!(plan.estado, EstadoAgentsMd::SinBloque);
        asegurar(plan.ruta.as_deref().unwrap()).unwrap();
        let meta = std::fs::symlink_metadata(proyecto.join("AGENTS.md")).unwrap();
        assert!(meta.file_type().is_symlink(), "el enlace se conserva");
        assert!(
            std::fs::read_to_string(&destino_dentro).unwrap().contains("## mcview"),
            "el bloque quedó en el destino"
        );
        // Destino fuera del proyecto: el plan dice que no se toca y el
        // archivo de fuera queda como estaba.
        let destino_fuera = fuera.join("CLAUDE.md");
        std::fs::write(&destino_fuera, "hola\n").unwrap();
        std::fs::remove_file(proyecto.join("AGENTS.md")).unwrap();
        std::os::unix::fs::symlink(&destino_fuera, proyecto.join("AGENTS.md")).unwrap();
        let plan = plan_agents_md(Some(&proyecto));
        assert!(matches!(plan.estado, EstadoAgentsMd::Malo(_)), "{plan:?}");
        assert_eq!(std::fs::read_to_string(&destino_fuera).unwrap(), "hola\n");
    }

    #[test]
    fn claude_sin_detectar_o_sin_importar() {
        let raiz = crate::tmp_test::fixture("setup-claude-plan");
        std::fs::create_dir_all(&raiz).unwrap();
        // Sin Claude Code detectado no es asunto de setup, aunque el
        // archivo exista.
        std::fs::write(raiz.join("CLAUDE.md"), "hola\n").unwrap();
        let plan = plan_claude_md(Some(&raiz), false);
        assert_eq!(plan.estado, EstadoAgentsMd::SinClaude, "{plan:?}");
        // Con una línea @AGENTS.md no se agrega el bloque.
        std::fs::write(raiz.join("CLAUDE.md"), "mío\n@AGENTS.md\n").unwrap();
        assert_eq!(
            plan_claude_md(Some(&raiz), true).estado,
            EstadoAgentsMd::ImportaAgents
        );
        // Y sin esa línea, el estado es el del bloque, como en AGENTS.md.
        std::fs::write(raiz.join("CLAUDE.md"), "mío\n").unwrap();
        assert_eq!(
            plan_claude_md(Some(&raiz), true).estado,
            EstadoAgentsMd::SinBloque
        );
    }

    #[cfg(unix)]
    #[test]
    fn claude_enlazado_a_un_agents_que_todavia_no_existe() {
        // El destino todavía no existe (lo crea setup en el paso de
        // AGENTS.md): la comparación no puede ser canónica, y aun así el
        // plan reconoce el enlace al AGENTS.md del proyecto.
        let raiz = crate::tmp_test::fixture("setup-claude-enlace");
        std::fs::create_dir_all(&raiz).unwrap();
        std::os::unix::fs::symlink("AGENTS.md", raiz.join("CLAUDE.md")).unwrap();
        assert_eq!(
            plan_claude_md(Some(&raiz), true).estado,
            EstadoAgentsMd::EnlaceAAgents
        );
    }

    #[test]
    fn quitar_no_pega_lo_que_se_escribio_debajo_del_bloque() {
        // `x` sin salto final: `setup` cerró esa línea; si después se
        // escribió debajo, ese salto ya separa dos líneas y se queda.
        let (puesto, _) = con_bloque("x").unwrap();
        let editado = format!("{puesto}y\n");
        assert_eq!(sin_bloque(&editado).unwrap().as_deref(), Some("x\ny\n"));
        assert_eq!(sin_bloque(&puesto).unwrap().as_deref(), Some("x"));
    }
}
