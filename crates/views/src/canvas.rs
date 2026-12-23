//! Canvas — the atlas as a page: a 2D canvas, no libraries and no network.
//!
//! Rust mirror of `render/canvas.py`. The JS computes no positions:
//! layers and columns arrive resolved from the atlas model, so the same
//! model gives the same map. `page` substitutes by markers (the CSS and
//! the JS are full of legitimate `%`), embeds the model JSON compactly
//! with `</` escaped so no string closes its own `<script>`, and reuses
//! the token palette under the canvas's own variable names
//! (`--bg`/`--fg`/`--sub`/`--borde`).
//!
//! `PAGINA` is the Python `_PAGINA` template verbatim (extracted by
//! AST, not retyped), so the only deliberate deltas are the JSON
//! shapes noted on `page`.

use crate::atlas::AtlasModel;
use crate::diagram_layout::{LegendKind, PlacedDiagram};
use crate::figure;
use crate::tokens::{self, LIGHT, STATUS, TONES};
use serde::Serialize;
use std::collections::BTreeMap;

const PAGINA: &str = r#"<meta charset="utf-8"><title>atlas — __TITLE__</title>
<style>
__TOKENS__
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--fg);font:13px/1.5 ui-sans-serif,system-ui,-apple-system,Segoe UI,sans-serif;overflow:hidden}
#barra{position:fixed;top:0;left:0;right:0;height:44px;display:flex;align-items:center;
 gap:14px;padding:0 14px;background:var(--panel);border-bottom:1px solid var(--borde);z-index:5}
#path{font-weight:600;letter-spacing:-.01em}#path span{color:var(--sub);font-weight:400}
#path b{cursor:pointer;text-decoration:underline dotted}
#pista{color:var(--sub);margin-left:auto;font-size:12px}
button{font:inherit;padding:3px 10px;border:1px solid var(--borde);border-radius:6px;
 background:transparent;color:var(--fg);cursor:pointer}
canvas{position:fixed;top:44px;left:0;cursor:grab}canvas.arrastrando{cursor:grabbing}
#tip{position:fixed;pointer-events:none;background:var(--panel);border:1px solid var(--borde);
 border-radius:8px;padding:9px 11px;max-width:340px;box-shadow:0 8px 24px #0003;display:none;z-index:9}
#tip h4{margin:0 0 5px;font-size:13px}#tip dl{margin:0;display:grid;grid-template-columns:auto 1fr;gap:1px 10px}
#tip dt{color:var(--sub)}#tip dd{margin:0}
#leyenda{position:fixed;bottom:12px;left:12px;background:var(--panel);border:1px solid var(--borde);
 border-radius:8px;padding:9px 11px;z-index:5;font-size:12px}
#leyenda i{display:inline-block;width:9px;height:9px;border-radius:50%;margin-right:6px}
#leyenda div{white-space:nowrap;color:var(--sub)}
#nota{position:fixed;bottom:12px;right:12px;max-width:330px;color:var(--sub);font-size:11.5px;
 background:var(--panel);border:1px solid var(--borde);border-radius:8px;padding:9px 11px;z-index:5}
</style>
<div id=barra>
  <button id=backward>← back</button>
  <div id=path></div>
  <div id=pista>wheel = zoom · drag = move · click = open</div>
  <button id=tema>theme</button>
</div>
<canvas id=c></canvas><div id=tip></div>
<div id=leyenda></div>
<div id=nota><b>Height is the dependency layer:</b> plumbing at the bottom, whoever uses it on
top. Size is usage mass (PageRank), not file size. Color is the census liveness level —
<b>not</b> reachability.</div>
<script id=datos type="application/json">__DATOS__</script>
<script>
const M = JSON.parse(document.getElementById('datos').textContent);
// T-DIA-03: placed DIA-02 geometry, or null. It rides inside this
// script (not a third `<script>`: the atlas page keeps its two
// scripts — datos + logic), with `</` written `<\/` below.
const DIA = __DIA__;
// T-DIA-03: with a placed DIA-02 diagram the module level draws its boxes
// and orthogonal arrows; file/symbol levels (and every page without one:
// route, sequence, workshop) keep the circle canvas below.
function diaEnVista(){
  return (view.level === 'module' && !view.parent && DIA) ? DIA : null;
}
const COLOR = __COLORES__;
const cv = document.getElementById('c'), cx = cv.getContext('2d');
let view = {level:'module', parent:null}, stack = [];
let esc = 1, dx = 0, dy = 0, nodes = [], edges = [], hover = null, opened = false;

