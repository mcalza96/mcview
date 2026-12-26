//! Diagram layout (T-DIA-02): Sugiyama-style placement of the common
//! [`Diagram`](crate::diagram::Diagram) model — layer order from
//! [`crate::atlas::layers`] (which already breaks cycles), recompressed
//! to longest-path layers so a wide layer stays wide instead of
//! splitting into a tall stack, barycenter ordering inside each layer,
//! and orthogonal routing through dedicated channels.
//!
//! The routing is built so the lock geometry holds by construction:
//! horizontal runs live in the gaps between layers, each in its own
//! labelled band; vertical runs live in the vertical corridors between
//! column slots (or in the side margins), which no box ever enters.
//! Box widths come from the text they hold, with long names truncated
//! (the full name stays on the node, for the `<title>`).

use crate::atlas;
use crate::diagram::{ChangeState, Diagram, DiagramDiff, EdgeKind, SinceInfo};
use std::collections::BTreeMap;

pub const BOX_H: i32 = 62;
pub const NAME_FONT: f64 = 13.0;
pub const SUB_FONT: f64 = 11.0;
pub const LABEL_FONT: f64 = 11.0;
pub const EV_FONT: f64 = 10.0;
pub const LEGEND_FONT: f64 = 11.5;
const MIN_BOX_W: i32 = 128;
const MAX_BOX_W: i32 = 232;
const PAD_X: i32 = 14;
const TOP: i32 = 16;
const GAP_PAD: i32 = 6;
/// Weight-label rect height; the label is centred on its lane.
pub const LABEL_H: i32 = 14;
/// Gap top pad to the first track centre: label rects clear the
/// arrowhead that ends TIP_LEN below a box above (lock h).
const TOP_INSET: i32 = TIP_LEN + LABEL_H / 2 + 1;
/// Last track centre to the gap bottom: the label rect clears the
/// destination arrowhead that ends TIP_LEN above the box (lock h).
const BOT_INSET: i32 = LABEL_H / 2 + 1 + TIP_LEN;
/// Arrowhead length in px (the `<marker>` is `userSpaceOnUse`, so
/// every tip measures this regardless of stroke width). The drawn
/// stroke ends one tip-length short of the destination box: the
/// stroke terminates at the base of the tip.
pub const TIP_LEN: i32 = 10;
/// Tip half-width in px.
pub const TIP_HALF_W: i32 = 5;
/// Minimum edge-to-edge distance between parallel runs of distinct
/// arrows that overlap along their length (lock i): centre distance
/// must reach `(wa + wb) / 2 + EDGE_GAP`.
pub const EDGE_GAP: f64 = 5.0;
/// Minimum centre distance between two ports on the same box edge
/// (lock k).
pub const PORT_GAP: i32 = 12;
/// Sublane step inside a vertical corridor: `ceil((3.5 + 3.5) / 2 +
/// EDGE_GAP)` so even the two thickest parallel runs keep the gap.
const CORRIDOR_STEP: i32 = 9;
/// Minimum centre distance between neighbouring tracks in a gap.
const TRACK_MIN: i32 = 8;

/// Conservative per-character advance, in ems, at the given size.
/// Wide glyphs (`W`, `M`, `%`, `@`) cost almost an em; narrow ones a
/// third. This is the measure box widths and the locks are built on.
pub fn text_width(text: &str, size: f64) -> f64 {
    text.chars().map(|c| char_em(c) * size).sum()
}

fn char_em(c: char) -> f64 {
    match c {
        ' ' | 'i' | 'l' | 'I' | '|' | '.' | ',' | ':' | ';' | '\'' | '!' | 'j' | 't' | 'f' | 'r'
        | '·' => 0.34,
        'W' | 'M' | '%' | '@' => 0.95,
        'm' | 'w' => 0.88,
        'A'..='Z' => 0.72,
        '0'..='9' => 0.62,
        '_' | '<' | '>' => 0.62,
        '-' | '+' | '=' | '"' => 0.42,
        '/' | '\\' | '(' | ')' | '[' | ']' | '{' | '}' => 0.36,
        '…' => 0.9,
        '&' => 0.78,
        _ if (c as u32) >= 0x1100 => 1.0,
        _ if c.is_ascii_lowercase() => 0.58,
        _ => 0.62,
    }
}

/// `text` cut to `max` px at `size`, with a trailing `…` when cut.
pub fn truncate_to_width(text: &str, max: f64, size: f64) -> String {
    if text_width(text, size) <= max {
        return text.to_owned();
    }
    let ell = "…";
    let mut budget = (max - text_width(ell, size)).max(0.0);
    let mut out = String::new();
    for c in text.chars() {
        let w = char_em(c) * size;
        if w > budget {
            break;
        }
        budget -= w;
        out.push(c);
    }
    format!("{}…", out.trim_end())
}

