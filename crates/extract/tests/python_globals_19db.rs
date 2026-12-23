//! Candados T-RUST-19DB (nivel extractor): `globals()["nombre"]` y
//! `globals().get("nombre"...)` con literal de texto cuentan como referencia
//! al símbolo de nivel de módulo de ese nombre en el mismo archivo. Una
//! clave no literal, otro diccionario y un `globals` propio no cuentan.
//! Nombres inventados para este fixture.

mod common;
use common::*;

use mcview_extract::extract_python;

const CON_SUBSCRIPT: &str =
    "def ayuda_dinamica():\n    return 1\n\n\ndef main():\n    return globals()[\"ayuda_dinamica\"]()\n";

#[test]
fn subscript_con_literal_cuenta_como_referencia() {
    let facts = extract_python(CON_SUBSCRIPT);
    let sitios = sites_named(&facts, "ayuda_dinamica");
    assert_eq!(sitios.len(), 1, "sitios: {sitios:?}");
    assert_eq!(sitios[0].line, 6);
    assert_eq!(sitios[0].fuerza, 1.0);
    assert!(sitios[0].lexico);
    assert_eq!(sitios[0].path, mcview_facts::PY_GLOBALS_REF_PATH);
}

#[test]
fn get_con_literal_cuenta_como_referencia() {
    let facts = extract_python(
        "def ayuda_dinamica():\n    return 1\n\n\ndef main():\n    return globals().get(\"ayuda_dinamica\")()\n",
    );
    let sitios = sites_named(&facts, "ayuda_dinamica");
    assert_eq!(sitios.len(), 1, "sitios: {sitios:?}");
    assert_eq!(sitios[0].line, 6);

    let facts = extract_python(
        "def ayuda_dinamica():\n    return 1\n\n\ndef main():\n    return globals().get(\"ayuda_dinamica\", lambda: 0)()\n",
    );
    assert_eq!(sites_named(&facts, "ayuda_dinamica").len(), 1);
}

#[test]
fn a_nivel_de_modulo_tambien_cuenta() {
    let facts = extract_python(
        "def ayuda_dinamica():\n    return 1\n\n\nresultado = globals()[\"ayuda_dinamica\"]()\n",
    );
    let sitios = sites_named(&facts, "ayuda_dinamica");
    assert_eq!(sitios.len(), 1, "sitios: {sitios:?}");
    assert_eq!(sitios[0].line, 5);
}

#[test]
fn clave_no_literal_no_cuenta() {
    for src in [
        // Variable.
        "def ayuda_dinamica():\n    return 1\n\n\ndef main(n):\n    return globals()[n]()\n",
        // Concatenación con `+`.
        "def ayuda_dinamica():\n    return 1\n\n\ndef main(n):\n    return globals()[\"ayuda_\" + n]()\n",
        // f-string.
        "def ayuda_dinamica():\n    return 1\n\n\ndef main(n):\n    return globals()[f\"{n}\"]()\n",
        // get con variable.
        "def ayuda_dinamica():\n    return 1\n\n\ndef main(n):\n    return globals().get(n)()\n",
    ] {
        let facts = extract_python(src);
        assert!(
            sites_named(&facts, "ayuda_dinamica").is_empty(),
            "sin sitio para {src:?}: {:?}",
            facts.ref_sites
        );
    }
}

#[test]
fn otro_diccionario_no_cuenta() {
    let facts = extract_python(
        "def ayuda_dinamica():\n    return 1\n\n\ndef main(tabla):\n    return tabla[\"ayuda_dinamica\"]()\n",
    );
    assert!(sites_named(&facts, "ayuda_dinamica").is_empty());

    let facts = extract_python(
        "def ayuda_dinamica():\n    return 1\n\n\ndef main(tabla):\n    return tabla.get(\"ayuda_dinamica\")()\n",
    );
    assert!(sites_named(&facts, "ayuda_dinamica").is_empty());
}

#[test]
fn globals_propio_no_cuenta() {
    let facts = extract_python(
        "def globals():\n    return {}\n\n\ndef ayuda_dinamica():\n    return 1\n\n\ndef main():\n    return globals()[\"ayuda_dinamica\"]()\n",
    );
    assert!(sites_named(&facts, "ayuda_dinamica").is_empty());
}

#[test]
fn nombre_sin_definicion_de_modulo_no_cuenta() {
    // No definida en el archivo.
    let facts = extract_python("def main():\n    return globals()[\"ayuda_dinamica\"]()\n");
    assert!(sites_named(&facts, "ayuda_dinamica").is_empty());

    // Definida solo anidada en otra función: no es símbolo de módulo.
    let facts = extract_python(
        "def envoltura():\n    def ayuda_dinamica():\n        return 1\n    return 1\n\n\ndef main():\n    return globals()[\"ayuda_dinamica\"]()\n",
    );
    assert!(sites_named(&facts, "ayuda_dinamica").is_empty());
}

#[test]
fn asignacion_local_globals_sombrea() {
    let facts = extract_python(
        "def ayuda_dinamica():\n    return 1\n\n\ndef main():\n    globals = {}\n    return globals()[\"ayuda_dinamica\"]()\n",
    );
    assert!(sites_named(&facts, "ayuda_dinamica").is_empty());
}

#[test]
fn parametro_globals_sombrea() {
    let facts = extract_python(
        "def ayuda_dinamica():\n    return 1\n\n\ndef main(globals):\n    return globals()[\"ayuda_dinamica\"]()\n",
    );
    assert!(sites_named(&facts, "ayuda_dinamica").is_empty());
}
