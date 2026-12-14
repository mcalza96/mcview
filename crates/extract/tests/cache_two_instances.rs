//! T-RUST-19E-retorno candado (b): dos `DiskCache` en un proceso comparten
//! el pack sin perder entradas.
//!
//! La instancia `a` es el lado "archivos" (lo que `collect`/driver
//! junta); la `b`, el lado "derivados" (lo que el `Index` guarda después).
//! Al cerrar el proceso ambas vuelcan; ninguna puede pisar a la otra.
//!
//! Solo superficie que existe en main (`DiskCache::new/get/put`,
//! `cache_key`, `cache_dir`) + sistema de archivos + `python3` para leer
//! el contrato en disco (gzip+marco binario, como `cache_compact.rs`). En
//! falla "no hay pack" (formato por archivo); en 19E-actual falla "falta
//! una clave" (el último drop pisa al otro); con el fix, verde.

use mcview_extract::cache::{cache_dir, cache_key, DiskCache};
use std::path::{Path, PathBuf};
use std::process::Command;

fn temp_root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mcview-cache-twoinst-{}-{tag}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).expect("temp root");
    dir
}

/// Claves dentro del pack, vía `python3` (gzip+JSON viven fuera del API de
/// la crate a propósito: el test fija el contrato en disco, no un helper).
fn pack_keys(root: &Path) -> Vec<String> {
    let out = Command::new("python3")
        .arg("-c")
        .arg("import gzip,json,struct,sys\ndata=open(sys.argv[1],'rb').read()\nraw=data\ntry:\n raw=gzip.decompress(data)\nexcept Exception:\n pass\nmagic=b'MCVPACK1'\nks=[]\nif raw[:8]==magic:\n n=struct.unpack('<I',raw[8:12])[0]\n p=12\n for _ in range(n):\n  kl=struct.unpack('<I',raw[p:p+4])[0]\n  p+=4\n  ks.append(raw[p:p+kl].decode())\n  p+=kl\n  vl=struct.unpack('<I',raw[p:p+4])[0]\n  p+=4\n  p+=vl\nelse:\n ks=list(json.loads(raw).keys())\nprint('\\n'.join(sorted(ks)))")
        .arg(cache_dir(root).join(mcview_extract::cache::PACK_NAME))
        .output()
        .expect("run python3");
    assert!(
        out.status.success(),
        "el pack debe descomprimir y parsear como objeto JSON: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    if text.trim().is_empty() {
        Vec::new()
    } else {
        text.lines().map(|l| l.to_owned()).collect()
    }
}

#[test]
fn two_instances_share_the_pack_without_losing_entries() {
    let root = temp_root("share");
    let a = DiskCache::new(&root);
    let b = DiskCache::new(&root);
    let k1 = cache_key(b"alpha", "src/a.rs");
    let k2 = cache_key(b"beta", "src/b.rs");
    // `a` junta archivos, `b` guarda su parte; cierran en este orden.
    a.put(&k1, "{\"a\":1}");
    b.put(&k2, "{\"b\":2}");
    drop(a);
    drop(b);

    let pack = cache_dir(&root).join(mcview_extract::cache::PACK_NAME);
    assert!(pack.is_file(), "dos instancias que escriben dejan un pack");
    let keys = pack_keys(&root);
    assert!(
        keys.contains(&k1),
        "k1 sobrevive al volcado de la otra instancia: {keys:?}"
    );
    assert!(
        keys.contains(&k2),
        "k2 sobrevive al volcado de la otra instancia: {keys:?}"
    );
    // Y una instancia fresca sirve ambas (un miss re-extrae: misma salida,
    // pero el pack no debe perder lo persistido).
    let c = DiskCache::new(&root);
    assert_eq!(c.get(&k1).as_deref(), Some("{\"a\":1}"));
    assert_eq!(c.get(&k2).as_deref(), Some("{\"b\":2}"));
    let _ = std::fs::remove_dir_all(&root);
}
