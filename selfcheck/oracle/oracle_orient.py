"""orient.json + consumption_fixture.json sobre el corpus (T-RUST-03C).

Transcripción fiel del generador que documenta
`orient_consumption_parity.rs`: el stub se construye desde el `graph.json`
recién generado (símbolos, edges y weights en orden del golden) con el cfg
del corpus. `dups` viene de `duplicates.analyze` sobre el proyecto del
corpus (los esqueletos necesitan los AST que el stub no tiene) y se
exporta ya expandido (`{name, file, line}` por símbolo).

Canonicidad (el gate regenera con dos semillas y compara byte a byte; la
paridad solo tolera 1e-12 en hojas float):
* `target_mass` suma sobre un set en Python: aquí se suma ordenado.
* los pares type3 de `dups` salen en orden de descubrimiento (depende del
  seed): aquí se ordenan con la misma clave canónica que el golden de
  diff; el test de Rust itera la misma lista, así que el orden coincide.
* `orient.target_mass` suma ordenado desde este ticket (una línea en la
  fuente, el mismo patrón que `markov.expected_visits`): sin eso dos
  semillas difieren en los últimos bits.
"""
from __future__ import annotations

import os
from collections import Counter, defaultdict
from types import SimpleNamespace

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


def file_of(project, extremo):
    s = project.symbols.get(extremo)
    return s.file if s else extremo


def generate(ctx: Ctx) -> dict[str, bytes]:
    import consumption as _consumption
    import duplicates as _duplicates
    import heatmap as _heatmap
    import orient as _orient

    g = ctx.read_json("crates/facts/tests/golden/graph.json")
    p = Stub()
    p.symbols = {d["id"]: Sym(d) for d in g["symbols"]}
    p.by_file, p.by_name = defaultdict(list), defaultdict(list)
    for d in g["symbols"]:
        s = p.symbols[d["id"]]
        p.by_file[s.file].append(s)
        p.by_name[s.name].append(s.id)
    p.weights = {(w["from"], w["to"]): w["weight"] for w in g["weights"]}
    p.edges = {k: set(v) for k, v in g["edges"].items()}
    p.strong_edges = {k: set(v) for k, v in g["strong_edges"].items()}
    p.module_refs = {k: set(v) for k, v in g["module_refs"].items()}
    p.strong_module_refs = {k: set(v) for k, v in g["strong_module_refs"].items()}
    p.roots, p.product_roots = set(g["roots"]), set(g["product_roots"])
    p.levels = lambda: {k: set(v) for k, v in g["levels"].items()}
    p.file_of = lambda extremo: file_of(p, extremo)
    p.cfg = ctx.corpus_config()
    rank, levels, cfg = _heatmap.pagerank(p), p.levels(), p.cfg
    c = Counter(cfg.module_of(a) for a in p.by_file)
    largest = next(n for n, _ in c.most_common() if n in cfg.modules)
    live = ctx.corpus_project()
    dups_live = _duplicates.analyze(live)
    expand = lambda s: {"name": s.name, "file": s.file, "line": s.line}
    type3 = [
        {"a": expand(q["a"]), "b": expand(q["b"]),
         "jaccard": q["jaccard"], "tokens": q["tokens"]}
        for q in dups_live["type3"]
    ]
    type3.sort(key=lambda p: (
        -(p["jaccard"] * p["tokens"]),
        p["a"]["file"], p["a"]["name"], p["a"]["line"],
        p["b"]["file"], p["b"]["name"], p["b"]["line"],
        p["jaccard"], p["tokens"]))
    dups_json = {
        "type12": [{"symbols": [expand(s) for s in x["symbols"]]}
                   for x in dups_live["type12"]],
        "type3": [{"a": p["a"], "b": p["b"], "jaccard": p["jaccard"]}
                  for p in type3],
    }
    targets = {t: {"none": _orient.orient(p, rank, levels, None, t),
                   "with_dups": _orient.orient(p, rank, levels, dups_live, t)}
               for t in (largest, "Grafo")}
    out = {
        "config": {
            "root_dirs": list(cfg.root_dirs),
            "product_dirs": list(cfg.product_dirs),
            "modules": {k: list(v) for k, v in sorted(cfg.modules.items())},
            "areas": {k: list(v) for k, v in sorted(cfg.areas.items())},
            "surfaces": {k: list(v) for k, v in sorted(cfg.surfaces.items())},
            "crosscutting_modules": list(cfg.crosscutting_modules),
            "observability": list(cfg.observability),
            "transport": list(cfg.transport),
        },
        "targets": targets,
        "nonexistent": _orient.orient(p, rank, levels, None,
                                     "this-target-does-not-exist-xyz"),
        "dups": dups_json,
        "no_consumer_real": _consumption.no_consumer(p),
    }
    # `target_mass` suma ordenado desde este ticket (ver `orient.py`).
    files: dict[str, bytes] = {
        "crates/views/tests/golden/orient.json": dump(out),
    }

    # --- consumption fixture (sintético, sin dependencia del repo) ---
    fsyms = [("metric.py:10:metric_value", "metric_value", "metric.py", 10),
             ("core.py:5:decision_value", "decision_value", "core.py", 5),
             ("local.py:3:internal_helper", "internal_helper", "local.py", 3),
             ("watched.py:7:watched_value", "watched_value", "watched.py", 7),
             ("carried.py:9:carried_value", "carried_value", "carried.py", 9),
             ("quiet.py:4:unread_value", "unread_value", "quiet.py", 4),
             ("telemetry.py:1:log_metric", "log_metric", "telemetry.py", 1),
             ("relay.py:1:forward_payload", "forward_payload", "relay.py", 1),
             ("main.py:1:run_main", "run_main", "main.py", 1),
             ("local.py:2:local_user", "local_user", "local.py", 2)]
    fedges = {"telemetry.py:1:log_metric": ["metric.py:10:metric_value", "core.py:5:decision_value"],
              "relay.py:1:forward_payload": ["metric.py:10:metric_value", "carried.py:9:carried_value"],
              "main.py:1:run_main": ["core.py:5:decision_value"],
              "local.py:2:local_user": ["local.py:3:internal_helper"]}
    fmodule_refs = {"audit.py": ["watched.py:7:watched_value"]}
    fp = Stub()
    fp.symbols = {sid: Sym({"id": sid, "name": n, "kind": "function",
                            "file": f, "line": ln, "end": ln + 1})
                  for sid, n, f, ln in fsyms}
    fp.edges = {k: set(v) for k, v in fedges.items()}
    fp.module_refs = {k: set(v) for k, v in fmodule_refs.items()}
    fp.cfg = SimpleNamespace(observability=("telemetry.py", "audit.py"),
                             transport=("relay.py",))
    fgraph = {
        "symbols": [{"id": sid, "name": n, "kind": "function",
                     "file": f, "line": ln, "end": ln + 1}
                    for sid, n, f, ln in fsyms],
        "edges": {k: sorted(v) for k, v in sorted(fedges.items())},
        "strong_edges": {}, "weights": [],
        "call_order": {}, "branches": {},
        "module_refs": {k: sorted(v) for k, v in sorted(fmodule_refs.items())},
        "strong_module_refs": {}, "roots": [], "product_roots": [],
        "reasons": {}, "roots_by_reason": {}, "levels": {}, "pagerank": [],
    }
    fout = {"config": {"observability": list(fp.cfg.observability),
                       "transport": list(fp.cfg.transport)},
            "graph": fgraph, "no_consumer": _consumption.no_consumer(fp)}
    files["crates/views/tests/golden/consumption_fixture.json"] = dump(fout)
    return files
