//! T-DIA-02 locks over the placed drawing, measured on the located
//! geometry itself: (a) no overlapping boxes, (b) no text wider than
//! its box or off the canvas, (c) no arrow through a third-party box,
//! (d) no overlapping labels (weight or evidence) or label over a
//! box, (e) the star is not one column, (f) the SVG is well-formed,
//! the page names no network and two runs are byte-identical, (g) a
//! name with `<`, `&` and quotes comes out escaped.

mod common;

use mcview_views::diagram::{Diagram, DiagramEdge, DiagramNode, EdgeKind, OmitReason, OmittedEdge};
use mcview_views::diagram_layout::{layout, text_width, PlacedDiagram, EV_FONT, NAME_FONT, SUB_FONT};
use mcview_views::diagram_svg::{page, svg};
use std::collections::BTreeSet;

fn nodo(id: &str, mass_pct: f64, symbols: usize) -> DiagramNode {
    DiagramNode {
        id: id.to_owned(),
        name: id.to_owned(),
        mass_pct,
        symbols,
        files: vec![format!("src/{id}.rs")],
    }
}

fn arco(from: &str, to: &str, weight: usize) -> DiagramEdge {
    DiagramEdge {
        from: from.to_owned(),
        to: to.to_owned(),
        kind: EdgeKind::Uses,
        weight,
        evidence: vec![format!("src/{}.rs:7", from.to_lowercase())],
    }
}

