//! `mcview setup`, parte 3 (T-ONB-10): agregar el directorio del ejecutable
//! al `PATH` editando el perfil de la terminal en uso (Linux y macOS), con
//! una sola línea entre marcas y copia previa del perfil. `--no-path` lo
//! salta y si el directorio ya está (bloque o línea a mano), no se agrega
//! nada. En otros sistemas o sin `HOME` no se edita nada: el paso queda
//! indicado para hacerlo a mano.
//!
//! - La terminal sale de `$SHELL` (`bash`, `zsh`, `fish`; otra shell POSIX
//!   o desconocida cae a `~/.profile`): `bash` usa `~/.bashrc` en Linux y
//!   en macOS el primero que exista de `.bash_profile`, `.bash_login`,
//!   `.profile` (en ese orden; si no hay ninguno se crea `.bash_profile`),
//!   `zsh` usa `$ZDOTDIR/.zshrc` si `ZDOTDIR` está definida y no vacía
//!   (si no, `~/.zshrc`) y `fish` usa
//!   `$XDG_CONFIG_HOME/fish/config.fish` (o `~/.config/fish/config.fish`).
//! - El bloque es una línea entre `# >>> mcview PATH >>>` y
//!   `# <<< mcview PATH <<<` (`export PATH="…:$PATH"` en POSIX y
//!   `fish_add_path` en `fish`). La copia previa va a `<perfil>.mcview-bak`
//!   y solo se escribe cuando el perfil ya existía, antes de tocarlo, con
//!   los permisos del original desde que se crea.
//! - Las funciones de texto son puras (reciben el contenido y el destino),
//!   así se prueban por terminal en cualquier sistema operativo, también
//!   en Windows. La única lectura/escritura queda en `plan_path` (solo lee)
//!   y `asegurar_en_perfil` (al aplicar).

use std::path::{Path, PathBuf};

/// Las marcas que delimitan la única línea que `setup` administra.
pub(crate) const MARCA_INICIO: &str = "# >>> mcview PATH >>>";
pub(crate) const MARCA_FIN: &str = "# <<< mcview PATH <<<";

/// La terminal en uso, reducida a lo que cambia la línea y el perfil.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shell {
    Bash,
    Zsh,
    Fish,
    /// Otra shell POSIX (`sh`, `dash`… y también desconocida o sin `$SHELL`).
    Posix,
}

impl Shell {
    /// La shell de un valor de `$SHELL` (`/usr/bin/zsh`, `-fish`,
    /// `C:\tools\bash.exe`): el último componente, sin `-` de login ni
    /// extensión, en minúsculas.
    pub(crate) fn de(valor: Option<&str>) -> Shell {
        let base = valor.unwrap_or("").trim();
        let nombre = base
            .rsplit(|c| c == '/' || c == '\\')
            .next()
            .unwrap_or("")
            .trim_start_matches('-')
            .to_ascii_lowercase();
        let nombre = nombre.strip_suffix(".exe").unwrap_or(&nombre);
        match nombre {
            "bash" => Shell::Bash,
            "zsh" => Shell::Zsh,
            "fish" => Shell::Fish,
            _ => Shell::Posix,
        }
    }

    pub(crate) fn nombre(self) -> &'static str {
        match self {
            Shell::Bash => "bash",
            Shell::Zsh => "zsh",
            Shell::Fish => "fish",
            Shell::Posix => "sh",
        }
    }
}

/// El perfil de `shell` bajo `hogar`: `xdg_config_home` solo mueve a
/// `fish` y `zdotdir` (solo si está definida y no vacía) solo mueve a
/// `zsh`. Para `bash` en macOS el que exista lo elige `perfil_bash_macos`
/// en el plan; acá queda el que se crearía si no hay ninguno.
pub(crate) fn perfil_para(
    shell: Shell,
    hogar: &Path,
    xdg_config_home: Option<&Path>,
    zdotdir: Option<&Path>,
    es_macos: bool,
) -> PathBuf {
    match shell {
        Shell::Bash => {
            if es_macos {
                hogar.join(".bash_profile")
            } else {
                hogar.join(".bashrc")
            }
        }
        Shell::Zsh => zdotdir
            .filter(|z| !z.as_os_str().is_empty())
            .map(|z| z.join(".zshrc"))
            .unwrap_or_else(|| hogar.join(".zshrc")),
        Shell::Fish => xdg_config_home
            .map(Path::to_path_buf)
            .unwrap_or_else(|| hogar.join(".config"))
            .join("fish")
            .join("config.fish"),
        Shell::Posix => hogar.join(".profile"),
    }
}

/// Los perfiles que lee un `bash` de login en macOS, en orden: se lee
/// solo el primero que exista.
pub(crate) const PERFILES_BASH_MACOS: [&str; 3] =
    [".bash_profile", ".bash_login", ".profile"];

/// El perfil de un `bash` de login en macOS según cuáles existen: el
/// primero de `PERFILES_BASH_MACOS` que exista; si no hay ninguno, el que
/// se crea (`.bash_profile`), para no tapar un `.profile` que ya hubiera.
pub(crate) fn perfil_bash_macos(hogar: &Path, existen: &[&str]) -> PathBuf {
    for nombre in PERFILES_BASH_MACOS {
        if existen.contains(&nombre) {
            return hogar.join(nombre);
        }
    }
    hogar.join(PERFILES_BASH_MACOS[0])
}

/// La copia previa de un perfil: el nombre del perfil más `.mcview-bak`
/// (`~/.zshrc.mcview-bak`).
pub(crate) fn ruta_backup(perfil: &Path) -> PathBuf {
    let mut nombre = perfil.as_os_str().to_os_string();
    nombre.push(".mcview-bak");
    PathBuf::from(nombre)
}

