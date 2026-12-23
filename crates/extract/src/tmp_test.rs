//! Ayudante único de temporales para los tests de `src` de esta crate
//! (T-RUST-19ES): la carpeta nace con guarda y se borra al caer, también
//! si la prueba falla. Con `MCVIEW_TEST_KEEP` puesta y distinta de `0`
//! no se borra: sirve para mirar una falla.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

pub struct Dir(pub PathBuf);

impl Dir {
    pub fn path(&self) -> &Path {
        &self.0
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

/// Una carpeta nueva en cada llamada (pid + secuencia), con su guarda.
pub fn fixture(name: &str) -> Dir {
    static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("mcview-extract-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Dir(dir)
}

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
    cmd.args(["--exact", "tmp_test::guarda_hijo", "--nocapture"])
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
