//! Las páginas generadas solo llaman métodos que existen (AUD-16).
//!
//! Un golden congela lo que haya: `querySereaderAll` vivió en los dos y dejó
//! `--atlas` en blanco. Aquí el JS de cada página se contrasta con la lista de
//! métodos que usa; uno nuevo se agrega tras comprobar que el navegador lo tiene.

use mcview_views::canvas::page_datos;
use mcview_views::page::render_sequence;
use mcview_views::TraceOutcome;
use std::collections::BTreeSet;

/// Métodos del DOM, del lienzo 2D y de JavaScript que llaman las páginas.
/// `rect`/`fillRect` (T-DIA-03, las cajas del nivel de módulos) son
/// `CanvasRenderingContext2D.rect`/`fillRect`, API básica del lienzo 2D
/// presente en todos los navegadores desde la especificación original.
const EXISTEN: &[&str] = &[
    "add", "addEventListener", "appendChild", "arc", "atan2", "beginPath", "catch", "ceil",
    "charCodeAt", "clearRect", "closePath", "cos", "createElement", "createObjectURL",
    "entries", "exp", "fill", "fillRect", "fillText", "filter", "forEach", "getContext",
    "getElementById", "getPropertyValue", "has", "hypot", "indexOf", "join", "lineTo", "map",
    "max", "min", "moveTo", "parse", "pipeThrough", "pop", "preventDefault", "push",
    "quadraticCurveTo", "querySelectorAll", "rect", "remove", "removeAttribute", "replace",
    "restore", "save",
    "setLineDash", "setTransform", "sin", "slice", "sort", "sqrt", "stream", "stroke",
    "strokeText", "text", "then", "toFixed", "trim", "values",
    // De mermaid y de la propia página, no del navegador.
    "__mcview_init", "initialize", "run",
];

/// Nombres que el JS de la página llama como método: `.nombre(`.
fn llamados(html: &str) -> BTreeSet<String> {
    let bloque = regex::Regex::new(r"(?s)<script([^>]*)>(.*?)</script>").unwrap();
    let llamada = regex::Regex::new(r"\.([A-Za-z_]\w*)\(").unwrap();
    bloque
        .captures_iter(html)
        .filter(|c| !c[1].contains("type="))
        .flat_map(|c| {
            llamada
                .captures_iter(&c[2])
                .map(|m| m[1].to_owned())
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn las_paginas_solo_llaman_metodos_que_existen() {
    let lienzo = page_datos("demo", "{}");
    let pagina = render_sequence(&TraceOutcome::Error("x".to_owned()), "mcview", &|_| {
        String::new()
    });
    for (nombre, html) in [("lienzo", &lienzo), ("página", &pagina)] {
        let usados = llamados(html);
        assert!(
            usados.contains("querySelectorAll"),
            "{nombre}: el test no está leyendo su script"
        );
        let ajenos: Vec<&String> = usados
            .iter()
            .filter(|m| !EXISTEN.contains(&m.as_str()))
            .collect();
        assert!(ajenos.is_empty(), "{nombre}: métodos sin comprobar: {ajenos:?}");
    }
}
