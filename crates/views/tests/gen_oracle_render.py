#!/usr/bin/env python3
"""Genera los goldens del oráculo para T-RUST-06A (tokens/figure/canvas/journey).

Procedencia
-----------
Cada valor esperado lo computan las funciones Python bajo prueba
(`render/tokens.py`, `render/figure.py`, `render/canvas.py`,
`render/journey.py`) importadas vía `_layers`, sobre entradas fijas
declaradas abajo. El test de Rust (`render_parity.rs`) corre el port
sobre las mismas entradas y compara.

Uso (desde la raíz del repo):
    python3 crates/views/tests/gen_oracle_render.py

Escribe `crates/views/tests/golden/render.json`. No modifica el árbol
Python ni `selfcheck/oracle_dump.py`.
"""
from __future__ import annotations

import json
import os
import sys

AQUI = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(AQUI)))
sys.path.insert(0, ROOT)
import _layers  # noqa: E402,F401  — monta extraction/, views/ y render/

import canvas as _canvas  # noqa: E402
import figure as _figure  # noqa: E402
import journey as _journey  # noqa: E402
import tokens as _tokens  # noqa: E402

GOLDEN = os.path.join(AQUI, "golden")

LARGOS = "L" * 70

ARBOL = {"steps": [
    {"name": "entra", "loc": "a.py:1", "id": "s1", "steps": [
        {"name": "procesa <rápido> & más", "loc": "b.py:2", "id": "s2",
         "veces": 3, "ejecutado": True, "steps": []},
    ]},
    {"name": "cruza", "loc": "c.py:3", "id": "s3", "ejecutado": False,
     "already_told": True, "hidden": 4, "steps": []},
    {"name": "sale con un nombre muy muy largo que pasa de veintiséis",
     "loc": "d.py:4", "id": "s4", "steps": []},
]}

CARRILES = {"s1": "web ▸ rutas", "s2": "web ▸ fondo",
            "s3": "otro ▸ borde", "s4": "otro ▸ borde"}

MODELO_MINI = {
    "project": "demo <&> \"t\"",
    "levels": {
        "module": {"nodes": [
            {"id": "m", "symbols": 2, "depth": 0, "sueltos": 0,
             "statuses": {"ALIVE_PRODUCT": 2}, "parent": None,
             "level": "module", "name": "m</x>", "pct": 100.0,
             "layer": 0, "col": 0},
        ], "edges": [], "layers": 1},
        "file": {"nodes": [
            {"id": "f.py", "symbols": 2, "depth": 0, "sueltos": 0,
             "statuses": {"ALIVE_PRODUCT": 2}, "parent": "m",
             "level": "file", "name": "f.py", "pct": 100.0,
             "layer": 0, "col": 0},
        ], "edges": [], "layers": 1},
        "symbol": {"nodes": [
            {"id": "f.py:1:s", "depth": 1, "parent": "f.py", "name": "s",
             "status": "ALIVE_PRODUCT", "pct": 50.0, "layer": 1, "col": 0},
            {"id": "f.py:2:t", "depth": 0, "parent": "f.py", "name": "t",
             "status": "", "pct": 50.0, "layer": 0, "col": 0},
        ], "edges": [], "layers": 2},
    },
    "max_depth": 1, "sueltos": 0, "symbols": 2,
}


def main() -> int:
    svg = _journey.draw(None, {"tree": ARBOL}, lambda _w, sid: CARRILES[sid])
    vacio = _journey.draw(None, {"tree": {"steps": []}}, lambda _w, sid: CARRILES[sid])
    payload = {
        "tokens": {
            "default": _tokens.css_vars(),
            "renamed": _tokens.css_vars(
                {"ground": "bg", "ink": "fg", "muted": "sub", "rule": "borde"},
                attr="data-tema"),
            "light": dict(_tokens.LIGHT),
            "dark": dict(_tokens.DARK),
            "status": dict(_tokens.STATUS),
            "tones": list(_tokens.TONES),
        },
        "figure": {
            "basic": _figure.open_svg(
                uid="j", width=100, height=50, title="t", desc="d"),
            "escape": _figure.open_svg(
                uid="x", width=200.5, height=40,
                title="a<b>&\"'c", desc="d<e>"),
            "long_title": _figure.open_svg(
                uid="y", width=10, height=10, title=LARGOS,
                desc="la descripción"),
            "extra": _figure.open_svg(
                uid="z", width=300, height=120, title="corto",
                desc="completa", view_box="0 0 99 88",
                extra="class=\"j\""),
            "node_basic": _figure.node_title("m — render/canvas.py:321"),
            "node_escape": _figure.node_title("a<b>&\"'c"),
        },
        "journey": {
            "tree": ARBOL,
            "lanes": CARRILES,
            "svg": svg,
            "empty": vacio,
        },
        "canvas": {
            "model": MODELO_MINI,
            "page": _canvas.page(MODELO_MINI),
        },
    }
    path = os.path.join(GOLDEN, "render.json")
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(json.dumps(payload, sort_keys=True, indent=2,
                            ensure_ascii=False) + "\n")
    print("crates/views/tests/golden/render.json")
    print("journey svg:", len(svg), "bytes,",
          svg.count("<circle"), "circles,",
          svg.count("<path"), "connectors")
    print("canvas page:", len(payload["canvas"]["page"]), "bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