fn comillas_posix(dir: &str) -> String {
    let mut out = String::with_capacity(dir.len() + 2);
    for c in dir.chars() {
        match c {
            '\\' | '"' | '$' | '`' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

fn comillas_fish(dir: &str) -> String {
    let mut out = String::with_capacity(dir.len() + 2);
    for c in dir.chars() {
        match c {
            '\\' | '\'' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

/// La única línea entre marcas, con el directorio entrecomillado para que
/// un espacio o un `$` de la ruta no lo partan ni lo ejecuten.
pub(crate) fn linea_para(shell: Shell, dir: &Path) -> String {
    let dir = dir.display().to_string();
    match shell {
        Shell::Fish => format!("fish_add_path '{}'", comillas_fish(&dir)),
        _ => format!("export PATH=\"{}:$PATH\"", comillas_posix(&dir)),
    }
}

/// El bloque completo (marcas y línea), sin salto de línea final.
pub(crate) fn bloque_para(shell: Shell, dir: &Path) -> String {
    format!(
        "{MARCA_INICIO}\n{}\n{MARCA_FIN}",
        linea_para(shell, dir)
    )
}

/// Lo que dice el perfil sobre el directorio de este binario, antes de
/// aplicar: hecho (bloque o línea a mano), falta, omitido por `--no-path`,
/// no aplicable (plataforma o sin `HOME`) o error (perfil ilegible o
/// marcas desbalanceadas).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EstadoPath {
    YaEsta,
    Falta,
    Omitido,
    NoAplica(String),
    Error(String),
}

impl EstadoPath {
    /// La etiqueta para `--json`.
    pub(crate) fn etiqueta(&self) -> &'static str {
        match self {
            EstadoPath::YaEsta => "already",
            EstadoPath::Falta => "missing",
            EstadoPath::Omitido => "skipped",
            EstadoPath::NoAplica(_) => "unsupported",
            EstadoPath::Error(_) => "error",
        }
    }

    /// `setup` no tiene nada que escribir por este paso: ya está, se
    /// pidió saltarlo o no aplica en esta máquina.
    pub(crate) fn cubierto(&self) -> bool {
        matches!(
            self,
            EstadoPath::YaEsta | EstadoPath::Omitido | EstadoPath::NoAplica(_)
        )
    }
}

/// El plan del paso `PATH`: qué perfil tocaría esta terminal y en qué
/// estado está hoy. Solo leer el perfil alimenta `estado`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PathPlan {
    pub(crate) shell: Shell,
    pub(crate) perfil: Option<PathBuf>,
    pub(crate) hogar: Option<PathBuf>,
    pub(crate) estado: EstadoPath,
}

/// Las formas en que un perfil a mano puede nombrar `dir`: la ruta
/// completa y, si está bajo el HOME, `~/…` y `$HOME/…` (con `/`, como se
/// escriben en un perfil).
fn formas_dir(dir: &Path, hogar: Option<&Path>) -> Vec<String> {
    let mut formas = vec![dir.display().to_string()];
    if let Some(h) = hogar {
        if let Ok(rel) = dir.strip_prefix(h) {
            if !rel.as_os_str().is_empty() {
                let rel: Vec<String> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                let rel = rel.join("/");
                formas.push(format!("~/{rel}"));
                formas.push(format!("$HOME/{rel}"));
            }
        }
    }
    formas
}

/// Los caracteres que pueden pegar a una entrada de `PATH` en una línea
/// de perfil sin formar parte de ella (comillas, separadores, espacios).
fn es_delimitador(c: char) -> bool {
    c.is_whitespace() || matches!(c, '"' | '\'' | ':' | ';' | '=' | '(' | ')' | '{' | '}')
}

/// ¿`forma` aparece en `linea` como entrada completa? Pegada a otra cosa
/// no cuenta: `…/bin2` o `…/bin/sub` no son `…/bin`, pero una `/` final
/// antes del separador sí (`…/bin/:$PATH`).
fn contiene_entrada(linea: &str, forma: &str) -> bool {
    if forma.is_empty() {
        return false;
    }
    for (i, _) in linea.match_indices(forma) {
        let antes_ok =
            i == 0 || linea[..i].chars().last().is_some_and(es_delimitador);
        if !antes_ok {
            continue;
        }
        let resto = &linea[i + forma.len()..];
        let sin_barras = resto.trim_start_matches('/');
        let despues_ok = resto.is_empty()
            || resto.chars().next().is_some_and(es_delimitador)
            || (resto.starts_with('/')
                && (sin_barras.is_empty()
                    || sin_barras.chars().next().is_some_and(es_delimitador)));
        if despues_ok {
            return true;
        }
    }
    false
}

/// ¿La línea asigna `PATH` (con o sin `export`)? El nombre debe ser
/// exactamente `PATH`: `MANPATH` o `PATHS` no cuentan. Ante la duda
/// devuelve false: repetir una entrada no daña.
fn asigna_path(t: &str) -> bool {
    let mut resto = t;
    if let Some(r) = resto.strip_prefix("export") {
        if r.starts_with(|c: char| c.is_whitespace()) {
            resto = r.trim_start();
        }
    }
    let Some(r) = resto.strip_prefix("PATH") else {
        return false;
    };
    let r = r.strip_prefix('+').unwrap_or(r);
    r.trim_start_matches(|c: char| c.is_whitespace())
        .starts_with('=')
}

/// ¿La línea de fish agrega al `PATH`: `fish_add_path …` o
/// `set … PATH …`? Otra variable (`MANPATH`, `fish_user_paths`) no cuenta.
fn fish_agrega_path(t: &str) -> bool {
    fn palabra(w: &str) -> &str {
        w.trim_matches(|c| c == '"' || c == '\'' || c == ';')
    }
    let mut palabras = t.split_whitespace().map(palabra);
    match palabras.next() {
        Some("fish_add_path") => true,
        Some("set") => palabras.any(|w| w == "PATH"),
        _ => false,
    }
}

/// ¿Alguna línea que no es comentario ya agrega `dir` al `PATH` a mano?
/// Una línea comentada no cuenta: no se ejecuta. Solo cuenta una entrada
/// completa del directorio en una asignación a `PATH`.
fn linea_manual(texto: &str, shell: Shell, dir: &Path, hogar: Option<&Path>) -> bool {
    let formas = formas_dir(dir, hogar);
    texto.lines().any(|linea| {
        let t = linea.trim();
        if t.is_empty() || t.starts_with('#') {
            return false;
        }
        let es_entrada = |f: &String| contiene_entrada(t, f);
        match shell {
            Shell::Fish => fish_agrega_path(t) && formas.iter().any(es_entrada),
            _ => asigna_path(t) && formas.iter().any(es_entrada),
        }
    })
}

/// Lo que `con_bloque` hizo (o no hizo) sobre un texto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cambio {
    YaEstaba,
    Agregado,
    Actualizado,
}

/// El resultado de `asegurar_en_perfil`: el cambio y, si el perfil ya
/// existía, su copia previa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EscrituraPerfil {
    pub(crate) cambio: Cambio,
    pub(crate) backup: Option<PathBuf>,
}

fn es_marca(linea: &str, marca: &str) -> bool {
    linea.trim() == marca
}

/// Asegura en `texto` el bloque de `shell` para `dir` (una línea entre
/// marcas): si ya está tal cual, o si una línea a mano ya agrega el
/// directorio, el texto sale intacto (`YaEstaba`); si hay un bloque de
/// otro directorio, su línea se reemplaza sin tocar el resto
/// (`Actualizado`); si no hay bloque, se agrega al final (`Agregado`).
/// Las marcas desbalanceadas o duplicadas son error: el texto no se toca.
pub(crate) fn con_bloque(
    texto: &str,
    shell: Shell,
    dir: &Path,
    hogar: Option<&Path>,
) -> Result<(String, Cambio), String> {
    let dir_txt = dir.display().to_string();
    if dir_txt.contains('\n') || dir_txt.contains('\r') {
        return Err(
            "the executable directory contains a newline and cannot be written \
             to a shell profile safely"
                .to_owned(),
        );
    }
    let linea = linea_para(shell, dir);
    let trozos: Vec<&str> = texto.split_inclusive('\n').collect();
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

    let bloque = match (inicios.as_slice(), fines.as_slice()) {
        ([], []) => None,
        ([b], [e]) if b < e => {
            let adentro: Vec<&str> = trozos[b + 1..*e]
                .iter()
                .map(|t| t.trim())
                .collect();
            if adentro.len() == 1 && adentro[0] == linea.as_str() {
                return Ok((texto.to_owned(), Cambio::YaEstaba));
            }
            Some((*b, *e))
        }
        _ => {
            return Err(
                "unbalanced or duplicated mcview PATH block markers".to_owned()
            )
        }
    };

    if linea_manual(texto, shell, dir, hogar) {
        return Ok((texto.to_owned(), Cambio::YaEstaba));
    }

    match bloque {
        Some((b, e)) => {
            let mut out = String::new();
            for t in &trozos[..=b] {
                out.push_str(t);
            }
            out.push_str(&linea);
            out.push('\n');
            for t in &trozos[e..] {
                out.push_str(t);
            }
            Ok((out, Cambio::Actualizado))
        }
        None => {
            let mut out = texto.to_owned();
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&bloque_para(shell, dir));
            out.push('\n');
            Ok((out, Cambio::Agregado))
        }
    }
}

