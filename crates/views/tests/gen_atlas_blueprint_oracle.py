#!/usr/bin/env python3
"""Genera los goldens del oráculo para atlas/blueprint (T-RUST-05H).

Procedencia
-----------
Stub construido desde `crates/facts/tests/golden/graph.json` (T-RUST-01):
símbolos, edges, strong_edges, weights, roots y raíces por razón en el
orden del golden (listas, no sets), con el cfg real de `mcview.toml`
(`extraction/config.py:load`). Construir el stub desde el golden —y no
desde un walk en vivo— es lo que hace reproducibles los floats y los
órdenes de inserción, igual que en el generador de `heatmap.json`.

Los estados de censo por símbolo NO vienen en el golden de grafo: este
script los deriva de los `levels` del golden aplicando el orden de
retorno de `extraction/core.py:Project.levels` (`ALIVE_PRODUCT`,
`ALIVE_PRODUCT_WEAK`, `ALIVE_NOT_PRODUCT`, `ALIVE_BY_NESTING`,
`DEAD_CANDIDATE`, con sobreescritura posterior, tal como arma el
`status_map` en `mcview.py`). Calcular el censo es trabajo del crate de
grafo (T-RUST-03); aquí solo se transporta el resultado ya calculado.

Este repo no declara `[surfaces]`, `[dispatch]` ni `[seams]` en su
`mcview.toml`, así que el caso de superficie fija usa un cfg aumentado
en código (mismo patrón que el fixture TS de `selfcheck/oracle_dump.py`):
superficies `cli`/`web`, dispatch en `mcview.py:main` que abre
`decorator:root_module` y seams de ejemplo. El caso por defecto usa el
cfg real tal cual.

Uso (desde la raíz del repo):
    python3 crates/views/tests/gen_atlas_blueprint_oracle.py

Escribe bajo `crates/views/tests/golden/`:
`statuses.json`, `atlas.json`, `blueprint.json`.
No modifica `selfcheck/oracle_dump.py` ni el árbol Python.
"""
from __future__ import annotations

import copy
import json
import os
import sys

AQUI = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(AQUI)))
sys.path.insert(0, ROOT)
import _layers  # noqa: E402,F401  — monta extraction/ y views/ en sys.path

import atlas as _atlas  # noqa: E402
import blueprint as _bp  # noqa: E402
import config as _config  # noqa: E402
import heatmap as _heatmap  # noqa: E402

GOLDEN = os.path.join(AQUI, "golden")
GRAPH = os.path.join(ROOT, "crates", "facts", "tests", "golden", "graph.json")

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


def write(name, payload) -> None:
    path = os.path.join(GOLDEN, name)
    text = json.dumps(payload, sort_keys=True, indent=2, ensure_ascii=False) + "\n"
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(text)
    print(f"crates/views/tests/golden/{name}")


def main() -> int:
    g = json.load(open(GRAPH))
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
    p.cfg = _config.load(os.path.join(ROOT, "mcview.toml"))

    # Estado de censo por símbolo, en el orden de Project.levels.
    status_map = {}
    level_sets = p.levels()
    for lv in LEVEL_ORDER:
        for s in level_sets[lv]:
            status_map[s] = lv
    write("statuses.json", status_map)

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
    atlas_payload = {
        "config": cfg_json(_config.load(os.path.join(ROOT, "mcview.toml"))),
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
    }
    write("atlas.json", atlas_payload)

    # --- blueprint: por defecto con el cfg real; luego con el aumentado.
    p.cfg = _config.load(os.path.join(ROOT, "mcview.toml"))
    bp_default = _bp.build(p, rank)
    obs = {sid: 1 for sid in sorted(rank)[:3]}
    bp_obs = _bp.build(p, rank, obs=obs)
    cands, question = _bp.door_candidates(p)
    p.cfg = cfg2
    bp_aug = _bp.build(p, rank)
    bp_payload = {
        "config": cfg_json(_config.load(os.path.join(ROOT, "mcview.toml"))),
        "default": bp_default,
        "report": _bp.report(bp_default),
        "with_obs": bp_obs,
        "with_surface_config": cfg_json(cfg2),
        "with_surface": bp_aug,
        "with_surface_report": _bp.report(bp_aug),
        "door_candidates": {"candidates": cands, "question": question},
    }
    write("blueprint.json", bp_payload)

    from collections import Counter
    print("status counts:", dict(sorted(Counter(status_map.values()).items())))
    print("atlas default levels:",
          {k: (len(v["nodes"]), len(v["edges"])) for k, v in default_model["levels"].items()})
    print("atlas surface levels:",
          {k: (len(v["nodes"]), len(v["edges"])) for k, v in surface_model["levels"].items()})
    print("blueprint nodes/edges:", len(bp_default["nodes"]), len(bp_default["edges"]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
