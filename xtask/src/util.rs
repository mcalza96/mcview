//! Shared plumbing for the gate checks: git index reads and temp dirs.
//! Everything resolves the file set from `git ls-files`
//! (the index, not the live tree), as the Python checks did.

use std::path::Path;
use std::process::Command;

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

/// La guarda de temporales vive una sola vez en `mcview_golden::tmp_test`
/// (T-RUST-19ES rework ronda 2): este `TempDir` solo la envuelve con la
/// API de siempre (`new` exclusivo + `path`); al caer, cae la guarda
/// interna y borra.
pub use mcview_golden::tmp_test::conservar_temporales;

pub struct TempDir {
    inner: mcview_golden::tmp_test::Dir,
}

impl TempDir {
    pub fn new(prefix: &str) -> Result<TempDir, String> {
        mcview_golden::tmp_test::Dir::new(prefix).map(|inner| TempDir { inner })
    }

    pub fn path(&self) -> &Path {
        self.inner.path()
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

}
