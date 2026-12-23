//! Candados T-RUST-19DB (nivel grafo): `globals()["f"]` y
//! `globals().get("f")` con literal de texto reviven a `f` de nivel de
//! módulo del mismo archivo; un homónimo en otro archivo, otro diccionario,
//! una clave no literal y un `globals` propio del archivo no reviven a
//! nadie. Los hechos entran por el extractor real (`extract_python`).
//! Fixture con nombres inventados.

mod common;
use common::*;

use mcview_graph::build;

#[test]
fn subscript_revive_a_la_de_mismo_archivo_y_no_a_la_sin_uso() {
    let mut cfg = config_python();
    cfg.root_decorators.insert("raiz".to_owned());
    let src = "@raiz\ndef main():\n    return globals()[\"ayuda_dinamica\"]()\n\n\ndef ayuda_dinamica():\n    return 1\n\n\ndef sin_uso():\n    return 2\n";
    let g = build(&hechos_python(vec![("paq/modulo.py", src)]), &cfg);
    let muertos = dead(&g);
    assert!(
        !muertos.contains("paq/modulo.py:6:ayuda_dinamica"),
        "ayuda_dinamica vive por globals(), DEAD trae {muertos:?}"
    );
    assert!(
        muertos.contains("paq/modulo.py:10:sin_uso"),
        "sin_uso sigue DEAD, DEAD trae {muertos:?}"
    );
}

#[test]
fn get_revive_a_la_de_mismo_archivo() {
    let src = "def ayuda_dinamica():\n    return 1\n\n\nresultado = globals().get(\"ayuda_dinamica\")()\n";
    let g = build(
        &hechos_python(vec![("paq/modulo.py", src)]),
        &config_python(),
    );
    let muertos = dead(&g);
    assert!(
        !muertos.contains("paq/modulo.py:1:ayuda_dinamica"),
        "ayuda_dinamica vive por globals().get(), DEAD trae {muertos:?}"
    );
}

#[test]
fn homonimo_en_otro_archivo_no_gana_uso() {
    let con_globals =
        "def ayuda_dinamica():\n    return 1\n\n\nresultado = globals()[\"ayuda_dinamica\"]()\n";
    let solo_def = "def ayuda_dinamica():\n    return 2\n";
    let g = build(
        &hechos_python(vec![
            ("paq/con_globals.py", con_globals),
            ("paq/solo_def.py", solo_def),
        ]),
        &config_python(),
    );
    let muertos = dead(&g);
    assert!(
        !muertos.contains("paq/con_globals.py:1:ayuda_dinamica"),
        "la de con_globals.py vive, DEAD trae {muertos:?}"
    );
    assert!(
        muertos.contains("paq/solo_def.py:1:ayuda_dinamica"),
        "la homónima de solo_def.py sigue DEAD, DEAD trae {muertos:?}"
    );
}

#[test]
fn otro_diccionario_no_revive() {
    let src = "def ayuda_dinamica():\n    return 1\n\n\ntabla = {\"ayuda_dinamica\": lambda: 3}\nresultado = tabla[\"ayuda_dinamica\"]()\n";
    let g = build(
        &hechos_python(vec![("paq/modulo.py", src)]),
        &config_python(),
    );
    let muertos = dead(&g);
    assert!(
        muertos.contains("paq/modulo.py:1:ayuda_dinamica"),
        "tabla['f'] no revive, DEAD trae {muertos:?}"
    );
}

#[test]
fn globals_propio_no_revive() {
    let src = "def globals():\n    return {}\n\n\ndef ayuda_dinamica():\n    return 1\n\n\nresultado = globals()[\"ayuda_dinamica\"]()\n";
    let g = build(
        &hechos_python(vec![("paq/modulo.py", src)]),
        &config_python(),
    );
    let muertos = dead(&g);
    assert!(
        muertos.contains("paq/modulo.py:5:ayuda_dinamica"),
        "con globals propio no revive, DEAD trae {muertos:?}"
    );
}

#[test]
fn clave_dinamica_no_revive() {
    let src = "def ayuda_dinamica():\n    return 1\n\n\nnombre = \"ayuda_dinamica\"\nresultado = globals()[nombre]()\n";
    let g = build(
        &hechos_python(vec![("paq/modulo.py", src)]),
        &config_python(),
    );
    let muertos = dead(&g);
    assert!(
        muertos.contains("paq/modulo.py:1:ayuda_dinamica"),
        "clave no literal no revive, DEAD trae {muertos:?}"
    );
}