// The symbol level is always drawn scoped to one file: 6,143 dots on screen is not a map,
// it is noise shaped like a map.
function datos(){
  const d = M.levels[view.level];
  let ns = view.parent ? d.nodes.filter(n => n.parent === view.parent) : d.nodes;
  // What sits behind the dispatch arrives COLLAPSED: 674 symbols across 14 modules, and
  // opened up they bury the path that really is made of calls, which is what you came to see.
  if (!opened) ns = ns.filter(n => !n.via_despacho);
  const ids = new Set(ns.map(n => n.id));
  return [ns, d.edges.filter(a => ids.has(a.from) && ids.has(a.to))];
}

function disponer(){
  [nodes, edges] = datos();
  const dia = diaEnVista();
  if (dia) {
    const porId = {};
    dia.nodes.forEach(b => porId[b.id] = b);
    nodes.forEach(n => {
      const b = porId[n.id];
      if (b) { n.x = b.x + b.w/2; n.y = b.y + b.h/2; n.r = Math.max(b.w, b.h)/2; n._caja = b; }
    });
    return;
  }
  const layers = Math.max(1, ...nodes.map(n => n.layer)) + 1;
  const anchoCapa = {};
  nodes.forEach(n => anchoCapa[n.layer] = Math.max(anchoCapa[n.layer]||0, n.col+1));
  const cols = Math.max(1, ...Object.values(anchoCapa));
  const W = cv.clientWidth, H = cv.clientHeight;
  const px = Math.min(170, Math.max(80, W / (cols+1))), py = Math.min(130, H/(layers+0.6));
  const maxPct = Math.max(0.001, ...nodes.map(n => n.pct));
  nodes.forEach(n => {
    const centered = (anchoCapa[n.layer]-1)/2;
    n.x = W/2 + (n.col - centered) * px;
    n.y = H - (n.layer + 0.7) * py;
    // Square root: the area grows with the mass, not the radius — otherwise a 24% covers half the map.
    n.r = 5 + 26 * Math.sqrt(n.pct / maxPct);
  });
}

const PROY = __TONOS__;
const projects = [...new Set(M.levels.module.nodes.map(n => n.project).filter(Boolean))].sort();
function colorDe(n){
  if (n.project) return PROY[projects.indexOf(n.project) % PROY.length];
  if (n.status !== undefined) return COLOR[n.status] || COLOR[''];
  const e = n.statuses || {}; let best = '', max = -1;
  for (const k in e) if (e[k] > max) { max = e[k]; best = k; }
  return COLOR[best] || COLOR[''];
}

