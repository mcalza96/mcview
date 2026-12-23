//! Lo que comparten las mediciones de xtask (`corpus`, `regresion`,
//! `latencia`): leer el manifiesto, traer y copiar un árbol, elegir el
//! binario de mcview y correrlo. Vive una sola vez para que todas midan lo
//! mismo: por defecto, el `target/release/mcview` de este árbol y no el
//! `mcview` instalado.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::util;

pub fn lista_toml(v: &toml::Value, repo: &str, clave: &str) -> Result<Vec<String>, String> {
    match v.get(clave) {
        None => Ok(Vec::new()),
        Some(a) => a
            .as_array()
            .ok_or_else(|| format!("repo '{repo}': '{clave}' debe ser lista de textos"))?
            .iter()
            .map(|x| {
                x.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("repo '{repo}': '{clave}' debe ser lista de textos"))
            })
            .collect(),
    }
}

pub fn texto_toml(v: &toml::Value, clave: &str, defecto: &str) -> String {
    v.get(clave)
        .and_then(toml::Value::as_str)
        .unwrap_or(defecto)
        .to_owned()
}

/// Raíz del workspace (el dir padre de `xtask/`).
pub fn raiz_workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn git_en(dir: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| format!("no se pudo lanzar git: {e}"))
}

/// Trae un solo commit a `destino` (`init + fetch --depth 1 + checkout`,
/// mismo observable que un clon superficial). Nunca compila ni ejecuta el
/// código traído.
pub fn traer(repo_url: &str, commit: &str, destino: &Path) -> Result<(), String> {
    if !git_en(destino, &["init", "-q"]).map(|s| s.status.success()).unwrap_or(false) {
        return Err(format!("no se pudo iniciar {}", destino.display()));
    }
    if !git_en(destino, &["remote", "add", "origin", repo_url])
        .map(|s| s.status.success())
        .unwrap_or(false)
    {
        return Err(format!("no se pudo clonar '{repo_url}': remote inválido"));
    }
    let traida = git_en(destino, &["fetch", "--depth", "1", "origin", commit])?;
    if !traida.status.success() {
        let detalle = String::from_utf8_lossy(&traida.stderr);
        let primera = detalle.lines().next().unwrap_or("").trim();
        let detalle = if primera.is_empty() { "fetch falló" } else { primera };
        return Err(format!("no se pudo clonar '{repo_url}': {detalle}"));
    }
    if !git_en(destino, &["checkout", "-q", "--detach", "FETCH_HEAD"])
        .map(|s| s.status.success())
        .unwrap_or(false)
    {
        return Err(format!("no se pudo clonar '{repo_url}': checkout falló"));
    }
    Ok(())
}

/// Copia el árbol entero, `.git` incluido: mcview lo mira para dejar fuera
/// los repos anidados y para no buscar `.gitattributes` por encima de la
/// raíz, así que sin él mediría otro conjunto de archivos.
pub fn copiar_arbol(src: &Path, dst: &Path) -> std::io::Result<()> {
    for entrada in std::fs::read_dir(src)? {
        let entrada = entrada?;
        let destino = dst.join(entrada.file_name());
        let tipo = entrada.file_type()?;
        if tipo.is_dir() {
            std::fs::create_dir_all(&destino)?;
            copiar_arbol(&entrada.path(), &destino)?;
        } else if tipo.is_file() {
            std::fs::copy(entrada.path(), destino)?;
        }
    }
    Ok(())
}

/// Arma el `Command` para el binario en `dir`: fija `RAYON_NUM_THREADS` al
/// valor del entorno o al defecto (2) para no saturar la máquina compartida.
/// Un valor explícito siempre manda.
fn comando_mcview(bin: &str, dir: &Path, args: &[&str], sin_cache: bool) -> Command {
    let mut cmd = Command::new(bin);
    cmd.args(args).current_dir(dir);
    util::aplica_hilos(&mut cmd, "RAYON_NUM_THREADS");
    if sin_cache {
        cmd.env("MCVIEW_EXTRACT_NO_CACHE", "1");
    }
    cmd
}

/// Corre el binario en `dir` y devuelve su stdout.
pub fn corre(bin: &str, dir: &Path, args: &[&str], sin_cache: bool) -> Result<String, String> {
    let salida = comando_mcview(bin, dir, args, sin_cache)
        .output()
        .map_err(|e| format!("mcview falló: no se pudo lanzar {bin}: {e}"))?;
    if !salida.status.success() {
        let detalle = String::from_utf8_lossy(&salida.stderr);
        let ultima = detalle.lines().last().unwrap_or("").trim();
        let detalle = if ultima.is_empty() {
            format!("exit {}", salida.status.code().unwrap_or(-1))
        } else {
            ultima.to_owned()
        };
        return Err(format!("mcview falló ({}): {detalle}", args.join(" ")));
    }
    Ok(String::from_utf8_lossy(&salida.stdout).into_owned())
}