/// Quita de `texto` el bloque entre marcas, y solo ese bloque: lo de
/// afuera (incluida una línea `PATH` escrita a mano) queda byte a byte.
/// `Ok(None)` = no hay bloque. Error = hay marcas pero el bloque no es el
/// nuestro tal cual (una sola marca, marcas duplicadas o en orden
/// invertido, o contenido distinto de la única línea de `PATH` que
/// `setup` escribe): el texto no se toca y quien llama lo nombra.
pub(crate) fn sin_bloque(texto: &str) -> Result<Option<String>, String> {
    let trozos: Vec<&str> = texto.split_inclusive('\n').collect();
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
    let (b, e) = match (inicios.as_slice(), fines.as_slice()) {
        ([], []) => return Ok(None),
        ([b], [e]) if b < e => (*b, *e),
        _ => {
            return Err(
                "unbalanced or duplicated mcview PATH block markers".to_owned()
            )
        }
    };
    let adentro: Vec<&str> = trozos[b + 1..e]
        .iter()
        .map(|t| t.trim())
        .collect();
    let es_nuestra = adentro.len() == 1
        && (asigna_path(adentro[0]) || fish_agrega_path(adentro[0]));
    if !es_nuestra {
        return Err(
            "the mcview PATH block was edited by hand (it does not hold the \
             single PATH line setup writes)"
                .to_owned(),
        );
    }
    let mut out = String::new();
    for t in &trozos[..b] {
        out.push_str(t);
    }
    for t in &trozos[e + 1..] {
        out.push_str(t);
    }
    Ok(Some(out))
}

/// Lo que `quitar_de_perfil` hizo (o no hizo) sobre un perfil.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CambioQuitar {
    /// No había bloque: no se escribió nada.
    SinBloque,
    /// Se quitó el bloque; `borrado` = el archivo quedó sin contenido,
    /// era el que `setup` creó (sin copia previa suya) y se borró.
    Quitado { borrado: bool },
}

/// Un perfil que `setup` puede elegir, con la terminal a la que pertenece
/// (para `--remove`: la terminal pudo cambiar desde que se instaló).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PerfilCandidato {
    pub perfil: PathBuf,
    pub shell: Shell,
}

/// Todos los perfiles que `setup` puede elegir para este hogar, sin
/// repetir: el de `bash` en Linux (`.bashrc`) o en macOS (los tres que
/// lee un `bash` de login, en orden), el de `zsh` (`$ZDOTDIR/.zshrc` si
/// está definida y no vacía, si no `~/.zshrc`), el de `fish`
/// (`$XDG_CONFIG_HOME/fish/config.fish` o `~/.config/fish/config.fish`)
/// y el POSIX (`.profile`).
pub(crate) fn perfiles_candidatos(
    hogar: &Path,
    xdg_config_home: Option<&Path>,
    zdotdir: Option<&Path>,
    es_macos: bool,
) -> Vec<PerfilCandidato> {
    let mut vistos: Vec<PathBuf> = Vec::new();
    let mut out: Vec<PerfilCandidato> = Vec::new();
    let mut push = |perfil: PathBuf, shell: Shell| {
        if !vistos.contains(&perfil) {
            vistos.push(perfil.clone());
            out.push(PerfilCandidato { perfil, shell });
        }
    };
    if es_macos {
        for nombre in PERFILES_BASH_MACOS {
            push(hogar.join(nombre), Shell::Bash);
        }
    } else {
        push(hogar.join(".bashrc"), Shell::Bash);
    }
    push(
        perfil_para(Shell::Zsh, hogar, xdg_config_home, zdotdir, false),
        Shell::Zsh,
    );
    push(
        perfil_para(Shell::Fish, hogar, xdg_config_home, zdotdir, false),
        Shell::Fish,
    );
    push(hogar.join(".profile"), Shell::Posix);
    out
}

/// Quita el bloque de `setup` del perfil de disco, sin escribir nada
/// desde la copia previa: se edita el texto actual y se escribe el
/// resultado (`fs::write` sigue un enlace simbólico y conserva los
/// permisos del archivo). Si el resultado queda sin contenido y no hay
/// copia previa de `setup` (el archivo no existía cuando `setup` lo
/// tocó: lo creó `setup`), el archivo se borra; si lo había creado el
/// usuario (hay copia previa), queda aunque quede vacío. Un bloque
/// malo o un error de lectura no tocan el archivo.
pub(crate) fn quitar_de_perfil(perfil: &Path) -> Result<CambioQuitar, String> {
    // El perfil que creó el usuario (hay copia previa suya) queda
    // aunque quede vacío; el que creó `setup` se borra.
    quitar_bloque_de(perfil, sin_bloque, !ruta_backup(perfil).exists())
}

/// Quita el bloque que `sin` reconoce en el archivo `ruta` (el de
/// `AGENTS.md` en `cmd_setup_agents_md` comparte este esqueleto): sin
/// archivo o sin bloque no se escribe nada; con las marcas rotas no se
/// toca; si el texto queda vacío y `borrar_si_vacio`, el archivo se
/// borra —salvo que sea un enlace, que se conserva y su destino queda
/// vacío—; si no, queda el texto sin el bloque.
pub(crate) fn quitar_bloque_de(
    ruta: &Path,
    sin: fn(&str) -> Result<Option<String>, String>,
    borrar_si_vacio: bool,
) -> Result<CambioQuitar, String> {
    let texto = match std::fs::read_to_string(ruta) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(CambioQuitar::SinBloque)
        }
        Err(e) => {
            return Err(format!(
                "could not read {}: {e}; it was not touched",
                ruta.display()
            ))
        }
    };
    let nuevo = match sin(&texto) {
        Ok(None) => return Ok(CambioQuitar::SinBloque),
        Ok(Some(n)) => n,
        Err(e) => {
            return Err(format!(
                "{}: {e}; it was not touched",
                ruta.display()
            ))
        }
    };
    let es_enlace = std::fs::symlink_metadata(ruta)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    if nuevo.is_empty() && borrar_si_vacio && !es_enlace {
        std::fs::remove_file(ruta).map_err(|e| {
            format!("could not remove {}: {e}", ruta.display())
        })?;
        return Ok(CambioQuitar::Quitado { borrado: true });
    }
    std::fs::write(ruta, &nuevo)
        .map_err(|e| format!("could not write {}: {e}", ruta.display()))?;
    Ok(CambioQuitar::Quitado { borrado: false })
}

