//! T-DIA-02: `--diagram` sin `--archify` dibuja su propia página
//! HTML autónoma; `--diagram --svg` da solo el SVG. `--archify`
//! sigue dando el JSON de T-DIA-01 byte a byte (misma salida: el
//! modelo no cambia y la ruta archify no toca el dibujo).

mod common;
use common::*;

fn monta_cadena(nombre: &str) -> Dir {
    let dir = Dir(fixture(nombre));
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"dia\"\nlanguage = \"rust\"\nroot = \".\"\n\n[modules]\nA = [\"src/a\"]\nB = [\"src/b\"]\nC = [\"src/c\"]\n",
    );
    write(&dir.0, "src/lib.rs", "pub mod a;\npub mod b;\npub mod c;\n");
    write(
        &dir.0,
        "src/a.rs",
        "use crate::b::la_b;\npub fn f1() -> i32 { la_b() }\npub fn f2() -> i32 { la_b() }\npub fn f3() -> i32 { la_b() }\n",
    );
    write(
        &dir.0,
        "src/b.rs",
        "use crate::c::la_c;\n\npub fn la_b() -> i32 { la_c() }\n",
    );
    write(&dir.0, "src/c.rs", "pub fn la_c() -> i32 { 1 }\n");
    dir
}

/// `--diagram` a secas: página HTML autónoma (sin script ni red),
/// con el dibujo, los dos temas y las líneas de evidencia.
#[test]
fn diagramo_solo_da_pagina_autonoma() {
    let dir = monta_cadena("dia-nativo-pagina");
    let (code, out, err) = run(&dir.0, &["--diagram"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.starts_with("<!doctype html>"), "no abre con doctype: {out}");
    assert!(out.contains("<svg "), "falta el dibujo: {out}");
    assert!(out.contains("prefers-color-scheme"), "falta el tema oscuro");
    for nombre in ["A", "B", "C"] {
        assert!(out.contains(&format!(">{nombre}<")), "falta la caja {nombre}");
    }
    // La única «red» nombrada es el identificador xmlns del SVG.
    assert_eq!(out.matches("http://").count(), 1, "la página nombra otra red");
    assert!(!out.contains("<script"), "la página trae script");
    assert!(!out.contains("href="), "la página enlaza fuera");
    assert!(!out.contains("@import"), "la página importa fuera");
    // Interacción sin JS y evidencia al señalar la flecha.
    assert!(out.contains("tabindex=\"0\""), "faltan los elementos enfocables");
    assert!(out.contains("src/a.rs:2"), "falta la evidencia dibujada: {out}");
}

/// `--diagram --svg`: solo el SVG, byte a byte igual en dos corridas.
#[test]
fn diagramo_svg_da_solo_el_svg_determinista() {
    let dir = monta_cadena("dia-nativo-svg");
    let (code1, out1, err1) = run(&dir.0, &["--diagram", "--svg"]);
    let (code2, out2, _) = run(&dir.0, &["--diagram", "--svg"]);
    assert_eq!(code1, 0, "{err1}");
    assert_eq!(code2, 0);
    assert_eq!(out1, out2, "dos corridas del SVG no son idénticas");
    assert!(out1.starts_with("<svg "), "no empieza en el SVG: {out1}");
    assert!(out1.contains("</svg>"), "el SVG no cierra");
    assert!(!out1.starts_with("<!doctype"), "el SVG solo no trae la página");
    // Con XML bien formado el escape no deja `<` crudo en los textos.
    assert!(!out1.contains("<A>"), "un nombre se coló sin escapar");
}

/// `--archify` no cambia: mismo JSON de T-DIA-01, también cuando
/// `--svg` viene junto (gana archify).
#[test]
fn archify_sigue_dando_el_json() {
    let dir = monta_cadena("dia-nativo-archify");
    let (code, out, err) = run(&dir.0, &["--diagram", "--archify"]);
    assert_eq!(code, 0, "{err}");
    let doc: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(doc["diagram_type"], "architecture");
    assert_eq!(doc["schema_version"], 1);
    assert_eq!(doc["layout"]["mode"], "auto");

    let (code, out, err) = run(&dir.0, &["--diagram", "--svg", "--archify"]);
    assert_eq!(code, 0, "{err}");
    let doc: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(doc["diagram_type"], "architecture", "con --archify manda el JSON");
}

/// `--svg` sin `--diagram` no tiene efecto y el modo lo rechaza,
/// igual que `--archify` sin `--diagram`.
#[test]
fn svg_sin_diagramo_se_rechaza() {
    let dir = monta_cadena("dia-nativo-rechazo");
    let (code, out, err) = run(&dir.0, &["--svg"]);
    assert_ne!(code, 0, "salió {code} con:\n{out}");
    assert!(err.contains("--svg"), "el error no nombra --svg: {err}");
}
