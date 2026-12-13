"""flow.json sobre el corpus (T-RUST-05C).

Transcripción fiel del generador que documenta `flow_parity.rs`: el stub
se construye desde el `graph.json` recién generado (símbolos, edges y
strong_edges como conjuntos —la semántica de `Project`—, weights,
strong_module_refs y product_roots en orden del golden) con el cfg del
corpus y el ranking PageRank del golden como entrada de rank, igual que
Python recibe `rank` ya calculado. Targets: el target mayor de
`check_view` (derivado con la lógica de `check_view._largest_target`: el
módulo declarado con más archivos; `files` como `_by_module` y el nombre
como el `target` que `orient` reporta para un módulo) y un segundo
target fijo (`views/sequence.py`, como en `oracle_sequence`). Sin
reordenar nada: `trace`, `neighbors_by_module`, `_internal_parts` y
ambos mermaid se vuelcan tal cual sale de `views/flow.py`.
"""
from __future__ import annotations

import os
from collections import Counter, defaultdict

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
    def file_of(self, extremo):
        s = self.symbols.get(extremo)
        return s.file if s else extremo


def generate(ctx: Ctx) -> dict[str, bytes]:
    import flow as _flow

    g = ctx.read_json("crates/facts/tests/golden/graph.json")
    p = Stub()
    p.symbols = {d["id"]: Sym(d) for d in g["symbols"]}
    p.edges = {k: set(v) for k, v in g["edges"].items()}
    p.strong_edges = {k: set(v) for k, v in g["strong_edges"].items()}
    p.weights = {(w["from"], w["to"]): w["weight"] for w in g["weights"]}
    p.strong_module_refs = {k: set(v) for k, v in g["strong_module_refs"].items()}
    p.roots, p.product_roots = set(g["roots"]), set(g["product_roots"])
    p.cfg = ctx.corpus_config()
    p.by_file = defaultdict(list)
    for sid, s in p.symbols.items():
        p.by_file[s.file].append(s)
    rank = {e["id"]: e["mass"] for e in g["pagerank"]}

    c = Counter(p.cfg.module_of(a) for a in p.by_file)
    OBJ = next(n for n, _ in c.most_common() if n in p.cfg.modules)
    FIXED = "views/sequence.py"
    SPECS = [
        (OBJ, "module", sorted(a for a in p.by_file if p.cfg.module_of(a) == OBJ)),
        (FIXED, "path", [FIXED]),
    ]
    out = {"config": {"root_dirs": list(p.cfg.root_dirs),
                      "product_dirs": list(p.cfg.product_dirs),
                      "modules": {k: list(v) for k, v in sorted(p.cfg.modules.items())},
                      "areas": {k: list(v) for k, v in sorted(p.cfg.areas.items())}},
           "targets": {}}
    for name, kind, files in SPECS:
        inside = {sid for sid, s in p.symbols.items() if s.file in set(files)}
        f = _flow.trace(p, inside, rank)
        usan, depende = _flow.neighbors_by_module(p, inside, set(files))
        parts = _flow._internal_parts(set(files))
        out["targets"][name] = {
            "name": name,
            "kind": kind,
            "files": files,
            "trace": f,
            "usan": usan,
            "depende": depende,
            "parts": parts,
            "mermaid_sequence": _flow.mermaid_sequence(f, name),
            "mermaid_map": _flow.mermaid(f, name, usan, depende, parts),
        }
    return {"crates/views/tests/golden/flow.json": dump(out)}