fn rects_overlap(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

/// (c): an axis-aligned segment meets the *interior* of a box.
fn segmento_cruza_caja(p: (i32, i32), q: (i32, i32), caja: (i32, i32, i32, i32)) -> bool {
    let (x, y, w, h) = caja;
    if p.1 == q.1 {
        // horizontal
        p.1 > y && p.1 < y + h && p.0.min(q.0) < x + w && x < p.0.max(q.0)
    } else {
        assert_eq!(p.0, q.0, "la ruta no es ortogonal: {p:?} -> {q:?}");
        p.0 > x && p.0 < x + w && p.1.min(q.1) < y + h && y < p.1.max(q.1)
    }
}

fn dentro_del_lienzo(r: (i32, i32, i32, i32), ancho: i32, alto: i32) -> bool {
    r.0 >= 0 && r.1 >= 0 && r.2 >= 0 && r.3 >= 0 && r.0 + r.2 <= ancho && r.1 + r.3 <= alto
}

/// Locks (a)-(d) over one placed drawing.
fn comprueba_bloqueos(p: &PlacedDiagram, etiqueta: &str) {
    // (a) boxes do not overlap; (b) texts fit their box and the canvas.
    for (i, a) in p.nodes.iter().enumerate() {
        assert!(
            dentro_del_lienzo((a.x, a.y, a.w, a.h), p.width, p.height),
            "{etiqueta}: caja fuera del lienzo: {a:?}"
        );
        assert!(
            text_width(&a.display_name, NAME_FONT) <= (a.w - 28) as f64 + 1.0,
            "{etiqueta}: nombre más ancho que su caja: {:?} w={}",
            a.display_name,
            a.w
        );
        assert!(
            text_width(&a.sublabel, SUB_FONT) <= (a.w - 28) as f64 + 1.0,
            "{etiqueta}: subetiqueta más ancha que su caja: {:?} w={}",
            a.sublabel,
            a.w
        );
        for b in &p.nodes[i + 1..] {
            assert!(
                !rects_overlap((a.x, a.y, a.w, a.h), (b.x, b.y, b.w, b.h)),
                "{etiqueta}: cajas superpuestas {a:?} {b:?}"
            );
        }
    }
    // (c) no arrow crosses a box that is not its origin or destination.
    for e in &p.edges {
        for seg in e.points.windows(2) {
            for n in &p.nodes {
                if n.id == e.from || n.id == e.to {
                    continue;
                }
                assert!(
                    !segmento_cruza_caja(seg[0], seg[1], (n.x, n.y, n.w, n.h)),
                    "{etiqueta}: la flecha {}->{} cruza la caja {}: {:?}",
                    e.from,
                    e.to,
                    n.id,
                    seg
                );
            }
        }
    }
    // (d) labels (weight and evidence) overlap neither each other nor boxes.
    let mut etiquetas: Vec<((i32, i32, i32, i32), String)> = Vec::new();
    for e in &p.edges {
        assert!(
            dentro_del_lienzo(e.label_rect, p.width, p.height),
            "{etiqueta}: etiqueta fuera del lienzo: {:?}",
            e.label_rect
        );
        etiquetas.push((e.label_rect, format!("{}->{}", e.from, e.to)));
        if let Some(r) = e.evidence_rect {
            assert!(
                dentro_del_lienzo(r, p.width, p.height),
                "{etiqueta}: evidencia fuera del lienzo: {r:?}"
            );
            etiquetas.push((r, format!("evidencia {}->{}", e.from, e.to)));
        }
    }
    for (i, (a, na)) in etiquetas.iter().enumerate() {
        for n in &p.nodes {
            assert!(
                !rects_overlap(*a, (n.x, n.y, n.w, n.h)),
                "{etiqueta}: la etiqueta {na} tapa la caja {}",
                n.id
            );
        }
        for (b, nb) in &etiquetas[i + 1..] {
            assert!(
                !rects_overlap(*a, *b),
                "{etiqueta}: etiquetas superpuestas {na} y {nb}"
            );
        }
    }
    // Legend texts stay on the canvas too.
    for l in &p.legend {
        let x = if l.kind == mcview_views::diagram_layout::LegendKind::Note {
            14
        } else {
            48
        };
        assert!(
            text_width(&l.text, 11.5) + x as f64 <= p.width as f64 - 2.0,
            "{etiqueta}: línea de leyenda fuera del lienzo: {:?}",
            l.text
        );
    }
}

fn cadena() -> Diagram {
    Diagram {
        nodes: vec![
            nodo("A", 40.0, 12),
            nodo("B", 30.0, 9),
            nodo("C", 20.0, 6),
            nodo("D", 10.0, 3),
        ],
        edges: vec![arco("A", "B", 3), arco("B", "C", 1), arco("C", "D", 2)],
        omitted: vec![OmittedEdge {
            from: "A".to_owned(),
            to: "D".to_owned(),
            kind: EdgeKind::Uses,
            reason: OmitReason::Threshold,
            weight: 1,
        }],
    }
}

fn estrella() -> Diagram {
    let mut nodes = vec![nodo("Centro", 60.0, 20)];
    let mut edges = Vec::new();
    for i in 0..8 {
        let hoja = format!("Hoja{i}");
        nodes.push(nodo(&hoja, 5.0, 2));
        edges.push(arco("Centro", &hoja, i + 1));
    }
    Diagram {
        nodes,
        edges,
        omitted: Vec::new(),
    }
}

fn con_ciclo() -> Diagram {
    Diagram {
        nodes: vec![
            nodo("A", 25.0, 5),
            nodo("B", 25.0, 5),
            nodo("C", 25.0, 5),
            nodo("D", 25.0, 5),
        ],
        edges: vec![
            arco("A", "B", 4),
            arco("B", "C", 4),
            arco("C", "A", 2),
            arco("D", "A", 1),
            arco("C", "D", 3),
        ],
        omitted: Vec::new(),
    }
}

fn denso() -> Diagram {
    let nodes: Vec<DiagramNode> = (0..30)
        .map(|i| nodo(&format!("n{i:02}"), 100.0 / 30.0, 3))
        .collect();
    let mut state: u32 = 42;
    let mut next = move || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 16) as usize
    };
    let mut seen: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut edges: Vec<DiagramEdge> = Vec::new();
    while edges.len() < 80 {
        let i = next() % 30;
        let j = next() % 30;
        if i == j || !seen.insert((i, j)) {
            continue;
        }
        edges.push(arco(
            &format!("n{i:02}"),
            &format!("n{j:02}"),
            1 + (i * 13 + j * 7) % 17,
        ));
    }
    Diagram {
        nodes,
        edges,
        omitted: Vec::new(),
    }
}

/// (a)-(d) sobre los cuatro grafos fijos del ticket.
#[test]
fn bloqueos_geometricos_en_los_cuatro_grafos() {
    for (nombre, d) in [
        ("cadena", cadena()),
        ("estrella", estrella()),
        ("con_ciclo", con_ciclo()),
        ("denso", denso()),
    ] {
        let p = layout(&d);
        comprueba_bloqueos(&p, nombre);
    }
}

/// (e) La estrella no queda en una sola columna.
#[test]
fn la_estrella_no_queda_en_una_sola_columna() {
    let p = layout(&estrella());
    let xs: BTreeSet<i32> = p.nodes.iter().map(|n| n.x).collect();
    assert!(xs.len() > 1, "la estrella quedó en una columna: {xs:?}");
}

