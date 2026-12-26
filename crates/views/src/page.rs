//! Page — the brief as a self-contained HTML page.
//!
//! Rust mirror of `render/page.py`. The mermaid renderer travels embedded
//! in base64 from the versioned asset (`vendor/mermaid.min.js.gz`,
//! referenced with `include_bytes!` from the repository root, never
//! copied into this crate), so the page needs no network: with no
//! `DecompressionStream` —or if decompression fails— the diagram stays
//! as the readable text inside its `<pre>`, never a blank gap. That is
//! the one deliberate delta from Python, whose loader fell back to a
//! CDN URL: the acceptance for this view forbids network references
//! outright, and the asset is present at compile time by construction.
//!
//! Determinism: catalogs arrive in a `BTreeMap`, bridge call counts keep
//! first-seen order, and nothing iterates a `HashMap` into the output.

use crate::figure;
use crate::flow::{FlowOutcome, NeighborModule};
use crate::journey::{self, JourneyNode, JourneyTree};
use crate::orient::OrientBrief;
use crate::seams::{Bridge, Catalog, Crossings};
use crate::sequence::{StepNode, TraceOutcome};
use crate::tokens;
use std::collections::BTreeMap;

/// The diagram engine, compressed, exactly as versioned at the repo root.
pub const RENDERER_GZ: &[u8] = include_bytes!("../../../vendor/mermaid.min.js.gz");

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            B64[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// The embedded-renderer script block (`_renderer`'s embedded branch,
/// minus the CDN fallback: no network reference leaves this crate).
pub fn renderer() -> String {
    format!(
        "<script id=\"mermaid-gz\" type=\"application/gzip-base64\">{}</script>\n<script>\n(function () {{\n  if (!window.DecompressionStream) return;   // old browser: the <pre> text stays\n  var crudo = atob(document.getElementById(\"mermaid-gz\").textContent);\n  var bytes = new Uint8Array(crudo.length);\n  for (var i = 0; i < crudo.length; i++) bytes[i] = crudo.charCodeAt(i);\n  new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream(\"gzip\")))\n    .text()\n    .then(function (js) {{\n      // As a <script> and not `eval`: the bundle assigns `globalThis.mermaid` at the end and needs\n      // to run in global reach.\n      var s = document.createElement(\"script\");\n      s.src = URL.createObjectURL(new Blob([js], {{ type: \"text/javascript\" }}));\n      s.onload = function () {{ window.__mcview_init && window.__mcview_init(); }};\n      document.head.appendChild(s);\n    }})\n    .catch(function () {{}});   // no CDN: degrade to the <pre> text, never a blank gap\n}})();\n</script>",
        base64(RENDERER_GZ)
    )
}

/// The page stylesheet after the generated token blocks (`page.CSS`'s
/// hand-written half; `--line` keeps its name, the token is `rule`).
const CSS_SUFIXO: &str = r##"
*{box-sizing:border-box}
body{
  margin:0; background:var(--ground); color:var(--ink);
  font:16px/1.6 ui-sans-serif,system-ui,-apple-system,"Segoe UI",sans-serif;
  font-variant-numeric:tabular-nums;
}
.wrap{max-width:60rem; margin:0 auto; padding:3rem 1.5rem 5rem; display:flex;
  flex-direction:column; gap:2.5rem}
code,.mono{font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace}

header h1{margin:0; font-size:2.1rem; letter-spacing:-.02em; text-wrap:balance}
.eyebrow{font-size:.75rem; letter-spacing:.14em; text-transform:uppercase;
  color:var(--accent); font-weight:600; margin-bottom:.4rem}
.cmd{margin-top:.9rem; font-size:.82rem; color:var(--muted); word-break:break-all}

/* Each strip is its own card. The previous version used the `gap:1px` trick over a line
   background, and when the last row came out incomplete the background peeked through as an
   empty grey block — visible on opening the page, not on reading the CSS. */
.tiras{display:grid; grid-template-columns:repeat(auto-fit,minmax(10rem,1fr)); gap:.75rem}
.tira{background:var(--panel); padding:.9rem 1rem; border:1px solid var(--line);
  border-radius:6px}
.tira .v{font-size:1.5rem; font-weight:600; letter-spacing:-.02em}
.tira .k{font-size:.72rem; text-transform:uppercase; letter-spacing:.1em; color:var(--muted)}
.tira .n{font-size:.76rem; color:var(--muted); margin-top:.25rem}

section h2{font-size:1.45rem; font-weight:600; margin:0 0 .35rem; letter-spacing:-.02em;
  line-height:1.25}
section .sub{font-size:.85rem; color:var(--muted); margin:0 0 1.1rem; max-width:62ch}

.barra{display:flex; height:1.6rem; border-radius:4px; overflow:hidden; border:1px solid var(--line)}
.barra span{display:block}
.leyenda{display:flex; flex-wrap:wrap; gap:.35rem 1.1rem; margin-top:.7rem; font-size:.8rem}
.leyenda i{display:inline-block; width:.6rem; height:.6rem; border-radius:2px; margin-right:.4rem}

figure{margin:0; border:1px solid var(--line); border-radius:6px; background:var(--panel);
  padding:1.2rem; overflow-x:auto}
figure pre{margin:0; font-size:.78rem; color:var(--muted); white-space:pre}
/* A wide diagram has to OVERFLOW and scroll (the `figure` carries `overflow-x:auto`), never
   shrink until it is illegible. Mermaid emits `width="100%"` as an ATTRIBUTE plus an inline
   `max-width`, so the SVG fills the container and a 3,565 px `viewBox` scales down to 463:
   the neighborhood map came out as a 42 px tall strip of stamps. CSS is not enough —the
   `width` attribute wins—; the natural size is set from JS once the render finishes. This is
   only the safety net. */
figure svg{height:auto; display:block}
.grupo-pasos summary{cursor:pointer; font-weight:600}
.grupo-pasos ul{margin:.45rem 0 .3rem; padding-left:1.3rem}
.grupo-pasos li{margin:.15rem 0}
figcaption{font-size:.8rem; color:var(--muted); margin-top:.9rem; padding-top:.9rem;
  border-top:1px solid var(--line)}

table{width:100%; border-collapse:collapse; font-size:.87rem}
th{text-align:left; font-size:.7rem; text-transform:uppercase; letter-spacing:.1em;
  position:sticky; top:0; z-index:2; background:var(--panel);
  box-shadow:0 1px 0 var(--line);
  color:var(--muted); font-weight:600; padding:0 .6rem .5rem 0; border-bottom:1px solid var(--line)}
tbody tr:nth-child(odd){background:color-mix(in srgb, var(--accent) 6%, transparent)}
tbody tr:hover{background:color-mix(in srgb, var(--accent) 12%, transparent)}
td,th{font-variant-numeric:tabular-nums}
td{padding:.55rem .7rem .55rem 0; border-bottom:1px solid var(--line); vertical-align:top}
td.num{text-align:right; width:6rem; white-space:nowrap}
tr:last-child td{border-bottom:none}
.tabla-scroll{overflow-x:auto}

.nota{border-left:3px solid var(--accent); background:var(--accent-soft);
  padding:.85rem 1rem; border-radius:0 4px 4px 0; font-size:.85rem}
.nota strong{font-weight:600}
.warning{border-left-color:var(--warn); background:var(--warn-soft)}
footer{border-top:1px solid var(--line); padding-top:1.4rem; font-size:.8rem; color:var(--muted)}
a{color:var(--accent)}
:focus-visible{outline:2px solid var(--accent); outline-offset:2px}
@media (prefers-reduced-motion:reduce){*{animation:none!important; transition:none!important}}
"##;

fn css() -> String {
    let names = BTreeMap::from([("rule".to_owned(), "line".to_owned())]);
    format!(
        "{}{}",
        tokens::css_vars(Some(&names), "data-theme"),
        CSS_SUFIXO
    )
}

fn e(x: &str) -> String {
    figure::escape(x)
}

/// `_table`: headers are `(text, is_numeric)`; cells arrive pre-built.
fn table(cabeceras: &[(&str, bool)], rows: &[Vec<String>]) -> String {
    let attrs: Vec<String> = rows.iter().map(|_| String::new()).collect();
    table_with_attrs(cabeceras, rows, &attrs)
}

/// `table` with a caller-written attribute string per body row
/// (the sequence table declares each row's step count there).
fn table_with_attrs(
    cabeceras: &[(&str, bool)],
    rows: &[Vec<String>],
    attrs: &[String],
) -> String {
    if rows.is_empty() {
        return "<p class=\"sub\">nothing to show.</p>".to_owned();
    }
    let th: String = cabeceras
        .iter()
        .map(|c| {
            if c.1 {
                format!("<th class=num>{}</th>", e(c.0))
            } else {
                format!("<th>{}</th>", e(c.0))
            }
        })
        .collect();
    let mut tr = String::new();
    for (row, attr) in rows.iter().zip(attrs.iter().chain(std::iter::repeat(&String::new()))) {
        tr.push_str(&format!("<tr{attr}>"));
        for (cab, cel) in cabeceras.iter().zip(row.iter()) {
            if cab.1 {
                tr.push_str(&format!("<td class=num>{cel}</td>"));
            } else {
                tr.push_str(&format!("<td>{cel}</td>"));
            }
        }
        tr.push_str("</tr>");
    }
    format!("<div class=\"tabla-scroll\"><table><thead><tr>{th}</tr></thead><tbody>{tr}</tbody></table></div>")
}

fn figure_html(code: &str, caption: &str) -> String {
    format!(
        "<figure><pre class=\"mermaid\">{}</pre><figcaption>{caption}</figcaption></figure>",
        e(code)
    )
}

fn tiras_html(tiras: &[(String, String, String)]) -> String {
    tiras
        .iter()
        .map(|(k, v, n)| {
            format!(
                "<div class=\"tira\"><div class=\"k\">{}</div><div class=\"v\">{}</div><div class=\"n\">{}</div></div>",
                e(k),
                e(v),
                e(n)
            )
        })
        .collect()
}

/// The printed command names the tool, never where the binary
/// lives: argv[0] as invoked can carry a personal absolute path
/// into a page that gets shared (T-DIA-04). A first token with a
/// path separator (Unix or Windows) becomes `mcview`; anything
/// else — the arguments included — prints as given.
fn comando_visible(comando: &str) -> String {
    match comando.find(char::is_whitespace) {
        Some(pos) if comando[..pos].contains('/') || comando[..pos].contains('\\') => {
            format!("mcview{}", &comando[pos..])
        }
        Some(_) => comando.to_owned(),
        None if comando.contains('/') || comando.contains('\\') => "mcview".to_owned(),
        None => comando.to_owned(),
    }
}

/// `_wrap`: `titulo` arrives already escaped, as at every Python call site.
fn wrap(
    titulo: &str,
    body: &str,
    comando: &str,
    tiras: &str,
    kind: Option<&str>,
    epigrafe: &str,
) -> String {
    let kind_part = match kind {
        Some(k) if !k.is_empty() => format!(" · {}", e(k)),
        _ => String::new(),
    };
    let tiras_part = if tiras.is_empty() {
        String::new()
    } else {
        format!("<div class=\"tiras\">{tiras}</div>")
    };
    format!(
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<title>{titulo} — mcview</title>\n<style>{}{}</style></head>\n<body><div class=\"wrap\">\n<header>\n  <div class=\"eyebrow\">mcview · {epigrafe}{kind_part}</div>\n  <h1>{titulo}</h1>\n  <p class=\"cmd mono\">{}</p>\n</header>\n\n{tiras_part}\n{body}\n<footer>Computed from today's code, not from documentation. Regenerating is one command —\nif the page and the repository disagree, the page is stale and the repository is right.</footer>\n</div>\n<script>\n  // Defined BEFORE loading the engine: the loader invokes it when the embedded\n  // bundle is ready. No `type=\"module\"` — an `import()` from a `file://` page is blocked\n  // by CORS, and opening the file with a double click IS the use case. Verified by opening the page, not by reasoning.\n  window.__mcview_init = function () {{\n    if (!window.mermaid) return;\n    var oscuro = matchMedia(\"(prefers-color-scheme: dark)\").matches\n      || document.documentElement.dataset.theme === \"dark\";\n    mermaid.initialize({{ startOnLoad: false, theme: oscuro ? \"dark\" : \"neutral\",\n                          securityLevel: \"strict\" }});\n    mermaid.run().then(function () {{\n      // Give each diagram back its NATURAL size. Mermaid leaves `width=\"100%\"`, which makes\n      // it shrink until illegible when it is wider than the column. We prefer it to\n      // overflow and scroll: a tiny diagram cannot be read, a scrolling one can.\n      document.querySelectorAll(\"figure svg\").forEach(function (svg) {{\n        var vb = svg.viewBox && svg.viewBox.baseVal;\n        if (!vb || !vb.width) return;\n        svg.removeAttribute(\"width\");\n        svg.style.maxWidth = \"none\";\n        svg.style.width = Math.ceil(vb.width) + \"px\";\n      }});\n    }});\n  }}\n  // If the engine does not load, the `<pre>` already holds the diagram as readable text — the same one\n  // `--mermaid` prints. It degrades to that, never to a blank gap.\n</script>\n{}\n</body></html>",
        css(),
        journey::CSS,
        e(&comando_visible(comando)),
        renderer()
    )
}

const COLOR_NIVEL: [(&str, &str); 5] = [
    ("ALIVE_PRODUCT", "var(--accent)"),
    ("ALIVE_PRODUCT_WEAK", "var(--warn)"),
    ("ALIVE_NOT_PRODUCT", "var(--warn)"),
    ("ALIVE_BY_NESTING", "var(--muted)"),
    ("DEAD_CANDIDATE", "var(--dead)"),
];

const GLOSA_NIVEL: [(&str, &str); 5] = [
    (
        "ALIVE_PRODUCT",
        "reachable from a real root, unambiguous name",
    ),
    (
        "ALIVE_PRODUCT_WEAK",
        "only via an ambiguous name — this is where entropy lives",
    ),
    (
        "ALIVE_NOT_PRODUCT",
        "reachable, but never from a product root",
    ),
    (
        "ALIVE_BY_NESTING",
        "alive only through nesting (its own, or its only caller's)",
    ),
    (
        "DEAD_CANDIDATE",
        "unreachable from every root — a hypothesis, NOT a deletion order",
    ),
];

const ORDEN_NIVEL: [&str; 5] = [
    "ALIVE_PRODUCT",
    "ALIVE_PRODUCT_WEAK",
    "ALIVE_NOT_PRODUCT",
    "ALIVE_BY_NESTING",
    "DEAD_CANDIDATE",
];

fn color(k: &str) -> &'static str {
    COLOR_NIVEL
        .iter()
        .find(|(n, _)| *n == k)
        .map(|(_, v)| *v)
        .unwrap_or("")
}

