//! Candados (g) de T-RUST-19AR retorno (M-778): una entrada de
//! `plugin_entrypoints` que no coincide con ninguna función de nivel de
//! módulo (`ruta:NOMBRE` o un nombre inexistente) avisa por stderr en
//! `--status`, como el aviso de raíces del 19AA, sin tocar el stdout.
//!
//! - Nombre inexistente ⇒ avisa en stderr, exit 0, stdout JSON intacto.
//! - Entrada `ruta:NOMBRE` ⇒ avisa igual y no cambia nada (mismo DEAD que
//!   sin la clave).
//! - Nombre válido ⇒ no avisa y el punto de carga vive.

mod common;
use common::*;
use std::fs;
use std::path::PathBuf;


fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-cli-19ar-g-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

const ENCHUFE: &str = "import host\nclass P(host.Base):\n    def init(self):\n        return 1\ndef PLUGIN_ENTRY():\n    return P()\n";

fn toml_con(puntos: Option<&str>) -> String {
    let clave = puntos
        .map(|p| format!("\nplugin_entrypoints = [{p}]\n"))
        .unwrap_or_default();
    format!(
        "[project]\nname = \"demo\"\nroot = \".\"\n\n\
         [roots]\ndirs = [\"paq/enchufe.py\"]\nproduct_dirs = [\"paq/enchufe.py\"]{clave}"
    )
}

const AVISO: &str = "no coincide con ninguna función de nivel de módulo";

#[test]
fn nombre_inexistente_avisa_y_stdout_queda_intacto() {
    let dir = fixture("inexistente");
    write(&dir, "paq/enchufe.py", ENCHUFE);
    write(&dir, "mcview.toml", &toml_con(Some("\"NO_EXISTE\"")));
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "sale 0: {out} {err}");
    assert!(
        err.contains("plugin_entrypoints: NO_EXISTE no coincide con ninguna función de nivel de módulo"),
        "el aviso por stderr: {err:?}"
    );
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout sigue siendo JSON");
    assert!(v.is_array(), "stdout es el array de siempre: {out}");
    assert!(!out.contains(AVISO), "el aviso no contamina stdout: {out}");
}

#[test]
fn ruta_nombre_avisa_y_no_cambia_nada() {
    let dir = fixture("ruta-nombre");
    write(&dir, "paq/enchufe.py", ENCHUFE);
    write(&dir, "mcview.toml", &toml_con(Some("\"paq/enchufe.py:PLUGIN_ENTRY\"")));
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "sale 0: {out} {err}");
    assert!(
        err.contains(
            "plugin_entrypoints: paq/enchufe.py:PLUGIN_ENTRY no coincide con ninguna función de nivel de módulo"
        ),
        "el aviso por stderr: {err:?}"
    );
    let con_clave: serde_json::Value = serde_json::from_str(&out).expect("stdout JSON");
    write(&dir, "mcview.toml", &toml_con(None));
    let (code, out_sin, err_sin) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "sale 0: {out_sin} {err_sin}");
    assert!(
        !err_sin.contains(AVISO),
        "sin la clave no hay aviso: {err_sin:?}"
    );
    let sin_clave: serde_json::Value = serde_json::from_str(&out_sin).expect("stdout JSON");
    assert_eq!(
        con_clave, sin_clave,
        "la entrada ruta:NOMBRE no cambia nada más"
    );
}

#[test]
fn nombre_valido_no_avisa_y_el_punto_de_carga_vive() {
    let dir = fixture("valido");
    write(&dir, "paq/enchufe.py", ENCHUFE);
    write(&dir, "mcview.toml", &toml_con(Some("\"PLUGIN_ENTRY\"")));
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "sale 0: {out} {err}");
    assert!(!err.contains(AVISO), "el nombre válido no avisa: {err:?}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout JSON");
    let muertos: Vec<&str> = v
        .as_array()
        .expect("array")
        .iter()
        .filter_map(|r| r.get("name").and_then(|n| n.as_str()))
        .collect();
    assert!(
        !muertos.contains(&"PLUGIN_ENTRY"),
        "el punto de carga vive: {muertos:?}"
    );
}
