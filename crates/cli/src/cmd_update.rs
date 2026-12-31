//! `mcview update [--check] [--json]`: se actualiza a sí mismo desde la
//! última release publicada. Es el ÚNICO comando que usa la red (ni `--json`,
//! ni `--map`, ni el hook ni el MCP consultan versiones).
//!
//! - Descarga con el `curl` (o `wget`) del sistema: meter una pila TLS en el
//!   binario costaría varios MB y superficie propia, por un camino que solo
//!   corre cuando alguien pide actualizar. Lo mismo vale para descomprimir:
//!   el `tar` del sistema. Aquí solo se suma `sha2`, ya usado por el resto
//!   del binario.
//! - La base sale de `MCVIEW_RELEASE_BASE` (la misma variable que
//!   `scripts/install.sh`; ahí un espejo publica `LATEST`, en GitHub se sigue
//!   el redirect de `/releases/latest`) y el objetivo de `MCVIEW_TARGET`.
//! - Nunca deja al usuario sin binario: descarga y verificación completas en
//!   un temporal antes de tocar el `mcview` actual; el reemplazo es rename en
//!   el mismo directorio (en Windows, renombrar el actual y dejar el nuevo).
//! - Solo reemplaza un binario que puso el instalador: bajo el mismo prefijo
//!   (`<prefijo>/share/mcview-rust/installed-version.txt` con esta versión).
//!   Un binario de cargo, de un gestor de paquetes o un build local más nuevo
//!   que la release no se pisa: se dice de dónde viene y cómo actualizarlo.
//! - Al terminar refresca, con el binario nuevo, las copias de la skill que
//!   instaló y nadie modificó y renueva el plugin global de opencode si es
//!   de una versión publicada anterior (con respaldo), y nombra lo que queda
//!   por hacer (reiniciar los servidores MCP abiertos; copias tocadas a mano
//!   y un plugin de opencode modificado o ajeno, que no se toca).
//! - Si el binario ya es el de la última release (y lo puso el instalador),
//!   hace ese mismo refresco con lo que haya quedado atrasado: el binario pudo
//!   llegar por otro camino que no toca esas copias. `--check` nunca escribe.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

const REPO: &str = "mcalza96/mcview";
const BASE_DEFECTO: &str = "https://github.com/mcalza96/mcview/releases/download";
const SOPORTADOS: &str =
    "aarch64-apple-darwin aarch64-unknown-linux-musl x86_64-apple-darwin x86_64-unknown-linux-gnu x86_64-unknown-linux-musl x86_64-pc-windows-msvc";

const AYUDA: &str = "usage: mcview update [--check] [--json]\n\
     updates mcview itself to the latest release (the only command that uses the network)\n\
     and refreshes the skill copies and the opencode plugin it installed, also when the\n\
     installed release is already the latest; copies modified by hand are named, never overwritten;\n\
     --check only reports whether an update is available; --json prints one object.\n\
     Base URL: $MCVIEW_RELEASE_BASE (a mirror may publish LATEST there); target: $MCVIEW_TARGET.";

fn version_actual() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// `1.2.3` -> [1, 2, 3]; `v1.2` -> [1, 2]; lo que no es dígito ni `.` corta.
fn partes_version(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches('v').split('.').map(|p| {
        let digitos: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
        digitos.parse().unwrap_or(0)
    }).collect()
}

pub(crate) fn cmp_version(a: &str, b: &str) -> Ordering {
    let (pa, pb) = (partes_version(a), partes_version(b));
    for i in 0..pa.len().max(pb.len()) {
        let ord = pa.get(i).copied().unwrap_or(0).cmp(&pb.get(i).copied().unwrap_or(0));
        if ord != Ordering::Equal {
            return ord;
        }
    }
    Ordering::Equal
}

