"""sequence.json sobre el corpus (T-RUST-03C).

Transcripción fiel del generador que documenta `sequence_parity.rs`: el
stub se construye desde el `graph.json` recién generado (símbolos, edges,
weights y call_order en orden del golden) con el cfg del corpus, el
ranking PageRank del golden como entrada de rank, y un `resolve` delegado
en `locks._resolve` (para que la rama `--to` tome la ruta, como con un
weave de workspace). Targets: el target mayor de `check_view` (derivado
con la lógica de `check_view._largest_target`: el módulo declarado con más
archivos), un segundo target fijo (`views/sequence.py`), más tres
variantes del fijo (poda top-by-mass, observación runtime y ruta destino).
Sin reordenar nada: el trace compara exacto.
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
    pass


def generate(ctx: Ctx) -> dict[str, bytes]:
    import locks as _locks
    import sequence as _seq

    g = ctx.read_json("crates/facts/tests/golden/graph.json")
    p = Stub()
    p.symbols = {d["id"]: Sym(d) for d in g["symbols"]}
    p.edges = {k: list(v) for k, v in g["edges"].items()}
    p.strong_edges = {k: list(v) for k, v in g["strong_edges"].items()}
    p.weights = {(w["from"], w["to"]): w["weight"] for w in g["weights"]}
    p.call_order = {k: [tuple(x) for x in v] for k, v in g["call_order"].items()}
    p.roots_by_reason = {k: list(v) for k, v in g["roots_by_reason"].items()}
    p.applied_seams = []
    p.cfg = ctx.corpus_config()
    p.by_file = defaultdict(list)
    for sid, s in p.symbols.items():
        p.by_file[s.file].append(s)
    p.by_name = defaultdict(list)
    for sid, s in p.symbols.items():
        p.by_name[s.name].append(sid)
    p.resolve = lambda target: _locks._resolve(p, target)
    c = Counter(p.cfg.module_of(a) for a in p.by_file)
    OBJ = next(n for n, _ in c.most_common() if n in p.cfg.modules)
    rank = {e["id"]: e["mass"] for e in g["pagerank"]}
    FIXED = "views/sequence.py"
    obs = {sid: 1 for sid, s in p.symbols.items() if s.file == FIXED}
    SPECS = [(OBJ, OBJ, {}), (FIXED, FIXED, {}),
             (FIXED + " (top=2)", FIXED, {"top": 2}),
             (FIXED + " (obs)", FIXED, {"obs": obs}),
             (FIXED + " (dst)", FIXED, {"dst": FIXED + ":collapse"})]
    out = {"config": {"root_dirs": list(p.cfg.root_dirs),
                      "product_dirs": list(p.cfg.product_dirs),
                      "modules": {k: list(v) for k, v in sorted(p.cfg.modules.items())},
                      "areas": {k: list(v) for k, v in sorted(p.cfg.areas.items())}},
           "targets": {}}
    for key, entry, kw in SPECS:
        tr = _seq.trace(p, entry, rank, **kw)
        rc = _seq.reach_all(p, entry, rank, obs=kw.get("obs"))
        out["targets"][key] = {"trace": tr, "report": _seq.report(p, tr),
                               "mermaid": _seq.mermaid(p, tr), "reach": rc,
                               "report_reach": _seq.report_reach(p, rc)}
    return {"crates/views/tests/golden/sequence.json": dump(out)}
