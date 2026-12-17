//! Journey — the turn as a timeline: horizontal lanes, time running right.
//!
//! Rust mirror of `render/journey.py`. The drawing is SVG (no canvas, no
//! JS): lanes in order of appearance, orthogonal elbows between steps,
//! hollow outlines for steps not seen executing, `×N` repeats and the
//! counts declared in `<desc>`. The tree is flattened in call order;
//! depth is kept as data but stops being the axis, exactly as Python.

use crate::figure;
use crate::tokens::TONES;
use serde::{Deserialize, Serialize};

pub const ALTO_CARRIL: i64 = 62;
pub const ANCHO_PASO: i64 = 132;
pub const MARGEN_IZQ: i64 = 208;
pub const MARGEN_SUP: i64 = 56;
pub const RADIO: i64 = 7;

/// One step of the input tree, mirroring the dicts `journey.draw` reads.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct JourneyNode {
    pub name: String,
    pub loc: String,
    pub id: String,
    #[serde(default)]
    pub steps: Vec<JourneyNode>,
    #[serde(default = "default_veces")]
    pub veces: i64,
    #[serde(default)]
    pub ejecutado: Option<bool>,
    #[serde(default)]
    pub already_told: Option<serde_json::Value>,
    #[serde(default)]
    pub hidden: i64,
}

fn default_veces() -> i64 {
    1
}

/// The input tree: `{"steps": [...]}` as `draw` receives it in `r["tree"]`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct JourneyTree {
    #[serde(default)]
    pub steps: Vec<JourneyNode>,
}

/// One step flattened in call order.
#[derive(Debug, Clone, PartialEq)]
pub struct FlatStep {
    pub name: String,
    pub loc: String,
    pub lane: String,
    pub veces: i64,
    pub ejecutado: Option<bool>,
    pub echo_note: bool,
    pub hidden: i64,
}

fn truthy(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Null => false,
        serde_json::Value::Bool(b) => *b,
        serde_json::Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        serde_json::Value::String(s) => !s.is_empty(),
        serde_json::Value::Array(a) => !a.is_empty(),
        serde_json::Value::Object(o) => !o.is_empty(),
    }
}

/// The tree flattened into a list in call order. Mirrors `_flatten`.
pub fn flatten(tree: &JourneyTree, lane_of: &dyn Fn(&str) -> String) -> Vec<FlatStep> {
    let mut out = Vec::new();
    fn descend(node: &JourneyNode, lane_of: &dyn Fn(&str) -> String, out: &mut Vec<FlatStep>) {
        for p in &node.steps {
            out.push(FlatStep {
                name: p.name.clone(),
                loc: p.loc.clone(),
                lane: lane_of(&p.id),
                veces: p.veces,
                ejecutado: p.ejecutado,
                echo_note: p.already_told.as_ref().is_some_and(truthy),
                hidden: p.hidden,
            });
            descend(p, lane_of, out);
        }
    }
    let root = JourneyNode {
        name: String::new(),
        loc: String::new(),
        id: String::new(),
        steps: tree.steps.clone(),
        veces: 1,
        ejecutado: None,
        already_told: None,
        hidden: 0,
    };
    descend(&root, lane_of, &mut out);
    out
}

/// A lane's repository, or empty if the map covers only one. Mirrors
/// `_project` (splitting on `▸` only when it exists).
pub fn project(lane: &str) -> &str {
    match lane.find('▸') {
        Some(i) => &lane[..i],
        None => "",
    }
}

/// Python `str(float)`: integral floats keep their `.0`.
fn py_num(v: f64) -> String {
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{v:.1}")
    } else {
        format!("{v}")
    }
}