fn sha256_archivo(path: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("could not read {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn sha256_texto(texto: &str) -> Option<String> {
    let tok = texto.split_whitespace().next()?.to_ascii_lowercase();
    (tok.len() == 64 && tok.bytes().all(|b| b.is_ascii_hexdigit())).then_some(tok)
}

/// Descarga `url` (http/https con curl o wget del sistema; `file://` o ruta
/// local copiando), espejo de `fetch()` en `scripts/install.sh`.
fn fetch(url: &str, dest: &Path) -> Result<(), String> {
    if let Some(resto) = url.strip_prefix("file://") {
        let origen = resto.strip_prefix('/').map(|r| format!("/{r}")).unwrap_or_else(|| resto.to_owned());
        // file:///abs y file://rel: si la ruta absoluta no existe, la relativa.
        let origen = if Path::new(&origen).exists() {
            origen
        } else {
            resto.to_owned()
        };
        return std::fs::copy(&origen, dest)
            .map(|_| ())
            .map_err(|e| format!("could not copy {origen}: {e}"));
    }
    if url.starts_with("http://") || url.starts_with("https://") {
        let curl = Command::new("curl")
            .args(["-fsSL", "--retry", "2", "-o"])
            .arg(dest)
            .arg(url)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if let Ok(s) = curl {
            if s.success() {
                return Ok(());
            }
        } else {
            let wget = Command::new("wget")
                .args(["-q", "-O"])
                .arg(dest)
                .arg(url)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            if let Ok(s) = wget {
                if s.success() {
                    return Ok(());
                }
            } else {
                return Err("neither curl nor wget is available to download".to_owned());
            }
        }
        return Err(format!("could not download {url}"));
    }
    std::fs::copy(url, dest)
        .map(|_| ())
        .map_err(|e| format!("could not copy {url}: {e}"))
}

/// The tag in the last `Location:` header of `texto` (wget prints the
/// headers), as `latest_tag` in `scripts/install.sh` extracts it.
fn tag_desde_location(texto: &str) -> Option<String> {
    texto.lines().rev().find_map(|l| {
        let (clave, valor) = l.split_once(':')?;
        if !clave.trim().eq_ignore_ascii_case("location") {
            return None;
        }
        let tag = valor.trim().trim_end_matches('/').rsplit('/').next().unwrap_or("");
        let v = tag.trim_start_matches('v');
        (!v.is_empty() && v.bytes().next().map(|b| b.is_ascii_digit()) == Some(true))
            .then(|| v.to_owned())
    })
}

/// The last version: the mirror's `LATEST`, or the `/releases/latest`
/// redirect. Like `latest_tag` in `scripts/install.sh`: `curl` if there is
/// one, otherwise `wget` (whose headers are parsed); the probe body goes to
/// a file in `tmp`, because `/dev/null` is not a path on Windows.
fn ultima_version(base: &str, tmp: &Path) -> Result<String, String> {
    let latest = tmp.join("LATEST");
    if fetch(&format!("{base}/LATEST"), &latest).is_ok() {
        if let Ok(texto) = std::fs::read_to_string(&latest) {
            let v = texto.lines().next().unwrap_or("").trim().trim_start_matches('v');
            if !v.is_empty() && v.bytes().next().map(|b| b.is_ascii_digit()) == Some(true) {
                return Ok(v.to_owned());
            }
        }
    }
    if base.starts_with("http://") || base.starts_with("https://") {
        let pagina = base.strip_suffix("/download").unwrap_or(base);
        let destino = format!("{pagina}/latest");
        let sumidero = tmp.join("latest-probe.out");
        match Command::new("curl")
            .args(["-fsSL", "-o"])
            .arg(&sumidero)
            .args(["-w", "%{url_effective}", &destino])
            .output()
        {
            Ok(salida) if salida.status.success() => {
                let url = String::from_utf8_lossy(&salida.stdout);
                let tag = url.trim().trim_end_matches('/').rsplit('/').next().unwrap_or("");
                let v = tag.trim_start_matches('v');
                if !v.is_empty() && v.bytes().next().map(|b| b.is_ascii_digit()) == Some(true) {
                    return Ok(v.to_owned());
                }
            }
            Ok(_) => {}
            Err(_) => {
                if let Ok(salida) = Command::new("wget")
                    .args(["-S", "-O"])
                    .arg(&sumidero)
                    .arg(&destino)
                    .output()
                {
                    let cabeceras = format!(
                        "{}\n{}",
                        String::from_utf8_lossy(&salida.stdout),
                        String::from_utf8_lossy(&salida.stderr)
                    );
                    if let Some(v) = tag_desde_location(&cabeceras) {
                        return Ok(v);
                    }
                }
            }
        }
    }
    Err(format!(
        "could not find out the latest version (offline? neither curl nor wget worked). Base: {base}"
    ))
}

/// ¿El sistema bajo `raiz` usa musl como libc? Mismo criterio que
/// `linux_musl()` en `scripts/install.sh`: `libc.musl-*` es el nombre
/// propio de Alpine; otro sistema musl solo tiene el cargador
/// `ld-musl-*`, que también puede estar en uno con glibc (paquete `musl`
/// de Debian), así que ahí decide el cargador de glibc.
fn es_musl(raiz: &Path) -> bool {
    let hay = |prefijo: &str| {
        ["lib", "usr/lib"].iter().any(|dir| {
            std::fs::read_dir(raiz.join(dir)).is_ok_and(|entradas| {
                entradas
                    .flatten()
                    .any(|e| e.file_name().to_string_lossy().starts_with(prefijo))
            })
        })
    };
    hay("libc.musl-") || (!raiz.join("lib64/ld-linux-x86-64.so.2").exists() && hay("ld-musl-"))
}

/// El target publicado para este equipo. Misma tabla que
/// `detect_target()` en `scripts/install.sh` (un test falla si se
/// separan): musl midió más de 10 % más lento que glibc (T-ONB-15),
/// así que en x86_64 con glibc se conserva el binario gnu y el musl
/// queda para los sistemas musl y para ARM64 (sin gnu publicado).
fn objetivo_para(os: &str, arch: &str, musl: bool) -> Result<String, String> {
    match (os, arch) {
        ("linux", "x86_64") if musl => Ok("x86_64-unknown-linux-musl".to_owned()),
        ("linux", "x86_64") => Ok("x86_64-unknown-linux-gnu".to_owned()),
        ("linux", "aarch64" | "arm64") => Ok("aarch64-unknown-linux-musl".to_owned()),
        ("macos", "aarch64") => Ok("aarch64-apple-darwin".to_owned()),
        ("macos", "x86_64") => Ok("x86_64-apple-darwin".to_owned()),
        ("windows", "x86_64") => Ok("x86_64-pc-windows-msvc".to_owned()),
        (os, arch) => Err(format!(
            "no published binary for this system ({os}/{arch}). Published targets: {SOPORTADOS}"
        )),
    }
}

fn objetivo() -> Result<String, String> {
    if let Ok(t) = std::env::var("MCVIEW_TARGET") {
        if !t.trim().is_empty() {
            return Ok(t.trim().to_owned());
        }
    }
    objetivo_para(
        std::env::consts::OS,
        std::env::consts::ARCH,
        es_musl(Path::new("/")),
    )
}

struct Procedencia {
    propio: bool,
    estado: Option<PathBuf>,
    detalle: String,
}

/// ¿Este `mcview` lo puso el instalador desde una release? Vive en
/// `<prefijo>/bin`, y el estado anota esta versión **con un sha256 de
/// release** (64 hexadecimales) en `installed-sha.txt`. `install.sh
/// --from-source` también anota la versión, pero deja ahí el SHA de git
/// (40 hexadecimales) o `sin-git`: eso es un build desde el código y no se
/// pisa (un `installed-origin.txt` viejo de una release anterior no decide
/// nada). Sin eso, vino de cargo, de un gestor de paquetes o de un build.
fn procedencia(exe: &Path) -> Procedencia {
    let Some(bin_dir) = exe.parent() else {
        return Procedencia {
            propio: false,
            estado: None,
            detalle: "its path has no parent directory".to_owned(),
        };
    };
    if bin_dir.file_name().map(|n| n != "bin") == Some(true) {
        return Procedencia {
            propio: false,
            estado: None,
            detalle: format!(
                "it does not live in a `bin/` directory ({}), so no installer prefix applies",
                bin_dir.display()
            ),
        };
    }
    let Some(prefijo) = bin_dir.parent() else {
        return Procedencia {
            propio: false,
            estado: None,
            detalle: "its `bin/` directory has no prefix".to_owned(),
        };
    };
    let estado = prefijo.join("share").join("mcview-rust");
    let anotada = estado
        .join("installed-version.txt")
        .contents_first_line();
    let esperada = format!("mcview {}", version_actual());
    let sha_anotado = estado.join("installed-sha.txt").contents_first_line();
    let sha_release = sha_anotado.as_deref().and_then(sha256_texto);
    if anotada.as_deref() == Some(esperada.as_str()) && sha_release.is_some() {
        Procedencia {
            propio: true,
            estado: Some(estado.clone()),
            detalle: format!("installer state at {}", estado.display()),
        }
    } else if anotada.as_deref() == Some(esperada.as_str()) {
        Procedencia {
            propio: false,
            estado: Some(estado.clone()),
            detalle: format!(
                "it came from a source build (`install.sh --from-source` / `install.ps1 -FromSource`), \
                 not from a release: installed-sha.txt at {} says '{}', not a release sha256",
                estado.display(),
                sha_anotado.unwrap_or_else(|| "nothing".to_owned())
            ),
        }
    } else {
        Procedencia {
            propio: false,
            estado: Some(estado.clone()),
            detalle: format!(
                "no matching installer state at {} (installed-version.txt says '{}')",
                estado.display(),
                anotada.unwrap_or_else(|| "nothing".to_owned())
            ),
        }
    }
}

trait PrimeraLinea {
    fn contents_first_line(&self) -> Option<String>;
}
impl PrimeraLinea for PathBuf {
    fn contents_first_line(&self) -> Option<String> {
        std::fs::read_to_string(self)
            .ok()
            .map(|t| t.lines().next().unwrap_or("").trim().to_owned())
    }
}

/// Busca un archivo por nombre dentro de un árbol, en orden estable.
fn buscar_nombre(dir: &Path, nombre: &str) -> Option<PathBuf> {
    let mut encontrados: Vec<PathBuf> = Vec::new();
    fn rec(dir: &Path, nombre: &str, out: &mut Vec<PathBuf>) {
        let Ok(le) = std::fs::read_dir(dir) else { return };
        let mut entradas: Vec<PathBuf> = le.flatten().map(|e| e.path()).collect();
        entradas.sort();
        for p in entradas {
            if p.is_file() && p.file_name().map(|n| n == nombre) == Some(true) {
                out.push(p);
            } else if p.is_dir() {
                rec(&p, nombre, out);
            }
        }
    }
    rec(dir, nombre, &mut encontrados);
    encontrados.into_iter().next()
}

/// The system `tar` to extract with. On Windows that is
/// `%SystemRoot%\System32\tar.exe` when it exists: from Git Bash, plain
/// `tar` is GNU tar and cannot open `.zip` assets.
fn tar_programa() -> PathBuf {
    if cfg!(windows) {
        if let Ok(root) = std::env::var("SystemRoot") {
            let p = Path::new(&root).join("System32").join("tar.exe");
            if p.exists() {
                return p;
            }
        }
        let p = PathBuf::from(r"C:\Windows\System32\tar.exe");
        if p.exists() {
            return p;
        }
    }
    PathBuf::from("tar")
}

fn extraer(archivo: &Path, a: &Path) -> Result<(), String> {
    std::fs::create_dir_all(a).map_err(|e| format!("could not create {}: {e}", a.display()))?;
    let args: Vec<String> = if cfg!(windows) {
        vec!["-xf".to_owned()]
    } else {
        vec!["-xzf".to_owned()]
    };
    let s = Command::new(tar_programa())
        .args(&args)
        .arg(archivo)
        .args(["-C"])
        .arg(a)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|e| format!("no system `tar` available to extract: {e}"))?;
    if s.success() {
        Ok(())
    } else {
        Err(format!("could not extract {} (truncated download?)", archivo.display()))
    }
}

