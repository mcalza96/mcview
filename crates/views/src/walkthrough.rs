//! Walkthrough — a journey as a figure: lanes, stages in order, cuts as bands.
//!
//! Rust mirror of `render/walkthrough.py`. The spec arrives as TOML
//! (`load`); every stage's `verify` target must resolve through the
//! caller-supplied resolver (`verify`, same `(ids, err)` contract as
//! `project.resolve` / `locks._resolve` — the journey port takes its
//! `lane_of` the same way); `draw` renders the SVG from the spec plus
//! the blueprint's cuts and caveats, and `to_png` keeps the optional
//! contract: no converter on the machine, no file.
//!
//! Parity notes:
//!
//! * caveats arrive as an ordered slice, not a map: Python iterates
//!   the dict it receives (the blueprint passes `CAVEATS` order),
//!   and a `BTreeMap` would sort the footer into another order;
//! * `stage.lane` is required at parse time: Python loads it and
//!   crashes with `KeyError` mid-draw, while `verify` already flags
//!   it — failing at `load` with the field named says the same
//!   thing earlier;
//! * the `ojo` mark Python sets on a declared cut the blueprint does
//!   not confirm is write-only there (nothing reads it back), so the
//!   port does not carry it: the SVG is identical either way;
//! * every float the figure emits is an integer value formatted
//!   `:.0f`, except `yy + h / 2` on the arrows, which can land on
//!   `.5` — both sides round the exact binary value half to even,
//!   so `f0` matches.

use crate::blueprint::BlueprintCut;
use crate::figure;
use crate::tokens::LIGHT;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Measured in a browser: an UPPER bound on advance width, so wrapping
/// breaks early and never overlaps. Same values as `CHAR_W` (`titulo`
/// has no reader in `draw` on either side, so only the two used here
/// are carried).
const AVANCE_NOTA: f64 = 6.3;
const AVANCE_MEDIDA: f64 = 6.0;

const BOX_W: i64 = 300;
const BOX_MIN_H: i64 = 96;
const MARGIN: i64 = 28;
const GAP: i64 = 18;
const WIDTH: i64 = 1360;

fn tok(name: &str) -> &str {
    LIGHT
        .iter()
        .find(|(k, _)| *k == name)
        .map(|(_, v)| *v)
        .unwrap_or("")
}

/// Python `f"{v:.0f}"`: the figure only emits integer values and
/// `.5` arrow midpoints, both rounded half to even on either side.
fn f0(v: f64) -> String {
    format!("{v:.0}")
}

/// One `[[lane]]`: the stages it holds, in the order they appear.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Lane {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub alternatives: bool,
}

/// One `[[stage]]`: a box the tool must be able to check.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Stage {
    pub lane: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub measured: Option<String>,
    #[serde(default)]
    pub verify: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
}

/// One `[[cut]]`: where the flow is dispatched by name.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SpecCut {
    #[serde(default)]
    pub after: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub at: Option<String>,
    #[serde(default)]
    pub id: Option<String>,
}

/// The whole SPEC: lanes, stages and cuts, as `load` reads them.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct WalkthroughSpec {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub lane: Vec<Lane>,
    #[serde(default)]
    pub stage: Vec<Stage>,
    #[serde(default)]
    pub cut: Vec<SpecCut>,
}

/// The SPEC off disk. Same fields Python's `load` returns; I/O and
/// TOML failures come back as `Err`, named with the path.
pub fn load(path: &str) -> Result<WalkthroughSpec, String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("walkthrough: cannot read {path}: {e}"))?;
    toml::from_str(&text).map_err(|e| format!("walkthrough: cannot parse {path}: {e}"))
}