/// Greedy word wrap to `max` px at `size` (one word longer than the
/// line stays whole on its own line).
pub fn wrap(text: &str, max: f64, size: f64) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        if cur.is_empty() {
            cur = word.to_owned();
        } else if text_width(&cur, size) + text_width(" ", size) + text_width(word, size) <= max
        {
            cur.push(' ');
            cur.push_str(word);
        } else {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_owned();
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// One placed box.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedNode {
    pub id: String,
    /// Full name (goes to the tooltip / `<title>`).
    pub name: String,
    /// Name as drawn (possibly truncated with `…`).
    pub display_name: String,
    pub sublabel: String,
    pub mass_pct: f64,
    pub symbols: usize,
    /// Change against the reference, when placed from a
    /// [`DiagramDiff`] (`--since`); `None` in a plain diagram.
    pub change: Option<ChangeState>,
    /// Row index, 0 at the top.
    pub row: usize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// One placed orthogonal arrow.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedEdge {
    pub from: String,
    pub to: String,
    pub kind: EdgeKind,
    pub weight: usize,
    /// Change against the reference with both weights' label, when
    /// placed from a [`DiagramDiff`]; `None` in a plain diagram.
    pub change: Option<ChangeState>,
    pub before_weight: Option<usize>,
    pub evidence: Vec<String>,
    /// Drawn against the layering (target not below the source).
    pub backward: bool,
    pub points: Vec<(i32, i32)>,
    pub stroke_width: f64,
    pub label: String,
    /// (x, y, w, h) of the weight label, inside its gap band.
    pub label_rect: (i32, i32, i32, i32),
    /// First evidence lines as drawn when the arrow is chosen, if any.
    pub evidence_text: Option<String>,
    pub evidence_rect: Option<(i32, i32, i32, i32)>,
}

/// What a legend line samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LegendKind {
    Uses,
    Implements,
    Backward,
    Added,
    Removed,
    Modified,
    Note,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LegendLine {
    pub kind: LegendKind,
    pub first: bool,
    pub text: String,
}

/// The whole drawing, placed: canvas size plus every box and arrow.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedDiagram {
    pub width: i32,
    pub height: i32,
    pub nodes: Vec<PlacedNode>,
    pub edges: Vec<PlacedEdge>,
    pub legend: Vec<LegendLine>,
    /// Provenance of a `--since` placement; `None` otherwise.
    pub since: Option<SinceInfo>,
}

/// The weight label of a placed edge: `+N` added, `−N` removed,
/// `before → after` modified (T-DIA-05), the plain weight otherwise.
/// `weight` is the drawn weight (the before weight of a removed edge).
fn edge_label(change: Option<ChangeState>, before_weight: Option<usize>, weight: usize) -> String {
    match change {
        Some(ChangeState::Added) => format!("+{weight}"),
        Some(ChangeState::Removed) => format!("−{}", before_weight.unwrap_or(weight)),
        Some(ChangeState::Modified) => {
            format!("{} → {weight}", before_weight.unwrap_or(weight))
        }
        _ => weight.to_string(),
    }
}

/// Stroke width by weight: 1.2 px at weight 0 up to 3.5 px,
/// logarithmic so 1, 56 and 311 stay distinguishable.
fn stroke_width(weight: usize) -> f64 {
    let v = 1.2 + 2.3 * (weight as f64).ln_1p() / 312.0f64.ln_1p();
    let v = v.min(3.5);
    (v * 10.0).round() / 10.0
}

#[derive(Clone, Copy, PartialEq)]
enum BandWhich {
    A,
    B,
    Both,
}

/// One horizontal run in a gap. Runs are packed onto tracks (lane
/// heights): runs whose x-ranges do not overlap may share a track,
/// so a gap grows only by tracks that truly overlap horizontally
/// (point 7). Track order is by phase — exit runs (A) above
/// through runs (Both) above entry runs (B) — so a vertical drop
/// from the box above never runs parallel under a foreign entry
/// riser at the same x. The weight label sits centred on its own
/// run (point 4).
struct Band {
    gap: usize,
    plan: usize,
    which: BandWhich,
    /// A = 0 (exit run of a span), Both = 1, B = 2 (entry run).
    phase: u8,
    /// x-range of the run.
    x1: i32,
    x2: i32,
    mid_x: i32,
    lane_y: i32,
    label_x: i32,
    label_w: i32,
    ev_text: Option<String>,
    ev_x: i32,
    ev_w: i32,
}

fn run(gap: usize, plan: usize, which: BandWhich, a: i32, b: i32) -> Band {
    let phase = match which {
        BandWhich::A => 0,
        BandWhich::Both => 1,
        BandWhich::B => 2,
    };
    Band {
        gap,
        plan,
        which,
        phase,
        x1: a.min(b),
        x2: a.max(b),
        mid_x: (a + b) / 2,
        lane_y: 0,
        label_x: 0,
        label_w: 0,
        ev_text: None,
        ev_x: 0,
        ev_w: 0,
    }
}

struct Plan {
    from: usize,
    to: usize,
    kind: EdgeKind,
    weight: usize,
    change: Option<ChangeState>,
    before_weight: Option<usize>,
    evidence: Vec<String>,
    backward: bool,
    same_row: bool,
    src_row: usize,
    dst_row: usize,
    boundary: Option<usize>,
    corridor_x: i32,
    src_port_x: i32,
    dst_port_x: i32,
    band_a: usize,
    band_b: Option<usize>,
}

impl Plan {
    fn vertical(&self) -> bool {
        // Adjacent forward arrows never leave their gap; same-row
        // arrows run straight under their row. The rest drop through
        // a corridor.
        !self.same_row && !(self.dst_row == self.src_row + 1 && !self.backward)
    }
}

fn clean_points(pts: Vec<(i32, i32)>) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = Vec::new();
    for p in pts {
        if out.last() == Some(&p) {
            continue;
        }
        out.push(p);
        while out.len() >= 3 {
            let n = out.len();
            let (a, b, c) = (out[n - 3], out[n - 2], out[n - 1]);
            let collinear = (a.0 == b.0 && b.0 == c.0) || (a.1 == b.1 && b.1 == c.1);
            if collinear {
                out.remove(n - 2);
            } else {
                break;
            }
        }
    }
    out
}

