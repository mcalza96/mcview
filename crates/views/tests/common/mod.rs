//! Helpers compartidos por los tests de `views` (T-RUST-19CM): una
//! sola definición por helper; cada test lo trae con
//! `mod common; use common::*;`.
#![allow(dead_code)]

use mcview_views::duplicates::DupSymbol;
use mcview_views::Graph;
use std::path::{Path, PathBuf};

pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Base de los temporales de test, fuera de cualquier proyecto: bajo el
/// arnés de relay `TMPDIR` cae dentro del worktree y un caso que espera
/// «sin git» encontraría el repositorio que lo contiene.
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

pub fn exact_floats(text: &str, key: &str) -> Vec<f64> {
    let pat = format!("\"{key}\": ");
    text.split(&pat)
        .skip(1)
        .map(|part| {
            let lit: String = part
                .chars()
                .take_while(|c| {
                    c.is_ascii_digit() || *c == '.' || *c == '-' || *c == 'e' || *c == '+'
                })
                .collect();
            lit.parse::<f64>()
                .unwrap_or_else(|e| panic!("float literal for {key}: {lit:?}: {e}"))
        })
        .collect()
}

pub fn sym(name: &str, file: &str) -> DupSymbol {
    DupSymbol {
        name: name.to_owned(),
        file: file.to_owned(),
        line: 1,
        kind: "function".to_owned(),
    }
}

pub fn graph() -> Graph {
    let path = repo_root().join("crates/facts/tests/golden/graph.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing golden {}: {e}", path.display()));
    let mut g: Graph =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("graph.json deserialize: {e}"));
    let weights = exact_floats(&text, "weight");
    assert_eq!(weights.len(), g.weights.len(), "weight literals vs weights");
    for (entry, w) in g.weights.iter_mut().zip(weights) {
        entry.weight = w;
    }
    let masses = exact_floats(&text, "mass");
    assert_eq!(masses.len(), g.pagerank.len(), "mass literals vs pagerank");
    for (entry, m) in g.pagerank.iter_mut().zip(masses) {
        entry.mass = m;
    }
    g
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
    let dir = temp_base().join(format!("mcview-views-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Dir(dir)
}