/// (f) Esqueleto XML bien formado: tags balanceados y `<title>` primero.
fn comprueba_esqueleto(svg: &str, etiqueta: &str) {
    assert!(svg.starts_with("<svg "), "{etiqueta}: la raíz no es <svg");
    assert!(svg.ends_with("</svg>"), "{etiqueta}: la raíz no cierra");
    let bytes = svg.as_bytes();
    let mut pila: Vec<String> = Vec::new();
    let mut primero: Option<String> = None;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let fin = svg[i..]
            .find('>')
            .unwrap_or_else(|| panic!("{etiqueta}: tag sin cerrar"))
            + i;
        let tag = &svg[i + 1..fin];
        if let Some(cierre) = tag.strip_prefix('/') {
            let nombre = cierre.split_whitespace().next().unwrap_or("");
            assert_eq!(
                pila.pop().as_deref(),
                Some(nombre),
                "{etiqueta}: desbalance en </{nombre}>"
            );
        } else if !tag.ends_with('/') {
            let nombre = tag.split([' ', '/']).next().unwrap_or("").to_owned();
            if pila.len() == 1 && primero.is_none() {
                primero = Some(nombre.clone());
            }
            pila.push(nombre);
        } else if pila.len() == 1 && primero.is_none() {
            primero = Some(tag.split([' ', '/']).next().unwrap_or("").to_owned());
        }
        i = fin + 1;
    }
    assert!(pila.is_empty(), "{etiqueta}: tags abiertos: {pila:?}");
    assert_eq!(primero.as_deref(), Some("title"), "{etiqueta}: sin <title> inicial");
}

/// (f) SVG bien formado, página sin red y dos corridas idénticas.
#[test]
fn svg_bien_formado_pagina_sin_red_y_determinista() {
    let d = denso();
    let s1 = svg(&d, "denso");
    comprueba_esqueleto(&s1, "svg");
    assert!(s1.contains("role=\"img\""), "falta role=img");
    let s2 = svg(&d, "denso");
    assert_eq!(s1, s2, "dos corridas del SVG no son idénticas");
    assert_eq!(layout(&d), layout(&d), "dos layouts no coinciden");

    let pg = page(&d, "denso");
    assert!(pg.starts_with("<!doctype html>"), "la página no abre con doctype");
    assert!(pg.contains("<svg "), "la página no trae el dibujo");
    assert!(
        pg.matches("http://").count() == 1 && pg.contains("xmlns=\"http://www.w3.org/2000/svg\""),
        "la página nombra otra red además del xmlns: {}",
        pg.matches("http").count()
    );
    assert!(!pg.contains("<script"), "la página trae script");
    assert!(!pg.contains("href="), "la página enlaza fuera");
    assert!(!pg.contains("@import"), "la página importa fuera");
    assert!(pg.contains("prefers-color-scheme"), "falta el tema oscuro");
    assert!(pg.contains("data-theme"), "falta el tema forzable");
}

/// (g) Un nombre con `<`, `&` y comillas sale escapado; el nombre muy
/// largo se corta con `…` en la caja y completo en el `<title>`.
#[test]
fn nombre_especial_escapa_y_el_largo_se_corta_con_puntos() {
    let raro = "<A&B> \"q\" 'x'";
    let largo = "modulo-excesivamente-largo-para-una-caja-0123456789-0123456789";
    let d = Diagram {
        nodes: vec![
            DiagramNode {
                id: raro.to_owned(),
                name: raro.to_owned(),
                mass_pct: 50.0,
                symbols: 4,
                files: vec!["src/raro.rs".to_owned()],
            },
            DiagramNode {
                id: "largo".to_owned(),
                name: largo.to_owned(),
                mass_pct: 50.0,
                symbols: 4,
                files: vec!["src/largo.rs".to_owned()],
            },
        ],
        edges: vec![arco(raro, "largo", 5)],
        omitted: Vec::new(),
    };
    let p = layout(&d);
    comprueba_bloqueos(&p, "escape");
    let nodo_largo = p.nodes.iter().find(|n| n.id == "largo").unwrap();
    assert!(
        nodo_largo.display_name.ends_with('…'),
        "el nombre largo no se cortó: {:?}",
        nodo_largo.display_name
    );
    assert_eq!(nodo_largo.name, largo);
    let s = svg(&d, raro);
    comprueba_esqueleto(&s, "escape");
    assert!(s.contains("&lt;A&amp;B&gt;"), "falta el escape de <: {s}");
    assert!(s.contains("&quot;q&quot;"), "falta el escape de comillas");
    assert!(s.contains("&#x27;x&#x27;"), "falta el escape de apóstrofo");
    assert!(!s.contains("<A&B>"), "el nombre crudo se coló: {s}");
    assert!(s.contains(largo), "el nombre largo completo no está en el <title>");
}