/// Port x positions for `k` ports on one box edge, in sorted
/// (direction) order. Neighbours are at least `PORT_GAP` apart
/// (lock k; the box widens to fit). Bottom ports stay in the left
/// third of the box and top ports in the right third, so in any
/// gap a riser from the box above (bottom port, left third) and
/// a riser to the box below (top port, right third) in the same
/// column land far apart in x (lock i), whatever their lanes.
fn port_positions(k: usize, x: i32, w: i32, right: bool) -> Vec<i32> {
    if k == 0 {
        return Vec::new();
    }
    if k == 1 {
        return vec![if right { x + w - PAD_X } else { x + PAD_X }];
    }
    let inner = (w - 2 * PAD_X).max(0);
    let max_span = inner / 3;
    let mut step = (inner / (k as i32 + 1)).max(PORT_GAP);
    if step * (k as i32 - 1) > max_span {
        step = PORT_GAP;
    }
    (0..k as i32)
        .map(|i| {
            if right {
                x + w - PAD_X - (k as i32 - 1 - i) * step
            } else {
                x + PAD_X + i * step
            }
        })
        .collect()
}

/// Do the x-ranges overlap with positive length (touching counts
/// as overlap here: a shared endpoint still needs clearance)?
fn x_overlap(a1: i32, a2: i32, b1: i32, b2: i32) -> bool {
    a1.min(a2).max(b1.min(b2)) <= a1.max(a2).min(b2.max(b1))
}

