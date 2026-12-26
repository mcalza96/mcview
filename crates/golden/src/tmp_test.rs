//! The one shared temp-dir guard for every crate's tests (T-RUST-19ES
//! rework): `fixture` hands out a `Dir` whose `Drop` removes the folder,
//! also when the test fails before finishing. With `MCVIEW_TEST_KEEP`
//! set and not `0` nothing is removed, so a failure can be inspected.
//! Each crate reaches it through its thin `common`/`tmp_test` shim,
//! which only adds the crate prefix to the folder name.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// A temp folder with a guard: dropping it removes the folder, also
/// when the test fails before finishing. With `MCVIEW_TEST_KEEP` set
/// and not `0` it is kept instead, to inspect a failure.
pub struct Dir(pub PathBuf);

impl Dir {
    pub fn path(&self) -> &Path {
        &self.0
    }

    /// An exclusive new folder under the temp base with `prefix` in its
    /// name (the gate's `TempDir::new` semantics): the counter plus
    /// `create_dir` rejecting an existing path mean two live folders
    /// never share a path, even from several threads at once.
    pub fn new(prefix: &str) -> Result<Dir, String> {
        static CONTADOR_TMP: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        for _ in 0..100 {
            let n = CONTADOR_TMP.fetch_add(1, Ordering::Relaxed);
            let ruta =
                temp_base().join(format!("{prefix}-{}-{nanos}-{n}", std::process::id()));
            match std::fs::create_dir(&ruta) {
                Ok(()) => return Ok(Dir(ruta)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("no se pudo crear {}: {e}", ruta.display())),
            }
        }
        Err("no se pudo crear un dir temporal exclusivo".to_owned())
    }
}

impl std::ops::Deref for Dir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for Dir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

/// ¿Se conservan los temporales de test? Sí cuando `MCVIEW_TEST_KEEP`
/// está puesta y no es `0` (vacía cuenta como no puesta).
pub fn conservar_temporales() -> bool {
    matches!(std::env::var("MCVIEW_TEST_KEEP"), Ok(v) if !v.is_empty() && v != "0")
}

impl Drop for Dir {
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
        let ruta = &self.0;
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

/// Base de los temporales de test, fuera de cualquier proyecto: bajo el
/// arnés de relay `TMPDIR` cae dentro del worktree y un caso que espera
/// «sin config» o «sin git» encontraría el proyecto que lo contiene.
pub fn temp_base() -> PathBuf {
    let base = std::env::temp_dir();
    let dentro_de_proyecto = base
        .ancestors()
        .any(|p| p.join("mcview.toml").is_file() || p.join(".git").exists());
    if cfg!(unix) && dentro_de_proyecto {
        PathBuf::from("/tmp")
    } else {
        base
    }
}

/// Una carpeta nueva en cada llamada (pid + secuencia dentro del
/// proceso), entregada con su guarda.
pub fn fixture(name: &str) -> Dir {
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = temp_base().join(format!("mcview-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Dir(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guarda_hijo() {
        // Hijo del padre de abajo (y, sin variables pedidas, prueba suelta):
        // al soltar la guarda la carpeta ya no está; con MCVIEW_TEST_KEEP=1
        // queda y se imprime su ruta para que el padre la borre.
        let dir = fixture("guarda-hijo");
        let ruta = dir.0.clone();
        drop(dir);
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
        cmd.args(["--exact", "tmp_test::tests::guarda_hijo", "--nocapture"])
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
        let ruta = PathBuf::from(linea.trim());
        assert!(ruta.is_dir(), "con MCVIEW_TEST_KEEP=1 queda: {}", ruta.display());
        std::fs::remove_dir_all(&ruta).expect("el padre limpia lo conservado");
    }
}