/// Punto 4: el grosor crece con el peso; `implements` va punteada y
/// su etiqueta lleva la cantidad. Punto 2: lo que va contra las
/// capas se distingue.
#[test]
fn grosor_por_peso_implements_punteada_y_contra_capas() {
    let mut d = cadena();
    d.edges[0].weight = 1;
    d.edges[1].weight = 4;
    d.edges[2].weight = 9;
    d.edges[0].kind = EdgeKind::Implements;
    d.edges[0].evidence.clear();
    let p = layout(&d);
    let imp = p.edges.iter().find(|e| e.kind == EdgeKind::Implements).unwrap();
    assert_eq!(imp.label, "1", "la etiqueta de implements no lleva su cantidad");
    assert_eq!(imp.evidence_text, None);
    let anchos: Vec<f64> = {
        let mut v: Vec<&DiagramEdge> = d.edges.iter().collect();
        v.sort_by_key(|e| e.weight);
        v.iter()
            .map(|e| {
                p.edges
                    .iter()
                    .find(|x| x.from == e.from && x.to == e.to)
                    .unwrap()
                    .stroke_width
            })
            .collect()
    };
    assert!(
        anchos.windows(2).all(|w| w[0] <= w[1]),
        "el grosor no crece con el peso: {anchos:?}"
    );
    let s = svg(&d, "cadena");
    assert!(s.contains("class=\"edge implement\""), "falta la clase implement: {s}");
    assert!(s.contains("stroke-dasharray:6 4"), "implements no va punteada");
    assert!(s.contains("Dashed line"), "la leyenda no explica el punteado");
    assert!(!s.contains("Warn color"), "la leyenda muestra lo que no aparece");

    let pc = layout(&con_ciclo());
    assert!(
        pc.edges.iter().any(|e| e.backward),
        "el ciclo no tiene flechas contra las capas"
    );
    let sc = svg(&con_ciclo(), "ciclo");
    assert!(sc.contains("Warn color"), "la leyenda no distingue lo contra-capas");
    assert!(sc.contains("backward"), "falta la clase contra-capas");

    let pl = layout(&cadena());
    assert!(
        pl.edges.iter().all(|e| !e.backward),
        "la cadena no debería tener flechas contra las capas"
    );
}

/// Punto 5: la leyenda solo trae lo que aparece, más la línea de lo
/// omitido con el caveat.
#[test]
fn leyenda_solo_con_lo_que_aparece_y_linea_de_omitidos() {
    let p = layout(&cadena());
    let texto: String = p.legend.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join(" ");
    assert!(texto.contains("Solid line"), "falta uses en la leyenda: {texto}");
    assert!(texto.contains("Omitted: 1 by threshold"), "falta el omitido: {texto}");
    assert!(
        texto.contains("Caveat: only firm (unambiguous) edges are drawn"),
        "falta el caveat: {texto}"
    );
    assert!(!texto.contains("Dashed"), "la leyenda anticipa implements que no hay");
    // Sin evidencia en las flechas, ninguna etiqueta de evidencia se dibuja.
    let sin_ev = Diagram {
        edges: cadena().edges.into_iter().map(|mut e| { e.evidence.clear(); e }).collect(),
        ..cadena()
    };
    let ps = layout(&sin_ev);
    assert!(ps.edges.iter().all(|e| e.evidence_text.is_none()));
}

/// Vacío y un solo nodo: layout y SVG sin cajas rotas.
#[test]
fn vacio_y_un_solo_nodo() {
    let vacio = Diagram::default();
    let p = layout(&vacio);
    assert!(p.nodes.is_empty() && p.edges.is_empty());
    comprueba_bloqueos(&p, "vacio");
    let s = svg(&vacio, "vacio");
    comprueba_esqueleto(&s, "vacio");
    assert!(s.contains("(empty project)"), "falta el aviso de proyecto vacío");

    let uno = Diagram {
        nodes: vec![nodo("Solo", 100.0, 1)],
        edges: Vec::new(),
        omitted: Vec::new(),
    };
    let p1 = layout(&uno);
    comprueba_bloqueos(&p1, "uno");
    comprueba_esqueleto(&svg(&uno, "uno"), "uno");
    let _ = text_width("x", EV_FONT);
}
