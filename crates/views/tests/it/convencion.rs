//! Candado de T-RUST-19ET: las pruebas de `views` se enlazan en un solo
//! programa (`tests/it/`); un `.rs` suelto en `tests/` volvería a crear
//! un programa aparte, con sus dependencias repetidas. Si aparece uno,
//! va adentro de `it/` como módulo declarado en `it/main.rs`.

use std::path::Path;

#[test]
fn ningun_rs_suelto_en_tests() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut sueltos: Vec<String> = Vec::new();
    for entrada in std::fs::read_dir(&dir).expect("leer crates/views/tests") {
        let entrada = entrada.expect("entrada de crates/views/tests");
        let ruta = entrada.path();
        if ruta.extension().is_some_and(|e| e == "rs") {
            sueltos.push(entrada.file_name().to_string_lossy().into_owned());
        }
    }
    sueltos.sort();
    assert!(
        sueltos.is_empty(),
        "hay .rs sueltos en crates/views/tests/ (deben vivir en tests/it/ \
         como módulos de it/main.rs): {sueltos:?}"
    );
}