fn rects_overlap(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

/// Place `diagram`. Deterministic: layers, ordering, ports and lanes
/// are all resolved in sorted order.
pub fn layout(diagram: &Diagram) -> PlacedDiagram {
    layout_inner(diagram, None)
}

/// Place the union diagram of a [`DiagramDiff`] (`--since REF`):
/// the same geometry, with each arrow's change carried into its
/// label, class and legend (T-DIA-05).
pub fn layout_diff(diff: &DiagramDiff) -> PlacedDiagram {
    layout_inner(&diff.diagram, Some(diff))
}

fn layout_inner(diagram: &Diagram, diff: Option<&DiagramDiff>) -> PlacedDiagram {
    let legend = legend_lines(diagram, 360, false, diff);
    if diagram.nodes.is_empty() {
        return PlacedDiagram {
            width: 360,
            height: 52 + legend.len() as i32 * 17 + 10,
            nodes: Vec::new(),
            edges: Vec::new(),
            legend,
            since: diff.map(|d| d.since.clone()),
        };
    }
    let ids: Vec<String> = diagram.nodes.iter().map(|n| n.id.clone()).collect();
    let index_of: BTreeMap<String, usize> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.clone(), i))
        .collect();
    let node_ok = |id: &str| index_of.contains_key(id);

    // --- layers (atlas::layers: cycles cut, wide layers split) -----
    let atlas_edges: Vec<atlas::AtlasEdge> = diagram
        .edges
        .iter()
        .filter(|e| node_ok(&e.from) && node_ok(&e.to))
        .map(|e| atlas::AtlasEdge {
            origin: e.from.clone(),
            target: e.to.clone(),
            weight: e.weight.max(1),
            seam: None,
        })
        .collect();
    let layer_of = atlas::layers(&ids, &atlas_edges, 1);
    // Recompress: on the edges that already run downhill in the
    // atlas order, the longest path gives the fewest rows (a star's
    // leaves share one row instead of splitting down the canvas).
    // Edges the atlas order sends uphill stay out of the layering
    // and draw as backward arrows.
    let layer_of = {
        let mut kept: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for e in &atlas_edges {
            if layer_of[&e.origin] > layer_of[&e.target] {
                kept.entry(e.origin.clone()).or_default().push(e.target.clone());
            }
        }
        let mut order: Vec<String> = ids.clone();
        order.sort_by_key(|id| layer_of[id]);
        let mut recompressed: BTreeMap<String, i64> = BTreeMap::new();
        for id in &order {
            let v = kept
                .get(id)
                .and_then(|ts| ts.iter().map(|t| recompressed[t]).max())
                .map(|m| m + 1)
                .unwrap_or(0);
            recompressed.insert(id.clone(), v);
        }
        recompressed
    };
    let mut by_layer: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for (i, id) in ids.iter().enumerate() {
        by_layer
            .entry(layer_of.get(id).copied().unwrap_or(0))
            .or_default()
            .push(i);
    }
    // Top row = highest layer (whoever uses), bottom = plumbing (0).
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for (_, mut row) in by_layer.into_iter().rev() {
        row.sort_by(|&a, &b| ids[a].cmp(&ids[b]));
        rows.push(row);
    }
    let n_rows = rows.len();
    let row_of: Vec<usize> = {
        let mut v = vec![0usize; ids.len()];
        for (r, row) in rows.iter().enumerate() {
            for &i in row {
                v[i] = r;
            }
        }
        v
    };

    // Neighbours (unique node indexes) for barycenter ordering.
    let mut incoming: Vec<Vec<usize>> = vec![Vec::new(); ids.len()];
    let mut outgoing: Vec<Vec<usize>> = vec![Vec::new(); ids.len()];
    for e in &diagram.edges {
        if let (Some(&f), Some(&t)) = (index_of.get(&e.from), index_of.get(&e.to)) {
            if !incoming[t].contains(&f) {
                incoming[t].push(f);
            }
            if !outgoing[f].contains(&t) {
                outgoing[f].push(t);
            }
        }
    }
    let col_of = |rows: &[Vec<usize>]| -> Vec<usize> {
        let mut col = vec![0usize; ids.len()];
        for row in rows {
            for (c, &i) in row.iter().enumerate() {
                col[i] = c;
            }
        }
        col
    };
    // Four barycenter sweeps (Sugiyama crossing reduction).
    for pass in 0..4 {
        let down = pass % 2 == 0;
        let order: Vec<usize> = if down {
            (0..n_rows).collect()
        } else {
            (0..n_rows).rev().collect()
        };
        for r in order {
            if down && r == 0 {
                continue;
            }
            if !down && r + 1 == n_rows {
                continue;
            }
            let col = col_of(&rows);
            let neigh = if down { &incoming } else { &outgoing };
            let mut keyed: Vec<(f64, usize, usize)> = rows[r]
                .iter()
                .enumerate()
                .map(|(pos, &i)| {
                    let ns = &neigh[i];
                    let bary = if ns.is_empty() {
                        pos as f64
                    } else {
                        ns.iter().map(|&j| col[j] as f64).sum::<f64>() / ns.len() as f64
                    };
                    (bary, pos, i)
                })
                .collect();
            keyed.sort_by(|a, b| {
                a.0.partial_cmp(&b.0)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.1.cmp(&b.1))
            });
            rows[r] = keyed.into_iter().map(|k| k.2).collect();
        }
    }
    let col_of = col_of(&rows);
    let max_cols = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
    let start_slot = |len: usize| (max_cols - len) / 2;
    let slot_col: Vec<usize> = (0..ids.len())
        .map(|i| start_slot(rows[row_of[i]].len()) + col_of[i])
        .collect();

    // --- box sizes ---------------------------------------------------
    // Port counts per box edge (bottom: every exit plus every
    // against-layer entry; top: forward entries), so the box can
    // widen until lock (k) fits: ports at least PORT_GAP apart.
    let mut port_need = vec![0i32; ids.len()];
    {
        let mut bottom_n = vec![0usize; ids.len()];
        let mut top_n = vec![0usize; ids.len()];
        for e in &diagram.edges {
            if let (Some(&f), Some(&t)) = (index_of.get(&e.from), index_of.get(&e.to)) {
                bottom_n[f] += 1;
                if row_of[t] > row_of[f] {
                    top_n[t] += 1;
                } else {
                    bottom_n[t] += 1;
                }
            }
        }
        for i in 0..ids.len() {
            let k = bottom_n[i].max(top_n[i]);
            if k >= 2 {
                // Ports live in the outer third of their edge (see
                // port_positions), so the box needs three times the
                // raw span to keep PORT_GAP between neighbours.
                port_need[i] = 2 * PAD_X + 3 * (k as i32 - 1) * PORT_GAP;
            }
        }
    }
    let mut box_w = vec![MIN_BOX_W; ids.len()];
    let mut display = vec![String::new(); ids.len()];
    let mut sublabel = vec![String::new(); ids.len()];
    for (i, n) in diagram.nodes.iter().enumerate() {
        let full = if n.name.is_empty() { n.id.clone() } else { n.name.clone() };
        let sub = n
            .sublabel
            .clone()
            .unwrap_or_else(|| format!("{:.1}% mass · {} symbols", n.mass_pct, n.symbols));
        let name_max = (MAX_BOX_W - 2 * PAD_X) as f64;
        let shown = truncate_to_width(&full, name_max, NAME_FONT);
        let need = text_width(&shown, NAME_FONT)
            .max(text_width(&sub, SUB_FONT)) + 2.0 * PAD_X as f64;
        box_w[i] = (need.ceil() as i32)
            .clamp(MIN_BOX_W, MAX_BOX_W)
            .max(port_need[i]);
        display[i] = shown;
        sublabel[i] = sub;
    }

    // --- edge plans ---------------------------------------------------
    let mut plans: Vec<Plan> = Vec::new();
    let mut sorted_edges: Vec<&crate::diagram::DiagramEdge> = diagram
        .edges
        .iter()
        .filter(|e| node_ok(&e.from) && node_ok(&e.to))
        .collect();
    sorted_edges.sort_by(|a, b| {
        a.from
            .cmp(&b.from)
            .then_with(|| a.to.cmp(&b.to))
            .then_with(|| a.kind.cmp(&b.kind))
            .then_with(|| b.weight.cmp(&a.weight))
    });
    for e in sorted_edges {
        let f = index_of[&e.from];
        let t = index_of[&e.to];
        let src_row = row_of[f];
        let dst_row = row_of[t];
        let forward = dst_row > src_row;
        let same_row = dst_row == src_row;
        // Long forward spans drop through a middle corridor (never
        // the right margin); against-layer arrows take the right
        // margin exclusively, so the two never share a corridor
        // (point 6 — both margins work).
        let boundary = if same_row {
            None
        } else if forward {
            let mid = ((slot_col[f] + slot_col[t]) as f64 / 2.0).round() as usize;
            Some(mid.clamp(0, max_cols.saturating_sub(1)))
        } else {
            Some(max_cols)
        };
        let ec = diff.and_then(|d| d.edge_change(&e.from, &e.to, e.kind));
        plans.push(Plan {
            from: f,
            to: t,
            kind: e.kind,
            weight: e.weight,
            change: ec.map(|c| c.change),
            before_weight: ec.map(|c| c.before_weight),
            evidence: e.evidence.clone(),
            backward: !forward,
            same_row,
            src_row,
            dst_row,
            boundary,
            corridor_x: 0,
            src_port_x: 0,
            dst_port_x: 0,
            band_a: usize::MAX,
            band_b: None,
        });
    }

    // --- column slots and corridors ----------------------------------
    let mut slot_w = vec![0i32; max_cols];
    for i in 0..ids.len() {
        slot_w[slot_col[i]] = slot_w[slot_col[i]].max(box_w[i]);
    }
    let n_boundaries = max_cols + 1;
    let mut corridor_count = vec![0usize; n_boundaries];
    for p in &plans {
        if p.vertical() {
            corridor_count[p.boundary.unwrap_or(0)] += 1;
        }
    }
    let corridor_width = |count: usize, min_w: i32| -> i32 {
        if count == 0 {
            min_w
        } else {
            (20 + (count as i32 - 1) * CORRIDOR_STEP).max(min_w)
        }
    };
    let left_w = corridor_width(corridor_count[0], 30);
    let right_w = corridor_width(corridor_count[max_cols], 30);
    let between = |b: usize| -> i32 { corridor_width(corridor_count[b], 28) };
    let boundary_w = |b: usize| -> i32 {
        if b == 0 {
            left_w
        } else if b == max_cols {
            right_w
        } else {
            between(b)
        }
    };
    let mut slot_left = vec![0i32; max_cols];
    for c in 0..max_cols {
        slot_left[c] = if c == 0 {
            left_w
        } else {
            slot_left[c - 1] + slot_w[c - 1] + between(c)
        };
    }
    let boundary_left = |b: usize| -> i32 {
        if b == 0 {
            0
        } else if b == max_cols {
            slot_left[max_cols - 1] + slot_w[max_cols - 1]
        } else {
            slot_left[b] - between(b)
        }
    };
    let width = slot_left[max_cols - 1] + slot_w[max_cols - 1] + right_w;

    // Sublane inside each corridor, in plan order, CORRIDOR_STEP
    // apart so parallel risers keep EDGE_GAP between their strokes.
    {
        let mut next_sub = vec![0usize; n_boundaries];
        for p in plans.iter_mut() {
            let b = p.boundary.unwrap_or(0);
            if p.vertical() {
                let bw = boundary_w(b);
                let span = (corridor_count[b] as i32 - 1) * CORRIDOR_STEP;
                p.corridor_x =
                    boundary_left(b) + (bw - span) / 2 + next_sub[b] as i32 * CORRIDOR_STEP;
                next_sub[b] += 1;
            } else {
                p.corridor_x = boundary_left(b) + boundary_w(b) / 2;
            }
        }
    }

    // --- box positions and ports --------------------------------------
    let mut node_x = vec![0i32; ids.len()];
    let mut node_y = vec![0i32; n_rows];
    for i in 0..ids.len() {
        let c = slot_col[i];
        node_x[i] = slot_left[c] + (slot_w[c] - box_w[i]) / 2;
    }
    {
        // Bottom ports: every exit and every backward entry.
        // Top ports: forward entries only.
        let mut bottom: Vec<Vec<(usize, bool)>> = vec![Vec::new(); ids.len()];
        let mut top: Vec<Vec<usize>> = vec![Vec::new(); ids.len()];
        for (pi, p) in plans.iter().enumerate() {
            bottom[p.from].push((pi, true));
            if p.backward {
                bottom[p.to].push((pi, false));
            } else {
                top[p.to].push(pi);
            }
        }
        // Ports ordered by where the line goes, not by name
        // (point 5): the corridor x for span arrows, otherwise the
        // other box's centre. Leftmost port takes the leftmost
        // direction, which removes crossings the name order made.
        let centre_x = |j: usize| node_x[j] + box_w[j] / 2;
        let exit_key: Vec<i32> = plans
            .iter()
            .map(|p| if p.vertical() { p.corridor_x } else { centre_x(p.to) })
            .collect();
        let entry_key: Vec<i32> = plans
            .iter()
            .map(|p| if p.vertical() { p.corridor_x } else { centre_x(p.from) })
            .collect();
        let dir_x = |exit_key: &[i32], entry_key: &[i32], pi: usize, is_exit: bool| -> i32 {
            if is_exit { exit_key[pi] } else { entry_key[pi] }
        };
        for i in 0..ids.len() {
            let mut ev = bottom[i].clone();
            ev.sort_by(|a, b| {
                let (pa, pb) = (&plans[a.0], &plans[b.0]);
                let ka = if a.1 { &ids[pa.to] } else { &ids[pa.from] };
                let kb = if b.1 { &ids[pb.to] } else { &ids[pb.from] };
                dir_x(&exit_key, &entry_key, a.0, a.1)
                    .cmp(&dir_x(&exit_key, &entry_key, b.0, b.1))
                    .then_with(|| ka.cmp(kb))
                    .then_with(|| a.1.cmp(&b.1))
                    .then_with(|| a.0.cmp(&b.0))
            });
            let xs = port_positions(ev.len(), node_x[i], box_w[i], false);
            for (at, (pi, is_exit)) in ev.into_iter().enumerate() {
                if is_exit {
                    plans[pi].src_port_x = xs[at];
                } else {
                    plans[pi].dst_port_x = xs[at];
                }
            }
            let mut tv = top[i].clone();
            tv.sort_by(|&a, &b| {
                dir_x(&exit_key, &entry_key, a, false)
                    .cmp(&dir_x(&exit_key, &entry_key, b, false))
                    .then_with(|| ids[plans[a].from].cmp(&ids[plans[b].from]))
                    .then_with(|| a.cmp(&b))
            });
            let xs = port_positions(tv.len(), node_x[i], box_w[i], true);
            for (at, pi) in tv.into_iter().enumerate() {
                plans[pi].dst_port_x = xs[at];
            }
        }
    }

    // --- bands (one per horizontal run, labelled) ----------------------
    let n_gaps = n_rows + 1;
    let mut bands: Vec<Band> = Vec::new();
    for (pi, p) in plans.iter().enumerate() {
        if p.same_row {
            bands.push(run(p.src_row + 1, pi, BandWhich::Both, p.src_port_x, p.dst_port_x));
        } else if !p.backward && p.dst_row == p.src_row + 1 {
            bands.push(run(p.dst_row, pi, BandWhich::Both, p.src_port_x, p.dst_port_x));
        } else if p.backward {
            bands.push(run(p.src_row + 1, pi, BandWhich::A, p.src_port_x, p.corridor_x));
            bands.push(run(p.dst_row + 1, pi, BandWhich::B, p.corridor_x, p.dst_port_x));
        } else {
            bands.push(run(p.src_row + 1, pi, BandWhich::A, p.src_port_x, p.corridor_x));
            bands.push(run(p.dst_row, pi, BandWhich::B, p.corridor_x, p.dst_port_x));
        }
    }
    // Assign band indexes back to plans.
    {
        let mut first_a: BTreeMap<usize, usize> = BTreeMap::new();
        for (bi, b) in bands.iter().enumerate() {
            match b.which {
                BandWhich::A => {
                    first_a.insert(b.plan, bi);
                }
                BandWhich::Both => {
                    first_a.insert(b.plan, bi);
                }
                BandWhich::B => {}
            }
        }
        for (pi, p) in plans.iter_mut().enumerate() {
            p.band_a = first_a[&pi];
            if !p.same_row && !(p.dst_row == p.src_row + 1 && !p.backward) {
                p.band_b = bands
                    .iter()
                    .position(|b| b.plan == pi && b.which == BandWhich::B);
            }
        }
    }
    // Order bands inside each gap by phase, then pack them onto
    // tracks: a run may share a track only within its phase and
    // only when its effective interval (the run, widened to its
    // label rect) is disjoint from the track's. Track spacing is
    // the least centre distance that keeps EDGE_GAP between
    // strokes (lock i), keeps a foreign parallel run off a label
    // rect (lock j) and keeps two labels apart (lock d). A gap
    // grows only by tracks that truly overlap in x (point 7).
    let mut by_gap: Vec<Vec<usize>> = vec![Vec::new(); n_gaps];
    for (bi, b) in bands.iter().enumerate() {
        by_gap[b.gap].push(bi);
    }
    // Vertical risers crossing each gap, by plan: a label shifts
    // along its own run so no foreign riser crosses its rect when
    // another spot on the run is free (point 4).
    let mut gap_risers: Vec<Vec<(usize, i32)>> = vec![Vec::new(); n_gaps];
    for (pi, p) in plans.iter().enumerate() {
        let ga = bands[p.band_a].gap;
        gap_risers[ga].push((pi, p.src_port_x));
        let gd = match p.band_b {
            Some(bb) => bands[bb].gap,
            None => ga,
        };
        gap_risers[gd].push((pi, p.dst_port_x));
        if p.vertical() {
            let (lo, hi) = (ga.min(gd), ga.max(gd));
            for g in lo..=hi {
                gap_risers[g].push((pi, p.corridor_x));
            }
        }
    }
    let mut gap_h = vec![0i32; n_gaps];
    let mut gap_top = vec![0i32; n_gaps];
    let mut band_off = vec![0i32; bands.len()];
    for (g, list) in by_gap.iter_mut().enumerate() {
        list.sort_by(|&a, &b| {
            bands[a]
                .phase
                .cmp(&bands[b].phase)
                .then_with(|| bands[a].x1.cmp(&bands[b].x1))
                .then_with(|| bands[a].x2.cmp(&bands[b].x2))
                .then_with(|| bands[a].plan.cmp(&bands[b].plan))
        });
        // Labels first: centred on their own run (point 4).
        for &bi in list.iter() {
            if bands[bi].which == BandWhich::B {
                continue;
            }
            let p = &plans[bands[bi].plan];
            let label_w =
                text_width(&edge_label(p.change, p.before_weight, p.weight), LABEL_FONT).ceil()
                    as i32
                    + 10;
            let (lo, hi) = (
                bands[bi].x1.max(label_w / 2 + 3),
                bands[bi].x2.min(width - label_w / 2 - 3),
            );
            let centre = if lo <= hi {
                let want = bands[bi].mid_x.clamp(lo, hi);
                let mut chosen = want;
                let mut offs: Vec<i32> = vec![0];
                let mut d = 4;
                while d <= hi - lo {
                    offs.push(-d);
                    offs.push(d);
                    d += 4;
                }
                for off in offs {
                    let c = want + off;
                    if c < lo || c > hi {
                        continue;
                    }
                    let (rx1, rx2) = (c - label_w / 2 - 2, c - label_w / 2 + label_w + 2);
                    let pi = bands[bi].plan;
                    if gap_risers[g]
                        .iter()
                        .all(|&(pj, xv)| pj == pi || xv < rx1 || xv > rx2)
                    {
                        chosen = c;
                        break;
                    }
                }
                chosen
            } else {
                clamp(bands[bi].mid_x, label_w / 2 + 3, width - label_w / 2 - 3)
            };
            let label_x = centre - label_w / 2;
            let ev_x = label_x + label_w + 4;
            let (ev_text, ev_w) = if p.evidence.is_empty() {
                (None, 0)
            } else {
                let avail = (width - 4 - ev_x).max(0) as f64;
                if avail < 50.0 {
                    (None, 0)
                } else {
                    let shown = truncate_to_width(
                        &p.evidence.join(" · "),
                        avail.min(340.0),
                        EV_FONT,
                    );
                    let w = text_width(&shown, EV_FONT).ceil() as i32 + 8;
                    (Some(shown), w)
                }
            };
            let b = &mut bands[bi];
            b.label_x = label_x;
            b.label_w = label_w;
            b.ev_text = ev_text;
            b.ev_x = ev_x;
            b.ev_w = ev_w;
        }
        let eff = |bands: &[Band], bi: usize| -> (i32, i32) {
            let b = &bands[bi];
            if b.which == BandWhich::B {
                (b.x1, b.x2)
            } else {
                (b.x1.min(b.label_x), b.x2.max(b.label_x + b.label_w))
            }
        };
        // Tracks, then their centre offsets.
        let mut tracks: Vec<(u8, Vec<usize>)> = Vec::new();
        let mut band_track: BTreeMap<usize, usize> = BTreeMap::new();
        for &bi in list.iter() {
            let (e1, e2) = eff(&bands, bi);
            let phase = bands[bi].phase;
            let mut placed: Option<usize> = None;
            for (ti, (ph, members)) in tracks.iter().enumerate() {
                if *ph != phase {
                    continue;
                }
                if members.iter().all(|&mj| {
                    let (m1, m2) = eff(&bands, mj);
                    e2 + 3 <= m1 || m2 + 3 <= e1
                }) {
                    placed = Some(ti);
                    break;
                }
            }
            match placed {
                Some(ti) => {
                    tracks[ti].1.push(bi);
                    band_track.insert(bi, ti);
                }
                None => {
                    band_track.insert(bi, tracks.len());
                    tracks.push((phase, vec![bi]));
                }
            }
        }
        let pair_need = |a: usize, b: usize, bands: &[Band]| -> i32 {
            let (ba, bb) = (&bands[a], &bands[b]);
            let wa = stroke_width(plans[ba.plan].weight);
            let wb = stroke_width(plans[bb.plan].weight);
            let mut need = TRACK_MIN as f64;
            if x_overlap(ba.x1, ba.x2, bb.x1, bb.x2) {
                need = need.max((wa + wb) / 2.0 + EDGE_GAP);
            }
            let half = (LABEL_H / 2) as f64;
            if ba.which != BandWhich::B
                && x_overlap(ba.label_x, ba.label_x + ba.label_w, bb.x1, bb.x2)
            {
                need = need.max(half + wb / 2.0 + 1.0);
            }
            if bb.which != BandWhich::B
                && x_overlap(bb.label_x, bb.label_x + bb.label_w, ba.x1, ba.x2)
            {
                need = need.max(half + wa / 2.0 + 1.0);
            }
            if ba.which != BandWhich::B
                && bb.which != BandWhich::B
                && x_overlap(ba.label_x, ba.label_x + ba.label_w, bb.label_x, bb.label_x + bb.label_w)
            {
                need = need.max((LABEL_H + 2) as f64);
            }
            need.ceil() as i32
        };
        let mut offsets: Vec<i32> = Vec::new();
        for t in 0..tracks.len() {
            if t == 0 {
                offsets.push(0);
            } else {
                let mut need = TRACK_MIN;
                for &a in &tracks[t - 1].1 {
                    for &b in &tracks[t].1 {
                        need = need.max(pair_need(a, b, &bands));
                    }
                }
                offsets.push(offsets[t - 1] + need);
            }
        }
        for (&bi, &ti) in band_track.iter() {
            band_off[bi] = offsets[ti];
        }
        gap_h[g] = if tracks.is_empty() {
            2 * GAP_PAD
        } else {
            TOP_INSET + offsets[offsets.len() - 1] + BOT_INSET
        };
    }
    {
        let mut y = TOP;
        for g in 0..n_gaps {
            gap_top[g] = y;
            if g < n_rows {
                node_y[g] = y + gap_h[g];
            }
            y += gap_h[g] + if g < n_rows { BOX_H } else { 0 };
        }
    }
    let content_bottom = gap_top[n_rows] + gap_h[n_rows];
    for (g, list) in by_gap.iter().enumerate() {
        for &bi in list {
            bands[bi].lane_y = gap_top[g] + TOP_INSET + band_off[bi];
        }
    }

    // --- points, labels, nodes -----------------------------------------
    let all_label_rects: Vec<(i32, i32, i32, i32)> = plans
        .iter()
        .map(|p| {
            let ba = &bands[p.band_a];
            (ba.label_x, ba.lane_y - LABEL_H / 2, ba.label_w, LABEL_H)
        })
        .collect();
    let box_rects: Vec<(i32, i32, i32, i32)> = (0..ids.len())
        .map(|i| (node_x[i], node_y[row_of[i]], box_w[i], BOX_H))
        .collect();
    let mut placed_edges: Vec<PlacedEdge> = Vec::new();
    for p in &plans {
        let sb = node_y[p.src_row] + BOX_H;
        let db = node_y[p.dst_row] + BOX_H;
        let dt = node_y[p.dst_row];
        let ba = &bands[p.band_a];
        let lane_a = ba.lane_y;
        // The stroke stops TIP_LEN short of the destination box:
        // it ends at the base of the (fixed-size) arrowhead, whose
        // tip then lands exactly on the box edge.
        let pts = if p.same_row {
            vec![
                (p.src_port_x, sb),
                (p.src_port_x, lane_a),
                (p.dst_port_x, lane_a),
                (p.dst_port_x, db + TIP_LEN),
            ]
        } else if p.backward {
            let bb = &bands[p.band_b.expect("backward span has band B")];
            let lane_b = bb.lane_y;
            vec![
                (p.src_port_x, sb),
                (p.src_port_x, lane_a),
                (p.corridor_x, lane_a),
                (p.corridor_x, lane_b),
                (p.dst_port_x, lane_b),
                (p.dst_port_x, db + TIP_LEN),
            ]
        } else if p.dst_row == p.src_row + 1 {
            vec![
                (p.src_port_x, sb),
                (p.src_port_x, lane_a),
                (p.dst_port_x, lane_a),
                (p.dst_port_x, dt - TIP_LEN),
            ]
        } else {
            let bb = &bands[p.band_b.expect("forward span has band B")];
            let lane_b = bb.lane_y;
            vec![
                (p.src_port_x, sb),
                (p.src_port_x, lane_a),
                (p.corridor_x, lane_a),
                (p.corridor_x, lane_b),
                (p.dst_port_x, lane_b),
                (p.dst_port_x, dt - TIP_LEN),
            ]
        };
        let label = edge_label(p.change, p.before_weight, p.weight);
        let label_rect = (ba.label_x, ba.lane_y - LABEL_H / 2, ba.label_w, LABEL_H);
        // Evidence sits right of the weight label on the same lane,
        // but only where it overlaps no label, no box and no other
        // evidence; elsewhere it stays in the arrow's <title>.
        let (evidence_text, evidence_rect) = match &ba.ev_text {
            Some(ev) => {
                let cand = (ba.ev_x, ba.lane_y - LABEL_H / 2, ba.ev_w, LABEL_H);
                let ok = cand.0 >= 0
                    && cand.1 >= 0
                    && cand.0 + cand.2 <= width
                    && !all_label_rects.iter().any(|&r| rects_overlap(cand, r))
                    && !placed_edges.iter().any(|e: &PlacedEdge| {
                        e.evidence_rect.is_some_and(|r| rects_overlap(cand, r))
                    })
                    && !box_rects.iter().any(|&r| rects_overlap(cand, r));
                if ok {
                    (Some(ev.clone()), Some(cand))
                } else {
                    (None, None)
                }
            }
            None => (None, None),
        };
        placed_edges.push(PlacedEdge {
            from: ids[p.from].clone(),
            to: ids[p.to].clone(),
            kind: p.kind,
            weight: p.weight,
            change: p.change,
            before_weight: p.before_weight,
            evidence: p.evidence.clone(),
            backward: p.backward,
            points: clean_points(pts),
            stroke_width: stroke_width(p.weight),
            label,
            label_rect,
            evidence_text,
            evidence_rect,
        });
    }
    let mut placed_nodes: Vec<PlacedNode> = Vec::new();
    for (i, n) in diagram.nodes.iter().enumerate() {
        placed_nodes.push(PlacedNode {
            id: n.id.clone(),
            name: if n.name.is_empty() { n.id.clone() } else { n.name.clone() },
            display_name: display[i].clone(),
            sublabel: sublabel[i].clone(),
            mass_pct: n.mass_pct,
            symbols: n.symbols,
            change: diff.and_then(|d| d.node_change(&n.id)),
            row: row_of[i],
            x: node_x[i],
            y: node_y[row_of[i]],
            w: box_w[i],
            h: BOX_H,
        });
    }
    let any_backward = plans.iter().any(|p| p.backward);
    let legend = legend_lines(diagram, width, any_backward, diff);
    let height = content_bottom + 14 + legend.len() as i32 * 17 + 10;
    PlacedDiagram {
        width,
        height,
        nodes: placed_nodes,
        edges: placed_edges,
        legend,
        since: diff.map(|d| d.since.clone()),
    }
}