fn glosa(k: &str) -> &'static str {
    GLOSA_NIVEL
        .iter()
        .find(|(n, _)| *n == k)
        .map(|(_, v)| *v)
        .unwrap_or("")
}

/// The flow inputs `render` reads beside the brief: the trace outcome,
/// the by-module neighbors and the seams crossings (the same pieces the
/// CLI attaches to Python's dict before calling the page).
pub struct BriefFlow<'a> {
    pub flow: &'a FlowOutcome,
    pub usan: &'a [NeighborModule],
    pub depende: &'a [NeighborModule],
    pub crossings: Option<&'a Crossings>,
}

/// One DIA-02 drawing inside a figure: the placed model rendered
/// as SVG (no script, no network), with the caption under it. The
/// figure scrolls sideways when the drawing outgrows the column
/// (`.wrap`'s `figure` carries `overflow-x:auto`).
fn diagram_figure(diagram: &crate::diagram::Diagram, title: &str, caption: &str) -> String {
    let placed = crate::diagram_layout::layout(diagram);
    let svg = crate::diagram_svg::svg_placed(&placed, diagram, title);
    format!("<figure>{svg}<figcaption>{caption}</figcaption></figure>")
}

/// The complete brief page (`render`). The route and neighbourhood
/// figures are drawn with the DIA-02 geometry from the flow data
/// itself (`flow::route_diagram`, `flow::map_diagram`), never from
/// mermaid text; `--mermaid` keeps printing that text unchanged.
pub fn render(brief: &OrientBrief, flow: Option<BriefFlow<'_>>, comando: &str) -> String {
    let total_sym: usize = brief.temperatura.values().sum();
    let total = if total_sym == 0 { 1 } else { total_sym };

    let cohesion_note = if brief.cohesion >= 0.15 {
        "threshold 0.15"
    } else {
        "under 0.15: not a unit, it is crosscutting"
    };
    let tiras = [
        (
            "files".to_owned(),
            brief.files.len().to_string(),
            String::new(),
        ),
        (
            "symbols".to_owned(),
            brief.symbols.to_string(),
            format!("{} cold", brief.frios),
        ),
        (
            "project mass".to_owned(),
            format!("{:.2}%", brief.mass_pct),
            "how much traffic, not how much value".to_owned(),
        ),
        (
            "cohesion".to_owned(),
            format!("{:.2}", brief.cohesion),
            cohesion_note.to_owned(),
        ),
    ];
    let html_tiras = tiras_html(&tiras);

    let barra: String = ORDEN_NIVEL
        .iter()
        .filter_map(|k| {
            let n = brief.temperatura.get(*k).copied().unwrap_or(0);
            (n > 0).then(|| {
                format!(
                    "<span style=\"width:{:.2}%;background:{}\" title=\"{}\"></span>",
                    100.0 * n as f64 / total as f64,
                    color(k),
                    e(k)
                )
            })
        })
        .collect();
    let leyenda: String = ORDEN_NIVEL
        .iter()
        .filter_map(|k| {
            let n = brief.temperatura.get(*k).copied().unwrap_or(0);
            (n > 0).then(|| {
                format!(
                    "<span><i style=\"background:{}\"></i><code>{}</code> {} — {}</span>",
                    color(k),
                    e(k),
                    n,
                    e(glosa(k))
                )
            })
        })
        .collect();

    let mut parts: Vec<String> = Vec::new();
    parts.push(format!(
        "<section>\n      <h2>Temperature</h2>\n      <p class=\"sub\">The grades of liveness evidence. <code>ALIVE_PRODUCT_WEAK</code> and\n      <code>ALIVE_NOT_PRODUCT</code> are where entropy piles up: code nobody deletes because the graph\n      says it is used, when what holds it up is a homonym or its own test.</p>\n      <div class=\"barra\">{barra}</div><div class=\"leyenda\">{leyenda}</div>\n      <p class=\"sub\" style=\"margin-top:1rem\">{} <b>cold</b> symbols (mass ~0):\n      referenced, but the system barely goes through them. They are not dead candidates.</p>\n    </section>",
        brief.frios
    ));

    if let Some(bf) = &flow {
        match bf.flow {
            FlowOutcome::Error(err) => {
                parts.push(format!(
                    "<section>\n          <h2>The route</h2>\n          <p class=\"sub\">The real paths from the declared roots, merged.</p>\n          <div class=\"nota warning\">{}</div>\n        </section>",
                    e(err)
                ));
            }
            FlowOutcome::Traced(result) => {
                let shown: usize = result
                    .paths
                    .iter()
                    .filter(|p| !p.is_empty())
                    .count();
                if shown > 0 {
                    let diagram = crate::flow::route_diagram(result);
                    let total_routes = result.raices_que_llegan.max(shown);
                    let sub = if total_routes > shown {
                        format!(
                            "Showing {shown} of {total_routes} routes from the declared roots, merged. What to look at is where\n          they <b>converge</b>: that is where the system decides once for many origins."
                        )
                    } else {
                        format!(
                            "{total_routes} routes from the declared roots, merged. What to look at is where\n          they <b>converge</b>: that is where the system decides once for many origins."
                        )
                    };
                    parts.push(format!(
                        "<section>\n          <h2>The route</h2>\n          <p class=\"sub\">{sub}</p>\n          {}\n        </section>",
                        diagram_figure(
                            &diagram,
                            &format!("Route into {}", brief.target),
                            "Root = where a route starts · gate = where it enters the target · step = merged middle · arrow weight = shown routes through it. Guards and seam crossings are not drawn here; they are in the tables below."
                        )
                    ));
                } else {
                    // Traced, but no declared root reaches the target:
                    // say so instead of dropping the section silently.
                    parts.push(
                        "<section>\n          <h2>The route</h2>\n          <p class=\"sub\">The real paths from the declared roots, merged.</p>\n          <div class=\"nota warning\">No route to draw: no path from a declared root reaches this target through a firm reference.</div>\n        </section>"
                            .to_owned(),
                    );
                }
                if !bf.usan.is_empty() || !bf.depende.is_empty() {
                    const CAP: usize = 5;
                    let diagram =
                        crate::flow::map_diagram(&brief.target, bf.usan, bf.depende, CAP);
                    let omitted = bf
                        .usan
                        .len()
                        .saturating_sub(CAP)
                        .saturating_add(bf.depende.len().saturating_sub(CAP));
                    let cap_note = if omitted > 0 {
                        format!(
                            "The drawing shows the top {CAP} users and the top {CAP} dependencies; {omitted} more module(s) are in the table below."
                        )
                    } else {
                        "Every module is drawn.".to_owned()
                    };
                    let files_set: std::collections::BTreeSet<String> =
                        brief.files.iter().cloned().collect();
                    let all_parts =
                        crate::flow::internal_parts(&files_set, files_set.len().max(1));
                    let inside_note = if all_parts.is_empty() {
                        String::new()
                    } else {
                        let shown_parts: Vec<String> = all_parts
                            .iter()
                            .take(5)
                            .map(|p| format!("{} ({} files)", e(&p.dir), p.n))
                            .collect();
                        let shown_joined = shown_parts.join(" · ");
                        let extra = all_parts.len().saturating_sub(5);
                        let more = if extra > 0 {
                            format!(" · and {extra} more directories")
                        } else {
                            String::new()
                        };
                        format!(" Inside the target: {shown_joined}{more}.")
                    };
                    parts.push(format!(
                        "<section>\n          <h2>The neighbourhood</h2>\n          <p class=\"sub\">One altitude up: which lines of work use it and which it depends on.\n          No tests, no scripts — they are consumers of the system, not part of its\n          structure.{inside_note} {cap_note}</p>\n          {}\n        </section>",
                        diagram_figure(
                            &diagram,
                            &format!("Neighbourhood of {}", brief.target),
                            "Solid arrow = uses · arrow weight = recorded references, rounded. To place the subsystem in the architecture, not to follow a path."
                        )
                    ));
                }
            }
        }
    }

    if let Some(bf) = &flow {
        if let FlowOutcome::Traced(result) = bf.flow {
            if !result.guards.is_empty() {
                let rows: Vec<Vec<String>> = result
                    .guards
                    .iter()
                    .map(|g| {
                        vec![
                            format!("<code>{}</code>", e(&g.name)),
                            format!("{:.0}%", 100.0 * g.fraccion),
                            format!("<code>{}</code>", e(&g.loc)),
                        ]
                    })
                    .collect();
                parts.push(format!(
                    "<section>\n          <h2>What it crosses first</h2>\n          <p class=\"sub\">What the paths <b>call</b> without being on them. It is the\n          anti-duplication signal: if the flow already crosses a tenant resolver, writing\n          another one would be the second.</p>\n          {}\n        </section>",
                    table(&[("guard", false), ("of the paths", true), ("where", false)], &rows)
                ));
            }
        }

        if !bf.usan.is_empty() || !bf.depende.is_empty() {
            let mut rows: Vec<Vec<String>> = bf
                .usan
                .iter()
                .take(6)
                .map(|m| {
                    vec![
                        format!("<b>{}</b>", e(&m.module)),
                        format!("{:.0}", m.refs),
                        "uses it".to_owned(),
                    ]
                })
                .collect();
            rows.extend(bf.depende.iter().take(6).map(|m| {
                vec![
                    format!("<b>{}</b>", e(&m.module)),
                    format!("{:.0}", m.refs),
                    "target depends on it".to_owned(),
                ]
            }));
            parts.push(format!(
                "<section>\n          <h2>Relations per line of work</h2>\n          {}\n        </section>",
                table(&[("module", false), ("refs", true), ("direction", false)], &rows)
            ));
        }

        if let Some(c) = bf.crossings {
            if !c.entra.is_empty() || !c.sale.is_empty() {
                fn first<'a>(v: &'a [String]) -> &'a str {
                    v.first().map(String::as_str).unwrap_or("")
                }
                let mut rows: Vec<Vec<String>> = c
                    .entra
                    .iter()
                    .take(8)
                    .map(|x| {
                        vec![
                            "<b>◀ incoming</b>".to_owned(),
                            format!("<code>{}</code>", e(&x.literal)),
                            format!("{}<br><code>{}</code>", e(&x.project), e(first(&x.src))),
                            format!("<code>{}</code>", e(first(&x.hacia))),
                        ]
                    })
                    .collect();
                rows.extend(c.sale.iter().take(8).map(|x| {
                    vec![
                        "<b>▶ outgoing</b>".to_owned(),
                        format!("<code>{}</code>", e(&x.literal)),
                        format!("<code>{}</code>", e(first(&x.src))),
                        format!("{}<br><code>{}</code>", e(&x.project), e(first(&x.hacia))),
                    ]
                }));
                parts.push(format!(
                    "<section>\n          <h2>Crosses into another project</h2>\n          <p class=\"sub\">The path does not end at the repository boundary. What holds each\n          edge up is that both sides write the <b>same literal</b> — a route, a tool name—,\n          not something similar. And it is not a local call: it is a process hop over the\n          network, which is where the expensive failure modes live.</p>\n          {}\n        </section>",
                    table(
                        &[("direction", false), ("literal", false), ("from", false), ("to", false)],
                        &rows
                    )
                ));
            }
        }
    }

    if !brief.duplicates.is_empty() {
        let rows: Vec<Vec<String>> = brief
            .duplicates
            .iter()
            .map(|d| {
                vec![
                    format!("<code>{}</code>", e(&d.what)),
                    format!("{:.2}", d.jaccard),
                    d.where_
                        .iter()
                        .map(|x| format!("<code>{}</code>", e(x)))
                        .collect::<Vec<_>>()
                        .join("<br>"),
                ]
            })
            .collect();
        parts.push(format!(
            "<section>\n          <h2>Already exists</h2>\n          <p class=\"sub\">Structural twins touching this subsystem, nested blocks included: a\n          name with a slash (<code>get_queue_status/except</code>) is a block. A block paired\n          against an already-extracted function means the helper was pulled out in one file\n          and is still copied by hand in the other.</p>\n          {}\n        </section>",
            table(&[("what", false), ("jaccard", true), ("where", false)], &rows)
        ));
    }

    parts.push(
        "<div class=\"nota warning\"><strong>What this does NOT say.</strong> It is\n      structure, not execution: a path that exists in the graph may never be walked in\n      production, and an absent one may exist anyway (dynamic dispatch, plugins by name). The\n      bias runs toward the false negative. And the graph says where the system goes, never\n      why — decisions and what was refuted do not come from here.</div>"
            .to_owned(),
    );

    wrap(
        &e(&brief.target),
        &parts.concat(),
        comando,
        &html_tiras,
        Some(&brief.kind),
        "orientation",
    )
}

