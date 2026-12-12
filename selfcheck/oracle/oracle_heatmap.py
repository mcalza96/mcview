"""heatmap.json sobre el corpus (T-RUST-03C).

Transcripción fiel del generador que documenta `heatmap_parity.rs`: el
stub se construye desde el `graph.json` recién generado (símbolos, edges y
weights en orden del golden, no desde un walk en vivo — eso es lo que hace
reproducibles los floats), con el cfg del corpus. Sin reordenar nada: la
paridad `by_file` es exacta y el orden de sumas ya es el medido.
"""
from __future__ import annotations

import os
from collections import defaultdict

AQUI = os.path.dirname(os.path.abspath(__file__))

from _ctx import Ctx, dump  # noqa: E402  (lo carga oracle_dump por ruta)


class Sym:
    def __init__(self, d):
        self.id, self.name, self.kind = d["id"], d["name"], d["kind"]
        self.file, self.line, self.end = d["file"], d["line"], d["end"]

    @property
    def loc(self):
        return f"{self.file}:{self.line}"


class Stub:
    pass


def generate(ctx: Ctx) -> dict[str, bytes]:
    import config as _config  # noqa: F401 (el cfg llega del corpus)
    import heatmap as _heatmap

    g = ctx.read_json("crates/facts/tests/golden/graph.json")
    p = Stub()
    p.symbols = {d["id"]: Sym(d) for d in g["symbols"]}
    p.edges = {k: list(v) for k, v in g["edges"].items()}
    p.weights = {(w["from"], w["to"]): w["weight"] for w in g["weights"]}
    p.roots, p.product_roots = set(g["roots"]), set(g["product_roots"])
    p.cfg = ctx.corpus_config()
    rank = _heatmap.pagerank(p)
    by_file = _heatmap.by_file(p, rank)
    out = {
        "config": {
            "root_dirs": list(p.cfg.root_dirs),
            "product_dirs": list(p.cfg.product_dirs),
            "modules": {k: list(v) for k, v in sorted(p.cfg.modules.items())},
            "areas": {k: list(v) for k, v in sorted(p.cfg.areas.items())},
        },
        "by_file": by_file,
        "by_module": _heatmap.by_module(p, rank),
        "concentration": _heatmap.concentration(by_file),
        "deletion_risk": _heatmap.deletion_risk(p, g["levels"]["DEAD_CANDIDATE"], rank),
    }
    return {"crates/views/tests/golden/heatmap.json": dump(out)}