// The DIA-02 module drawing on this canvas (T-DIA-03): the geometry
// (boxes, orthogonal routes, label rects, legend) arrives placed from
// `diagram_layout::layout` in Rust; here it is only painted, scaled by
// the same pan/zoom transform as the circle levels. A box's stroke is
// its life colour, so point 3 (dominant level without tests) is visible
// without changing the DIA-02 panel fill. The arrowhead is drawn at the
// last placed point (the SVG marker's base), TIP_LEN toward the box.
function dibujarDia(dia){
  const dpr = window.devicePixelRatio || 1;
  const W = cv.clientWidth, H = cv.clientHeight;
  cx.setTransform(dpr,0,0,dpr,0,0); cx.clearRect(0,0,W,H);
  cx.setTransform(esc*dpr,0,0,esc*dpr,dx*dpr,dy*dpr);
  cx.lineJoin = 'round'; cx.lineCap = 'round';
  cx.textBaseline = 'alphabetic';
  const css = getComputedStyle(document.documentElement);
  const fg = css.getPropertyValue('--fg').trim(), sub = css.getPropertyValue('--sub').trim();
  const fondo = css.getPropertyValue('--bg').trim(), panel = css.getPropertyValue('--panel').trim();
  const bordeFlecha = css.getPropertyValue('--edge').trim();
  const aviso = css.getPropertyValue('--warn').trim() || __WARN__;
  dia.edges.forEach(a => {
    const resaltada = hover && (a.from === hover.id || a.to === hover.id);
    cx.globalAlpha = hover ? (resaltada ? .95 : .15) : .9;
    cx.lineWidth = a.stroke_width;
    cx.strokeStyle = a.backward ? aviso : bordeFlecha;
    cx.setLineDash(a.kind === 'implements' ? [6,4] : []);
    cx.beginPath();
    a.points.forEach((p, i) => { if (i === 0) cx.moveTo(p[0], p[1]); else cx.lineTo(p[0], p[1]); });
    cx.stroke();
    const u = a.points[a.points.length-2], v = a.points[a.points.length-1];
    if (u && v) {
      const ang = Math.atan2(v[1]-u[1], v[0]-u[0]);
      const ux = Math.cos(ang), uy = Math.sin(ang), px = -uy, py = ux;
      cx.setLineDash([]); cx.fillStyle = cx.strokeStyle;
      cx.beginPath();
      cx.moveTo(v[0] + ux*10, v[1] + uy*10);
      cx.lineTo(v[0] + px*5, v[1] + py*5);
      cx.lineTo(v[0] - px*5, v[1] - py*5);
      cx.closePath(); cx.fill();
    }
  });
  cx.setLineDash([]); cx.globalAlpha = 1;
  dia.edges.forEach(a => {
    const r = a.label_rect;
    cx.fillStyle = fondo; cx.fillRect(r[0], r[1], r[2], r[3]);
    cx.font = '600 11px system-ui,sans-serif'; cx.textAlign = 'center';
    cx.fillStyle = fg; cx.fillText(a.label, r[0] + r[2]/2, r[1] + 12);
  });
  nodes.forEach(n => {
    const b = n._caja; if (!b) return;
    cx.globalAlpha = hover && hover !== n ? .45 : 1;
    cx.beginPath(); cx.rect(b.x, b.y, b.w, b.h);
    cx.fillStyle = panel; cx.fill();
    cx.lineWidth = hover === n ? 2.4 : 1.6;
    cx.strokeStyle = hover === n ? fg : colorDe(n); cx.stroke();
    cx.globalAlpha = 1;
    cx.textAlign = 'left';
    cx.fillStyle = fg; cx.font = '700 13px ui-sans-serif,system-ui,sans-serif';
    cx.fillText(b.display_name, b.x + 14, b.y + 25);
    cx.fillStyle = sub; cx.font = '11px ui-sans-serif,system-ui,sans-serif';
    cx.fillText(b.sublabel, b.x + 14, b.y + 45);
  });
  const tope = dia.height - 10 - dia.legend.length*17;
  cx.font = '11.5px ui-sans-serif,system-ui,sans-serif'; cx.textAlign = 'left';
  dia.legend.forEach((li, i) => {
    const y = tope + 13 + i*17;
    if (li.first && li.kind !== 'note') {
      cx.strokeStyle = li.kind === 'backward' ? aviso : bordeFlecha;
      cx.lineWidth = 2; cx.setLineDash(li.kind === 'implements' ? [6,4] : []);
      cx.beginPath(); cx.moveTo(14, y-4); cx.lineTo(40, y-4); cx.stroke();
      cx.setLineDash([]);
    }
    cx.fillStyle = sub;
    cx.fillText(li.text, li.kind === 'note' ? 14 : 48, y);
  });
}