struct RetiroExtract {
    retirado: Option<PathBuf>,
    dejado: Option<String>,
}

/// Retira el `mcview-extract` de una versión anterior solo si consta, byte a
/// byte, que lo puso este instalador (origen y sha256 anotados, igual que en
/// `scripts/install.sh`); si no, lo deja y lo nombra.
fn retirar_extract(exe: &Path, estado: &Path, tmp: &Path) -> RetiroExtract {
    let nombre = if cfg!(windows) { "mcview-extract.exe" } else { "mcview-extract" };
    let Some(bin_dir) = exe.parent() else {
        return RetiroExtract { retirado: None, dejado: None };
    };
    let viejo = bin_dir.join(nombre);
    let meta = match std::fs::symlink_metadata(&viejo) {
        Ok(m) => m,
        Err(_) => return RetiroExtract { retirado: None, dejado: None },
    };
    let dejar = |razon: &str| RetiroExtract {
        retirado: None,
        dejado: Some(format!("{} ({razon})", viejo.display())),
    };
    // Como en install.sh: un symlink no se toca.
    if meta.file_type().is_symlink() {
        return dejar("it is a symlink; left untouched");
    }
    let (Some(origen), Some(sha_ok)) = (
        estado.join("installed-origin.txt").contents_first_line(),
        estado.join("installed-sha.txt").contents_first_line().and_then(|s| sha256_texto(&s)),
    ) else {
        return dejar("there is no record that this installer put it there; delete it by hand if it is mcview's");
    };
    let previo = tmp.join("previo");
    if std::fs::create_dir_all(&previo).is_err() {
        return dejar("could not verify it against the previous release");
    }
    let asset = previo.join("previo.tar.gz");
    let Ok(hash_viejo) = sha256_archivo(&viejo) else {
        return dejar("could not read it to verify it");
    };
    let verificado = fetch(&origen, &asset).is_ok()
        && sha256_archivo(&asset).map(|h| h == sha_ok) == Ok(true)
        && extraer(&asset, &previo.join("x")).is_ok()
        && buscar_nombre(&previo.join("x"), nombre)
            .and_then(|p| sha256_archivo(&p).ok())
            .map(|h| h == hash_viejo)
            == Some(true);
    if verificado {
        match std::fs::remove_file(&viejo) {
            Ok(()) => RetiroExtract { retirado: Some(viejo), dejado: None },
            Err(e) => dejar(&format!("the installer did put it there but it could not be deleted ({e}); delete it by hand")),
        }
    } else {
        dejar("there is no record that this installer put it there; delete it by hand if it is mcview's")
    }
}

