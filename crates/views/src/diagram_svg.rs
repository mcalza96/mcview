//! Diagram drawing (T-DIA-02): the placed model of
//! [`crate::diagram_layout`] as a standalone SVG, and as a standalone
//! HTML page embedding that SVG. No script, no network: the page
//! names nothing outside itself (the SVG `xmlns` identifier aside).
//!
//! `<title>`/`<desc>` come from [`crate::figure`]; colours are the
//! [`crate::tokens`] palette as CSS variables, light by default and
//! dark under `prefers-color-scheme` or `[data-theme="dark"]`.
//! Interaction is CSS only: hovering or focusing a box highlights its
//! arrows (generated `:has` rules), and hovering or focusing an arrow
//! shows its evidence line under its weight label.

use crate::diagram::{ChangeState, Diagram, DiagramDiff, EdgeKind};
use crate::diagram_layout::{LegendKind, PlacedDiagram, layout, layout_diff};
use crate::figure;
use crate::tokens;
use std::collections::BTreeMap;

const FONT: &str = "-apple-system,\"Segoe UI\",Helvetica,Arial,sans-serif";

/// The plain diagram's arrowheads; a `--since` drawing adds the
/// green/red pair for added/removed edges (T-DIA-05).
const BASE_MARKERS: &str = "<defs>\
<marker id=\"dia-arrow\" markerUnits=\"userSpaceOnUse\" markerWidth=\"10\" markerHeight=\"10\" refX=\"0\" refY=\"5\" orient=\"auto\"><path d=\"M0,0 L10,5 L0,10 z\" style=\"fill:var(--edge)\"/></marker>\
<marker id=\"dia-back\" markerUnits=\"userSpaceOnUse\" markerWidth=\"10\" markerHeight=\"10\" refX=\"0\" refY=\"5\" orient=\"auto\"><path d=\"M0,0 L10,5 L0,10 z\" style=\"fill:var(--warn)\"/></marker>\
<marker id=\"dia-acc\" markerUnits=\"userSpaceOnUse\" markerWidth=\"10\" markerHeight=\"10\" refX=\"0\" refY=\"5\" orient=\"auto\"><path d=\"M0,0 L10,5 L0,10 z\" style=\"fill:var(--accent)\"/></marker>\
</defs>";

fn fmt(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.1}")
    }
}

/// Rounded-corner orthogonal path through `points`.
fn path_d(points: &[(i32, i32)]) -> String {
    if points.is_empty() {
        return String::new();
    }
    let mut d = format!("M {} {}", points[0].0, points[0].1);
    if points.len() == 1 {
        return d;
    }
    for i in 1..points.len() - 1 {
        let (px, py) = points[i - 1];
        let (x, y) = points[i];
        let (nx, ny) = points[i + 1];
        let in_len = (x - px).abs() + (y - py).abs();
        let out_len = (nx - x).abs() + (ny - y).abs();
        let r = (in_len.min(out_len) / 2).min(9);
        if r > 0 {
            let dx = (x - px).signum();
            let dy = (y - py).signum();
            let ex = (nx - x).signum();
            let ey = (ny - y).signum();
            d.push_str(&format!(
                " L {} {} Q {} {} {} {}",
                x - dx * r,
                y - dy * r,
                x,
                y,
                x + ex * r,
                y + ey * r
            ));
        } else {
            d.push_str(&format!(" L {x} {y}"));
        }
    }
    let last = points[points.len() - 1];
    d.push_str(&format!(" L {} {}", last.0, last.1));
    d
}