function draw(){
  const dia = diaEnVista();
  if (dia) { dibujarDia(dia); return; }
  const dpr = window.devicePixelRatio || 1;
  const W = cv.clientWidth, H = cv.clientHeight;
  cx.setTransform(dpr,0,0,dpr,0,0); cx.clearRect(0,0,W,H);
  cx.setTransform(esc*dpr,0,0,esc*dpr,dx*dpr,dy*dpr);
  cx.lineJoin = 'round'; cx.lineCap = 'round';
  cx.textBaseline = 'alphabetic';
  const idx = {}; nodes.forEach(n => idx[n.id] = n);
  const maxPeso = Math.max(1, ...edges.map(a => a.weight));
  const css = getComputedStyle(document.documentElement);
  const fg = css.getPropertyValue('--fg').trim(), sub = css.getPropertyValue('--sub').trim();
  cx.strokeStyle = css.getPropertyValue('--edge').trim();
  edges.forEach(a => {
    const o = idx[a.from], d = idx[a.to]; if (!o || !d) return;
    const highlighted = hover && (a.from === hover.id || a.to === hover.id);
    cx.globalAlpha = highlighted ? .95 : (hover ? .06 : .3);
    cx.lineWidth = Math.max(.6, 3.2 * a.weight / maxPeso);
    cx.setLineDash(a.seam ? [5,4] : []);
    cx.beginPath(); cx.moveTo(o.x, o.y);
    cx.quadraticCurveTo((o.x+d.x)/2 + (o.y-d.y)*.12, (o.y+d.y)/2, d.x, d.y);
    cx.stroke();
    // The branch number, only where the node DECIDES: elsewhere it would be noise, and a
    // drawing with a percentage on every line does not read as a decision tree.
    if (a.p !== undefined) {
      const mx = (o.x+d.x)/2 + (o.y-d.y)*.06, my = (o.y+d.y)/2 - 4;
      cx.save(); cx.globalAlpha = hover && !highlighted ? .15 : 1;
      cx.font = '600 11px system-ui,sans-serif'; cx.textAlign = 'center';
      cx.lineWidth = 3.5; cx.strokeStyle = css.getPropertyValue('--bg').trim();
      cx.strokeText(a.p + '%', mx, my); cx.fillStyle = fg;
      cx.fillText(a.p + '%', mx, my); cx.restore();
    }
    // The arrowhead says who uses whom: without direction the map cannot tell a dependency
    // from its inverse, which is exactly what you came to look at.
    const ang = Math.atan2(d.y-o.y, d.x-o.x), L = 7;
    const hx = d.x - Math.cos(ang)*(d.r+2), hy = d.y - Math.sin(ang)*(d.r+2);
    cx.beginPath(); cx.moveTo(hx, hy);
    cx.lineTo(hx-Math.cos(ang-.4)*L, hy-Math.sin(ang-.4)*L);
    cx.moveTo(hx, hy);
    cx.lineTo(hx-Math.cos(ang+.4)*L, hy-Math.sin(ang+.4)*L);
    cx.stroke();
  });
  cx.setLineDash([]); cx.globalAlpha = 1;
  nodes.forEach(n => {
    cx.globalAlpha = hover && hover !== n ? .35 : .9;
    if (n.dispatch) {
      // A diamond and not a circle: it is not a component, it is a SEAM — the point where the
      // system stops resolving by call. Looking different is the point.
      const R = 16; cx.beginPath();
      cx.moveTo(n.x, n.y-R); cx.lineTo(n.x+R, n.y); cx.lineTo(n.x, n.y+R); cx.lineTo(n.x-R, n.y);
      cx.closePath(); cx.fillStyle = __WARN__; cx.fill();
      cx.lineWidth = 1.5; cx.strokeStyle = __WARN_INK__; cx.stroke();
      cx.globalAlpha = 1; cx.fillStyle = '#fff'; cx.font = 'bold 11px ui-sans-serif,sans-serif';
      cx.textAlign = 'center'; cx.fillText(opened ? '−' : '+', n.x, n.y+4);
      cx.fillStyle = css.getPropertyValue('--fg').trim();
      cx.font = '11px ui-sans-serif,system-ui,sans-serif';
      cx.fillText('the agent chooses by name', n.x, n.y + R + 13);
      cx.fillStyle = sub;
      cx.fillText((opened ? 'hide ' : 'show ') + n.symbols + ' behind the seam', n.x, n.y + R + 26);
      cx.globalAlpha = 1; return;
    }
    cx.beginPath(); cx.arc(n.x, n.y, n.r, 0, 7);
    cx.fillStyle = colorDe(n); cx.fill();
    // A ring where the flow splits: it is what you come to look for in this view, and
    // without the mark you have to deduce it by counting outgoing lines.
    if (n.decide) {
      cx.beginPath(); cx.arc(n.x, n.y, n.r + 4.5, 0, 7);
      cx.lineWidth = 1.6; cx.strokeStyle = colorDe(n); cx.globalAlpha = .55; cx.stroke();
      cx.globalAlpha = hover && hover !== n ? .35 : .9;
    }
    if (n.entry) {
      cx.beginPath(); cx.arc(n.x, n.y, n.r + 8, 0, 7);
      cx.lineWidth = 2; cx.strokeStyle = fg; cx.setLineDash([3,3]); cx.stroke();
      cx.setLineDash([]);
    }
    if (n === hover) { cx.lineWidth = 2; cx.strokeStyle = fg; cx.stroke(); }
    cx.globalAlpha = 1;
    if (esc > .28 || n.r > 9) {
      cx.fillStyle = hover && hover !== n ? sub : fg;
      cx.font = (n.r > 16 ? 12 : 11) + 'px ui-sans-serif,system-ui,sans-serif';
      cx.textAlign = 'center';
      const t = n.name.length > 26 ? n.name.slice(0,25)+'…' : n.name;
      // Halo: the background color stroked underneath the text. Without this, a label
      // falling on an edge reads half text half line, and in the map's dense area that
      // is most of the labels.
      cx.lineWidth = 3.5; cx.strokeStyle = css.getPropertyValue('--bg').trim();
      cx.strokeText(t, n.x, n.y + n.r + 13);
      cx.fillText(t, n.x, n.y + n.r + 13);
    }
  });
}