/// El binario que se mide y de dónde salió; se imprime en cada medición.
#[derive(Debug, PartialEq, Eq)]
pub struct Binario {
    pub ruta: String,
    pub origen: &'static str,
}

impl std::fmt::Display for Binario {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "binario: {} ({})", self.ruta, self.origen)
    }
}

/// Resuelve el binario de mcview: `--mcview-bin` > `$MCVIEW_BIN` >
/// `target/release/mcview` del árbol, compilándolo si falta (M-464).
pub fn resuelve_bin(flag: Option<&str>) -> Result<Binario, String> {
    let entorno = std::env::var("MCVIEW_BIN").ok();
    elige_bin(flag, entorno.as_deref(), &raiz_workspace())
}

fn elige_bin(flag: Option<&str>, entorno: Option<&str>, raiz: &Path) -> Result<Binario, String> {
    let pedido = flag
        .map(|v| (v, "--mcview-bin"))
        .or_else(|| entorno.filter(|v| !v.is_empty()).map(|v| (v, "MCVIEW_BIN")));
    if let Some((valor, origen)) = pedido {
        // Un nombre sin separador lo busca el sistema en PATH: se resuelve
        // igual aquí para informar la ruta que de verdad corre. Una ruta
        // relativa con separador (`/` o `\` en Windows) se vuelve absoluta
        // contra la raíz al leerla: el binario después corre desde otra
        // carpeta y la ruta relativa ya no apuntaría a ningún archivo.
        let ruta = if valor.contains('/') || valor.contains('\\') {
            let pedida = Path::new(valor);
            let absoluta = if pedida.is_absolute() {
                pedida.to_path_buf()
            } else {
                raiz.join(pedida)
            };
            absoluta
                .is_file()
                .then(|| absoluta.to_string_lossy().into_owned())
        } else {
            bin_en_path(valor)
        };
        return ruta.map(|ruta| Binario { ruta, origen }).ok_or_else(|| {
            format!(
                "error: binario mcview no encontrado: '{valor}' (de {origen}); corrige la ruta, \
                 o quita {origen} para medir target/release/mcview de este árbol"
            )
        });
    }
    let destino = raiz.join("target").join("release").join("mcview");
    asegura_release(raiz, &destino)?;
    Ok(Binario {
        ruta: destino.to_string_lossy().into_owned(),
        origen: "target/release de este árbol",
    })
}

fn bin_en_path(nombre: &str) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(nombre))
        .find(|cand| es_ejecutable(cand))
        .map(|cand| cand.to_string_lossy().into_owned())
}