/// Every `verify` target must resolve. Mirrors `walkthrough.verify`,
/// including the failure texts: the resolver answers `(ids, err)` like
/// `project.resolve` does, and an empty `ids` with no error still
/// fails — resolving to nothing is not resolving.
pub fn verify(
    spec: &WalkthroughSpec,
    resolve: &dyn Fn(&str) -> (Vec<String>, Option<String>),
) -> Vec<String> {
    let mut failures = Vec::new();
    for st in &spec.stage {
        let title = st.title.as_deref().unwrap_or("?");
        match st.verify.as_deref().filter(|t| !t.is_empty()) {
            None => failures.push(format!("stage «{title}»: no `verify` — it cannot be checked")),
            Some(target) => {
                let (ids, err) = resolve(target);
                if err.is_some() || ids.is_empty() {
                    let mut msg = format!("stage «{title}»: «{target}» does not resolve");
                    if let Some(e) = err {
                        msg.push_str(&format!(" — {e}"));
                    }
                    failures.push(msg);
                }
            }
        }
    }
    let lanes: BTreeSet<&str> = spec.lane.iter().map(|l| l.id.as_str()).collect();
    for st in &spec.stage {
        if !lanes.contains(st.lane.as_str()) {
            let title = st.title.as_deref().unwrap_or("?");
            failures.push(format!(
                "stage «{title}»: lane «{}» not declared",
                st.lane
            ));
        }
    }
    for c in &spec.cut {
        let after = c.after.as_deref().unwrap_or("None");
        if c.after.as_deref().is_none_or(|a| !lanes.contains(a)) {
            failures.push(format!(
                "cut after «{after}»: that lane is not declared"
            ));
        }
    }
    failures
}