function enPantalla(ev){
  return [(ev.clientX - dx) / esc, (ev.clientY - 44 - dy) / esc];
}
function nodoEn(ev){
  const [x, y] = enPantalla(ev);
  if (diaEnVista()) {
    for (const n of nodes) {
      const b = n._caja;
      if (b && x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h) return n;
    }
    return null;
  }
  let best = null, md = 1e9;
  nodes.forEach(n => { const r = n.dispatch ? 18 : n.r + 4;
    const d = Math.hypot(n.x-x, n.y-y); if (d < r && d < md) { md = d; best = n; } });
  return best;
}

const tip = document.getElementById('tip');
function mostrarTip(n, ev){
  const f = [];
  f.push(['usage mass', n.pct.toFixed(2) + '%']);
  f.push(['layer', n.layer]);
  if (n.symbols !== undefined) f.push(['symbols', n.symbols]);
  if (n.status) f.push(['status', n.status]);
  if (n.statuses) for (const k in n.statuses) if (k) f.push([k, n.statuses[k]]);
  // T-DIA-03: the module colour leaves tests out of `statuses`; what is
  // left between `symbols` and the counted statuses is what was set aside.
  if (n.symbols !== undefined && n.statuses) {
    let contados = 0;
    for (const k in n.statuses) contados += n.statuses[k];
    const aparte = n.symbols - contados;
    if (aparte > 0) f.push(['excluded (tests)', aparte]);
  }
  if (n.sueltos) f.push(['no strong path', n.sueltos]);
  tip.innerHTML = '<h4>' + n.name.replace(/</g,'&lt;') + '</h4><dl>' +
    f.map(([a,b]) => '<dt>'+a+'</dt><dd>'+b+'</dd>').join('') + '</dl>';
  tip.style.display = 'block';
  tip.style.left = Math.min(ev.clientX + 14, innerWidth - 350) + 'px';
  tip.style.top = Math.min(ev.clientY + 14, innerHeight - 160) + 'px';
}

function path(){
  const r = document.getElementById('path');
  const parts = ['<b data-i="-1">' + M.project + '</b>'];
  stack.forEach((p, i) => parts.push('<b data-i="'+i+'">' + (p.label||p.parent) + '</b>'));
  const dia = diaEnVista();
  r.innerHTML = parts.join(' <span>›</span> ') +
    ' <span>· ' + (dia ? dia.nodes.length : nodes.length) + ' nodes · ' +
    (dia ? dia.edges.length : edges.length) + ' connections</span>';
  r.querySelectorAll('b').forEach(b => b.onclick = () => {
    const i = +b.dataset.i;
    stack = stack.slice(0, i + 1);
    view = i < 0 ? {level:'module', parent:null} : stack[i].view;
    refresh();
  });
}
// Frame on entry: with 18 layers the content ran off screen and the map started by showing
// half of it. It is computed from the content, not from a hand-picked zoom.
function encuadrar(){
  const dia = diaEnVista();
  if (dia) {
    const m = 30;
    const W = cv.clientWidth, H = cv.clientHeight;
    esc = Math.min(1.6, (W-2*m)/Math.max(1, dia.width), (H-2*m)/Math.max(1, dia.height));
    dx = m + (W-2*m-dia.width*esc)/2;
    dy = m + (H-2*m-dia.height*esc)/2;
    return;
  }
  if (!nodes.length) return;
  const x0 = Math.min(...nodes.map(n => n.x-n.r)), x1 = Math.max(...nodes.map(n => n.x+n.r));
  const y0 = Math.min(...nodes.map(n => n.y-n.r)), y1 = Math.max(...nodes.map(n => n.y+n.r+16));
  const m = 30;
  const W = cv.clientWidth, H = cv.clientHeight;
  esc = Math.min(1.6, (W-2*m)/Math.max(1,x1-x0), (H-2*m)/Math.max(1,y1-y0));
  dx = m - x0*esc + (W-2*m-(x1-x0)*esc)/2;
  dy = m - y0*esc + (H-2*m-(y1-y0)*esc)/2;
}
function refresh(){ disponer(); path(); encuadrar(); draw(); }