pub fn es_ejecutable(ruta: &Path) -> bool {
    if !ruta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(ruta)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Arma el `cargo build` de release: fija `CARGO_BUILD_JOBS` al valor
/// del entorno o al defecto (2). Un valor explícito siempre manda.
fn comando_cargo(raiz: &Path) -> Command {
    let mut cmd = Command::new("cargo");
    cmd.args(["build", "--release", "-p", "mcview-cli"])
        .current_dir(raiz);
    util::aplica_hilos(&mut cmd, "CARGO_BUILD_JOBS");
    cmd
}

/// Compila mcview en release si falta el binario por defecto (M-464).
fn asegura_release(raiz: &Path, destino: &Path) -> Result<(), String> {
    if destino.is_file() {
        return Ok(());
    }
    let que_hacer = format!(
        "corre `cargo build --release -p mcview-cli` en {}, o pasa otro binario con \
         --mcview-bin o MCVIEW_BIN",
        raiz.display()
    );
    eprintln!("compilando mcview en release (cargo build --release -p mcview-cli)...");
    let estado = comando_cargo(raiz)
        .status()
        .map_err(|e| format!("error: falta {} y no se pudo lanzar cargo: {e}; {que_hacer}", destino.display()))?;
    if !estado.success() {
        return Err(format!("error: falta {} y no compiló; {que_hacer}", destino.display()));
    }
    if destino.is_file() {
        return Ok(());
    }
    Err(format!(
        "error: compiló, pero falta {} (¿CARGO_TARGET_DIR apunta a otra carpeta?); pasa el \
         binario con --mcview-bin o MCVIEW_BIN",
        destino.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Componente a componente, como el código: Windows muestra `\`.
    fn bin_de(raiz: &Path) -> PathBuf {
        raiz.join("target").join("release").join("mcview")
    }

    fn escribe_bin(ruta: &Path) {
        std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        std::fs::write(ruta, "#!/bin/sh\necho '[]'\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    /// AUD-21: `corpus` medía el `mcview` instalado y `regresion` el del
    /// árbol. Ahora: flag > `MCVIEW_BIN` > `target/release` del árbol.
    #[test]
    fn el_binario_se_elige_por_flag_luego_entorno_luego_arbol() {
        let td = util::TempDir::new("arnes-bin").unwrap();
        let raiz = td.path().join("arbol");
        let (flag, entorno) = (td.path().join("flag"), td.path().join("entorno"));
        let arbol = bin_de(&raiz);
        for b in [&flag, &entorno, &arbol] {
            escribe_bin(b);
        }
        let (f, e) = (flag.to_str().unwrap(), entorno.to_str().unwrap());
        let elegido = |flag, entorno| elige_bin(flag, entorno, &raiz).unwrap().to_string();
        assert_eq!(elegido(Some(f), Some(e)), format!("binario: {f} (--mcview-bin)"));
        assert_eq!(elegido(None, Some(e)), format!("binario: {e} (MCVIEW_BIN)"));
        let del_arbol = format!("binario: {} (target/release de este árbol)", arbol.display());
        assert_eq!(elegido(None, None), del_arbol);
        assert_eq!(elegido(None, Some("")), del_arbol, "vacío es como no ponerlo");
    }

    /// #328: una ruta relativa con separador se vuelve absoluta contra la
    /// raíz al leerla, por la bandera y por el entorno; si no, el binario
    /// se lanzaría desde otra carpeta y no se encontraría.
    #[test]
    fn ruta_relativa_con_separador_se_vuelve_absoluta() {
        let td = util::TempDir::new("arnes-relativa").unwrap();
        let raiz = td.path().join("arbol");
        let relativa = Path::new("subdir").join("bin").join("mcview");
        let esperada = raiz.join(&relativa);
        escribe_bin(&esperada);
        let pedida = relativa.to_str().unwrap();
        assert!(
            pedida.contains('/') || pedida.contains('\\'),
            "la ruta pedida lleva separador: {pedida}"
        );
        for (flag, entorno, origen) in [
            (Some(pedida), None, "--mcview-bin"),
            (None, Some(pedida), "MCVIEW_BIN"),
        ] {
            let bin = elige_bin(flag, entorno, &raiz).unwrap();
            assert_eq!(bin.ruta, esperada.to_string_lossy(), "origen {origen}");
            assert_eq!(bin.origen, origen);
            assert!(Path::new(&bin.ruta).is_absolute(), "{}", bin.ruta);
        }
    }

    /// Un binario pedido que no existe es un error: no se mide otro callando.
    #[test]
    fn binario_pedido_que_falta_dice_que_hacer() {
        let td = util::TempDir::new("arnes-falta").unwrap();
        escribe_bin(&bin_de(td.path()));
        for (flag, entorno, origen) in [
            (Some("/no/existe"), None, "--mcview-bin"),
            (None, Some("/no/existe"), "MCVIEW_BIN"),
            (Some("mcview-que-no-esta-en-path"), None, "--mcview-bin"),
        ] {
            let e = elige_bin(flag, entorno, td.path()).unwrap_err();
            assert!(e.contains(&format!("(de {origen}); corrige la ruta")), "{e}");
            assert!(e.contains(&format!("quita {origen}")), "{e}");
        }
    }

    #[test]
    fn sin_binario_y_sin_compilar_dice_que_hacer() {
        // Sin `Cargo.toml`, el `cargo build` falla enseguida.
        let td = util::TempDir::new("arnes-sin-cargo").unwrap();
        let _candado = util::candado_env();
        let e = elige_bin(None, None, td.path()).unwrap_err();
        assert!(e.contains(&bin_de(td.path()).display().to_string()), "{e}");
        assert!(e.contains("cargo build --release -p mcview-cli"), "{e}");
        assert!(e.contains("--mcview-bin o MCVIEW_BIN"), "{e}");
    }

    /// mcview deja fuera un repo anidado porque ve su `.git`: la copia que
    /// lo omitía hacía medir archivos que en el árbol real no cuentan.
    #[test]
    fn la_copia_conserva_el_git_de_un_repo_anidado() {
        let td = util::TempDir::new("arnes-copia").unwrap();
        let (src, dst) = (td.path().join("src"), td.path().join("dst"));
        std::fs::create_dir_all(src.join("anidado/.git")).unwrap();
        std::fs::write(src.join("anidado/a.rs"), "fn a() {}\n").unwrap();
        std::fs::create_dir(&dst).unwrap();
        copiar_arbol(&src, &dst).unwrap();
        assert!(dst.join("anidado/a.rs").is_file());
        assert!(mcview_facts::config::is_git_tree(&dst.join("anidado")));
    }

    fn valor_env(cmd: &Command, nombre: &str) -> Option<String> {
        cmd.get_envs()
            .find(|(k, _)| *k == nombre)
            .and_then(|(_, v)| v)
            .map(|v| v.to_string_lossy().into_owned())
    }

    #[test]
    fn hijo_sin_rayon_en_entorno_recibe_dos() {
        let _candado = util::candado_env();
        let guardado = std::env::var("RAYON_NUM_THREADS").ok();
        std::env::remove_var("RAYON_NUM_THREADS");
        let cmd = comando_mcview("mcview", Path::new("/tmp"), &["--version"], false);
        let (hilos, origen) = util::hilos_hijo("RAYON_NUM_THREADS");
        assert_eq!(valor_env(&cmd, "RAYON_NUM_THREADS").as_deref(), Some("2"));
        assert_eq!((hilos.as_str(), origen), ("2", "por defecto"));
        match guardado {
            Some(v) => std::env::set_var("RAYON_NUM_THREADS", v),
            None => std::env::remove_var("RAYON_NUM_THREADS"),
        }
    }

    #[test]
    fn hijo_con_rayon_en_entorno_respeta_valor() {
        let _candado = util::candado_env();
        let guardado = std::env::var("RAYON_NUM_THREADS").ok();
        std::env::set_var("RAYON_NUM_THREADS", "6");
        let cmd = comando_mcview("mcview", Path::new("/tmp"), &["--version"], false);
        let (hilos, origen) = util::hilos_hijo("RAYON_NUM_THREADS");
        assert_eq!(valor_env(&cmd, "RAYON_NUM_THREADS").as_deref(), Some("6"));
        assert_eq!((hilos.as_str(), origen), ("6", "del entorno"));
        match guardado {
            Some(v) => std::env::set_var("RAYON_NUM_THREADS", v),
            None => std::env::remove_var("RAYON_NUM_THREADS"),
        }
    }

    #[test]
    fn mcview_sin_rayon_en_entorno_recibe_dos() {
        let _candado = util::candado_env();
        let guardado = std::env::var("RAYON_NUM_THREADS").ok();
        std::env::remove_var("RAYON_NUM_THREADS");
        let cmd = comando_mcview("mcview", Path::new("/tmp"), &["--version"], false);
        assert_eq!(valor_env(&cmd, "RAYON_NUM_THREADS").as_deref(), Some("2"));
        match guardado {
            Some(v) => std::env::set_var("RAYON_NUM_THREADS", v),
            None => std::env::remove_var("RAYON_NUM_THREADS"),
        }
    }

    #[test]
    fn cargo_sin_jobs_en_entorno_recibe_dos() {
        let _candado = util::candado_env();
        let guardado = std::env::var("CARGO_BUILD_JOBS").ok();
        std::env::remove_var("CARGO_BUILD_JOBS");
        let cmd = comando_cargo(Path::new("/tmp"));
        let (puestos, origen) = util::hilos_hijo("CARGO_BUILD_JOBS");
        assert_eq!(valor_env(&cmd, "CARGO_BUILD_JOBS").as_deref(), Some("2"));
        assert_eq!((puestos.as_str(), origen), ("2", "por defecto"));
        match guardado {
            Some(v) => std::env::set_var("CARGO_BUILD_JOBS", v),
            None => std::env::remove_var("CARGO_BUILD_JOBS"),
        }
    }

    #[test]
    fn cargo_con_jobs_en_entorno_respeta_valor() {
        let _candado = util::candado_env();
        let guardado = std::env::var("CARGO_BUILD_JOBS").ok();
        std::env::set_var("CARGO_BUILD_JOBS", "6");
        let cmd = comando_cargo(Path::new("/tmp"));
        let (puestos, origen) = util::hilos_hijo("CARGO_BUILD_JOBS");
        assert_eq!(valor_env(&cmd, "CARGO_BUILD_JOBS").as_deref(), Some("6"));
        assert_eq!((puestos.as_str(), origen), ("6", "del entorno"));
        match guardado {
            Some(v) => std::env::set_var("CARGO_BUILD_JOBS", v),
            None => std::env::remove_var("CARGO_BUILD_JOBS"),
        }
    }
}