fn first_n(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

/// The SVG for the flattened steps. `lane_of` maps a step id to its
/// lane, as the Python caller passes. Mirrors `journey.draw`, including
/// the `<p>no steps</p>` empty case.
pub fn draw(tree: &JourneyTree, lane_of: &dyn Fn(&str) -> String) -> String {
    let steps = flatten(tree, lane_of);
    if steps.is_empty() {
        return "<p>no steps</p>".to_owned();
    }

    let mut lanes: Vec<String> = Vec::new();
    for p in &steps {
        if !lanes.contains(&p.lane) {
            lanes.push(p.lane.clone());
        }
    }
    let mut projects: Vec<String> = Vec::new();
    for c in &lanes {
        let pr = project(c).to_owned();
        if !projects.contains(&pr) {
            projects.push(pr);
        }
    }

    let row = |c: &str| lanes.iter().position(|l| l == c).unwrap_or(0);
    let y =
        |c: &str| MARGEN_SUP as f64 + row(c) as f64 * ALTO_CARRIL as f64 + ALTO_CARRIL as f64 / 2.0;
    let x = |i: usize| MARGEN_IZQ + i as i64 * ANCHO_PASO;
    let tone = |c: &str| {
        let idx = projects.iter().position(|p| p == project(c)).unwrap_or(0);
        TONES[idx % TONES.len()]
    };

    let w = MARGEN_IZQ + steps.len() as i64 * ANCHO_PASO + 80;
    let h = MARGEN_SUP + lanes.len() as i64 * ALTO_CARRIL + 40;

    let cruces = (0..steps.len().saturating_sub(1))
        .filter(|&i| project(&steps[i].lane) != project(&steps[i + 1].lane))
        .count();
    let vistos = steps.iter().filter(|p| p.ejecutado == Some(true)).count();

    let mut o = vec![figure::open_svg(
        "journey",
        w as f64,
        h as f64,
        "the turn's sequence by lanes",
        &format!(
            "{} steps in order across {} lanes, {cruces} of them crossing between repositories; {vistos} were seen executing.",
            steps.len(),
            lanes.len()
        ),
        None,
        "class=\"journey\"",
    )];

    for c in &lanes {
        let yy = MARGEN_SUP + row(c) as i64 * ALTO_CARRIL;
        if row(c) % 2 == 0 {
            o.push(format!(
                "<rect x=\"0\" y=\"{yy}\" width=\"{w}\" height=\"{ALTO_CARRIL}\" class=\"banda\"/>"
            ));
        }
        o.push(format!(
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" class=\"riel\" stroke=\"{}\"/>",
            MARGEN_IZQ - 16,
            py_num(y(c)),
            w - 40,
            py_num(y(c)),
            tone(c)
        ));
        let label = c.split('▸').next_back().unwrap_or(c);
        let proj = project(c);
        o.push(format!(
            "<text x=\"{}\" y=\"{}\" class=\"lane\" text-anchor=\"end\">{}</text>",
            MARGEN_IZQ - 26,
            py_num(y(c) - 3.0),
            figure::escape(label)
        ));
        if !proj.is_empty() {
            o.push(format!(
                "<text x=\"{}\" y=\"{}\" class=\"lane-proj\" text-anchor=\"end\" fill=\"{}\">{}</text>",
                MARGEN_IZQ - 26,
                py_num(y(c) + 11.0),
                tone(c),
                figure::escape(proj)
            ));
        }
    }

    for i in 0..steps.len().saturating_sub(1) {
        let (a, b) = (&steps[i], &steps[i + 1]);
        let (x1, y1) = (x(i), y(&a.lane));
        let (x2, y2) = (x(i + 1), y(&b.lane));
        let salta = a.lane != b.lane;
        let cruza_repo = project(&a.lane) != project(&b.lane);
        let kind = if cruza_repo {
            "salto cruce"
        } else if salta {
            "salto"
        } else {
            "sigue"
        };
        let middle = (x1 as f64 + x2 as f64) / 2.0;
        o.push(format!(
            "<path d=\"M{x1} {} H{} V{} H{x2}\" class=\"{kind}\"/>",
            py_num(y1),
            py_num(middle),
            py_num(y2)
        ));
    }

    for (i, p) in steps.iter().enumerate() {
        let (cx, cy) = (x(i), y(&p.lane));
        let t = tone(&p.lane);
        let seen = p.ejecutado;
        let relleno = if seen == Some(false) {
            "var(--panel)"
        } else {
            t
        };
        o.push(format!(
            "<g>{}<circle cx=\"{cx}\" cy=\"{}\" r=\"{RADIO}\" fill=\"{relleno}\" stroke=\"{t}\" stroke-width=\"2\" class=\"hito\"/></g>",
            figure::node_title(&format!("{} — {}", p.name, p.loc)),
            py_num(cy)
        ));
        if seen == Some(true) {
            o.push(format!(
                "<circle cx=\"{cx}\" cy=\"{}\" r=\"{}\" fill=\"none\" stroke=\"{t}\" stroke-width=\"1\" opacity=\".33\"/>",
                py_num(cy),
                RADIO + 5
            ));
        }
        let arriba = i % 2 == 0;
        let ty = if arriba {
            cy - RADIO as f64 - 11.0
        } else {
            cy + RADIO as f64 + 20.0
        };
        o.push(format!(
            "<text x=\"{cx}\" y=\"{}\" class=\"step\" text-anchor=\"middle\">{}</text>",
            py_num(ty),
            figure::escape(&first_n(&p.name, 26))
        ));
        let mut sub = Vec::new();
        if p.veces > 1 {
            sub.push(format!("×{}", p.veces));
        }
        if p.echo_note {
            sub.push(format!("↑ {} steps ya narrados", p.hidden));
        }
        if !sub.is_empty() {
            let ty2 = ty + if arriba { -12.0 } else { 13.0 };
            o.push(format!(
                "<text x=\"{cx}\" y=\"{}\" class=\"step-sub\" text-anchor=\"middle\">{}</text>",
                py_num(ty2),
                figure::escape(&sub.join(" · "))
            ));
        }
    }

    o.push("</svg>".to_owned());
    o.join("\n")
}

/// The stylesheet the page wraps the figure with. Verbatim from
/// `journey.CSS` (the page owns the frame; the figure owns the shape).
pub const CSS: &str = "
.journey-marco{overflow-x:auto; overflow-y:hidden; border:1px solid var(--line);
  border-radius:14px; background:var(--panel); padding:0 0 8px}
.journey{display:block; min-width:100%}
.journey .banda{fill:color-mix(in srgb, var(--ink) 3%, transparent)}
.journey .riel{stroke-width:2; opacity:.22}
.journey .sigue{fill:none; stroke:color-mix(in srgb, var(--ink) 22%, transparent);
  stroke-width:1.5}
.journey .salto{fill:none; stroke:color-mix(in srgb, var(--ink) 42%, transparent);
  stroke-width:2}
.journey .cruce{fill:none; stroke:var(--accent); stroke-width:2.5; stroke-dasharray:6 4}
.journey .lane{font:600 12.5px system-ui,sans-serif; fill:var(--ink)}
.journey .lane-proj{font:11px ui-monospace,monospace; opacity:.85}
.journey .step{font:12px ui-monospace,SFMono-Regular,monospace; fill:var(--ink)}
.journey .step-sub{font:600 10.5px system-ui,sans-serif; fill:var(--accent)}
.journey .hito{transition:r .12s ease-out}
.journey .hito:hover{r:10}
";
