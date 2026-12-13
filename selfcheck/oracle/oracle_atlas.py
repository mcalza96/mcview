"""statuses.json + atlas.json + blueprint.json sobre el corpus (T-RUST-03C).

Movido desde `crates/views/tests/gen_atlas_blueprint_oracle.py` (borrado)
sin cambiar el cálculo: el stub se construye desde el `graph.json` recién
generado (no desde un walk en vivo — eso es lo que hace reproducibles los
floats y los órdenes de inserción), con el cfg del corpus. El caso de
superficie fija sigue armado en código (mismo patrón que el fixture TS).
"""
from __future__ import annotations

import copy
import os

AQUI = os.path.dirname(os.path.abspath(__file__))

from _ctx import Ctx, dump  # noqa: E402  (lo carga oracle_dump por ruta)

# Orden de retorno de `Project.levels` (extraction/core.py): el status_map
# de mcview.py se arma en este orden y las claves posteriores pisan.
LEVEL_ORDER = ["ALIVE_PRODUCT", "ALIVE_PRODUCT_WEAK", "ALIVE_NOT_PRODUCT",
               "ALIVE_BY_NESTING", "DEAD_CANDIDATE"]


class Sym:
    def __init__(self, d):
        self.id, self.name, self.kind = d["id"], d["name"], d["kind"]
        self.file, self.line, self.end = d["file"], d["line"], d["end"]

    @property
    def loc(self):
        return f"{self.file}:{self.line}"


class Stub:
    def __init__(self, graph):
        self._graph = graph

    def levels(self):
        return {lv: set(self._graph["levels"][lv]) for lv in LEVEL_ORDER}


def cfg_json(cfg) -> dict:
    return {
        "name": cfg.name,
        "root_dirs": list(cfg.root_dirs),
        "product_dirs": list(cfg.product_dirs),
        "modules": {k: list(v) for k, v in sorted(cfg.modules.items())},
        "areas": {k: list(v) for k, v in sorted(cfg.areas.items())},
        "surfaces": {k: list(v) for k, v in sorted(cfg.surfaces.items())},
        "dispatch": dict(cfg.dispatch),
        "seams": {k: list(v) for k, v in sorted(cfg.seams.items())},
    }


def generate(ctx: Ctx) -> dict[str, bytes]:
    import atlas as _atlas
    import blueprint as _bp
    import heatmap as _heatmap

    g = ctx.read_json("crates/facts/tests/golden/graph.json")
    p = Stub(g)
    p.symbols = {d["id"]: Sym(d) for d in g["symbols"]}
    p.edges = {k: list(v) for k, v in g["edges"].items()}
    p.strong_edges = {k: list(v) for k, v in g["strong_edges"].items()}
    p.weights = {(w["from"], w["to"]): w["weight"] for w in g["weights"]}
    p.roots, p.product_roots = set(g["roots"]), set(g["product_roots"])
    p.roots_by_reason = {k: set(v) for k, v in g["roots_by_reason"].items()}
    p.by_file = {}
    p.by_name = {}
    for sid, s in p.symbols.items():
        p.by_file.setdefault(s.file, []).append(sid)
        p.by_name.setdefault(s.name, []).append(sid)
    p.cfg = ctx.corpus_config()

    # Estado de censo por símbolo, en el orden de Project.levels.
    status_map = {}
    level_sets = p.levels()
    for lv in LEVEL_ORDER:
        for s in level_sets[lv]:
            status_map[s] = lv
    out = {"crates/views/tests/golden/statuses.json": dump(status_map)}

    rank = _heatmap.pagerank(p)

    # --- atlas por defecto (sin superficie): raíces de producto filtradas,
    # como en mcview.py (--atlas sin --origin).
    roots = {s for s in p.product_roots
             if _heatmap._is_product(p, p.symbols[s].file)}
    default_model = _atlas.build(p, rank, status_map, roots)
    e0, r0, err0, seam0 = _atlas.from_surface(p, "web")
    undeclared = {"name": "web", "entries": sorted(e0), "reachable": sorted(r0),
                  "error": err0,
                  "seam": None if seam0 is None else
                  {"puerta": sorted(seam0["puerta"]), "via": sorted(seam0["via"])}}

    # --- cfg aumentado (superficie fija) construido en código.
    cfg2 = copy.copy(p.cfg)
    cfg2.surfaces = {"cli": ("mcp_server.py:get", "gate.py"),
                     "web": ("mcview.py:main",)}
    cfg2.dispatch = {"at": "mcview.py:main", "opens": "decorator:root_module"}
    cfg2.seams = {"exports_tool": ["tool_a"], "inert": ["x"],
                  "selectors": ["y"],
                  "touches_table": [f"t{i}" for i in range(9)]}
    p.cfg = cfg2
    entries, only, err, seam = _atlas.from_surface(p, "web")
    assert err is None, err
    surface_model = _atlas.build(p, rank, status_map, entries, only=only, seam=seam)
    out["crates/views/tests/golden/atlas.json"] = dump({
        "config": cfg_json(ctx.corpus_config()),
        "default": default_model,
        "surface": {
            "config": cfg_json(cfg2),
            "name": "web",
            "from_surface": {
                "entries": sorted(entries), "reachable": sorted(only),
                "error": None,
                "seam": {"puerta": sorted(seam["puerta"]),
                         "via": sorted(seam["via"])},
            },
            "model": surface_model,
        },
        "undeclared_surface": undeclared,
    })

    # --- blueprint: por defecto con el cfg real; luego con el aumentado.
    p.cfg = ctx.corpus_config()
    bp_default = _bp.build(p, rank)
    obs = {sid: 1 for sid in sorted(rank)[:3]}
    bp_obs = _bp.build(p, rank, obs=obs)
    cands, question = _bp.door_candidates(p)
    p.cfg = cfg2
    bp_aug = _bp.build(p, rank)
    out["crates/views/tests/golden/blueprint.json"] = dump({
        "config": cfg_json(ctx.corpus_config()),
        "default": bp_default,
        "report": _bp.report(bp_default),
        "with_obs": bp_obs,
        "with_surface_config": cfg_json(cfg2),
        "with_surface": bp_aug,
        "with_surface_report": _bp.report(bp_aug),
        "door_candidates": {"candidates": cands, "question": question},
    })
    return out