fn css(placed: &PlacedDiagram, index_of: &BTreeMap<String, usize>) -> String {
    let mut rules: Vec<String> = vec![
        tokens::css_vars(None, "data-theme"),
        format!(".node rect{{fill:var(--panel);stroke:var(--edge);stroke-width:1.2}}"),
        ".node:hover rect,.node:focus rect{stroke:var(--accent);stroke-width:2}".to_owned(),
        ".node{outline:none}".to_owned(),
        ".nm{fill:var(--ink);font-size:13px;font-weight:700}".to_owned(),
        ".sb{fill:var(--muted);font-size:11px}".to_owned(),
        ".edge{outline:none}".to_owned(),
        ".edge path{fill:none;stroke:var(--edge);marker-end:url(#dia-arrow)}".to_owned(),
        ".edge.implement path{stroke-dasharray:6 4}".to_owned(),
        ".edge.backward path{stroke:var(--warn);marker-end:url(#dia-back)}".to_owned(),
        ".edge:hover path,.edge:focus path{stroke:var(--accent);marker-end:url(#dia-acc)}"
            .to_owned(),
        ".lb-bg{fill:var(--ground)}".to_owned(),
        ".lb{fill:var(--ink-soft);font-size:11px;font-weight:600}".to_owned(),
        ".ev{fill:var(--muted);font-size:10px;opacity:0}".to_owned(),
        ".edge:hover .ev,.edge:focus .ev{opacity:1}".to_owned(),
        ".lg{fill:var(--ink-soft);font-size:11.5px}".to_owned(),
    ];
    // Change colors (T-DIA-05) only in a `--since` drawing: the
    // plain diagram's CSS — and byte output — is untouched. They sit
    // before the hover rules so hover still highlights.
    if placed.since.is_some() {
        let nodo = [
            ".node.added rect{stroke:var(--accent)}",
            ".node.removed rect{stroke:var(--dead);stroke-dasharray:6 4}",
        ];
        let at = rules
            .iter()
            .position(|r| r.contains(".node:hover rect"))
            .unwrap_or(rules.len());
        for (i, r) in nodo.iter().enumerate() {
            rules.insert(at + i, r.to_string());
        }
        let flecha = [
            ".edge.added path{stroke:var(--accent);marker-end:url(#dia-added)}",
            ".edge.removed path{stroke:var(--dead);stroke-dasharray:6 4;marker-end:url(#dia-removed)}",
        ];
        let at = rules
            .iter()
            .position(|r| r.contains(".edge:hover path"))
            .unwrap_or(rules.len());
        for (i, r) in flecha.iter().enumerate() {
            rules.insert(at + i, r.to_string());
        }
    }
    // Box hover/focus -> its arrows. Dim everything first, then the
    // connected ones back up (rules below are emitted in that order).
    let n = placed.nodes.len();
    let mut dim: Vec<String> = Vec::new();
    let mut hi: Vec<String> = Vec::new();
    for i in 0..n {
        for pseudo in ["hover", "focus"] {
            dim.push(format!(
                "#dia:has(.node[data-n=\"{i}\"]:{pseudo}) .edge{{opacity:.12}}"
            ));
        }
        let _ = index_of;
        hi.push(format!(
            "#dia:has(.node[data-n=\"{i}\"]:hover) .edge[data-f=\"{i}\"],\
#dia:has(.node[data-n=\"{i}\"]:hover) .edge[data-t=\"{i}\"],\
#dia:has(.node[data-n=\"{i}\"]:focus) .edge[data-f=\"{i}\"],\
#dia:has(.node[data-n=\"{i}\"]:focus) .edge[data-t=\"{i}\"]{{opacity:1}}"
        ));
        hi.push(format!(
            "#dia:has(.node[data-n=\"{i}\"]:hover) .edge[data-f=\"{i}\"] path,\
#dia:has(.node[data-n=\"{i}\"]:hover) .edge[data-t=\"{i}\"] path,\
#dia:has(.node[data-n=\"{i}\"]:focus) .edge[data-f=\"{i}\"] path,\
#dia:has(.node[data-n=\"{i}\"]:focus) .edge[data-t=\"{i}\"] path{{stroke:var(--accent)}}"
        ));
    }
    rules.extend(dim);
    rules.extend(hi);
    rules.join("\n")
}

fn desc_text(diagram: &Diagram, placed: &PlacedDiagram) -> String {
    let backward = placed.edges.iter().filter(|e| e.backward).count();
    let mut d = format!(
        "{} module(s), {} firm edge(s) drawn",
        placed.nodes.len(),
        placed.edges.len()
    );
    if backward > 0 {
        d.push_str(&format!(", {backward} of them against the layers"));
    }
    d.push_str(&format!(
        ". Omitted: {} by threshold, {} from test code, {} synthetic. \
Caveat: only firm (unambiguous) edges are drawn; weak edges are left out.",
        diagram.omitted_count(crate::diagram::OmitReason::Threshold),
        diagram.omitted_count(crate::diagram::OmitReason::Test),
        diagram.omitted_count(crate::diagram::OmitReason::Synthetic),
    ));
    if let Some(s) = &placed.since {
        d.push_str(&format!(
            " Since {}: {} edge(s) added, {} removed, {} modified; {} module(s) added, {} removed, {} modified.",
            s.reference,
            s.edges_added,
            s.edges_removed,
            s.edges_modified,
            s.nodes_added,
            s.nodes_removed,
            s.nodes_modified
        ));
        if s.hidden_nodes > 0 || s.hidden_edges > 0 {
            d.push_str(&format!(
                " Not shown: {} module(s), {} edge(s) (use --all).",
                s.hidden_nodes, s.hidden_edges
            ));
        }
    }
    d
}

