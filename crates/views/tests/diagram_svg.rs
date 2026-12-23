//! T-DIA-02 locks over the placed drawing, measured on the located
//! geometry itself: (a) no overlapping boxes, (b) no text wider than
//! its box or off the canvas, (c) no arrow through a third-party box,
//! (d) no overlapping labels (weight or evidence) or label over a
//! box, (e) the star is not one column, (f) the SVG is well-formed,
//! the page names no network and two runs are byte-identical, (g) a
//! name with `<`, `&` and quotes comes out escaped.

mod common;

use mcview_views::diagram::{Diagram, DiagramEdge, DiagramNode, EdgeKind, OmitReason, OmittedEdge};
use mcview_views::diagram_layout::{
    layout, text_width, PlacedDiagram, EV_FONT, NAME_FONT, SUB_FONT, TIP_HALF_W, TIP_LEN,
};
use mcview_views::diagram_svg::{page, svg};
use std::collections::BTreeSet;

fn nodo(id: &str, mass_pct: f64, symbols: usize) -> DiagramNode {
    DiagramNode {
        id: id.to_owned(),
        name: id.to_owned(),
        mass_pct,
        symbols,
        files: vec![format!("src/{id}.rs")],
        sublabel: None,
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
    // (h) Every arrowhead is TIP_LEN long (fixed by the marker,
    // checked in the SVG test), lands exactly on its destination
    // box edge, and touches no foreign box and no label. Strokes
    // stay within 1.2..=3.5 px (point 2).
    let mut todas_etiquetas: Vec<(i32, i32, i32, i32)> = Vec::new();
    for e in &p.edges {
        todas_etiquetas.push(e.label_rect);
        if let Some(r) = e.evidence_rect {
            todas_etiquetas.push(r);
        }
    }
    for e in &p.edges {
        assert!(
            (1.2..=3.5).contains(&e.stroke_width),
            "{etiqueta}: grosor fuera de 1.2..=3.5 en {}->{}: {}",
            e.from,
            e.to,
            e.stroke_width
        );
        let base = *e.points.last().unwrap();
        let prev = e.points[e.points.len() - 2];
        let dx = (base.0 - prev.0).signum();
        let dy = (base.1 - prev.1).signum();
        assert!(
            (dx == 0) != (dy == 0),
            "{etiqueta}: último tramo no ortogonal en {}->{}",
            e.from,
            e.to
        );
        let tip = (base.0 + dx * TIP_LEN, base.1 + dy * TIP_LEN);
        let punta = if dx != 0 {
            (base.0.min(tip.0), base.1 - TIP_HALF_W, TIP_LEN, 2 * TIP_HALF_W)
        } else {
            (base.0 - TIP_HALF_W, base.1.min(tip.1), 2 * TIP_HALF_W, TIP_LEN)
        };
        let dst = p.nodes.iter().find(|n| n.id == e.to).unwrap();
        assert!(
            (tip.1 == dst.y || tip.1 == dst.y + dst.h)
                && tip.0 >= dst.x
                && tip.0 <= dst.x + dst.w,
            "{etiqueta}: la punta de {}->{} no cae en el borde de {}: tip={tip:?} caja=({},{},{},{})",
            e.from,
            e.to,
            dst.id,
            dst.x,
            dst.y,
            dst.w,
            dst.h
        );
        for n in &p.nodes {
            if n.id == e.to {
                continue;
            }
            assert!(
                !rects_overlap(punta, (n.x, n.y, n.w, n.h)),
                "{etiqueta}: la punta de {}->{} toca la caja {}",
                e.from,
                e.to,
                n.id
            );
        }
        for (li, r) in todas_etiquetas.iter().enumerate() {
            assert!(
                !rects_overlap(punta, *r),
                "{etiqueta}: la punta de {}->{} toca la etiqueta {li} {r:?}",
                e.from,
                e.to
            );
        }
    }
    // (i) Parallel runs of distinct arrows that overlap along
    // their length keep at least 5 px between stroke edges.
    for (i, a) in p.edges.iter().enumerate() {
        for b in &p.edges[i + 1..] {
            for sa in a.points.windows(2) {
                for sb in b.points.windows(2) {
                    let ha = sa[0].1 == sa[1].1;
                    let hb = sb[0].1 == sb[1].1;
                    if ha && hb {
                        let ov = sa[0].0.min(sa[1].0).max(sb[0].0.min(sb[1].0));
                        let ov_end = sa[0].0.max(sa[1].0).min(sb[0].0.max(sb[1].0));
                        if ov_end > ov {
                            let dist =
                                (sa[0].1 - sb[0].1).abs() as f64 - (a.stroke_width + b.stroke_width) / 2.0;
                            assert!(
                                dist >= 5.0 - 1e-9,
                                "{etiqueta}: tramos horizontales paralelos {}->{} y {}->{} a {dist:.2} px de borde (< 5)",
                                a.from, a.to, b.from, b.to
                            );
                        }
                    } else if !ha && !hb {
                        let ov = sa[0].1.min(sa[1].1).max(sb[0].1.min(sb[1].1));
                        let ov_end = sa[0].1.max(sa[1].1).min(sb[0].1.max(sb[1].1));
                        if ov_end > ov {
                            let dist =
                                (sa[0].0 - sb[0].0).abs() as f64 - (a.stroke_width + b.stroke_width) / 2.0;
                            assert!(
                                dist >= 5.0 - 1e-9,
                                "{etiqueta}: tramos verticales paralelos {}->{} y {}->{} a {dist:.2} px de borde (< 5)",
                                a.from, a.to, b.from, b.to
                            );
                        }
                    }
                }
            }
        }
    }
    // (j) Each label centre lies on its own arrow, and no foreign
    // horizontal run passes through its rect (stroke included).
    for (ei, e) in p.edges.iter().enumerate() {
        let (lx, ly, lw, lh) = e.label_rect;
        let (cx2, cy2) = (lx * 2 + lw, ly * 2 + lh);
        let sobre = e.points.windows(2).any(|s| {
            s[0].1 == s[1].1
                && s[0].1 * 2 == cy2
                && s[0].0.min(s[1].0) * 2 <= cx2
                && cx2 <= s[0].0.max(s[1].0) * 2
        });
        assert!(
            sobre,
            "{etiqueta}: el centro de la etiqueta de {}->{} no cae sobre su flecha: {:?}",
            e.from,
            e.to,
            e.label_rect
        );
        for (fi, f) in p.edges.iter().enumerate() {
            if fi == ei {
                continue;
            }
            for s in f.points.windows(2) {
                if s[0].1 != s[1].1 {
                    continue;
                }
                let y = s[0].1 as f64;
                let dentro_y = y >= ly as f64 - f.stroke_width / 2.0
                    && y <= (ly + lh) as f64 + f.stroke_width / 2.0;
                let ov = s[0].0.min(s[1].0).max(lx);
                let ov_end = s[0].0.max(s[1].0).min(lx + lw);
                assert!(
                    !(dentro_y && ov_end > ov),
                    "{etiqueta}: un tramo de {}->{} pasa por la etiqueta de {}->{}",
                    f.from,
                    f.to,
                    e.from,
                    e.to
                );
            }
        }
    }
    // (k) Two endpoints on the same box edge at least 12 px apart
    // (centre to centre).
    for n in &p.nodes {
        let mut abajo: Vec<i32> = Vec::new();
        let mut arriba: Vec<i32> = Vec::new();
        for e in &p.edges {
            if e.from == n.id {
                abajo.push(e.points[0].0);
            }
            if e.to == n.id {
                let fin = *e.points.last().unwrap();
                if fin.1 < n.y {
                    arriba.push(fin.0);
                } else {
                    abajo.push(fin.0);
                }
            }
        }
        for (xs, lado) in [(&arriba, "arriba"), (&abajo, "abajo")] {
            let mut xs = xs.clone();
            xs.sort_unstable();
            for w in xs.windows(2) {
                assert!(
                    w[1] - w[0] >= 12,
                    "{etiqueta}: puertos a {} px (< 12) en el borde {lado} de {}: {:?}",
                    w[1] - w[0],
                    n.id,
                    xs
                );
            }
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

/// Forma de este repo (Devolución 1): 6 cajas en cadena, saltos
/// de 2 a 4 capas, dos flechas contra las capas y pesos 1..=311.
fn forma_repo() -> Diagram {
    let names = ["Alpha", "Beta", "Gamma", "Delta", "Epsilon", "Zeta"];
    let nodes: Vec<DiagramNode> = names
        .iter()
        .enumerate()
        .map(|(i, n)| nodo(n, 100.0 / 6.0 - i as f64, 4 + i))
        .collect();
    let mut edges = vec![
        arco("Alpha", "Beta", 311),
        arco("Beta", "Gamma", 56),
        arco("Gamma", "Delta", 67),
        arco("Delta", "Epsilon", 3),
        arco("Epsilon", "Zeta", 12),
        arco("Alpha", "Gamma", 40),   // salto de 2 capas
        arco("Alpha", "Delta", 9),    // salto de 3
        arco("Beta", "Epsilon", 21),  // salto de 3
        arco("Alpha", "Epsilon", 2),  // salto de 4
        arco("Zeta", "Beta", 30),     // contra las capas
        arco("Epsilon", "Gamma", 5),  // contra las capas
    ];
    for e in &mut edges {
        e.evidence = vec![format!("src/{}.rs:11", e.from.to_lowercase())];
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

/// (a)-(d) y (h)-(k) sobre el grafo con la forma de este repo.
#[test]
fn bloqueos_en_el_grafo_con_forma_de_repo() {
    let p = layout(&forma_repo());
    comprueba_bloqueos(&p, "forma_repo");
}

/// Punto 1 de la Devolución 1: las tres puntas son del mismo
/// tamaño fijo en espacio de usuario (no crecen con el grosor).
#[test]
fn puntas_de_tamano_fijo() {
    let s = svg(&cadena(), "cadena");
    assert_eq!(
        s.matches("markerUnits=\"userSpaceOnUse\"").count(),
        3,
        "faltan puntas userSpaceOnUse: {s}"
    );
    assert_eq!(s.matches("markerWidth=\"10\"").count(), 3);
    assert_eq!(s.matches("markerHeight=\"10\"").count(), 3);
    assert_eq!(s.matches("refX=\"0\"").count(), 3);
    assert!(!s.contains("markerWidth=\"8\""), "quedó la punta escalable: {s}");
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
                sublabel: None,
            },
            DiagramNode {
                id: "largo".to_owned(),
                name: largo.to_owned(),
                mass_pct: 50.0,
                symbols: 4,
                files: vec!["src/largo.rs".to_owned()],
                sublabel: None,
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

/// T-DIA-05: el diff dibuja la agregada en verde con `+`, la quitada
/// en rojo punteado con `−` y la cambiada con `antes → después`;
/// la leyenda y la descripción dicen desde cuándo y cuántos
/// módulos quedaron fuera. Sin diff, la salida es la de siempre.
#[test]
fn diff_dibuja_agregada_quitada_y_modificada() {
    use mcview_views::diagram::compare;
    use mcview_views::diagram_layout::layout_diff;
    use mcview_views::diagram_svg::{page_diff, svg_diff};
    let nodos = || {
        vec![
            nodo("A", 30.0, 3),
            nodo("B", 20.0, 2),
            nodo("C", 15.0, 2),
            nodo("D", 15.0, 2),
            nodo("E", 10.0, 1),
            nodo("F", 5.0, 1),
            nodo("G", 5.0, 1),
        ]
    };
    let before = Diagram {
        nodes: nodos(),
        edges: vec![arco("A", "D", 7), arco("B", "C", 1), arco("D", "E", 2), arco("F", "G", 1)],
        omitted: Vec::new(),
    };
    let after = Diagram {
        nodes: nodos(),
        edges: vec![arco("A", "C", 2), arco("A", "D", 8), arco("D", "E", 2), arco("F", "G", 1)],
        omitted: Vec::new(),
    };
    let diff = compare(&before, &after, None, false, "base");
    let p = layout_diff(&diff);
    comprueba_bloqueos(&p, "diff");
    let s = svg_diff(&diff, "diff");
    assert!(s.contains("class=\"edge added\""), "falta la agregada: {s}");
    assert!(s.contains("class=\"edge removed\""), "falta la quitada: {s}");
    assert!(s.contains("class=\"edge modified\""), "falta la cambiada: {s}");
    assert!(s.contains(">+2<"), "falta la etiqueta +2: {s}");
    assert!(s.contains(">−1<"), "falta la etiqueta −1: {s}");
    assert!(s.contains(">7 → 8<"), "falta la etiqueta 7 → 8: {s}");
    assert!(s.contains("stroke-dasharray:6 4"), "la quitada no va punteada: {s}");
    assert!(s.contains("added since base"), "la leyenda no dice el desde: {s}");
    assert!(s.contains("removed since base"), "la leyenda no dice el desde: {s}");
    assert!(
        s.contains("Not shown: 2 module(s)"),
        "la página no dice cuántos quedaron fuera: {s}"
    );
    assert!(s.contains("5 module(s)"), "la descripción no cuenta lo mostrado: {s}");
    let pagina = page_diff(&diff, "diff");
    assert!(pagina.contains("edge added"), "la página no trae el dibujo del diff");
    // El mismo diagrama sin diff: ninguna marca de cambio.
    let plano = svg(&diff.diagram, "diff");
    assert!(!plano.contains("edge added"), "sin diff no hay clases de cambio");
    assert!(!plano.contains(">7 → 8<"), "sin diff la etiqueta es el peso de hoy");
}