/// Word wrap by MEASURED width, not by character count — an upper
/// bound, so it breaks early and never late. Mirrors `_wrap`.
fn wrap(text: &str, width_px: f64, advance: f64) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if candidate.chars().count() as f64 * advance <= width_px || current.is_empty() {
            current = candidate;
        } else {
            lines.push(current);
            current = word.to_owned();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn box_height(st: &Stage) -> i64 {
    let n = wrap(
        st.note.as_deref().unwrap_or(""),
        (BOX_W - 32) as f64,
        AVANCE_NOTA,
    )
    .len() as i64;
    let m = wrap(
        st.measured.as_deref().unwrap_or(""),
        (BOX_W - 32) as f64,
        AVANCE_MEDIDA,
    )
    .len() as i64;
    BOX_MIN_H.max(46 + n * 17 + if m > 0 { 14 + m * 15 } else { 0 })
}

/// A cut as drawn: spec-declared ones carry `after`, blueprint ones
/// never do (their dicts have no `after` key), so only the spec can
/// draw a band. Mirrors how `draw` picks `declared or list(cuts)`.
struct Banda {
    after: Option<String>,
    text: Option<String>,
    kind: String,
    at_or_id: Option<String>,
}

fn non_empty(s: Option<&String>) -> Option<String> {
    s.filter(|v| !v.is_empty()).cloned()
}

/// The SVG for the spec. `cuts` and `caveats` are the blueprint's
/// (`mcview.py` passes `r["cuts"]` and `r["caveats"]`); caveats keep
/// the caller's order. Mirrors `walkthrough.draw` line for line.
pub fn draw(
    spec: &WalkthroughSpec,
    cuts: &[BlueprintCut],
    caveats: &[(String, String)],
) -> String {
    // The cuts the blueprint really has, by `at` or `id` — only read
    // for the write-only `ojo` mark in Python, kept here for the shape.
    let real: BTreeSet<String> = cuts
        .iter()
        .map(|c| {
            let at = c.at.clone().flatten().unwrap_or_default();
            if at.is_empty() {
                c.id.clone().unwrap_or_default()
            } else {
                at
            }
        })
        .collect();
    let _ = real;
    let declared: Vec<Banda> = spec
        .cut
        .iter()
        .map(|c| Banda {
            after: non_empty(c.after.as_ref()),
            text: non_empty(c.text.as_ref()),
            kind: c.kind.clone().unwrap_or_else(|| "declared".to_owned()),
            at_or_id: non_empty(c.at.as_ref()).or_else(|| non_empty(c.id.as_ref())),
        })
        .collect();
    let bandas: Vec<Banda> = if declared.is_empty() {
        cuts.iter()
            .map(|c| Banda {
                after: None,
                text: None,
                kind: c.kind.clone(),
                at_or_id: c
                    .at
                    .clone()
                    .flatten()
                    .filter(|s| !s.is_empty())
                    .or_else(|| c.id.clone()),
            })
            .collect()
    } else {
        declared
    };

    let mut by_lane: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, st) in spec.stage.iter().enumerate() {
        by_lane.entry(st.lane.as_str()).or_default().push(i);
    }

    // ── layout, computed before a single element is emitted ──
    let usable: i64 = WIDTH - 2 * MARGIN;
    let per_row: usize = (((usable - 2 * GAP) / (BOX_W + GAP)).max(1)) as usize;
    let mut cut_after: BTreeMap<&str, &Banda> = BTreeMap::new();
    for b in &bandas {
        if let Some(a) = b.after.as_deref() {
            cut_after.insert(a, b);
        }
    }
    struct Tramo {
        lane: usize,
        y: i64,
        height: i64,
        rows: Vec<Vec<usize>>,
        row_heights: Vec<i64>,
    }
    let mut plan: Vec<Tramo> = Vec::new();
    let mut y: i64 = 96;
    for (li, lane) in spec.lane.iter().enumerate() {
        let stages: &[usize] = by_lane.get(lane.id.as_str()).map(Vec::as_slice).unwrap_or(&[]);
        let mut rows: Vec<Vec<usize>> = stages
            .chunks(per_row)
            .map(<[usize]>::to_vec)
            .collect();
        if rows.is_empty() {
            rows.push(Vec::new());
        }
        let row_heights: Vec<i64> = rows
            .iter()
            .map(|r| {
                r.iter()
                    .map(|&i| box_height(&spec.stage[i]))
                    .max()
                    .unwrap_or(40)
            })
            .collect();
        let height: i64 =
            44 + row_heights.iter().sum::<i64>() + GAP * (rows.len() as i64 - 1) + 18;
        plan.push(Tramo {
            lane: li,
            y,
            height,
            rows,
            row_heights,
        });
        y += height + 20;
        if cut_after.contains_key(lane.id.as_str()) {
            y += 74;
        }
    }
    // MEASURED, not estimated: the footer is computed from the wrapped
    // lines so the last caveat never falls outside the viewBox.
    let lineas_pie: i64 = caveats
        .iter()
        .map(|(k, v)| {
            wrap(&format!("· {k}: {v}"), (usable - 10) as f64, AVANCE_NOTA).len() as i64 + 1
        })
        .sum();
    let total_h: i64 = y + 46 + 21 + lineas_pie * 16 + 24;

    let n_stages = spec.stage.len();
    let titulo = spec.title.as_deref().unwrap_or("recorrido");
    let base = spec
        .subtitle
        .as_deref()
        .filter(|s| !s.is_empty())
        .or(spec.title.as_deref())
        .unwrap_or("recorrido");
    let mut desc = format!("{base} {n_stages} stages grouped into {} lanes", plan.len());
    if !bandas.is_empty() {
        desc.push_str(&format!(
            ", with {} cut(s) where the flow is dispatched by name",
            bandas.len()
        ));
    }
    desc.push_str(&format!(
        ". {} caveat(s) stated at the foot.",
        caveats.len()
    ));

    let mut o: Vec<String> = vec![
        figure::open_svg(
            "wt",
            WIDTH as f64,
            total_h as f64,
            titulo,
            &desc,
            None,
            "font-family=\"-apple-system,Segoe UI,Helvetica,Arial,sans-serif\"",
        ),
        format!(
            "<rect width=\"{WIDTH}\" height=\"{total_h}\" fill=\"{}\"/>",
            tok("panel")
        ),
    ];

    o.push(format!(
        "<text x=\"{MARGIN}\" y=\"46\" font-size=\"27\" font-weight=\"700\" fill=\"{}\">{}</text>",
        tok("ink"),
        figure::escape(titulo),
    ));
    if spec.subtitle.as_deref().filter(|s| !s.is_empty()).is_some() {
        o.push(format!(
            "<text x=\"{MARGIN}\" y=\"72\" font-size=\"13\" fill=\"{}\">{}</text>",
            tok("muted"),
            figure::escape(spec.subtitle.as_deref().unwrap_or("")),
        ));
    }

    for p in &plan {
        let lane = &spec.lane[p.lane];
        let (y0, height) = (p.y, p.height);
        let tint = lane.color.as_deref().unwrap_or(tok("ground"));
        o.push(format!(
            "<rect x=\"{MARGIN}\" y=\"{y0}\" width=\"{usable}\" height=\"{height}\" rx=\"14\" fill=\"{tint}\" stroke=\"{}\"/>",
            tok("rule"),
        ));
        let nombre = lane.title.as_deref().unwrap_or(&lane.id).to_uppercase();
        o.push(format!(
            "<text x=\"{}\" y=\"{}\" font-size=\"11.5\" font-weight=\"700\" letter-spacing=\"1.1\" fill=\"{}\">{}</text>",
            MARGIN + 20,
            y0 + 26,
            tok("soft"),
            figure::escape(&nombre),
        ));

        let mut yy = y0 + 44;
        for (row, alto) in p.rows.iter().zip(p.row_heights.iter()) {
            for (i, &si) in row.iter().enumerate() {
                let st = &spec.stage[si];
                let x = MARGIN + 20 + i as i64 * (BOX_W + GAP);
                let h = box_height(st);
                o.push(format!(
                    "<rect x=\"{x}\" y=\"{yy}\" width=\"{BOX_W}\" height=\"{h}\" rx=\"10\" fill=\"{}\" stroke=\"{}\"/>",
                    tok("panel"),
                    st.color.as_deref().unwrap_or(tok("rule")),
                ));
                o.push(format!(
                    "<text x=\"{}\" y=\"{}\" font-size=\"14\" font-weight=\"700\" fill=\"{}\">{}</text>",
                    x + 16,
                    yy + 26,
                    tok("ink"),
                    figure::escape(st.title.as_deref().unwrap_or("")),
                ));
                let mut ty = yy + 46;
                for ln in wrap(
                    st.note.as_deref().unwrap_or(""),
                    (BOX_W - 32) as f64,
                    AVANCE_NOTA,
                ) {
                    o.push(format!(
                        "<text x=\"{}\" y=\"{ty}\" font-size=\"11.5\" fill=\"{}\">{}</text>",
                        x + 16,
                        tok("ink_soft"),
                        figure::escape(&ln),
                    ));
                    ty += 17;
                }
                if let Some(measured) = st.measured.as_deref().filter(|s| !s.is_empty()) {
                    ty += 8;
                    for ln in wrap(measured, (BOX_W - 32) as f64, AVANCE_MEDIDA) {
                        o.push(format!(
                            "<text x=\"{}\" y=\"{ty}\" font-size=\"11\" font-weight=\"600\" fill=\"{}\">{}</text>",
                            x + 16,
                            tok("accent"),
                            figure::escape(&ln),
                        ));
                        ty += 15;
                    }
                }
                // The arrow to the next stage: horizontal, INSIDE the
                // row. Never diagonal — and never across ALTERNATIVAS:
                // two doors are not two steps.
                if i + 1 < row.len() && !lane.alternatives {
                    let xa = x + BOX_W;
                    o.push(format!(
                        "<path d=\"M {} {} H {}\" stroke=\"{}\" stroke-width=\"1.6\" marker-end=\"url(#wt-arrow)\"/>",
                        xa + 3,
                        f0(yy as f64 + h as f64 / 2.0),
                        xa + GAP - 4,
                        tok("soft"),
                    ));
                }
            }
            yy += alto + GAP;
        }

        if let Some(cut) = cut_after.get(lane.id.as_str()) {
            let yc = y0 + height + 12;
            o.push(format!(
                "<rect x=\"{MARGIN}\" y=\"{yc}\" width=\"{usable}\" height=\"52\" rx=\"8\" fill=\"{}\" stroke=\"{}\" stroke-width=\"2\" stroke-dasharray=\"9 6\"/>",
                tok("warn_soft"),
                tok("warn"),
            ));
            let txt = cut.text.clone().unwrap_or_else(|| {
                format!(
                    "CUT — {} {}: the target is chosen BY NAME. No call crosses this line.",
                    cut.kind,
                    cut.at_or_id.as_deref().unwrap_or(""),
                )
            });
            o.push(format!(
                "<text x=\"{}\" y=\"{}\" font-size=\"13\" font-weight=\"700\" text-anchor=\"middle\" fill=\"{}\">{}</text>",
                f0(WIDTH as f64 / 2.0),
                yc + 31,
                tok("warn_ink"),
                figure::escape(&txt),
            ));
        }
    }

    let mut yf = y + 24;
    o.push(format!(
        "<text x=\"{MARGIN}\" y=\"{yf}\" font-size=\"12.5\" font-weight=\"700\" fill=\"{}\">What this figure does NOT claim</text>",
        tok("ink"),
    ));
    for (k, v) in caveats {
        yf += 14;
        for ln in wrap(&format!("· {k}: {v}"), (usable - 10) as f64, AVANCE_NOTA) {
            o.push(format!(
                "<text x=\"{MARGIN}\" y=\"{yf}\" font-size=\"11\" fill=\"{}\">{}</text>",
                tok("muted"),
                figure::escape(&ln),
            ));
            yf += 16;
        }
    }

    o.push(format!(
        "<defs><marker id=\"wt-arrow\" markerWidth=\"7\" markerHeight=\"7\" refX=\"6\" refY=\"3.5\" orient=\"auto\"><path d=\"M0,0 L7,3.5 L0,7 z\" fill=\"{}\"/></marker></defs>",
        tok("soft"),
    ));
    o.push("</svg>".to_owned());
    o.join("\n")
}