/// The workspace as a diagram (`_bridge_diagram`): catalogs are the only
/// nodes drawn — a bridge naming a project outside the catalogs draws
/// no node and no edge for it, exactly as Python.
pub fn bridge_diagram(bridges: &[Bridge], catalogs: &BTreeMap<String, Catalog>) -> String {
    let ids: BTreeMap<&str, String> = catalogs
        .keys()
        .enumerate()
        .map(|(i, p)| (p.as_str(), format!("P{i}")))
        .collect();
    let mut l: Vec<String> = vec!["flowchart LR".to_owned()];
    for (proj, nid) in &ids {
        // Mermaid rótulo: igual que `flow::nickname`, una comilla o un
        // corchete del nombre no puede cerrar el rótulo (el `e()` es
        // para el `<pre>`, y el texto decodificado es lo que lee mermaid).
        let rotulo: String = crate::display::display(proj)
            .chars()
            .map(|c| match c {
                '"' => '\'',
                '[' => '(',
                ']' => ')',
                other => other,
            })
            .collect();
        l.push(format!("  {}[\"{}\"]", nid, e(&rotulo)));
    }

    // First-seen order, like Python's Counter dict.
    let mut calls: Vec<((String, String), usize)> = Vec::new();
    for p in bridges {
        if p.recurso.unwrap_or(false) || !p.in_product.unwrap_or(true) {
            continue;
        }
        let key = (
            p.from.clone().unwrap_or_default(),
            p.to.clone().unwrap_or_default(),
        );
        if let Some(entry) = calls.iter_mut().find(|(k, _)| *k == key) {
            entry.1 += 1;
        } else {
            calls.push((key, 1));
        }
    }
    for ((de, a), n) in &calls {
        if let (Some(de_id), Some(a_id)) = (ids.get(de.as_str()), ids.get(a.as_str())) {
            l.push(format!("  {de_id} -->|{n} literals| {a_id}"));
        }
    }

    let recursos: Vec<&Bridge> = bridges
        .iter()
        .filter(|p| p.recurso.unwrap_or(false))
        .collect();
    if !recursos.is_empty() {
        let mut tocan: Vec<&str> = Vec::new();
        for p in &recursos {
            if let Some(cp) = &p.compartido_por {
                for x in cp {
                    if !tocan.contains(&x.as_str()) {
                        tocan.push(x.as_str());
                    }
                }
            }
        }
        tocan.sort();
        l.push(format!(
            "  DB[(\"shared state<br/><i>{} tables and RPCs</i>\")]",
            recursos.len()
        ));
        for proj in tocan {
            if let Some(nid) = ids.get(proj) {
                l.push(format!("  {nid} -.-> DB"));
            }
        }
    }
    l.join("\n")
}

