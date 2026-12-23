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
use crate::diagram::{Diagram, EdgeKind};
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
const LABEL_ROW_H: i32 = 18;
const LANE_STEP: i32 = 5;
const SUBLANE_STEP: i32 = 7;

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
}

fn stroke_width(weight: usize) -> f64 {
    let v = (1.0 + (weight as f64).sqrt() * 0.7).min(6.0);
    (v * 10.0).round() / 10.0
}

#[derive(Clone, Copy, PartialEq)]
enum BandWhich {
    A,
    B,
    Both,
}

/// One horizontal run in a gap: its lane (where the line runs) and
/// its label row (where the weight — and evidence, to its right —
/// sits above the lanes). Labels sharing a row have disjoint
/// intervals, which is what keeps lock (d) true by construction.
struct Band {
    gap: usize,
    plan: usize,
    which: BandWhich,
    mid_x: i32,
    row: usize,
    lane_idx: usize,
    label_x: i32,
    label_w: i32,
    label_y: i32,
    lane_y: i32,
    ev_text: Option<String>,
    ev_x: i32,
    ev_w: i32,
}

fn run(gap: usize, plan: usize, which: BandWhich, mid_x: i32) -> Band {
    Band {
        gap,
        plan,
        which,
        mid_x,
        row: 0,
        lane_idx: 0,
        label_x: 0,
        label_w: 0,
        label_y: 0,
        lane_y: 0,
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

fn spread(sorted_len: usize, idx: usize, x: i32, w: i32) -> i32 {
    let inner = (w - 2 * PAD_X).max(0);
    x + PAD_X + ((inner as i64) * (idx as i64 + 1) / (sorted_len as i64 + 1)) as i32
}

/// Place `diagram`. Deterministic: layers, ordering, ports and lanes
/// are all resolved in sorted order.
pub fn layout(diagram: &Diagram) -> PlacedDiagram {
    let legend = legend_lines(diagram, 360, false);
    if diagram.nodes.is_empty() {
        return PlacedDiagram {
            width: 360,
            height: 52 + legend.len() as i32 * 17 + 10,
            nodes: Vec::new(),
            edges: Vec::new(),
            legend,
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
    let mut box_w = vec![MIN_BOX_W; ids.len()];
    let mut display = vec![String::new(); ids.len()];
    let mut sublabel = vec![String::new(); ids.len()];
    for (i, n) in diagram.nodes.iter().enumerate() {
        let full = if n.name.is_empty() { n.id.clone() } else { n.name.clone() };
        let sub = format!("{:.1}% mass · {} symbols", n.mass_pct, n.symbols);
        let name_max = (MAX_BOX_W - 2 * PAD_X) as f64;
        let shown = truncate_to_width(&full, name_max, NAME_FONT);
        let need = text_width(&shown, NAME_FONT)
            .max(text_width(&sub, SUB_FONT)) + 2.0 * PAD_X as f64;
        box_w[i] = (need.ceil() as i32).clamp(MIN_BOX_W, MAX_BOX_W);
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
        let boundary = if same_row {
            None
        } else if forward {
            let mid = ((slot_col[f] + slot_col[t]) as f64 / 2.0).round() as usize;
            Some(mid.clamp(0, max_cols))
        } else {
            Some(0)
        };
        plans.push(Plan {
            from: f,
            to: t,
            kind: e.kind,
            weight: e.weight,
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
    let left_w = (16 + corridor_count[0] as i32 * SUBLANE_STEP).max(34);
    let right_w = (16 + corridor_count[max_cols] as i32 * SUBLANE_STEP).max(26);
    let between = |b: usize| -> i32 { 14 + corridor_count[b] as i32 * SUBLANE_STEP };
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

    // Sublane inside each corridor, in plan order.
    {
        let mut next_sub = vec![0usize; n_boundaries];
        for p in plans.iter_mut() {
            let b = p.boundary.unwrap_or(0);
            if p.vertical() {
                p.corridor_x = boundary_left(b) + 5 + next_sub[b] as i32 * SUBLANE_STEP;
                next_sub[b] += 1;
            } else {
                let bw = if b == 0 {
                    left_w
                } else if b == max_cols {
                    right_w
                } else {
                    between(b)
                };
                p.corridor_x = boundary_left(b) + bw / 2;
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
        for i in 0..ids.len() {
            let mut ev = bottom[i].clone();
            ev.sort_by(|a, b| {
                let (pa, pb) = (&plans[a.0], &plans[b.0]);
                let ka = if a.1 { &ids[pa.to] } else { &ids[pa.from] };
                let kb = if b.1 { &ids[pb.to] } else { &ids[pb.from] };
                ka.cmp(kb).then_with(|| a.1.cmp(&b.1)).then_with(|| a.0.cmp(&b.0))
            });
            let k = ev.len();
            for (at, (pi, is_exit)) in ev.into_iter().enumerate() {
                let x = spread(k, at, node_x[i], box_w[i]);
                if is_exit {
                    plans[pi].src_port_x = x;
                } else {
                    plans[pi].dst_port_x = x;
                }
            }
            let mut tv = top[i].clone();
            tv.sort_by(|&a, &b| {
                ids[plans[a].from]
                    .cmp(&ids[plans[b].from])
                    .then_with(|| a.cmp(&b))
            });
            let k = tv.len();
            for (at, pi) in tv.into_iter().enumerate() {
                plans[pi].dst_port_x = spread(k, at, node_x[i], box_w[i]);
            }
        }
    }

    // --- bands (one per horizontal run, labelled) ----------------------
    let n_gaps = n_rows + 1;
    let mut bands: Vec<Band> = Vec::new();
    for (pi, p) in plans.iter().enumerate() {
        let mid = |a: i32, b: i32| (a + b) / 2;
        if p.same_row {
            bands.push(run(p.src_row + 1, pi, BandWhich::Both, mid(p.src_port_x, p.dst_port_x)));
        } else if !p.backward && p.dst_row == p.src_row + 1 {
            bands.push(run(p.dst_row, pi, BandWhich::Both, mid(p.src_port_x, p.dst_port_x)));
        } else if p.backward {
            bands.push(run(p.src_row + 1, pi, BandWhich::A, mid(p.src_port_x, p.corridor_x)));
            bands.push(run(p.dst_row + 1, pi, BandWhich::B, mid(p.corridor_x, p.dst_port_x)));
        } else {
            bands.push(run(p.src_row + 1, pi, BandWhich::A, mid(p.src_port_x, p.corridor_x)));
            bands.push(run(p.dst_row, pi, BandWhich::B, mid(p.corridor_x, p.dst_port_x)));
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
    // Order bands inside each gap by where their run sits, then pack
    // their labels into rows: first row whose intervals are disjoint
    // from this label's (weight, plus evidence to its right). A gap
    // is label rows over lane rows: `2*pad + rows*18 + lanes*5`.
    let mut by_gap: Vec<Vec<usize>> = vec![Vec::new(); n_gaps];
    for (bi, b) in bands.iter().enumerate() {
        by_gap[b.gap].push(bi);
    }
    let mut gap_h = vec![0i32; n_gaps];
    let mut gap_rows = vec![0i32; n_gaps];
    let mut gap_top = vec![0i32; n_gaps];
    for (g, list) in by_gap.iter_mut().enumerate() {
        list.sort_by(|&a, &b| {
            bands[a]
                .mid_x
                .cmp(&bands[b].mid_x)
                .then_with(|| bands[a].plan.cmp(&bands[b].plan))
        });
        let mut rows: Vec<Vec<(i32, i32)>> = Vec::new();
        for (lane_idx, &bi) in list.iter().enumerate() {
            bands[bi].lane_idx = lane_idx;
            // Entry-only runs (B) get a lane but no label row: the
            // label sits on the run where the arrow leaves.
            if bands[bi].which == BandWhich::B {
                continue;
            }
            let p = &plans[bands[bi].plan];
            let label_w = text_width(&p.weight.to_string(), LABEL_FONT).ceil() as i32 + 10;
            let center = clamp(
                bands[bi].mid_x,
                label_w / 2 + 3,
                width - label_w / 2 - 3,
            );
            let label_x = center - label_w / 2;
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
            let end = if ev_text.is_some() {
                ev_x + ev_w
            } else {
                label_x + label_w
            };
            let row = rows
                .iter()
                .position(|ivs| ivs.iter().all(|&(a, b)| end + 3 <= a || label_x >= b + 3))
                .unwrap_or_else(|| {
                    rows.push(Vec::new());
                    rows.len() - 1
                });
            rows[row].push((label_x, end));
            let b = &mut bands[bi];
            b.row = row;
            b.label_x = label_x;
            b.label_w = label_w;
            b.ev_text = ev_text;
            b.ev_x = ev_x;
            b.ev_w = ev_w;
        }
        gap_rows[g] = rows.len() as i32;
        gap_h[g] = 2 * GAP_PAD
            + gap_rows[g] * LABEL_ROW_H
            + list.len() as i32 * LANE_STEP;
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
            bands[bi].label_y =
                gap_top[g] + GAP_PAD + bands[bi].row as i32 * LABEL_ROW_H + 1;
            bands[bi].lane_y = gap_top[g]
                + GAP_PAD
                + gap_rows[g] * LABEL_ROW_H
                + 2
                + bands[bi].lane_idx as i32 * LANE_STEP;
        }
    }

    // --- points, labels, nodes -----------------------------------------
    let mut placed_edges: Vec<PlacedEdge> = Vec::new();
    for p in &plans {
        let sb = node_y[p.src_row] + BOX_H;
        let db = node_y[p.dst_row] + BOX_H;
        let dt = node_y[p.dst_row];
        let ba = &bands[p.band_a];
        let lane_a = ba.lane_y;
        let pts = if p.same_row {
            vec![
                (p.src_port_x, sb),
                (p.src_port_x, lane_a),
                (p.dst_port_x, lane_a),
                (p.dst_port_x, db),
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
                (p.dst_port_x, db),
            ]
        } else if p.dst_row == p.src_row + 1 {
            vec![
                (p.src_port_x, sb),
                (p.src_port_x, lane_a),
                (p.dst_port_x, lane_a),
                (p.dst_port_x, dt),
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
                (p.dst_port_x, dt),
            ]
        };
        let label = p.weight.to_string();
        let label_rect = (ba.label_x, ba.label_y, ba.label_w, 14);
        let (evidence_text, evidence_rect) = match &ba.ev_text {
            Some(ev) => (
                Some(ev.clone()),
                Some((ba.ev_x, ba.label_y, ba.ev_w, 14)),
            ),
            None => (None, None),
        };
        placed_edges.push(PlacedEdge {
            from: ids[p.from].clone(),
            to: ids[p.to].clone(),
            kind: p.kind,
            weight: p.weight,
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
            row: row_of[i],
            x: node_x[i],
            y: node_y[row_of[i]],
            w: box_w[i],
            h: BOX_H,
        });
    }
    let any_backward = plans.iter().any(|p| p.backward);
    let legend = legend_lines(diagram, width, any_backward);
    let height = content_bottom + 14 + legend.len() as i32 * 17 + 10;
    PlacedDiagram {
        width,
        height,
        nodes: placed_nodes,
        edges: placed_edges,
        legend,
    }
}

fn clamp(v: i32, lo: i32, hi: i32) -> i32 {
    if hi < lo {
        return lo;
    }
    v.clamp(lo, hi)
}

fn legend_lines(diagram: &Diagram, width: i32, any_backward: bool) -> Vec<LegendLine> {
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

