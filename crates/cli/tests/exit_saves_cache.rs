//! T-OPT-10: la salida común del CLI guarda la caché de forma explícita
//! antes de terminar sin destructores. Sin eso, el blob derivado que la
//! corrida calculó no llegaría al pack y el siguiente comando lo reharía.
//!
//! El candado mira el pack en disco: las claves viajan como texto en el
//! marco, así que `index-v` (el prefijo del blob derivado) es observable
//! sin abrir la caché desde el test.

mod common;
use common::*;

#[test]
fn la_salida_comun_deja_el_blob_derivado_en_el_pack() {
    let dir = fixture("opt10-salida");
    write(&dir, "mcview.toml", "language = \"python\"\n");
    write(
        &dir,
        "app/a.py",
        "from app.b import b\n\ndef a():\n    return b()\n",
    );
    write(&dir, "app/b.py", "def b():\n    return 1\n");
    let out = std::process::Command::new(bin())
        .arg("--json")
        .current_dir(&dir)
        .env_remove("MCVIEW_EXTRACT_NO_CACHE")
        .output()
        .expect("mcview runs");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let pack = dir.join(".mcview").join("cache").join("pack.frm");
    let bytes = std::fs::read(&pack).expect("la corrida escribió el pack");
    assert!(
        bytes.windows(b"index-v".len()).any(|w| w == b"index-v"),
        "el blob derivado no quedó en el pack: la salida no guardó la caché"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
