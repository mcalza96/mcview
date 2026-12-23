//! `mcview setup`, parte 3 (T-ONB-10): agregar el directorio del ejecutable
//! al `PATH` editando el perfil de la terminal en uso (Linux y macOS), con
//! una sola línea entre marcas y copia previa del perfil. `--no-path` lo
//! salta y si el directorio ya está (bloque o línea a mano), no se agrega
//! nada. En otros sistemas o sin `HOME` no se edita nada: el paso queda
//! indicado para hacerlo a mano.
//!
//! - La terminal sale de `$SHELL` (`bash`, `zsh`, `fish`; otra shell POSIX
//!   o desconocida cae a `~/.profile`): `bash` usa `~/.bashrc` en Linux y
//!   `~/.bash_profile` en macOS, `zsh` usa `~/.zshrc` y `fish` usa
//!   `$XDG_CONFIG_HOME/fish/config.fish` (o `~/.config/fish/config.fish`).
//! - El bloque es una línea entre `# >>> mcview PATH >>>` y
//!   `# <<< mcview PATH <<<` (`export PATH="…:$PATH"` en POSIX y
//!   `fish_add_path` en `fish`). La copia previa va a `<perfil>.mcview-bak`
//!   y solo se escribe cuando el perfil ya existía, antes de tocarlo.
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

/// El perfil de `shell` bajo `hogar`: `xdg_config_home` solo mueve a `fish`.
pub(crate) fn perfil_para(
    shell: Shell,
    hogar: &Path,
    xdg_config_home: Option<&Path>,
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
        Shell::Zsh => hogar.join(".zshrc"),
        Shell::Fish => xdg_config_home
            .map(Path::to_path_buf)
            .unwrap_or_else(|| hogar.join(".config"))
            .join("fish")
            .join("config.fish"),
        Shell::Posix => hogar.join(".profile"),
    }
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

/// ¿Alguna línea que no es comentario ya agrega `dir` al `PATH` a mano?
/// Una línea comentada no cuenta: no se ejecuta.
fn linea_manual(texto: &str, shell: Shell, dir: &Path, hogar: Option<&Path>) -> bool {
    let formas = formas_dir(dir, hogar);
    texto.lines().any(|linea| {
        let t = linea.trim();
        if t.is_empty() || t.starts_with('#') {
            return false;
        }
        match shell {
            Shell::Fish => {
                (t.contains("fish_add_path") || t.starts_with("set "))
                    && formas.iter().any(|f| t.contains(f.as_str()))
            }
            _ => {
                t.contains("PATH")
                    && (t.contains("export") || t.starts_with("PATH="))
                    && formas.iter().any(|f| t.contains(f.as_str()))
            }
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
    let perfil = perfil_para(shell, hogar, xdg_config_home, es_macos);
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
        std::fs::write(&ruta, &texto).map_err(|e| {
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
            perfil_para(Shell::Bash, &hogar, None, false),
            hogar.join(".bashrc")
        );
        assert_eq!(
            perfil_para(Shell::Bash, &hogar, None, true),
            hogar.join(".bash_profile")
        );
        assert_eq!(
            perfil_para(Shell::Zsh, &hogar, None, false),
            hogar.join(".zshrc")
        );
        assert_eq!(
            perfil_para(Shell::Zsh, &hogar, None, true),
            hogar.join(".zshrc")
        );
        assert_eq!(
            perfil_para(Shell::Fish, &hogar, Some(&xdg), false),
            config_fish
        );
        assert_eq!(
            perfil_para(Shell::Fish, &hogar, None, false),
            config_fish
        );
        let xdg_especial = PathBuf::from("xdg");
        assert_eq!(
            perfil_para(Shell::Fish, &hogar, Some(&xdg_especial), false),
            xdg_especial.join("fish").join("config.fish")
        );
        assert_eq!(
            perfil_para(Shell::Posix, &hogar, None, true),
            hogar.join(".profile")
        );
    }

    #[test]
    fn la_linea_va_entrecomillada_segun_la_shell() {
        let d = dir();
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

    fn temporal(nombre: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "mcview-setup-path-{}-{}",
            nombre,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        base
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
            Some("/bin/bash"),
            false,
            false,
            false,
            &d,
        );
        assert!(matches!(p.estado, EstadoPath::NoAplica(_)));
        assert_eq!(p.perfil, None);
        let p = plan_path(None, None, None, false, true, false, &d);
        assert!(matches!(p.estado, EstadoPath::NoAplica(_)));
        let _ = std::fs::remove_dir_all(&base);
    }
}
