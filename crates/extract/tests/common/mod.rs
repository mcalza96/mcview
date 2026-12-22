//! Helpers compartidos por los tests de `extract` (T-RUST-19CM): una
//! sola definición por helper; cada test lo trae con
//! `mod common; use common::*;`.
#![allow(dead_code)]

use mcview_extract::extract_typescript;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Ruta del binario `mcview-extract` bajo prueba: el harness deja los
/// ejecutables de test en `target/.../out/`, así que se sube hasta encontrarlo.
pub fn bin() -> PathBuf {
    let exe = std::env::current_exe().expect("test executable path");
    let mut dir: Option<&Path> = exe.parent();
    for _ in 0..8 {
        let Some(d) = dir else { break };
        let cand = d.join(format!("mcview-extract{}", std::env::consts::EXE_SUFFIX));
        if cand.is_file() {
            return cand;
        }
        dir = d.parent();
    }
    panic!("mcview-extract binary not found above {}", exe.display());
}

pub fn sites_named<'a>(
    facts: &'a mcview_facts::FileFacts,
    name: &str,
) -> Vec<&'a mcview_facts::RefSite> {
    facts.ref_sites.iter().filter(|r| r.name == name).collect()
}

pub fn hechos(src: &str) -> mcview_facts::FileFacts {
    extract_typescript(src).unwrap_or_else(|| panic!("no hubo hechos para el fixture"))
}

pub fn pasos(v: &Value, funcion: &str) -> Vec<Value> {
    let waits = v.get("waits").and_then(|w| w.as_array());
    assert!(waits.is_some(), "sin waits en {v}");
    let fila = waits.unwrap().iter().find(|w| w["name"] == funcion);
    assert!(fila.is_some(), "sin función {funcion} en {v}");
    fila.unwrap()["steps"].as_array().unwrap().clone()
}

/// Cuántas veces esta corrida tuvo que EXTRAER una fixture (fallo del pack
/// compartido). Lo lee el candado de T-RUST-19CY.
pub fn fixture_misses() -> usize {
    MISSES.load(Ordering::Relaxed)
}

static MISSES: AtomicUsize = AtomicUsize::new(0);

/// Raíz del pack de fixtures de la corrida (T-RUST-19CY): `target/tmp/
/// fixtures-<hash>`. El hash es el de la extractora, así que un cambio de
/// código no sirve hechos viejos (misma regla que la caché de producción).
fn fixtures_dir() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let target = std::env::var_os("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| repo_root().join("target"));
        let hash = &mcview_extract::cache::EXTRACTOR_CODE_HASH[..16];
        target.join("tmp").join(format!("fixtures-{hash}"))
    })
}

/// Ruta del pack de una fixture: la clave de la caché de producción ya
/// cubre contenido, ruta relativa y versión de la extractora.
pub fn fixture_pack(rel: &str, src: &str) -> PathBuf {
    fixtures_dir().join(format!(
        "{}.json",
        mcview_extract::cache::cache_key(src.as_bytes(), rel)
    ))
}

/// Hechos de una fixture analizada UNA sola vez por corrida (T-RUST-19CY):
/// la primera llamada extrae y publica el pack; las siguientes (de este u
/// otro proceso de test) lo leen. Devuelve lo mismo que `extract_for_path`.
pub fn hechos_una_vez(rel: &str, src: &str) -> mcview_facts::FileFacts {
    static MAPA: OnceLock<Mutex<HashMap<String, mcview_facts::FileFacts>>> = OnceLock::new();
    let clave = mcview_extract::cache::cache_key(src.as_bytes(), rel);
    let mapa = MAPA.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(hechos) = mapa.lock().unwrap().get(&clave) {
        return hechos.clone();
    }
    let ruta = fixture_pack(rel, src);
    let hechos = match std::fs::read(&ruta)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
    {
        Some(hechos) => hechos,
        None => {
            MISSES.fetch_add(1, Ordering::Relaxed);
            let hechos = mcview_extract::extract_for_path(rel, src)
                .unwrap_or_else(|| panic!("{rel}: el registro no dio hechos"));
            if let Some(dir) = ruta.parent() {
                std::fs::create_dir_all(dir).expect("crear el dir del pack");
            }
            let texto = serde_json::to_vec(&hechos).expect("los hechos serializan");
            let tmp = ruta.with_extension(format!(
                "json.tmp-{}-{}",
                std::process::id(),
                MISSES.load(Ordering::Relaxed)
            ));
            std::fs::write(&tmp, &texto).expect("escribir el pack temporal");
            std::fs::rename(&tmp, &ruta).expect("publicar el pack");
            hechos
        }
    };
    mapa.lock().unwrap().insert(clave, hechos.clone());
    hechos
}