function abrir(n){
  if (n.dispatch) { opened = !opened; hover = null; refresh(); return; }
  const nxt = {module:'file', file:'symbol'}[view.level];
  if (!nxt) return;
  const children = M.levels[nxt].nodes.filter(h => h.parent === n.id);
  if (!children.length) return;
  stack.push({label: n.name, parent: n.id, view: {level: nxt, parent: n.id}});
  view = {level: nxt, parent: n.id};
  hover = null; refresh();
}

let arrastrando = false, ox = 0, oy = 0;
cv.addEventListener('mousedown', e => { arrastrando = true; ox = e.clientX - dx; oy = e.clientY - dy; cv.classList.add('arrastrando'); });
addEventListener('mouseup', () => { arrastrando = false; cv.classList.remove('arrastrando'); });
cv.addEventListener('mousemove', e => {
  if (arrastrando) { tip.style.display = 'none';
    dx = e.clientX - ox; dy = e.clientY - oy; draw(); return; }
  const n = nodoEn(e);
  if (n !== hover) { hover = n; draw(); }
  if (n) mostrarTip(n, e); else tip.style.display = 'none';
});
cv.addEventListener('wheel', e => {
  e.preventDefault();
  const k = Math.exp(-e.deltaY * .0016), [mx, my] = [e.clientX, e.clientY - 44];
  dx = mx - (mx - dx) * k; dy = my - (my - dy) * k; esc *= k; draw();
}, {passive:false});
cv.addEventListener('click', e => { const n = nodoEn(e); if (n) abrir(n); });
document.getElementById('backward').onclick = () => {
  if (!stack.length) return;
  stack.pop();
  view = stack.length ? stack[stack.length-1].view : {level:'module', parent:null};
  refresh();
};
document.getElementById('tema').onclick = () => {
  const r = document.documentElement;
  // Ask the DOM what it IS, not what colour it happens to be. Comparing against a hex
  // literal put the palette in a fifth place: changing a token silently froze the toggle.
  const oscuro = r.dataset.tema
    ? r.dataset.tema === 'dark'
    : matchMedia('(prefers-color-scheme: dark)').matches;
  r.dataset.tema = oscuro ? 'light' : 'dark'; draw();
};
document.getElementById('leyenda').innerHTML = projects.length
  ? projects.map((p,i) => '<div><i style="background:'+PROY[i%PROY.length]+'"></i>'+p+'</div>').join('')
    + '<div style="margin-top:6px">╌╌ seam (string, no call)</div>'
  : Object.entries(COLOR).filter(([k]) => k)
      .map(([k,v]) => '<div><i style="background:'+v+'"></i>'+k+'</div>').join('');
if (projects.length) document.getElementById('nota').innerHTML =
  '<b>' + (projects.length === 1 ? '1 repository' : projects.length + ' repositories') +
  ' in one map.</b> The dashed lines are SEAMS: a literal ' +
  '—a route, a tool name— that one project writes and another serves. They are not ' +
  'calls, and no call graph crosses them.';

// The canvas is sized in PHYSICAL pixels and scaled to logical ones. Without this, on a
// retina screen (dpr=2) it is drawn at half the panel's resolution and everything —text and
// edges— comes out blurry. It is not a matter of taste: it is the difference between reading
// a label and guessing it.
function medir(){
  const dpr = window.devicePixelRatio || 1;
  const w = innerWidth, h = innerHeight - 44;
  cv.width = w * dpr; cv.height = h * dpr;
  cv.style.width = w + 'px'; cv.style.height = h + 'px';
  refresh();
}
addEventListener('resize', medir); medir();
</script>
"#;

/// Python `json.dumps` with the default separators (`, `, `: `) for a
/// flat string map in the given order. `serde_json` only emits the
/// compact form, so the two renderer constants are built by hand.
fn py_map(pairs: &[(&str, &str)]) -> String {
    let inner: Vec<String> = pairs
        .iter()
        .map(|(k, v)| format!("\"{k}\": \"{v}\""))
        .collect();
    format!("{{{}}}", inner.join(", "))
}

