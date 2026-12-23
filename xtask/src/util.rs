//! Shared plumbing for the gate checks: git index reads and temp dirs.
//! Everything resolves the file set from `git ls-files`
//! (the index, not the live tree), as the Python checks did.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

/// `git ls-files -z [-- <pattern>]` in `root`; paths as listed by git.
pub fn ls_files(root: &Path, pattern: Option<&str>) -> Result<Vec<String>, String> {
    let mut cmd = Command::new("git");
    cmd.arg("ls-files").arg("-z");
    if let Some(p) = pattern {
        cmd.arg("--").arg(p);
    }
    let out = cmd
        .current_dir(root)
        .output()
        .map_err(|e| format!("`git ls-files` falló en {}: {e}", root.display()))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        let detalle = format!("{err}{stdout}").trim().to_owned();
        let detalle = if !err.is_empty() {
            err.trim().to_owned()
        } else {
            detalle
        };
        return Err(format!(
            "`git ls-files` falló en {}: {detalle}",
            root.display()
        ));
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    Ok(text.split('\0').filter(|s| !s.is_empty()).map(str::to_owned).collect())
}

/// Run a git command in `root`, erroring with the Python checks' wording.
pub fn git_run(root: &Path, args: &[&str]) -> Result<(), String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|e| format!("`git {}` falló: {e}", args.join(" ")))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        return Err(format!("`git {}` falló: {}", args.join(" "), err.trim()));
    }
    Ok(())
}

static CONTADOR_TMP: AtomicU64 = AtomicU64::new(0);

/// Crea una carpeta nueva bajo el dir temporal del sistema y devuelve su
/// ruta; quien llama la borra. El contador la distingue dentro del proceso
/// (la hora no basta: dos hilos pueden leer la misma) y `create_dir`
/// rechaza una que ya exista, así que nunca se comparte.
pub fn dir_temporal(prefijo: &str) -> Result<PathBuf, String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    for _ in 0..100 {
        let n = CONTADOR_TMP.fetch_add(1, Ordering::Relaxed);
        let ruta =
            std::env::temp_dir().join(format!("{prefijo}-{}-{nanos}-{n}", std::process::id()));
        match std::fs::create_dir(&ruta) {
            Ok(()) => return Ok(ruta),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("no se pudo crear {}: {e}", ruta.display())),
        }
    }
    Err("no se pudo crear un dir temporal exclusivo".to_owned())
}

/// A disposable directory under the system temp dir, removed on drop.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(prefix: &str) -> Result<TempDir, String> {
        dir_temporal(prefix).map(|path| TempDir { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// ¿Se conservan los temporales? Sí con `MCVIEW_TEST_KEEP` puesta y
/// distinta de `0`: sirve para mirar una falla (también fuera de tests).
pub fn conservar_temporales() -> bool {
    matches!(std::env::var("MCVIEW_TEST_KEEP"), Ok(v) if !v.is_empty() && v != "0")
}

impl Drop for TempDir {
    fn drop(&mut self) {
        if conservar_temporales() {
            return;
        }
        // El hook puede dejar un `mcview --reindex` desacoplado: si hay
        // un sello de refresco reciente, ese hijo puede recrear la
        // carpeta al guardar, así que se borra cada reaparición hasta
        // que no vuelva. En Windows un archivo abierto hace fallar el
        // primer borrado: reintentar también cubre eso, y ningún error
        // de borrado se propaga.
        let ruta = &self.path;
        let fresco = std::fs::metadata(ruta.join(".mcview/hooks/refresh.stamp"))
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < 10));
        let _ = std::fs::remove_dir_all(ruta);
        if fresco {
            let mut quieto = 0;
            for _ in 0..200 {
                std::thread::sleep(std::time::Duration::from_millis(25));
                if ruta.exists() {
                    let _ = std::fs::remove_dir_all(ruta);
                    quieto = 0;
                } else {
                    quieto += 1;
                    if quieto >= 40 {
                        break;
                    }
                }
            }
        }
    }
}

/// Process exit code the way Python's `subprocess.returncode` reports it
/// (negative signal number when the child dies by signal, on unix).
pub fn exit_code(status: std::process::ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return -sig;
        }
    }
    -1
}

