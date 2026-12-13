"""page.json: HTML del brief, de puentes y de la secuencia (T-RUST-06B).

Cada valor esperado lo computa `render/page.py` (y `render/journey.py`
embebido en la secuencia) sobre entradas fijas declaradas abajo, con la
misma forma de dict que el CLI pasa en producción: brief de orient con
`flow` adentro, puentes de seams con catálogos, y trace de sequence con
su mapa de carriles. Sin dependencia del árbol analizado.

La página oráculo se normaliza ANTES de versionar: el bloque del motor
(guión mermaid embebido en base64 + su cargador) se reemplaza por
``<MOTOR/>``. El payload base64 se verifica aparte contra
``vendor/mermaid.min.js.gz`` byte a byte (aceptación 1); el cargador
difiere a propósito —sin URL de CDN— porque la aceptación exige cero
referencias de red (ver el reporte del ticket).
"""
from __future__ import annotations

import os

AQUI = os.path.dirname(os.path.abspath(__file__))

from _ctx import Ctx, dump  # noqa: E402  (lo carga oracle_dump por ruta)

COMANDO = "mcview.py --orient Demo --flow --html"

BRIEF = {
    "target": "Demo<&>",
    "kind": "module <x>",
    "files": ["demo/a.py", "demo/b.py", "demo/c.py"],
    "symbols": 7,
    "mass_pct": 3.14159,
    "cohesion": 0.42,
    "temperatura": {
        "ALIVE_PRODUCT": 3,
        "ALIVE_PRODUCT_WEAK": 2,
        "ALIVE_NOT_PRODUCT": 1,
        "ALIVE_BY_NESTING": 1,
        "DEAD_CANDIDATE": 0,
        "ALIVE_PROVEN": 5,
    },
    "frios": 2,
    "duplicates": [
        {"what": "viejo <gemelo>", "jaccard": 0.5,
         "where": ["demo/a.py:1", "otra/b.py:2"]},
    ],
    "flow": {
        "guards": [
            {"name": "valida <x>", "fraccion": 0.666, "loc": "seg.py:9"},
        ],
        "usan": [
            {"module": "Entrada <Web>", "refs": 12.4},
            {"module": "CLI", "refs": 3.6},
        ],
        "depende": [
            {"module": "Datos", "refs": 9.5},
        ],
        "crossings": {
            "entra": [
                {"literal": "POST /x", "project": "web",
                 "src": ["demo/a.py:1"], "hacia": ["web/r.py:2"]},
            ],
            "sale": [
                {"literal": "tool_y", "project": "datos",
                 "src": ["demo/b.py:3"], "hacia": ["datos/s.py:4"]},
            ],
        },
    },
}

SEQUENCE_MERMAID = 'flowchart LR\n  A["x <y> & z"] --> B'
MAP_MERMAID = "flowchart TB\n  M --> N"

BRIEF_MIN = {
    "target": "Minimo",
    "kind": "file",
    "files": [],
    "symbols": 0,
    "mass_pct": 0.0,
    "cohesion": 0.05,
    "temperatura": {},
    "frios": 0,
    "duplicates": [],
    "flow": {},
}

BRIEF_ERROR = {"error": "no resolvio <nada>", "target": "Demo<&>"}

CATALOGOS = ["alfa", "beta", "gamma"]

BRIDGES = [
    {"from": "alfa", "to": "beta", "kind": "tool", "literal": "hacer_x",
     "usos": 3, "exacto": True, "in_product": True},
    {"from": "alfa", "to": "beta", "kind": "table", "literal": "tabla_y",
     "usos": 1, "exacto": True, "in_product": True},
    {"from": "beta", "to": "gamma", "kind": "rpc", "literal": "rpc_z",
     "usos": 2, "exacto": True, "in_product": False},
    {"from": "gamma", "to": "alfa", "kind": "path", "literal": "ruta/q",
     "usos": 1, "exacto": False},
    {"kind": "table", "literal": "compartida", "usos": 5, "exacto": True,
     "recurso": True, "compartido_por": ["alfa", "beta", "inventado"]},
    {"from": "inventado", "to": "alfa", "kind": "tool",
     "literal": "tool_inventada", "usos": 4, "exacto": True,
     "in_product": True},
]

ARBOL = {
    "name": "arranca_demo", "loc": "app/main.py:1", "id": "s0",
    "off_path": 2,
    "steps": [
        {"name": "valida <entrada>", "loc": "seg.py:2", "id": "s1",
         "ejecutado": True,
         "steps": [
             {"name": "procesa", "loc": "svc.py:3", "id": "s2",
              "ejecutado": False, "repeats": True, "times": 3,
              "pruned": 3, "steps": []},
             {"name": "registra", "loc": "datos.py:4", "id": "s3",
              "steps": []},
         ]},
        {"name": "cruza", "loc": "web.py:5", "id": "s4",
         "ejecutado": True, "already_told": "svc.py:3", "hidden": 2,
         "steps": [
             {"name": "responde", "loc": "web.py:6", "id": "s5",
              "ejecutado": False, "steps": []},
         ]},
    ],
}

SEQUENCE_R = {
    "entry": "arranca_demo",
    "starts_at": "raiz.py:1:entry",
    "dst": "destino_final",
    "tree": ARBOL,
}

CARRILES = {
    "s1": "web ▸ rutas",
    "s2": "web ▸ fondo",
    "s3": "otro ▸ borde",
    "s4": "web ▸ fondo",
    "s5": "otro ▸ borde",
}

SEQUENCE_ERROR = {"error": "sin camino <x>"}


def _norm(html: str) -> str:
    """Saca el bloque del motor; su payload se verifica contra el asset."""
    start = html.index('<script id="mermaid-gz"')
    end = html.index("</body>")
    return html[:start] + "<MOTOR/>" + html[end:]


def generate(ctx: Ctx) -> dict[str, bytes]:
    import page as _page

    _ = ctx
    catalogs = {name: {} for name in CATALOGOS}
    payload = {
        "brief": {
            "comando": COMANDO,
            "sequence": SEQUENCE_MERMAID,
            "map_html": MAP_MERMAID,
            "page_normalized": _norm(_page.render(BRIEF, SEQUENCE_MERMAID,
                                                  MAP_MERMAID, COMANDO)),
        },
        "brief_min": {
            "comando": COMANDO,
            "page_normalized": _norm(_page.render(BRIEF_MIN, "", "", COMANDO)),
        },
        "brief_error": {
            "comando": COMANDO,
            "page_normalized": _norm(_page.render(BRIEF_ERROR, "", "", COMANDO)),
        },
        "bridges": {
            "comando": COMANDO,
            "diagram": _page._bridge_diagram(BRIDGES, catalogs),
            "page_normalized": _norm(_page.render_bridges(BRIDGES, catalogs,
                                                          COMANDO)),
        },
        "sequence": {
            "comando": COMANDO,
            "page_normalized": _norm(_page.render_sequence(
                None, SEQUENCE_R, COMANDO,
                lambda _w, sid: CARRILES[sid])),
        },
        "sequence_error": {
            "comando": COMANDO,
            "page_normalized": _norm(_page.render_sequence(
                None, SEQUENCE_ERROR, COMANDO,
                lambda _w, sid: CARRILES[sid])),
        },
    }
    return {"crates/views/tests/golden/page.json": dump(payload)}