fn py_list(items: &[&str]) -> String {
    let inner: Vec<String> = items.iter().map(|v| format!("\"{v}\"")).collect();
    format!("[{}]", inner.join(", "))
}

fn warn(name: &str) -> String {
    let v = LIGHT
        .iter()
        .find(|(k, _)| *k == name)
        .map(|(_, v)| *v)
        .unwrap_or("");
    format!("\"{v}\"")
}

/// The atlas page for the model. The `<script id="datos">` carries the
/// model compactly (parse-equal to the input); the colour/tones
/// constants keep Python's `json.dumps` spacing so the surrounding
/// page is byte-identical to the oracle — the only accepted textual
/// delta is the key order inside `datos` (Rust serializes the struct
/// field order, Python its dict build order; both parse to the same
/// model, which is what the acceptance checks).
/// El dato escapado para el lugar donde el JS lo inserta (T-SEG-01): el
/// modelo viaja en un `<script type="application/json">`, pero la página
/// vuelca nombres del repositorio en `innerHTML` (la ruta navegada, el
/// tooltip, la leyenda de proyectos), donde un nombre
/// `<img src=x onerror=…>.py` sí se ejecutaría. En un `innerHTML` de
/// contenido, lo que ejecuta es la apertura de etiqueta: un `<` seguido
/// de letra (o de `!`, comentario/declaración) se escribe `&lt;` y el
/// resto queda como texto — un `&` suelto se decodifica a texto, igual
/// que un `<` que no abre etiqueta. Escapar así cada string (claves
/// incluidas) y escribir visible lo prohibido invisible deja el HTML
/// inerte sin tocar el JS, y un modelo sin datos hostiles no cambia ni
/// un byte (los datos del oráculo, con su `</x>` y su `<&>`, tampoco:
/// ninguno abre etiqueta). Las comillas no se tocan: en el JSON ya van
/// escapadas para el cable y en el `innerHTML` van como texto, no como
/// atributo.
fn escapar_para_html(texto: &str) -> String {
    let mut out = String::with_capacity(texto.len());
    let mut chars = texto.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '<' if chars.peek().is_some_and(|n| n.is_ascii_alphabetic() || *n == '!') => {
                out.push_str("&lt;")
            }
            c if crate::display::is_forbidden(c) && !matches!(c, '\t' | '\n' | '\r') => {
                out.push_str(&format!("\\u{{{:x}}}", c as u32))
            }
            _ => out.push(c),
        }
    }
    out
}

fn escapar_datos(valor: &mut serde_json::Value) {
    match valor {
        serde_json::Value::String(s) => *s = escapar_para_html(s),
        serde_json::Value::Array(items) => items.iter_mut().for_each(escapar_datos),
        serde_json::Value::Object(map) => {
            let mut nuevo = serde_json::Map::with_capacity(map.len());
            for (k, mut v) in std::mem::take(map).into_iter() {
                let clave = escapar_para_html(&k);
                escapar_datos(&mut v);
                nuevo.insert(clave, v);
            }
            *map = nuevo;
        }
        _ => {}
    }
}