/// Paralelismo por defecto para los procesos hijos (T-RUST-19AT): la
/// máquina es compartida con gates y devs, así que el arnés limita los
/// hilos salvo que el entorno traiga un valor explícito.
pub const HILOS_DEFECTO: &str = "2";

/// Valor efectivo de la variable `nombre` para un proceso hijo: el del
/// entorno si trae uno no vacío, si no el defecto. Devuelve también el
/// origen para el resumen (`del entorno` o `por defecto`). Vale para
/// cualquier variable de hilos/puestos, sin nombres atados a un repo.
pub fn hilos_hijo(nombre: &str) -> (String, &'static str) {
    match std::env::var(nombre).ok().filter(|v| !v.is_empty()) {
        Some(v) => (v, "del entorno"),
        None => (HILOS_DEFECTO.to_owned(), "por defecto"),
    }
}

/// Fija en `cmd` el valor efectivo de la variable `nombre` (el explícito
/// manda, si no el defecto), para que el hijo siempre lo reciba.
pub fn aplica_hilos(cmd: &mut Command, nombre: &str) {
    let (valor, _) = hilos_hijo(nombre);
    cmd.env(nombre, valor);
}

#[cfg(test)]
static CANDADO_ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Candado compartido para los tests que mutan variables de entorno
/// (el entorno es global al proceso y los tests corren en hilos).
#[cfg(test)]
pub fn candado_env() -> std::sync::MutexGuard<'static, ()> {
    CANDADO_ENV.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Candado (T-RUST-19DZ): muchas `TempDir` con el mismo prefijo, creadas
    /// desde varios hilos y vivas a la vez, nunca comparten carpeta. El
    /// reloj no basta para distinguirlas: en macOS avanza de a microsegundos.
    #[test]
    fn temp_dir_con_el_mismo_prefijo_nunca_comparte_carpeta() {
        const HILOS: usize = 8;
        const POR_HILO: usize = 50;
        let salida = std::sync::Barrier::new(HILOS);
        let vivas: Vec<TempDir> = std::thread::scope(|s| {
            let hilos: Vec<_> = (0..HILOS)
                .map(|_| {
                    s.spawn(|| {
                        salida.wait();
                        (0..POR_HILO)
                            .map(|_| TempDir::new("mcview-tempdir-unico").expect("tempdir"))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            hilos.into_iter().flat_map(|h| h.join().expect("hilo")).collect()
        });
        let rutas: std::collections::BTreeSet<&Path> = vivas.iter().map(TempDir::path).collect();
        assert_eq!(rutas.len(), HILOS * POR_HILO, "hay carpetas compartidas");
        assert!(rutas.iter().all(|r| r.is_dir()));
    }

    #[test]
    fn guarda_hijo() {
        let td = TempDir::new("guarda-hijo").expect("tempdir");
        let ruta = td.path().to_path_buf();
        drop(td);
        if conservar_temporales() {
            assert!(ruta.is_dir(), "con keep la carpeta queda: {}", ruta.display());
            println!("GUARDA-QUEDO {}", ruta.display());
        } else {
            assert!(!ruta.exists(), "la guarda borra al caer: {}", ruta.display());
            println!("GUARDA-BORRADA");
        }
    }

    fn corre_hijo(keep: bool) -> String {
        let exe = std::env::current_exe().expect("test exe");
        let mut cmd = std::process::Command::new(exe);
        cmd.args(["--exact", "util::tests::guarda_hijo", "--nocapture"])
            .env_remove("MCVIEW_TEST_KEEP");
        if keep {
            cmd.env("MCVIEW_TEST_KEEP", "1");
        }
        let out = cmd.output().expect("hijo corre");
        assert!(
            out.status.success(),
            "hijo: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[test]
    fn guarda_borra_y_respeta_keep() {
        let sin = corre_hijo(false);
        assert!(sin.contains("GUARDA-BORRADA"), "{sin}");
        let con = corre_hijo(true);
        let linea = con
            .lines()
            .find_map(|l| l.strip_prefix("GUARDA-QUEDO "))
            .expect("el hijo con keep imprime la ruta");
        let ruta = std::path::PathBuf::from(linea.trim());
        assert!(ruta.is_dir(), "con MCVIEW_TEST_KEEP=1 queda: {}", ruta.display());
        std::fs::remove_dir_all(&ruta).expect("el padre limpia lo conservado");
    }
}