fn clamp(v: i32, lo: i32, hi: i32) -> i32 {
    if hi < lo {
        return lo;
    }
    v.clamp(lo, hi)
}

fn legend_lines(
    diagram: &Diagram,
    width: i32,
    any_backward: bool,
    diff: Option<&DiagramDiff>,
) -> Vec<LegendLine> {
    let max_w = (width - 56).max(120) as f64;
    let mut entries: Vec<(LegendKind, String)> = Vec::new();
    if diagram.edges.iter().any(|e| e.kind == EdgeKind::Uses) {
        entries.push((
            LegendKind::Uses,
            "Solid line — uses; thickness grows with the number of uses."
                .to_owned(),
        ));
    }
    if diagram.edges.iter().any(|e| e.kind == EdgeKind::Implements) {
        entries.push((
            LegendKind::Implements,
            "Dashed line — implements (trait to impl methods).".to_owned(),
        ));
    }
    if any_backward {
        entries.push((
            LegendKind::Backward,
            "Warn color — against the layers (drawn upward, toward their users)."
                .to_owned(),
        ));
    }
    if let Some(d) = diff {
        let reference = &d.since.reference;
        let tiene = |s: ChangeState| d.edge_changes.values().any(|c| c.change == s);
        if tiene(ChangeState::Added) {
            entries.push((
                LegendKind::Added,
                format!("Green with + — added since {reference}."),
            ));
        }
        if tiene(ChangeState::Removed) {
            entries.push((
                LegendKind::Removed,
                format!("Red dashed with − — removed since {reference}."),
            ));
        }
        if tiene(ChangeState::Modified) {
            entries.push((
                LegendKind::Modified,
                format!("Label «before → after» — weight changed since {reference}."),
            ));
        }
        if d.since.hidden_nodes > 0 || d.since.hidden_edges > 0 {
            entries.push((
                LegendKind::Note,
                format!(
                    "Not shown: {} module(s) and {} edge(s) untouched since {reference}; use --all to see everything.",
                    d.since.hidden_nodes, d.since.hidden_edges
                ),
            ));
        }
    }
    let omitted = format!(
        "Omitted: {} by threshold, {} from test code, {} synthetic links. \
Caveat: only firm (unambiguous) edges are drawn; weak edges are left out.",
        diagram.omitted_count(crate::diagram::OmitReason::Threshold),
        diagram.omitted_count(crate::diagram::OmitReason::Test),
        diagram.omitted_count(crate::diagram::OmitReason::Synthetic),
    );
    entries.push((LegendKind::Note, omitted));
    let mut out: Vec<LegendLine> = Vec::new();
    for (kind, text) in entries {
        for (k, line) in wrap(&text, max_w, LEGEND_FONT).into_iter().enumerate() {
            out.push(LegendLine {
                kind,
                first: k == 0,
                text: line,
            });
        }
    }
    out
}