/// The placed DIA-02 drawing as a JSON literal inside the page's
/// logic script (T-DIA-03; no third script element). Ids carry the
/// same HTML escape as `datos` (the JS matches them against the
/// model nodes); every
/// human-readable name goes through [`figure::escape`], like the SVG
/// drawing, and `</` is written `<\/` so no name closes the script
/// tag — a JS string reads `\/` back as `/` identically. Evidence
/// lines are left out: the canvas shows the weight on the arrow and
/// the node's own tooltip from `datos`; the SVG page carries evidence.
#[derive(Serialize)]
struct DiaNodeJson {
    id: String,
    display_name: String,
    sublabel: String,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

#[derive(Serialize)]
struct DiaEdgeJson {
    from: String,
    to: String,
    kind: &'static str,
    backward: bool,
    weight: usize,
    label: String,
    points: Vec<(i32, i32)>,
    label_rect: (i32, i32, i32, i32),
    stroke_width: f64,
}

#[derive(Serialize)]
struct DiaLegendJson {
    kind: &'static str,
    first: bool,
    text: String,
}

#[derive(Serialize)]
struct DiaJson {
    width: i32,
    height: i32,
    nodes: Vec<DiaNodeJson>,
    edges: Vec<DiaEdgeJson>,
    legend: Vec<DiaLegendJson>,
}

fn dia_json(placed: &PlacedDiagram) -> String {
    let dia = DiaJson {
        width: placed.width,
        height: placed.height,
        nodes: placed
            .nodes
            .iter()
            .map(|n| DiaNodeJson {
                // Ids carry the same escape `datos` carries (a module
                // id can be a hostile file name when nothing is
                // declared): the JS matches DIA ids against model ids.
                id: escapar_para_html(&n.id),
                display_name: figure::escape(&n.display_name),
                sublabel: figure::escape(&n.sublabel),
                x: n.x,
                y: n.y,
                w: n.w,
                h: n.h,
            })
            .collect(),
        edges: placed
            .edges
            .iter()
            .map(|e| DiaEdgeJson {
                from: escapar_para_html(&e.from),
                to: escapar_para_html(&e.to),
                kind: match e.kind {
                    crate::diagram::EdgeKind::Uses => "uses",
                    crate::diagram::EdgeKind::Implements => "implements",
                },
                backward: e.backward,
                weight: e.weight,
                label: figure::escape(&e.label),
                points: e.points.clone(),
                label_rect: e.label_rect,
                stroke_width: e.stroke_width,
            })
            .collect(),
        legend: placed
            .legend
            .iter()
            .map(|l| DiaLegendJson {
                // The canvas only ever receives a plain `layout` (never
                // a `--since` diff placement), so the change kinds
                // T-DIA-05 added to `LegendKind` cannot occur here; the
                // wildcard keeps this match exhaustive — and renders
                // their text as a note — whichever base this merges on.
                kind: match l.kind {
                    LegendKind::Uses => "uses",
                    LegendKind::Implements => "implements",
                    LegendKind::Backward => "backward",
                    _ => "note",
                },
                first: l.first,
                text: figure::escape(&l.text),
            })
            .collect(),
    };
    serde_json::to_string(&dia)
        .expect("placed diagram serializes")
        .replace("</", "<\\/")
}

pub fn page(model: &AtlasModel) -> String {
    let datos = serde_json::to_string(model).expect("atlas model serializes");
    page_datos(&model.project, &datos)
}

/// The same page over an already-serialized model (T-RUST-07C: the
/// decisions and workshop models are not `AtlasModel`s — Python's
/// `canvas.page` takes the model dict as-is).
pub fn page_datos(project: &str, datos_json: &str) -> String {
    page_datos_dia(project, datos_json, None)
}

/// The atlas page with a placed DIA-02 diagram for the module level
/// (T-DIA-03): `datos` still deserializes to the input model exactly
/// (golden `atlas.json` does not move); the placed geometry rides as
/// a literal in the logic script and is `null` on every other page.
pub fn page_datos_dia(
    project: &str,
    datos_json: &str,
    colocado: Option<&PlacedDiagram>,
) -> String {
    // El mismo escape que en `page`: quien llama trae el JSON ya armado
    // (decisions, workshop) y el destino es el mismo `innerHTML`.
    let datos = match serde_json::from_str::<serde_json::Value>(datos_json) {
        Ok(mut valor) => {
            escapar_datos(&mut valor);
            serde_json::to_string(&valor).unwrap_or_else(|_| datos_json.to_owned())
        }
        Err(_) => datos_json.to_owned(),
    }
    .replace("</", "<\\/");
    let mut nombres = BTreeMap::new();
    nombres.insert("ground".to_owned(), "bg".to_owned());
    nombres.insert("ink".to_owned(), "fg".to_owned());
    nombres.insert("muted".to_owned(), "sub".to_owned());
    nombres.insert("rule".to_owned(), "borde".to_owned());
    PAGINA
        .replace("__TOKENS__", &tokens::css_vars(Some(&nombres), "data-tema"))
        .replace("__TITLE__", &figure::escape(project))
        .replace("__COLORES__", &py_map(&STATUS))
        .replace("__TONOS__", &py_list(&TONES))
        .replace("__WARN__", &warn("warn"))
        .replace("__WARN_INK__", &warn("warn_ink"))
        .replace(
            "__DIA__",
            &colocado.map(dia_json).unwrap_or_else(|| "null".to_owned()),
        )
        .replace("__DATOS__", &datos)
}