fn sin_hogar() -> EstadoPath {
    EstadoPath::NoAplica(
        "HOME is not set; setup cannot edit your shell profile".to_owned(),
    )
}

/// El estado del paso `PATH` tal como se ve en el plan: elige el perfil de
/// la terminal y, si aplica, lee el perfil para decir si el directorio ya
/// está. Solo lee; con `omitido` (`--no-path`) ni siquiera eso hace falta,
/// pero el perfil se calcula igual para mostrar dónde iría.
pub(crate) fn plan_path(
    hogar: Option<&Path>,
    xdg_config_home: Option<&Path>,
    zdotdir: Option<&Path>,
    shell_env: Option<&str>,
    es_macos: bool,
    soportado: bool,
    omitido: bool,
    dir: &Path,
) -> PathPlan {
    let shell = Shell::de(shell_env);
    let hogar_buf = hogar.map(Path::to_path_buf);
    if !soportado {
        return PathPlan {
            shell,
            perfil: None,
            hogar: hogar_buf,
            estado: EstadoPath::NoAplica(
                "setup does not edit your shell profile on this platform".to_owned(),
            ),
        };
    }
    let Some(hogar) = hogar else {
        return PathPlan {
            shell,
            perfil: None,
            hogar: None,
            estado: sin_hogar(),
        };
    };
    let perfil = if shell == Shell::Bash && es_macos {
        // Un bash de login en macOS lee solo el primer perfil que exista:
        // se toca ese, y solo se crea `.bash_profile` si no hay ninguno.
        let existen: Vec<&str> = PERFILES_BASH_MACOS
            .iter()
            .copied()
            .filter(|nombre| hogar.join(nombre).exists())
            .collect();
        perfil_bash_macos(hogar, &existen)
    } else {
        perfil_para(shell, hogar, xdg_config_home, zdotdir, es_macos)
    };
    if omitido {
        return PathPlan {
            shell,
            perfil: Some(perfil),
            hogar: hogar_buf,
            estado: EstadoPath::Omitido,
        };
    }
    let dir_txt = dir.display().to_string();
    if dir_txt.contains('\n') || dir_txt.contains('\r') {
        return PathPlan {
            shell,
            perfil: Some(perfil),
            hogar: hogar_buf,
            estado: EstadoPath::Error(
                "the executable directory contains a newline and cannot be \
                 written to a shell profile safely"
                    .to_owned(),
            ),
        };
    }
    let estado = match std::fs::read_to_string(&perfil) {
        Ok(texto) => match con_bloque(&texto, shell, dir, Some(hogar)) {
            Ok((_, Cambio::YaEstaba)) => EstadoPath::YaEsta,
            Ok(_) => EstadoPath::Falta,
            Err(e) => EstadoPath::Error(format!("{}: {e}", perfil.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => EstadoPath::Falta,
        Err(e) => EstadoPath::Error(format!("could not read {}: {e}", perfil.display())),
    };
    PathPlan {
        shell,
        perfil: Some(perfil),
        hogar: hogar_buf,
        estado,
    }
}

/// Escribe la copia previa con los permisos del perfil original: nace
/// con esos permisos y, si ya había una copia más abierta, se le ponen
/// los del original antes de escribir el contenido, para que un perfil
/// con secretos nunca quede legible para otros usuarios.
fn escribir_copia(
    ruta: &Path,
    texto: &str,
    permisos: Option<&std::fs::Permissions>,
) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        // Al crear se suma el bit de escritura del dueño (un original de
        // solo lectura igual se puede copiar); los permisos exactos se
        // ponen antes de escribir el contenido.
        let modo = permisos.map_or(0o666, |p| (p.mode() & 0o7777) | 0o200);
        let mut archivo = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(modo)
            .open(ruta)?;
        if let Some(p) = permisos {
            archivo.set_permissions(p.clone())?;
        }
        archivo.write_all(texto.as_bytes())?;
        return Ok(());
    }
    #[cfg(not(unix))]
    {
        std::fs::write(ruta, texto)?;
        if let Some(p) = permisos {
            std::fs::set_permissions(ruta, p.clone())?;
        }
        Ok(())
    }
}

/// Aplica `con_bloque` sobre el perfil de disco: si hay que cambiar algo,
/// primero deja la copia previa (cuando el perfil ya existía) y recién
/// después escribe. Si el directorio ya está, no escribe nada ni refresca
/// la copia.
pub(crate) fn asegurar_en_perfil(
    perfil: &Path,
    shell: Shell,
    dir: &Path,
    hogar: Option<&Path>,
) -> Result<EscrituraPerfil, String> {
    let (texto, existia) = match std::fs::read_to_string(perfil) {
        Ok(t) => (t, true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (String::new(), false),
        Err(e) => return Err(format!("could not read {}: {e}", perfil.display())),
    };
    let (nuevo, cambio) =
        con_bloque(&texto, shell, dir, hogar).map_err(|e| {
            format!("{}: {e}; it was not touched", perfil.display())
        })?;
    if cambio == Cambio::YaEstaba {
        return Ok(EscrituraPerfil {
            cambio,
            backup: None,
        });
    }
    if let Some(padre) = perfil.parent() {
        if !padre.as_os_str().is_empty() {
            std::fs::create_dir_all(padre).map_err(|e| {
                format!("could not create {}: {e}", padre.display())
            })?;
        }
    }
    let backup = if existia {
        let ruta = ruta_backup(perfil);
        let permisos = std::fs::metadata(perfil).ok().map(|m| m.permissions());
        escribir_copia(&ruta, &texto, permisos.as_ref()).map_err(|e| {
            format!(
                "could not write the backup {}: {e}; {} was not touched",
                ruta.display(),
                perfil.display()
            )
        })?;
        Some(ruta)
    } else {
        None
    };
    std::fs::write(perfil, &nuevo)
        .map_err(|e| format!("could not write {}: {e}", perfil.display()))?;
    Ok(EscrituraPerfil { cambio, backup })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hogar() -> PathBuf {
        PathBuf::from("hogar")
    }

    fn dir() -> PathBuf {
        hogar().join(".local").join("bin")
    }

    #[test]
    fn la_shell_sale_del_valor_de_shell() {
        assert_eq!(Shell::de(Some("/bin/bash")), Shell::Bash);
        assert_eq!(Shell::de(Some("/usr/local/bin/zsh")), Shell::Zsh);
        assert_eq!(Shell::de(Some("fish")), Shell::Fish);
        assert_eq!(Shell::de(Some("-zsh")), Shell::Zsh);
        assert_eq!(Shell::de(Some("/bin/sh")), Shell::Posix);
        assert_eq!(Shell::de(Some("nu")), Shell::Posix);
        assert_eq!(Shell::de(None), Shell::Posix);
        assert_eq!(Shell::de(Some("")), Shell::Posix);
        assert_eq!(Shell::de(Some(r"C:\tools\FISH.EXE")), Shell::Fish);
        assert_eq!(Shell::de(Some("/bin/bash.exe")), Shell::Bash);
    }

    #[test]
    fn cada_shell_tiene_su_perfil() {
        let hogar = hogar();
        let xdg = hogar.join(".config");
        let config_fish = xdg.join("fish").join("config.fish");
        assert_eq!(
            perfil_para(Shell::Bash, &hogar, None, None, false),
            hogar.join(".bashrc")
        );
        assert_eq!(
            perfil_para(Shell::Bash, &hogar, None, None, true),
            hogar.join(".bash_profile")
        );
        assert_eq!(
            perfil_para(Shell::Zsh, &hogar, None, None, false),
            hogar.join(".zshrc")
        );
        assert_eq!(
            perfil_para(Shell::Zsh, &hogar, None, None, true),
            hogar.join(".zshrc")
        );
        // Con ZDOTDIR definida y no vacía, zsh lee de ahí; vacía no manda.
        let zdotdir = hogar.join("zdot");
        assert_eq!(
            perfil_para(Shell::Zsh, &hogar, None, Some(&zdotdir), false),
            zdotdir.join(".zshrc")
        );
        assert_eq!(
            perfil_para(Shell::Zsh, &hogar, None, Some(Path::new("")), false),
            hogar.join(".zshrc")
        );
        // ZDOTDIR no mueve a las demás shells.
        assert_eq!(
            perfil_para(Shell::Bash, &hogar, None, Some(&zdotdir), false),
            hogar.join(".bashrc")
        );
        assert_eq!(
            perfil_para(Shell::Fish, &hogar, Some(&xdg), None, false),
            config_fish
        );
        assert_eq!(
            perfil_para(Shell::Fish, &hogar, None, None, false),
            config_fish
        );
        let xdg_especial = PathBuf::from("xdg");
        assert_eq!(
            perfil_para(Shell::Fish, &hogar, Some(&xdg_especial), None, false),
            xdg_especial.join("fish").join("config.fish")
        );
        assert_eq!(
            perfil_para(Shell::Posix, &hogar, None, None, true),
            hogar.join(".profile")
        );
    }

    #[test]
    fn bash_en_macos_usa_el_primer_perfil_que_existe() {
        let hogar = hogar();
        assert_eq!(perfil_bash_macos(&hogar, &[]), hogar.join(".bash_profile"));
        assert_eq!(
            perfil_bash_macos(&hogar, &[".profile"]),
            hogar.join(".profile")
        );
        assert_eq!(
            perfil_bash_macos(&hogar, &[".bash_login", ".profile"]),
            hogar.join(".bash_login")
        );
        assert_eq!(
            perfil_bash_macos(&hogar, &[".profile", ".bash_login"]),
            hogar.join(".bash_login")
        );
        assert_eq!(
            perfil_bash_macos(&hogar, &[".bash_profile", ".bash_login", ".profile"]),
            hogar.join(".bash_profile")
        );
    }

    #[test]
    fn la_linea_va_entrecomillada_segun_la_shell() {
        // Con `/` escritas a mano: `join` pondría `\` en Windows, y dentro
        // de comillas dobles esa barra se escapa.
        let d = PathBuf::from("/hogar/.local/bin");
        let txt = d.display().to_string();
        assert_eq!(
            linea_para(Shell::Bash, &d),
            format!("export PATH=\"{txt}:$PATH\"")
        );
        assert_eq!(
            linea_para(Shell::Zsh, &d),
            format!("export PATH=\"{txt}:$PATH\"")
        );
        assert_eq!(
            linea_para(Shell::Posix, &d),
            format!("export PATH=\"{txt}:$PATH\"")
        );
        assert_eq!(
            linea_para(Shell::Fish, &d),
            format!("fish_add_path '{txt}'")
        );
        // Espacios, `$`, comillas y backticks de la ruta quedan dentro de
        // las comillas, escapados para que la shell no los ejecute. Un
        // solo componente, para que el texto sea el mismo en Windows.
        let raro = PathBuf::from("mi carpeta $x\"`y`");
        let raro_txt = raro.display().to_string();
        assert_eq!(
            linea_para(Shell::Bash, &raro),
            format!("export PATH=\"{}:$PATH\"", raro_txt.replace('$', "\\$").replace('"', "\\\"").replace('`', "\\`"))
        );
        let con_comilla = PathBuf::from("carpeta de uno'otro");
        assert_eq!(
            linea_para(Shell::Fish, &con_comilla),
            format!(
                "fish_add_path '{}'",
                con_comilla.display().to_string().replace('\'', "\\'")
            )
        );
    }

    #[test]
    fn el_bloque_se_agrega_una_sola_vez() {
        let d = dir();
        let (uno, cambio) = con_bloque("", Shell::Zsh, &d, None).unwrap();
        assert_eq!(cambio, Cambio::Agregado);
        assert_eq!(uno, format!("{}\n{}\n{}\n", bloque_para(Shell::Zsh, &d).lines().next().unwrap(), linea_para(Shell::Zsh, &d), MARCA_FIN));
        let (dos, cambio) = con_bloque(&uno, Shell::Zsh, &d, None).unwrap();
        assert_eq!(cambio, Cambio::YaEstaba);
        assert_eq!(dos, uno, "la segunda vez no agrega nada");
    }

    #[test]
    fn el_bloque_se_agrega_al_final_sin_tocar_lo_demas() {
        let d = dir();
        let bloque = bloque_para(Shell::Bash, &d);
        let (out, cambio) =
            con_bloque("# mi bashrc\nexport EDITOR=vim\n", Shell::Bash, &d, None).unwrap();
        assert_eq!(cambio, Cambio::Agregado);
        assert_eq!(out, format!("# mi bashrc\nexport EDITOR=vim\n{bloque}\n"));
        // Sin salto de línea final: se agrega uno antes del bloque.
        let (out, _) = con_bloque("export EDITOR=vim", Shell::Bash, &d, None).unwrap();
        assert_eq!(out, format!("export EDITOR=vim\n{bloque}\n"));
        // fish: su propia línea.
        let (out, cambio) =
            con_bloque("set -gx EDITOR vim\n", Shell::Fish, &d, None).unwrap();
        assert_eq!(cambio, Cambio::Agregado);
        assert!(out.contains("fish_add_path"), "{out}");
    }

    #[test]
    fn un_bloque_de_otro_directorio_se_actualiza_en_sitio() {
        let viejo = PathBuf::from("/opt/viejo/bin");
        let texto = format!(
            "antes\n{}\nexport PATH=\"{}:$PATH\"\n{}\ndespues\n",
            MARCA_INICIO,
            viejo.display(),
            MARCA_FIN
        );
        let (out, cambio) =
            con_bloque(&texto, Shell::Bash, &dir(), None).unwrap();
        assert_eq!(cambio, Cambio::Actualizado);
        assert!(out.starts_with("antes\n"), "{out}");
        assert!(out.ends_with("despues\n"), "{out}");
        assert!(out.contains(&linea_para(Shell::Bash, &dir())), "{out}");
        assert!(!out.contains(&viejo.display().to_string()), "{out}");
        assert_eq!(out.matches(MARCA_INICIO).count(), 1, "{out}");
    }

    #[test]
    fn una_linea_a_mano_que_ya_agrega_el_directorio_no_se_duplica() {
        let d = dir();
        let hogar_buf = hogar();
        let hogar = hogar_buf.as_path();
        for linea in [
            format!("export PATH=\"{}:$PATH\"\n", d.display()),
            "export PATH=\"$HOME/.local/bin:$PATH\"\n".to_owned(),
            "export PATH=\"~/.local/bin:$PATH\"\n".to_owned(),
        ] {
            let (out, cambio) =
                con_bloque(&linea, Shell::Bash, &d, Some(hogar)).unwrap();
            assert_eq!(cambio, Cambio::YaEstaba, "{linea}");
            assert_eq!(out, linea);
        }
        let manual_fish = format!("fish_add_path '{}'\n", d.display());
        let (out, cambio) =
            con_bloque(&manual_fish, Shell::Fish, &d, Some(hogar)).unwrap();
        assert_eq!(cambio, Cambio::YaEstaba);
        assert_eq!(out, manual_fish);
        // Una línea comentada no agrega nada: el bloque sí va.
        let comentada = format!("# export PATH=\"{}:$PATH\"\n", d.display());
        let (_, cambio) = con_bloque(&comentada, Shell::Bash, &d, Some(hogar)).unwrap();
        assert_eq!(cambio, Cambio::Agregado);
    }

    #[test]
    fn una_ruta_que_solo_empieza_igual_no_cuenta_como_hecha() {
        let d = dir();
        let txt = d.display().to_string();
        let hogar_buf = hogar();
        let hogar = hogar_buf.as_path();
        // Solo comparte el comienzo, es una subruta, o es el prefijo en
        // `~/…`/`$HOME/…`: no agrega el directorio, así que el bloque va.
        for linea in [
            format!("export PATH=\"{txt}2:$PATH\"\n"),
            format!("export PATH=\"{txt}/sub:$PATH\"\n"),
            "export PATH=\"~/.local/bin2:$PATH\"\n".to_owned(),
            "export PATH=\"$HOME/.local/bin2:$PATH\"\n".to_owned(),
            "export PATH=\"$HOME/.local/bin/sub:$PATH\"\n".to_owned(),
        ] {
            let (_, cambio) =
                con_bloque(&linea, Shell::Bash, &d, Some(hogar)).unwrap();
            assert_eq!(cambio, Cambio::Agregado, "{linea}");
        }
        let prefijo_fish = format!("fish_add_path '{txt}2'\n");
        let (_, cambio) =
            con_bloque(&prefijo_fish, Shell::Fish, &d, Some(hogar)).unwrap();
        assert_eq!(cambio, Cambio::Agregado, "{prefijo_fish}");
        // Entrada completa, también con `/` final: ya está, sin duplicar.
        for linea in [
            format!("export PATH=\"{txt}/:$PATH\"\n"),
            format!("export PATH=\"$PATH:{txt}\"\n"),
            format!("export PATH=\"{txt}:$PATH\"\n"),
            "export PATH=\"$HOME/.local/bin/:$PATH\"\n".to_owned(),
            "export PATH=\"~/.local/bin:$PATH\"\n".to_owned(),
            format!("PATH=\"{txt}:$PATH\"\n"),
        ] {
            let (out, cambio) =
                con_bloque(&linea, Shell::Bash, &d, Some(hogar)).unwrap();
            assert_eq!(cambio, Cambio::YaEstaba, "{linea}");
            assert_eq!(out, linea);
        }
        let completa_fish = format!("fish_add_path '{txt}/'\n");
        let (out, cambio) =
            con_bloque(&completa_fish, Shell::Fish, &d, Some(hogar)).unwrap();
        assert_eq!(cambio, Cambio::YaEstaba, "{completa_fish}");
        assert_eq!(out, completa_fish);
    }

    #[test]
    fn solo_una_asignacion_a_path_cuenta_como_hecha() {
        let d = dir();
        let txt = d.display().to_string();
        let hogar_buf = hogar();
        let hogar = hogar_buf.as_path();
        // Otra variable que menciona el directorio (o empieza con PATH):
        // no agrega al PATH, así que el bloque va.
        for linea in [
            format!("export MANPATH=\"{txt}/man\"\n"),
            format!("export MANPATH=\"{txt}\"\n"),
            format!("MANPATH=\"{txt}:$MANPATH\"\n"),
            format!("export PATHS=\"{txt}:$PATHS\"\n"),
        ] {
            let (_, cambio) =
                con_bloque(&linea, Shell::Bash, &d, Some(hogar)).unwrap();
            assert_eq!(cambio, Cambio::Agregado, "{linea}");
        }
        for linea in [
            format!("set -gx MANPATH {txt}\n"),
            format!("set -gx fish_user_paths {txt}\n"),
            format!("set -gx PATHS {txt}\n"),
        ] {
            let (_, cambio) =
                con_bloque(&linea, Shell::Fish, &d, Some(hogar)).unwrap();
            assert_eq!(cambio, Cambio::Agregado, "{linea}");
        }
        // Asignación a PATH, con o sin export (y en fish, `set … PATH`):
        // ya está.
        for linea in [
            format!("export PATH=\"{txt}:$PATH\"\n"),
            format!("PATH=\"{txt}:$PATH\"\n"),
        ] {
            let (out, cambio) =
                con_bloque(&linea, Shell::Bash, &d, Some(hogar)).unwrap();
            assert_eq!(cambio, Cambio::YaEstaba, "{linea}");
            assert_eq!(out, linea);
        }
        for linea in [
            format!("set -gx PATH {txt} $PATH\n"),
            format!("set PATH {txt}\n"),
            format!("fish_add_path {txt}\n"),
        ] {
            let (out, cambio) =
                con_bloque(&linea, Shell::Fish, &d, Some(hogar)).unwrap();
            assert_eq!(cambio, Cambio::YaEstaba, "{linea}");
            assert_eq!(out, linea);
        }
    }

    #[test]
    fn las_marcas_desbalanceadas_no_se_tocan() {
        let d = dir();
        for texto in [
            format!("{MARCA_INICIO}\nexport EDITOR=vim\n"),
            format!("export EDITOR=vim\n{MARCA_FIN}\n"),
            format!("{MARCA_INICIO}\nx\n{MARCA_INICIO}\ny\n{MARCA_FIN}\n"),
        ] {
            assert!(con_bloque(&texto, Shell::Bash, &d, None).is_err(), "{texto}");
        }
    }

    #[test]
    fn la_copia_previa_es_el_nombre_mas_mcview_bak() {
        let hogar = hogar();
        let zshrc = hogar.join(".zshrc");
        assert_eq!(
            ruta_backup(&zshrc),
            hogar.join(".zshrc.mcview-bak")
        );
        let config_fish = hogar.join(".config").join("fish").join("config.fish");
        assert_eq!(
            ruta_backup(&config_fish),
            hogar
                .join(".config")
                .join("fish")
                .join("config.fish.mcview-bak")
        );
    }

    fn temporal(nombre: &str) -> crate::tmp_test::Dir {
        crate::tmp_test::fixture(&format!("setup-path-{nombre}"))
    }

    #[test]
    fn asegurar_crea_el_perfil_y_la_copia_cuando_existe() {
        let base = temporal("asegurar");
        let d = dir();
        // No existe: se crea (con su carpeta) y no hay copia previa.
        let perfil = base.join(".config/fish/config.fish");
        let r = asegurar_en_perfil(&perfil, Shell::Fish, &d, None).unwrap();
        assert_eq!(r.cambio, Cambio::Agregado);
        assert_eq!(r.backup, None);
        let texto = std::fs::read_to_string(&perfil).unwrap();
        assert!(texto.contains("fish_add_path"), "{texto}");
        assert!(!ruta_backup(&perfil).exists());
        // Segunda vez: ya está, no se escribe ni se crea copia.
        let r = asegurar_en_perfil(&perfil, Shell::Fish, &d, None).unwrap();
        assert_eq!(r.cambio, Cambio::YaEstaba);
        assert_eq!(r.backup, None);
        assert_eq!(std::fs::read_to_string(&perfil).unwrap(), texto);
        assert!(!ruta_backup(&perfil).exists());
        // Existía sin bloque: la copia guarda el contenido original.
        let perfil = base.join(".zshrc");
        std::fs::write(&perfil, "# mia\n").unwrap();
        let r = asegurar_en_perfil(&perfil, Shell::Zsh, &d, None).unwrap();
        assert_eq!(r.cambio, Cambio::Agregado);
        assert_eq!(r.backup, Some(ruta_backup(&perfil)));
        assert_eq!(
            std::fs::read_to_string(ruta_backup(&perfil)).unwrap(),
            "# mia\n"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn la_copia_previa_conserva_los_permisos_del_original() {
        use std::os::unix::fs::PermissionsExt;
        let base = temporal("permisos");
        let d = dir();
        let modo_de = |p: &Path| {
            std::fs::metadata(p).unwrap().permissions().mode() & 0o777
        };
        // Sin copia previa: la copia nace con los permisos del original.
        let perfil = base.join(".zshrc");
        std::fs::write(&perfil, "# mia\n").unwrap();
        std::fs::set_permissions(&perfil, std::fs::Permissions::from_mode(0o600))
            .unwrap();
        asegurar_en_perfil(&perfil, Shell::Zsh, &d, None).unwrap();
        assert_eq!(modo_de(&ruta_backup(&perfil)), 0o600);
        assert_eq!(
            std::fs::read_to_string(ruta_backup(&perfil)).unwrap(),
            "# mia\n"
        );
        // Con una copia previa más abierta: también queda como el original.
        let perfil = base.join(".bashrc");
        std::fs::write(&perfil, "# mia bash\n").unwrap();
        std::fs::set_permissions(&perfil, std::fs::Permissions::from_mode(0o600))
            .unwrap();
        let copia = ruta_backup(&perfil);
        std::fs::write(&copia, "copia vieja\n").unwrap();
        std::fs::set_permissions(&copia, std::fs::Permissions::from_mode(0o644))
            .unwrap();
        asegurar_en_perfil(&perfil, Shell::Bash, &d, None).unwrap();
        assert_eq!(modo_de(&copia), 0o600);
        assert_eq!(std::fs::read_to_string(&copia).unwrap(), "# mia bash\n");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn asegurar_con_marcas_malas_no_toca_el_archivo() {
        let base = temporal("malformado");
        let perfil = base.join(".zshrc");
        let malo = format!("{MARCA_INICIO}\nexport EDITOR=vim\n");
        std::fs::write(&perfil, &malo).unwrap();
        let err = asegurar_en_perfil(&perfil, Shell::Zsh, &dir(), None).unwrap_err();
        assert!(err.contains("markers"), "{err}");
        assert_eq!(std::fs::read_to_string(&perfil).unwrap(), malo);
        assert!(!ruta_backup(&perfil).exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn el_plan_lee_el_perfil_y_respeta_no_path() {
        let base = temporal("plan");
        let d = dir();
        // Perfil ausente: falta.
        let p = plan_path(
            Some(&base),
            None,
            None,
            Some("/usr/bin/zsh"),
            false,
            true,
            false,
            &d,
        );
        assert_eq!(p.estado, EstadoPath::Falta);
        assert_eq!(p.perfil, Some(base.join(".zshrc")));
        assert_eq!(p.shell, Shell::Zsh);
        // Con el bloque ya puesto: ya está.
        asegurar_en_perfil(&base.join(".zshrc"), Shell::Zsh, &d, Some(&base)).unwrap();
        let p = plan_path(
            Some(&base),
            None,
            None,
            Some("/usr/bin/zsh"),
            false,
            true,
            false,
            &d,
        );
        assert_eq!(p.estado, EstadoPath::YaEsta);
        assert!(p.estado.cubierto());
        // --no-path: omitido, aunque el perfil no exista.
        let p = plan_path(
            Some(&base),
            None,
            None,
            Some("/bin/bash"),
            false,
            true,
            true,
            &d,
        );
        assert_eq!(p.estado, EstadoPath::Omitido);
        assert_eq!(p.perfil, Some(base.join(".bashrc")));
        // Sin soporte (Windows) o sin HOME: no aplica.
        let p = plan_path(
            Some(&base),
            None,
            None,
            Some("/bin/bash"),
            false,
            false,
            false,
            &d,
        );
        assert!(matches!(p.estado, EstadoPath::NoAplica(_)));
        assert_eq!(p.perfil, None);
        let p = plan_path(None, None, None, None, false, true, false, &d);
        assert!(matches!(p.estado, EstadoPath::NoAplica(_)));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn sin_bloque_quita_solo_el_bloque_y_conserva_lo_demas() {
        let d = dir();
        // Bloque en el medio, con una línea PATH a mano fuera del bloque:
        // sale solo el bloque, byte a byte el resto.
        let manual = format!("export PATH=\"{}:$PATH\"\n", d.display());
        let texto = format!(
            "# mia\n{manual}{MARCA_INICIO}\n{}\n{MARCA_FIN}\nexport EDITOR=vim\n",
            linea_para(Shell::Bash, &d)
        );
        assert_eq!(
            sin_bloque(&texto).unwrap(),
            Some(format!("# mia\n{manual}export EDITOR=vim\n"))
        );
        // Sin bloque: nada que quitar. Bloque de fish: su línea vale.
        assert_eq!(sin_bloque("# mia\n").unwrap(), None);
        let pez = format!("antes\n{}\ndespues\n", bloque_para(Shell::Fish, &d));
        assert_eq!(sin_bloque(&pez).unwrap(), Some("antes\ndespues\n".to_owned()));
        // Una marca sola, duplicada o invertida: error, no se toca.
        for malo in [
            format!("{MARCA_INICIO}\nexport EDITOR=vim\n"),
            format!("export EDITOR=vim\n{MARCA_FIN}\n"),
            format!("{MARCA_FIN}\nx\n{MARCA_INICIO}\n"),
        ] {
            assert!(sin_bloque(&malo).is_err(), "{malo}");
        }
        // Editado a mano (otra línea además de la de PATH, o vacío): error.
        for malo in [
            format!("{MARCA_INICIO}\n{}\nexport EDITOR=vim\n{MARCA_FIN}\n", linea_para(Shell::Bash, &d)),
            format!("{MARCA_INICIO}\n{MARCA_FIN}\n"),
        ] {
            let err = sin_bloque(&malo).unwrap_err();
            assert!(err.contains("edited by hand"), "{err}");
        }
    }

    #[test]
    fn quitar_borra_el_perfil_creado_por_setup_y_conserva_el_del_usuario() {
        let base = temporal("quitar");
        let d = dir();
        // Creado por setup (sin copia previa): queda vacío y se borra.
        let perfil = base.join(".zshrc");
        asegurar_en_perfil(&perfil, Shell::Zsh, &d, None).unwrap();
        assert!(!ruta_backup(&perfil).exists());
        let r = quitar_de_perfil(&perfil).unwrap();
        assert_eq!(r, CambioQuitar::Quitado { borrado: true });
        assert!(!perfil.exists(), "el perfil creado por setup se borró");
        // Del usuario (hay copia previa): queda aunque quede vacío.
        let perfil = base.join(".bashrc");
        std::fs::write(&perfil, "# mia\n").unwrap();
        asegurar_en_perfil(&perfil, Shell::Bash, &d, None).unwrap();
        std::fs::write(&perfil, format!("{}\n", bloque_para(Shell::Bash, &d))).unwrap();
        let r = quitar_de_perfil(&perfil).unwrap();
        assert_eq!(r, CambioQuitar::Quitado { borrado: false });
        assert_eq!(std::fs::read_to_string(&perfil).unwrap(), "");
        // Segunda vez: sin bloque, sin cambios.
        assert_eq!(quitar_de_perfil(&perfil).unwrap(), CambioQuitar::SinBloque);
        // Bloque malo: error y archivo intacto.
        let malo = format!("{MARCA_INICIO}\nexport EDITOR=vim\n");
        std::fs::write(&perfil, &malo).unwrap();
        assert!(quitar_de_perfil(&perfil).is_err());
        assert_eq!(std::fs::read_to_string(&perfil).unwrap(), malo);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn los_perfiles_candidatos_cubren_todas_las_terminal() {
        let hogar = hogar();
        let xdg = hogar.join(".config");
        let zdot = hogar.join("zdot");
        let linux = perfiles_candidatos(&hogar, Some(&xdg), Some(&zdot), false);
        let rutas: Vec<PathBuf> = linux.iter().map(|c| c.perfil.clone()).collect();
        assert_eq!(
            rutas,
            vec![
                hogar.join(".bashrc"),
                zdot.join(".zshrc"),
                xdg.join("fish").join("config.fish"),
                hogar.join(".profile"),
            ]
        );
        // macOS: los tres perfiles de bash de login, sin repetir .profile.
        let mac = perfiles_candidatos(&hogar, None, None, true);
        let rutas: Vec<PathBuf> = mac.iter().map(|c| c.perfil.clone()).collect();
        assert_eq!(
            rutas,
            vec![
                hogar.join(".bash_profile"),
                hogar.join(".bash_login"),
                hogar.join(".profile"),
                hogar.join(".zshrc"),
                hogar.join(".config/fish/config.fish"),
            ]
        );
    }

    #[test]
    fn el_plan_usa_zdotdir_y_el_primer_perfil_bash_en_macos() {
        let base = temporal("planzdot");
        let d = dir();
        // zsh con ZDOTDIR: el perfil vive ahí, no en el HOME.
        let zdotdir = base.join("zdot");
        std::fs::create_dir_all(&zdotdir).unwrap();
        let p = plan_path(
            Some(&base),
            None,
            Some(&zdotdir),
            Some("/usr/bin/zsh"),
            false,
            true,
            false,
            &d,
        );
        assert_eq!(p.perfil, Some(zdotdir.join(".zshrc")));
        assert_eq!(p.estado, EstadoPath::Falta);
        // ZDOTDIR vacía no manda: vuelve al HOME.
        let p = plan_path(
            Some(&base),
            None,
            Some(Path::new("")),
            Some("/usr/bin/zsh"),
            false,
            true,
            false,
            &d,
        );
        assert_eq!(p.perfil, Some(base.join(".zshrc")));
        // bash en macOS: el primero que exista; si no hay ninguno, se crea
        // `.bash_profile`. En Linux estos archivos no cambian nada.
        let p = plan_path(
            Some(&base),
            None,
            None,
            Some("/bin/bash"),
            true,
            true,
            false,
            &d,
        );
        assert_eq!(p.perfil, Some(base.join(".bash_profile")));
        std::fs::write(base.join(".profile"), "# mia\n").unwrap();
        let p = plan_path(
            Some(&base),
            None,
            None,
            Some("/bin/bash"),
            true,
            true,
            false,
            &d,
        );
        assert_eq!(p.perfil, Some(base.join(".profile")));
        std::fs::write(base.join(".bash_login"), "# mia\n").unwrap();
        let p = plan_path(
            Some(&base),
            None,
            None,
            Some("/bin/bash"),
            true,
            true,
            false,
            &d,
        );
        assert_eq!(p.perfil, Some(base.join(".bash_login")));
        let p = plan_path(
            Some(&base),
            None,
            None,
            Some("/bin/bash"),
            false,
            true,
            false,
            &d,
        );
        assert_eq!(p.perfil, Some(base.join(".bashrc")));
        let _ = std::fs::remove_dir_all(&base);
    }
}