struct Reemplazo {
    respaldo_sin_borrar: Option<PathBuf>,
}

/// Deja el binario nuevo en el lugar del actual, sin ventana sin binario:
/// copia a un temporal del mismo directorio y rename. En Windows un `.exe`
/// en uso no se sobrescribe: se renombra el actual, se deja el nuevo y solo
/// entonces se intenta borrar el respaldo (si no se puede, queda nombrado
/// para borrarlo a mano cuando el proceso suelte el archivo).
fn reemplazar(staged: &Path, exe: &Path) -> Result<Reemplazo, String> {
    let bin_dir = exe.parent().ok_or("the executable has no directory")?;
    let tmp = bin_dir.join(format!(".mcview.tmp.{}", std::process::id()));
    std::fs::copy(staged, &tmp).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("could not copy the new binary next to the current one: {e}")
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }
    if cfg!(windows) {
        let respaldo = PathBuf::from(format!("{}.old-{}", exe.display(), std::process::id()));
        std::fs::rename(exe, &respaldo).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("could not rename the current mcview (in use?): {e}")
        })?;
        if let Err(e) = std::fs::rename(&tmp, exe) {
            let _ = std::fs::rename(&respaldo, exe);
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("could not put the new binary in place: {e}"));
        }
        let sin_borrar = match std::fs::remove_file(&respaldo) {
            Ok(()) => None,
            Err(_) => Some(respaldo),
        };
        Ok(Reemplazo { respaldo_sin_borrar: sin_borrar })
    } else {
        std::fs::rename(&tmp, exe).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("could not replace {}: {e}", exe.display())
        })?;
        Ok(Reemplazo { respaldo_sin_borrar: None })
    }
}