/// The WORKSPACE page (`render_bridges`): how the projects join.
pub fn render_bridges(
    bridges: &[Bridge],
    catalogs: &BTreeMap<String, Catalog>,
    comando: &str,
) -> String {
    let is_recurso = |p: &Bridge| p.recurso.unwrap_or(false);
    let exact: Vec<&Bridge> = bridges
        .iter()
        .filter(|p| !is_recurso(p) && p.exacto && p.in_product.unwrap_or(true))
        .collect();
    let solo_test: Vec<&Bridge> = bridges
        .iter()
        .filter(|p| !is_recurso(p) && p.exacto && !p.in_product.unwrap_or(true))
        .collect();
    let recursos: Vec<&Bridge> = bridges.iter().filter(|p| is_recurso(p)).collect();

    let tiras = [
        (
            "projects".to_owned(),
            catalogs.len().to_string(),
            "joined by their literals".to_owned(),
        ),
        (
            "calls".to_owned(),
            exact.len().to_string(),
            "exact identifier, in production".to_owned(),
        ),
        (
            "shared state".to_owned(),
            recursos.len().to_string(),
            "tables and RPCs touched by 2+".to_owned(),
        ),
        (
            "tests only".to_owned(),
            solo_test.len().to_string(),
            "they prove no production relation".to_owned(),
        ),
    ];
    let html_tiras = tiras_html(&tiras);

    let mut parts: Vec<String> = vec![format!(
        "<section>\n      <h2>How the projects join</h2>\n      <p class=\"sub\">The seam between repositories is made of <b>strings</b>, not symbols:\n      nobody imports a function from the other side. The solid arrow is a call — somebody\n      writes the other's identifier. The dashed one is shared state.</p>\n      {}\n    </section>",
        figure_html(
            &bridge_diagram(bridges, catalogs),
            "Solid arrow = call · dashed = same table, never calling each other."
        )
    )];

    if !exact.is_empty() {
        let rows: Vec<Vec<String>> = periods(&exact, 40)
            .iter()
            .map(|p| {
                vec![
                    format!("<code>{}</code>", e(&p.literal)),
                    e(&p.kind),
                    format!(
                        "{} → <b>{}</b>",
                        e(p.from.as_deref().unwrap_or("")),
                        e(p.to.as_deref().unwrap_or(""))
                    ),
                    p.usos.to_string(),
                ]
            })
            .collect();
        parts.push(format!(
            "<section>\n          <h2>Calls</h2>\n          <p class=\"sub\">What holds each one up is that both sides write the same identifier, not\n          something similar — the same criterion as the unambiguous edges\n          inside a project.</p>\n          {}\n        </section>",
            table(&[("literal", false), ("kind", false), ("direction", false), ("uses", true)], &rows)
        ));
    }

    if !recursos.is_empty() {
        let rows: Vec<Vec<String>> = periods(&recursos, 40)
            .iter()
            .map(|p| {
                vec![
                    format!("<code>{}</code>", e(&p.literal)),
                    e(&p.kind),
                    p.compartido_por
                        .as_ref()
                        .map(|cp| cp.iter().map(|x| e(x)).collect::<Vec<_>>().join(" + "))
                        .unwrap_or_default(),
                    p.usos.to_string(),
                ]
            })
            .collect();
        parts.push(format!(
            "<section>\n          <h2>Shared state</h2>\n          <p class=\"sub\">Tables and RPCs touched by two or more projects <b>without calling each\n          other</b>. It appears in no call graph, and here it is the most sensitive relation:\n          the frontend reads the database directly under RLS and the backend writes with\n          service_role, so the table is the only point where they meet.</p>\n          {}\n        </section>",
            table(&[("resource", false), ("kind", false), ("touched by", false), ("uses", true)], &rows)
        ));
    }

    if !solo_test.is_empty() {
        parts.push(format!(
            "<div class=\"nota warning\"><strong>{} literals only in\n          tests.</strong> A project names them solely from its own suite, so they prove no\n          production relation. Counting them exaggerated the seam by 5×.</div>",
            solo_test.len()
        ));
    }

    parts.push(
        "<div class=\"nota\"><strong>What it does NOT say.</strong> A dynamically\n      built literal is not detected: the bias runs toward the false negative, never toward\n      inventing an edge. And only projects declaring <code>[seams]</code> are included —\n      with no declaration there is nothing to join.</div>"
            .to_owned(),
    );

    wrap(
        "Workspace bridges",
        &parts.concat(),
        comando,
        &html_tiras,
        None,
        "workspace",
    )
}