#[cfg(unix)]
fn can_run(p: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.is_file()
        && p.metadata()
            .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn can_run(p: &std::path::Path) -> bool {
    p.is_file()
}

/// The raster converter on `PATH`, if any. `rsvg-convert` first,
/// `cairosvg` second — the same order `to_png` probes them in.
pub fn find_converter() -> Option<String> {
    let path = std::env::var_os("PATH")?;
    for name in ["rsvg-convert", "cairosvg"] {
        for dir in std::env::split_paths(&path) {
            let p = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            if can_run(&p) {
                return Some(p.to_string_lossy().into_owned());
            }
        }
    }
    None
}

/// PNG only if a converter is already on the machine — mirroring
/// `to_png`: without one it returns `None` and writes nothing; with
/// one it renders through a `.svg` sidecar (removed afterwards) and
/// returns the destination. A failing converter also yields `None`.
pub fn to_png(svg: &str, destino: &str) -> Option<String> {
    to_png_with(svg, destino, find_converter().as_deref())
}

/// `to_png` with the converter given explicitly: `None` is the
/// no-converter branch, which the suite asserts writes no file.
pub fn to_png_with(svg: &str, destino: &str, converter: Option<&str>) -> Option<String> {
    let conv = converter?;
    let tmp = format!("{destino}.svg");
    if std::fs::write(&tmp, svg.as_bytes()).is_err() {
        return None;
    }
    let out = if conv.ends_with("cairosvg") {
        std::process::Command::new(conv)
            .args([&tmp, "-o", destino])
            .output()
    } else {
        std::process::Command::new(conv)
            .args(["-w", "2400", &tmp, "-o", destino])
            .output()
    };
    let ok = out.is_ok_and(|o| o.status.success());
    let _ = std::fs::remove_file(&tmp);
    if ok { Some(destino.to_owned()) } else { None }
}