/// The placed diagram as a standalone SVG document.
pub fn svg_placed(placed: &PlacedDiagram, diagram: &Diagram, title: &str) -> String {
    let index_of: BTreeMap<String, usize> = placed
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.clone(), i))
        .collect();
    let files_of: BTreeMap<String, &Vec<String>> = diagram
        .nodes
        .iter()
        .map(|n| (n.id.clone(), &n.files))
        .collect();
    let mut o: Vec<String> = vec![
        figure::open_svg(
            "dia",
            placed.width as f64,
            placed.height as f64,
            title,
            &desc_text(diagram, placed),
            None,
            "font-family=\"-apple-system,Segoe UI,Helvetica,Arial,sans-serif\"",
        ),
        format!("<style>{}</style>", css(placed, &index_of)),
        format!(
            "<rect width=\"{}\" height=\"{}\" style=\"fill:var(--ground)\"/>",
            placed.width, placed.height
        ),
        // userSpaceOnUse: the tip is 10 px for every stroke width;
        // refX=0 puts the marker base at the stroke's end point.
        BASE_MARKERS.to_owned(),
    ];
    if placed.since.is_some() {
        let defs = o.last_mut().expect("base pieces");
        *defs = defs.replace(
            "</defs>",
            "<marker id=\"dia-added\" markerUnits=\"userSpaceOnUse\" markerWidth=\"10\" markerHeight=\"10\" refX=\"0\" refY=\"5\" orient=\"auto\"><path d=\"M0,0 L10,5 L0,10 z\" style=\"fill:var(--accent)\"/></marker>\
<marker id=\"dia-removed\" markerUnits=\"userSpaceOnUse\" markerWidth=\"10\" markerHeight=\"10\" refX=\"0\" refY=\"5\" orient=\"auto\"><path d=\"M0,0 L10,5 L0,10 z\" style=\"fill:var(--dead)\"/></marker>\
</defs>",
        );
    }
    if placed.nodes.is_empty() {
        o.push(format!(
            "<text x=\"20\" y=\"36\" font-size=\"13\" style=\"fill:var(--muted)\">(empty project)</text>"
        ));
    }
    for e in &placed.edges {
        let f = index_of[&e.from];
        let t = index_of[&e.to];
        let mut cls = String::from("edge");
        if e.kind == EdgeKind::Implements {
            cls.push_str(" implement");
        }
        if e.backward {
            cls.push_str(" backward");
        }
        match e.change {
            Some(ChangeState::Added) => cls.push_str(" added"),
            Some(ChangeState::Removed) => cls.push_str(" removed"),
            Some(ChangeState::Modified) => cls.push_str(" modified"),
            _ => {}
        }
        let ev_suffix = if e.evidence.is_empty() {
            String::new()
        } else {
            format!("; evidence: {}", e.evidence.join(", "))
        };
        let peso = match e.change {
            Some(ChangeState::Added) => format!("+{} uses (added)", e.weight),
            Some(ChangeState::Removed) => {
                format!("−{} uses (removed)", e.before_weight.unwrap_or(e.weight))
            }
            Some(ChangeState::Modified) => format!(
                "{} → {} uses (modified)",
                e.before_weight.unwrap_or(e.weight),
                e.weight
            ),
            _ => format!("{} uses", e.weight),
        };
        let tip = format!("{} → {}: {}{}", e.from, e.to, peso, ev_suffix);
        o.push(format!(
            "<g class=\"{cls}\" tabindex=\"0\" focusable=\"true\" data-f=\"{f}\" data-t=\"{t}\" aria-label=\"{}\">{}",
            figure::escape(&tip),
            figure::node_title(&tip),
        ));
        o.push(format!(
            "<path d=\"{}\" stroke-width=\"{}\"/>",
            path_d(&e.points),
            fmt(e.stroke_width),
        ));
        let (lx, ly, lw, lh) = e.label_rect;
        o.push(format!(
            "<rect class=\"lb-bg\" x=\"{lx}\" y=\"{ly}\" width=\"{lw}\" height=\"{lh}\"/>"
        ));
        o.push(format!(
            "<text class=\"lb\" x=\"{}\" y=\"{}\" text-anchor=\"middle\">{}</text>",
            lx + lw / 2,
            ly + 12,
            figure::escape(&e.label),
        ));
        if let (Some(ev), Some((ex, ey, ew, _))) = (&e.evidence_text, e.evidence_rect) {
            o.push(format!(
                "<text class=\"ev\" x=\"{}\" y=\"{}\" text-anchor=\"middle\">{}</text>",
                ex + ew / 2,
                ey + 10,
                figure::escape(ev),
            ));
        }
        o.push("</g>".to_owned());
    }
    for (i, n) in placed.nodes.iter().enumerate() {
        let files_suffix = match files_of.get(&n.id) {
            Some(files) if !files.is_empty() => {
                let shown: Vec<&str> = files.iter().take(3).map(String::as_str).collect();
                let extra = if files.len() > 3 {
                    format!(" (+{} more)", files.len() - 3)
                } else {
                    String::new()
                };
                format!("; files: {}{extra}", shown.join(", "))
            }
            _ => String::new(),
        };
        // A node with a drawn sublabel override (T-DIA-04: route and
        // neighbourhood boxes are not modules) says that sublabel in
        // its tooltip instead of a mass it does not have. The layout
        // writes the override verbatim, so the mass form is the one
        // plain module diagrams always carry here.
        let tip = if n.sublabel
            == format!("{:.1}% mass · {} symbols", n.mass_pct, n.symbols)
        {
            format!(
                "{} — {:.1}% mass, {} symbols{}",
                n.name, n.mass_pct, n.symbols, files_suffix
            )
        } else {
            format!("{} — {}{}", n.name, n.sublabel, files_suffix)
        };
        let ncls = match n.change {
            Some(ChangeState::Added) => "node added",
            Some(ChangeState::Removed) => "node removed",
            Some(ChangeState::Modified) => "node modified",
            _ => "node",
        };
        o.push(format!(
            "<g class=\"{ncls}\" tabindex=\"0\" focusable=\"true\" data-n=\"{i}\" aria-label=\"{}\">{}",
            figure::escape(&tip),
            figure::node_title(&tip),
        ));
        o.push(format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"10\"/>",
            n.x, n.y, n.w, n.h
        ));
        o.push(format!(
            "<text class=\"nm\" x=\"{}\" y=\"{}\">{}</text>",
            n.x + 14,
            n.y + 25,
            figure::escape(&n.display_name),
        ));
        o.push(format!(
            "<text class=\"sb\" x=\"{}\" y=\"{}\">{}</text>",
            n.x + 14,
            n.y + 45,
            figure::escape(&n.sublabel),
        ));
        o.push("</g>".to_owned());
    }
    // Legend at the foot, only with what this drawing shows.
    let legend_top = placed.height - 10 - placed.legend.len() as i32 * 17;
    for (li, line) in placed.legend.iter().enumerate() {
        let y = legend_top + 13 + li as i32 * 17;
        if line.first && line.kind != LegendKind::Note {
            let (stroke, dash) = match line.kind {
                LegendKind::Uses => ("var(--edge)", ""),
                LegendKind::Implements => ("var(--edge)", " stroke-dasharray=\"6 4\""),
                LegendKind::Backward => ("var(--warn)", ""),
                LegendKind::Added => ("var(--accent)", ""),
                LegendKind::Removed => ("var(--dead)", " stroke-dasharray=\"6 4\""),
                LegendKind::Modified => ("var(--ink-soft)", ""),
                LegendKind::Note => ("var(--edge)", ""),
            };
            o.push(format!(
                "<line x1=\"14\" x2=\"40\" y1=\"{}\" y2=\"{}\" style=\"stroke:{stroke}\" stroke-width=\"2\"{dash}/>",
                y - 4,
                y - 4,
            ));
        }
        let x = if line.kind == LegendKind::Note { 14 } else { 48 };
        o.push(format!(
            "<text class=\"lg\" x=\"{x}\" y=\"{y}\">{}</text>",
            figure::escape(&line.text),
        ));
    }
    o.push("</svg>".to_owned());
    o.join("\n")
}