fn periods<'a>(rows: &[&'a Bridge], n: usize) -> Vec<&'a Bridge> {
    rows.iter().take(n).copied().collect()
}

fn to_journey(node: &StepNode) -> JourneyNode {
    JourneyNode {
        name: node.name.clone(),
        loc: node.loc.clone(),
        id: node.id.clone(),
        steps: node.steps.iter().map(to_journey).collect(),
        veces: node.times.unwrap_or(1) as i64,
        ejecutado: node.ejecutado,
        already_told: node
            .already_told
            .as_ref()
            .map(|s| serde_json::Value::String(s.clone())),
        hidden: node.hidden.map(|h| h as i64).unwrap_or(0),
    }
}

/// The sequence as a page (`render_sequence`): the journey diagram on
/// top, the step-by-step narrative below, runtime marks beside each step.
pub fn render_sequence(
    result: &TraceOutcome,
    comando: &str,
    lane_of: &dyn Fn(&str) -> String,
) -> String {
    let r = match result {
        TraceOutcome::Error(err) => {
            let body = format!("<div class=\"nota warning\">{}</div>", e(err));
            return wrap("sequence", &body, comando, "", None, "sequence");
        }
        TraceOutcome::Traced(r) => r.as_ref(),
    };

    // Every step in written order (notes ride on the step they
    // belong to), then folded into segments of consecutive steps
    // in one lane — the same partition the journey drawing folds
    // (T-DIA-04). Every row declares its step count in
    // `data-count`, so the counts on the page add back to the
    // declared total; a folded group opens on choosing it.
    struct StepEntry<'a> {
        node: &'a StepNode,
        depth: usize,
        lane: String,
        notes: Vec<String>,
    }
    fn notes_of(n: &StepNode) -> Vec<String> {
        let mut v = Vec::new();
        if let Some(off) = n.off_path.filter(|v| *v > 0) {
            v.push(format!("{off} calls that do not lead to the target"));
        }
        if n.pruned > 0 {
            v.push(format!("{} more calls, not expanded", n.pruned));
        }
        v
    }
    fn sello_de(p: &StepNode) -> String {
        match p.ejecutado {
            Some(true) => "<b title='seen executing'>✓</b>".to_owned(),
            Some(false) => {
                "<span title='not observed — it does NOT mean it does not happen'>·</span>"
                    .to_owned()
            }
            None => String::new(),
        }
    }
    fn name_html(entry: &StepEntry<'_>, with_times: bool) -> String {
        let indent = "&nbsp;".repeat(entry.depth * 4);
        let repeats = if entry.node.repeats.unwrap_or(false) {
            " ↻"
        } else {
            ""
        };
        let times = match entry.node.times {
            Some(t) if with_times && t > 1 => format!(" ×{t}"),
            _ => String::new(),
        };
        let mut out = format!(
            "{indent}{}{repeats}{times}",
            e(&entry.node.name)
        );
        for note in &entry.notes {
            out.push_str(&format!("<br>{indent}<i>{}</i>", e(note)));
        }
        out
    }
    let mut entries: Vec<StepEntry<'_>> = Vec::new();
    let (mut si, mut no) = (0usize, 0usize);
    fn collect<'a>(
        parent: &'a StepNode,
        depth: usize,
        lane_of: &dyn Fn(&str) -> String,
        entries: &mut Vec<StepEntry<'a>>,
        si: &mut usize,
        no: &mut usize,
    ) {
        for p in &parent.steps {
            match p.ejecutado {
                Some(true) => *si += 1,
                Some(false) => *no += 1,
                None => {}
            }
            entries.push(StepEntry {
                node: p,
                depth,
                lane: lane_of(&p.id),
                notes: notes_of(p),
            });
            collect(p, depth + 1, lane_of, entries, si, no);
        }
    }
    collect(&r.tree, 0, lane_of, &mut entries, &mut si, &mut no);
    let step_total = entries.len();
    let mut segments: Vec<Vec<usize>> = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        match segments.last_mut() {
            Some(members) if entries[*members.last().expect("segment")].lane == entry.lane => {
                members.push(i)
            }
            _ => segments.push(vec![i]),
        }
    }
    let segment_count = segments.len();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row_attrs: Vec<String> = Vec::new();
    for members in &segments {
        if members.len() == 1 {
            let entry = &entries[members[0]];
            rows.push(vec![
                sello_de(entry.node),
                name_html(entry, false),
                e(&entry.lane),
                e(&entry.node.loc),
            ]);
            row_attrs.push(" data-count=\"1\"".to_owned());
        } else {
            let first = &entries[members[0]];
            let last = &entries[*members.last().expect("segment")];
            let items: String = members
                .iter()
                .map(|&i| {
                    let entry = &entries[i];
                    let sello = sello_de(entry.node);
                    let sello = if sello.is_empty() {
                        sello
                    } else {
                        format!("{sello} ")
                    };
                    format!(
                        "<li>{sello}{} <code>{}</code></li>",
                        name_html(entry, true),
                        e(&entry.node.loc)
                    )
                })
                .collect();
            let grupo_si = members
                .iter()
                .filter(|&&i| entries[i].node.ejecutado == Some(true))
                .count();
            let grupo_no = members
                .iter()
                .filter(|&&i| entries[i].node.ejecutado == Some(false))
                .count();
            let mut seal = Vec::new();
            if grupo_si > 0 {
                seal.push(format!("✓{grupo_si}"));
            }
            if grupo_no > 0 {
                seal.push(format!("·{grupo_no}"));
            }
            let n = members.len();
            rows.push(vec![
                seal.join(" "),
                format!(
                    "<details class=\"grupo-pasos\"><summary>{} … {} · {n} consecutive steps · {}</summary><ul>{items}</ul></details>",
                    e(&first.node.name),
                    e(&last.node.name),
                    e(&first.lane)
                ),
                e(&first.lane),
                format!("{} … {}", e(&first.node.loc), e(&last.node.loc)),
            ]);
            row_attrs.push(format!(" data-count=\"{n}\""));
        }
    }
    for note in notes_of(&r.tree) {
        rows.push(vec![
            String::new(),
            format!("<i>{}</i>", e(&note)),
            String::new(),
            String::new(),
        ]);
        row_attrs.push(String::new());
    }

    let dst_part = match &r.dst {
        Some(d) => format!(" · dst <code>{}</code>", e(d)),
        None => String::new(),
    };
    let mut body: Vec<String> = vec![
        format!("<h2>{}</h2>", e(&r.entry)),
        format!(
            "<p class=\"sub\">starts at <code>{}</code>{dst_part} · {step_total} steps</p>",
            e(&r.starts_at)
        ),
    ];
    body.push(
        "<div class=\"nota\">The order is the <b>WRITTEN</b> one, not the executed one: a call inside an <code>if</code> shows up anyway, and a dynamically dispatched one does not.</div>"
            .to_owned(),
    );
    if si > 0 || no > 0 {
        body.push(format!(
            "<div class=\"nota\">Runtime: <b>{si}</b> steps seen executing, <b>{no}</b> not observed. <b>«not observed» is not «does not happen»</b> — it may sit behind an <code>if</code>, outside the measured window, or in a process with no probe. It confirms, never refutes.</div>"
        ));
    }

    let tree = JourneyTree {
        steps: r.tree.steps.iter().map(to_journey).collect(),
    };
    body.push(format!(
        "<div class=\"journey-marco\">{}</div><p class=\"sub\">time runs to the right · each lane change is a change of hands · <b>dashed</b> = crosses repository · filled = seen executing, hollow = not observed · {step_total} steps folded into {segment_count} groups (consecutive steps in one lane share one mark); open a group in the table to see its steps · the drawing scrolls sideways when it outgrows the column</p>",
        journey::draw(&tree, lane_of)
    ));
    body.push(table_with_attrs(
        &[
            ("", false),
            ("step", false),
            ("lane", false),
            ("where", false),
        ],
        &rows,
        &row_attrs,
    ));

    wrap(
        &e(&r.entry),
        &body.join("\n"),
        comando,
        "",
        None,
        "sequence",
    )
}