/// Anota en `estado` lo que quedó instalado, como `scripts/install.sh`.
fn anotar_estado(estado: &Path, version: &str, sha: &str, url: &str) -> Result<(), String> {
    std::fs::create_dir_all(estado).map_err(|e| format!("{}: {e}", estado.display()))?;
    for (nombre, texto) in [
        ("installed-version.txt", format!("mcview {version}\n")),
        ("installed-sha.txt", format!("{sha}\n")),
        ("installed-origin.txt", format!("{url}\n")),
        ("installed-files.txt", "mcview\n".to_owned()),
    ] {
        let destino = estado.join(nombre);
        std::fs::write(&destino, texto).map_err(|e| format!("{}: {e}", destino.display()))?;
    }
    Ok(())
}

const REVISAR_A_MANO: &str =
    "skill copies: check them with `mcview skill --setup claude|codex|opencode|grok` \
     (a copy modified by hand needs --force)";

/// Tras reemplazar, el binario nuevo refresca las copias de la skill: su
/// contenido incrustado es el de la versión nueva, no el de quien corre.
fn refrescar_con_nuevo(exe: &Path) -> (Vec<String>, Vec<String>) {
    let manual = vec![REVISAR_A_MANO.to_owned()];
    let Ok(salida) = Command::new(exe)
        .args(["skill", "--refresh-installed", "--json"])
        .output()
    else {
        return (Vec::new(), manual);
    };
    if !salida.status.success() {
        return (Vec::new(), manual);
    }
    let texto = String::from_utf8_lossy(&salida.stdout);
    let Ok(valor) = serde_json::from_str::<Value>(&texto) else {
        return (Vec::new(), manual);
    };
    (
        crate::cmd_skill::valor_json(&valor["refreshed"]),
        crate::cmd_skill::valor_json(&valor["pending"]),
    )
}

/// El binario ya es el de la última release: refresca, con su propio
/// contenido, solo lo que quedó atrasado.
fn refrescar_atrasadas() -> (Vec<String>, Vec<String>) {
    let Some(home) = crate::cmd_skill::home_dir() else {
        return (Vec::new(), vec![REVISAR_A_MANO.to_owned()]);
    };
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let entorno = crate::cmd_skill::EntornoAgentes::desde_entorno();
    crate::cmd_skill::refrescar_atrasadas(&cwd, &home, &entorno)
}

fn decir_refrescadas(refrescadas: &[String]) {
    println!("skill copies and plugins refreshed:");
    for r in refrescadas {
        println!("  {r}");
    }
}

/// Prueba el binario descargado copiándolo junto al actual
/// (`<bin>/.mcview.tmp.<pid>`, como `stage_bin` en `install.sh`): el
/// temporal del sistema puede estar montado `noexec` y ahí no correría.
/// El temporal se borra siempre, también si la copia falla a medias.
fn probar_binario(staged: &Path, exe: &Path) -> Result<String, String> {
    let bin_dir = exe.parent().ok_or("the executable has no directory")?;
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let probe = bin_dir.join(format!(".mcview.tmp.{}{ext}", std::process::id()));
    let intento = (|| -> Result<String, String> {
        std::fs::copy(staged, &probe).map_err(|e| {
            format!("could not copy the new binary next to the current one to test it: {e}")
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&probe, std::fs::Permissions::from_mode(0o755));
        }
        let salida = Command::new(&probe)
            .arg("--version")
            .output()
            .map_err(|e| format!("the downloaded binary does not run on this system: {e}"))?;
        if !salida.status.success() {
            return Err("the downloaded binary does not run on this system".to_owned());
        }
        let v = String::from_utf8_lossy(&salida.stdout).trim().to_owned();
        if v.is_empty() || v.bytes().next().map(|b| b.is_ascii_digit()) != Some(true) {
            return Err("the downloaded binary does not run on this system".to_owned());
        }
        Ok(v)
    })();
    let _ = std::fs::remove_file(&probe);
    intento
}

struct TmpDir(PathBuf);
impl TmpDir {
    /// Crea un temporal propio sin pisar el de nadie: `create_dir` falla si
    /// el nombre ya existe y se prueba otro (pid + reloj + intento), con
    /// permisos 0700 en Unix. Nunca borra un directorio que no creó.
    fn crear() -> Result<TmpDir, String> {
        use std::time::{SystemTime, UNIX_EPOCH};
        for intento in 0..100 {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let p = std::env::temp_dir().join(format!(
                "mcview-update-{}-{nanos}-{intento}",
                std::process::id()
            ));
            match std::fs::create_dir(&p) {
                Ok(()) => {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        if std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o700)).is_err() {
                            let _ = std::fs::remove_dir(&p);
                            continue;
                        }
                    }
                    return Ok(TmpDir(p));
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("could not create {}: {e}", p.display())),
            }
        }
        Err("could not create a temporary directory".to_owned())
    }
}
impl Drop for TmpDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn como_actualizarlo() -> String {
    format!(
        "Update it the way it was installed:\n\
         - from a source checkout: scripts/install.sh --from-source (Windows: scripts\\install.ps1 -FromSource)\n\
         - with cargo or a package manager: re-run that same tool\n\
         - or install the release from scratch: curl -fsSL https://raw.githubusercontent.com/{REPO}/main/scripts/install.sh | sh"
    )
}

