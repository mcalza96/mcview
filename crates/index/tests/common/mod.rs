//! Corre el índice en un proceso hijo, para los tests que necesitan otro
//! entorno (`MCVIEW_EXTRACT_NO_CACHE`, `RAYON_NUM_THREADS`), una corrida
//! tibia de verdad (otro proceso) o leer el stderr. El hijo es el mismo
//! ejecutable de test, filtrado a [`proceso_hijo`].
#![allow(dead_code)]

use mcview_extract::facts_json;
use mcview_index::Index;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const CONFIG_ENV: &str = "MCVIEW_TEST_CONFIG";
const SALIDA_ENV: &str = "MCVIEW_TEST_SALIDA";

/// No es una comprobación: sin las variables de [`hechos_y_avisos`] no hace
/// nada.
#[test]
fn proceso_hijo() {
    let (Ok(config), Ok(salida)) = (std::env::var(CONFIG_ENV), std::env::var(SALIDA_ENV)) else {
        return;
    };
    let idx = Index::open(Path::new(&config)).expect("index opens");
    let map: BTreeMap<&String, serde_json::Value> =
        idx.facts().iter().map(|(rel, f)| (rel, facts_json(f))).collect();
    let text = serde_json::to_string_pretty(&map).expect("facts serialize");
    std::fs::write(salida, text).expect("write facts");
}

/// Los hechos por archivo que deja `Index::open` sobre `root/mcview.toml`
/// (JSON `ruta → hechos`) y el stderr de esa corrida.
pub fn hechos_y_avisos(root: &Path, envs: &[(&str, &str)]) -> (Vec<u8>, String) {
    // Fuera de `root`: un archivo suelto ahí cambiaría el árbol medido.
    let salida = root.with_extension("facts.json");
    let out = Command::new(std::env::current_exe().expect("test executable path"))
        .args(["--exact", "common::proceso_hijo", "--nocapture"])
        .env_remove("MCVIEW_EXTRACT_NO_CACHE")
        .env(CONFIG_ENV, root.join("mcview.toml"))
        .env(SALIDA_ENV, &salida)
        .envs(envs.iter().copied())
        .output()
        .expect("run the child test");
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(0), "the index run fails: {err}");
    let facts = std::fs::read(&salida).expect("the child wrote its facts");
    let _ = std::fs::remove_file(&salida);
    (facts, err)
}

/// Carpeta temporal de test con guarda: al caer la guarda la carpeta se
/// borra, también si la prueba falla antes. Con `MCVIEW_TEST_KEEP`
/// puesta y distinta de `0` no se borra: sirve para mirar una falla.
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

/// Una carpeta nueva en cada llamada (pid + secuencia dentro del
/// proceso), entregada con su guarda.
pub fn fixture(name: &str) -> Dir {
    static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mcview-index-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Dir(dir)
}