/// The diagram as a standalone SVG (for a README).
pub fn svg(diagram: &Diagram, title: &str) -> String {
    let placed = layout(diagram);
    svg_placed(&placed, diagram, title)
}

/// The `--since` union diagram as a standalone SVG (T-DIA-05).
pub fn svg_diff(diff: &DiagramDiff, title: &str) -> String {
    let placed = layout_diff(diff);
    svg_placed(&placed, &diff.diagram, title)
}

/// The diagram as a standalone HTML page embedding the SVG.
pub fn page(diagram: &Diagram, title: &str) -> String {
    let placed = layout(diagram);
    let inner = svg_placed(&placed, diagram, title);
    page_with(&inner, title)
}

/// The `--since` union diagram as a standalone HTML page (T-DIA-05).
pub fn page_diff(diff: &DiagramDiff, title: &str) -> String {
    let inner = svg_diff(diff, title);
    page_with(&inner, title)
}

fn page_with(inner: &str, title: &str) -> String {
    format!(
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>{} — mcview diagram</title><style>{}\n\
body{{margin:0;background:var(--ground);color:var(--ink);font-family:{FONT}}}\
.wrap{{padding:24px;max-width:100%}}\
h1{{font-size:22px;margin:0 0 4px}}\
.sub{{color:var(--muted);margin:0 0 16px;font-size:13px}}\
svg{{max-width:100%;height:auto;display:block}}\
</style></head>\n<body><main class=\"wrap\">\
<h1>{}</h1><p class=\"sub\">Modules and their firm dependencies, computed from today's code.</p>\n{}\n</main></body></html>",
        figure::escape(title),
        tokens::css_vars(None, "data-theme"),
        figure::escape(title),
        inner,
    )
}