pub(crate) fn run(args: &[String]) -> i32 {
    let mut solo_comprobar = false;
    let mut json = false;
    for a in args {
        match a.as_str() {
            "--check" => solo_comprobar = true,
            "--json" => json = true,
            "-h" | "--help" => {
                println!("{AYUDA}");
                return 0;
            }
            otro => {
                if json {
                    println!("{}", json!({"status": "error", "error": format!("unrecognized arguments: {otro}")}));
                } else {
                    eprintln!("mcview update: unrecognized arguments: {otro}");
                    eprintln!("{AYUDA}");
                }
                return 2;
            }
        }
    }

    let actual = version_actual().to_owned();
    let exe = std::env::current_exe().unwrap_or_default();
    let base = std::env::var("MCVIEW_RELEASE_BASE")
        .ok()
        .filter(|b| !b.trim().is_empty())
        .unwrap_or_else(|| BASE_DEFECTO.to_owned());
    let base = base.trim_end_matches('/').to_owned();

    let error = |msg: String, extra: Value| -> i32 {
        if json {
            let mut v = json!({"status": "error", "current_version": actual, "error": msg});
            if let Value::Object(m) = &mut v {
                if let Value::Object(e) = extra {
                    m.extend(e);
                }
            }
            println!("{v}");
        } else {
            eprintln!("mcview update: {msg}");
        }
        1
    };

    let tmp = match TmpDir::crear() {
        Ok(t) => t,
        Err(e) => return error(e, json!({})),
    };
    let objetivo = match objetivo() {
        Ok(t) => t,
        Err(e) => return error(e, json!({})),
    };
    let ultima = match ultima_version(&base, &tmp.0) {
        Ok(v) => v,
        Err(e) => return error(e, json!({"latest_version": null})),
    };

    let prov = procedencia(&exe);
    let orden = cmp_version(&actual, &ultima);

    if orden == Ordering::Equal || orden == Ordering::Greater {
        let (estado, frase) = if orden == Ordering::Equal {
            (
                "up-to-date",
                format!("mcview {actual} is up to date (latest release {ultima})."),
            )
        } else {
            (
                "newer-than-release",
                format!(
                    "mcview {actual} is newer than the latest release {ultima}; nothing to do \
                     (a local build newer than the release is never downgraded)."
                ),
            )
        };
        // El binario puede estar al día y lo que instaló no: se refresca aquí
        // también. Un build local no lo hace: su contenido no es el publicado.
        let refresco = (orden == Ordering::Equal && !solo_comprobar && prov.propio)
            .then(refrescar_atrasadas);
        if json {
            let mut v = json!({
                "status": estado,
                "current_version": actual,
                "latest_version": ultima,
                "update_available": false,
                "check": solo_comprobar,
                "executable": exe.display().to_string(),
            });
            if let Some((refrescadas, pendientes)) = &refresco {
                v["skills_refreshed"] = json!(refrescadas);
                v["skills_pending"] = json!(pendientes);
            }
            println!("{v}");
        } else {
            println!("{frase}");
            if let Some((refrescadas, pendientes)) = &refresco {
                if !refrescadas.is_empty() {
                    decir_refrescadas(refrescadas);
                }
                for p in pendientes {
                    println!("not touched: {p}");
                }
            }
        }
        return 0;
    }

    // Hay versión nueva.
    if solo_comprobar {
        if json {
            println!(
                "{}",
                json!({
                    "status": "update-available",
                    "current_version": actual,
                    "latest_version": ultima,
                    "update_available": true,
                    "check": true,
                    "executable": exe.display().to_string(),
                    "installer_owned": prov.propio,
                })
            );
        } else {
            println!("mcview {actual}: update available (latest release {ultima}).");
            println!("run `mcview update` to install it.");
            if !prov.propio {
                println!(
                    "note: this binary was not put there by the installer ({}); \
                     `mcview update` will not replace it.",
                    prov.detalle
                );
            }
        }
        return 0;
    }

    if !prov.propio {
        let msg = format!(
            "{} was not put there by the installer ({}).\nIt will not be replaced.\n{}",
            exe.display(),
            prov.detalle,
            como_actualizarlo()
        );
        if json {
            println!(
                "{}",
                json!({
                    "status": "not-owned",
                    "current_version": actual,
                    "latest_version": ultima,
                    "update_available": true,
                    "check": false,
                    "executable": exe.display().to_string(),
                    "installer_owned": false,
                    "error": msg,
                })
            );
        } else {
            eprintln!("mcview update: {msg}");
        }
        return 1;
    }

    let estado_dir = prov.estado.clone().unwrap_or_default();
    let asset = if cfg!(windows) {
        format!("mcview-{ultima}-{objetivo}.zip")
    } else {
        format!("mcview-{ultima}-{objetivo}.tar.gz")
    };
    let url = format!("{base}/v{ultima}/{asset}");
    let descargado = tmp.0.join(&asset);
    if let Err(e) = fetch(&url, &descargado) {
        return error(
            format!("{e}\nthe previous mcview is intact. Does release {ultima} exist for {objetivo}?"),
            json!({"latest_version": ultima}),
        );
    }
    let sha_path = tmp.0.join(format!("{asset}.sha256"));
    if let Err(e) = fetch(&format!("{url}.sha256"), &sha_path) {
        return error(format!("{e}\nthe previous mcview is intact."), json!({"latest_version": ultima}));
    }
    let esperado = std::fs::read_to_string(&sha_path)
        .ok()
        .and_then(|t| sha256_texto(&t));
    let Some(esperado) = esperado else {
        return error(
            "the published sha256 file is not understood; the previous mcview is intact.".to_owned(),
            json!({"latest_version": ultima}),
        );
    };
    let actual_sha = match sha256_archivo(&descargado) {
        Ok(h) => h,
        Err(e) => return error(format!("{e}\nthe previous mcview is intact."), json!({"latest_version": ultima})),
    };
    if actual_sha != esperado {
        return error(
            format!(
                "sha256 mismatch for {asset}\n  expected: {esperado}\n  obtained: {actual_sha}\n\
                 the download arrived cut or corrupt. Nothing was installed: the previous mcview is intact."
            ),
            json!({"latest_version": ultima}),
        );
    }

    let extraido = tmp.0.join("x");
    if let Err(e) = extraer(&descargado, &extraido) {
        return error(format!("{e}\nnothing was installed: the previous mcview is intact."), json!({"latest_version": ultima}));
    }
    let nombre_bin = if cfg!(windows) { "mcview.exe" } else { "mcview" };
    let Some(staged) = buscar_nombre(&extraido, nombre_bin) else {
        return error(
            format!("{asset} does not contain the mcview binary. Nothing was installed."),
            json!({"latest_version": ultima}),
        );
    };
    // El binario nuevo tiene que correr y decir una versión antes de pisar;
    // se prueba junto al actual, no desde el temporal (puede ser `noexec`).
    let staged_version = match probar_binario(&staged, &exe) {
        Ok(v) => v,
        Err(e) => {
            return error(
                format!("{e}\nnothing was installed: the previous mcview is intact."),
                json!({"latest_version": ultima}),
            )
        }
    };

    let reemplazo = match reemplazar(&staged, &exe) {
        Ok(r) => r,
        Err(e) => {
            return error(
                format!("{e}\nthe previous mcview is intact."),
                json!({"latest_version": ultima}),
            )
        }
    };

    // Después de reemplazar y antes de reescribir el estado, como en
    // install.sh: si el reemplazo falla, el mcview-extract anterior (de la
    // versión que sigue instalada) no se ha tocado.
    let retiro = retirar_extract(&exe, &estado_dir, &tmp.0);

    // Anotar lo que quedó instalado, como hace el instalador.
    let anotado = anotar_estado(&estado_dir, &staged_version, &actual_sha, &url);

    let (refrescadas, pendientes) = refrescar_con_nuevo(&exe);

    let mut notas: Vec<String> = Vec::new();
    if let Err(e) = &anotado {
        notas.push(format!(
            "the install record could not be written ({e}): the next `mcview update` will not \
             recognize this binary; run the installer again to repair it"
        ));
    }
    if let Some(r) = &retiro.retirado {
        notas.push(format!("removed {}: mcview no longer ships it", r.display()));
    }
    if let Some(d) = &retiro.dejado {
        notas.push(format!("mcview-extract left as is: {d}"));
    }
    if let Some(b) = &reemplazo.respaldo_sin_borrar {
        notas.push(format!(
            "the previous binary could not be deleted yet ({}); delete it by hand once no mcview process uses it",
            b.display()
        ));
    }

    if json {
        println!(
            "{}",
            json!({
                "status": "updated",
                "current_version": actual,
                "latest_version": ultima,
                "update_available": true,
                "check": false,
                "executable": exe.display().to_string(),
                "installer_owned": true,
                "skills_refreshed": refrescadas,
                "skills_pending": pendientes,
                "mcp_restart_required": true,
                "notes": notas,
            })
        );
    } else {
        println!("mcview updated: {actual} -> {ultima} ({})", exe.display());
        if refrescadas.is_empty() {
            println!("skill copies and plugins refreshed: none");
        } else {
            decir_refrescadas(&refrescadas);
        }
        for n in &notas {
            println!("{n}");
        }
        println!("still to do:");
        println!("  - restart any open MCP servers: they still run the previous binary");
        for p in &pendientes {
            println!("  - not touched: {p}");
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparar_versiones() {
        assert_eq!(cmp_version("0.3.2", "0.3.2"), Ordering::Equal);
        assert_eq!(cmp_version("0.3.2", "0.3.3"), Ordering::Less);
        assert_eq!(cmp_version("9.9.9", "0.3.2"), Ordering::Greater);
        assert_eq!(cmp_version("v1.2", "1.2.0"), Ordering::Equal);
        assert_eq!(cmp_version("0.3.2", "0.3.10"), Ordering::Less);
    }

    #[test]
    fn objetivo_linux_segun_arquitectura_y_libc() {
        // La misma tabla que detect_target() en scripts/install.sh:
        // glibc x86_64 conserva gnu; musl x86_64 y todo ARM64 van a musl.
        assert_eq!(
            objetivo_para("linux", "x86_64", true).unwrap(),
            "x86_64-unknown-linux-musl"
        );
        assert_eq!(
            objetivo_para("linux", "x86_64", false).unwrap(),
            "x86_64-unknown-linux-gnu"
        );
        assert_eq!(
            objetivo_para("linux", "aarch64", false).unwrap(),
            "aarch64-unknown-linux-musl"
        );
        assert_eq!(
            objetivo_para("linux", "arm64", true).unwrap(),
            "aarch64-unknown-linux-musl"
        );
        assert_eq!(
            objetivo_para("macos", "aarch64", false).unwrap(),
            "aarch64-apple-darwin"
        );
        assert_eq!(
            objetivo_para("windows", "x86_64", false).unwrap(),
            "x86_64-pc-windows-msvc"
        );
        let err = objetivo_para("linux", "riscv64", false).unwrap_err();
        assert!(err.contains("x86_64-unknown-linux-musl"), "{err}");
        assert!(err.contains("aarch64-unknown-linux-musl"), "{err}");
    }

    #[test]
    fn es_musl_distingue_los_sistemas() {
        // (archivos presentes, ¿musl?): los mismos casos que el 6c de
        // scripts/tests/install_test.sh.
        let glibc = "lib64/ld-linux-x86-64.so.2";
        for (nombre, archivos, musl) in [
            ("alpine", vec!["lib/ld-musl-x86_64.so.1", "lib/libc.musl-x86_64.so.1"], true),
            ("alpine-gcompat", vec!["lib/libc.musl-x86_64.so.1", glibc], true),
            ("void-musl", vec!["usr/lib/ld-musl-x86_64.so.1"], true),
            ("debian", vec![glibc], false),
            ("debian-con-musl", vec!["lib/ld-musl-x86_64.so.1", glibc], false),
            ("vacio", vec![], false),
        ] {
            let raiz = crate::tmp_test::fixture(nombre);
            for a in archivos {
                let p = raiz.join(a);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(p, "").unwrap();
            }
            assert_eq!(es_musl(&raiz), musl, "{nombre}");
        }
    }

    #[test]
    fn sha256_publicado() {
        let bueno = "a".repeat(64);
        assert_eq!(sha256_texto(&format!("{bueno}  mcview.tar.gz\n")).as_deref(), Some(bueno.as_str()));
        assert_eq!(sha256_texto("xyz"), None);
        assert_eq!(sha256_texto(""), None);
        assert_eq!(sha256_texto(&"g".repeat(64)), None);
    }

    #[test]
    fn procedencia_exige_prefijo_del_instalador() {
        let base = crate::tmp_test::fixture("update-prov");
        let bin = base.join("bin");
        let estado = base.join("share").join("mcview-rust");
        std::fs::create_dir_all(&estado).unwrap();
        let exe = bin.join("mcview");
        // Sin estado anotado: no es del instalador.
        assert!(!procedencia(&exe).propio);
        std::fs::write(
            estado.join("installed-version.txt"),
            format!("mcview {}\n", version_actual()),
        )
        .unwrap();
        // Solo la versión anotada no basta: --from-source también la escribe.
        assert!(!procedencia(&exe).propio);
        // Desde el código: SHA de git (40) o `sin-git` en installed-sha.txt.
        for sha_origen in ["0123456789abcdef0123456789abcdef01234567", "sin-git"] {
            std::fs::write(estado.join("installed-sha.txt"), format!("{sha_origen}\n")).unwrap();
            let p = procedencia(&exe);
            assert!(!p.propio, "{sha_origen}");
            assert!(p.detalle.contains("source build"), "{}", p.detalle);
        }
        // Desde una release: sha256 de 64 hexadecimales.
        std::fs::write(estado.join("installed-sha.txt"), format!("{}\n", "a".repeat(64))).unwrap();
        assert!(procedencia(&exe).propio);
        // Fuera de un bin/, cargo manda: no es del instalador.
        assert!(!procedencia(&base.join("target").join("debug").join("mcview")).propio);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn tag_desde_location_usa_la_ultima_cabecera() {
        let texto = "HTTP/1.1 302 Found\r\n\
            location: https://github.com/mcalza96/mcview/releases/tag/v0.1.0\r\n\
            Location: https://github.com/mcalza96/mcview/releases/tag/v9.9.9\r\n";
        assert_eq!(tag_desde_location(texto).as_deref(), Some("9.9.9"));
        assert_eq!(tag_desde_location("sin cabeceras\n"), None);
        assert_eq!(tag_desde_location("Location: https://x/tag/latest\n"), None);
    }
}
