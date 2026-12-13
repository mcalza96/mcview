"""services_route_locks.json sobre el corpus + fixtures sintéticos (T-RUST-05F).

Transcripción fiel del generador que documenta
`services_route_locks_parity.rs`: el stub real se construye desde el
`graph.json` recién generado (símbolos, edges y weights en orden del
golden) con el cfg del corpus; `route.trace` corre sobre un stub con la
misma superficie que un weave de un proyecto (`resolve` delegado en
`locks._resolve`, `applied_seams` vacío, como en el stub de sequence).

Determinismo entre semillas `PYTHONHASHSEED` (el gate regenera dos veces
y compara byte a byte): todo set que sale se ordena; los pares de ruta
elegidos tienen camino más corto único y los `mass` de los fixtures son
distintos, así que ningún orden de iteración de un set decide la salida.
"""
from __future__ import annotations

import os
from collections import defaultdict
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


def stub_from(g: dict, cfg) -> Stub:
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
    p.cfg = cfg
    p.applied_seams = []
    return p


def graph_json(symbols, edges, strong_edges, module_refs=None, roots=None) -> dict:
    return {
        "symbols": [{"id": sid, "name": n, "kind": "function",
                     "file": f, "line": ln, "end": ln + 1}
                    for sid, n, f, ln in symbols],
        "edges": {k: sorted(v) for k, v in sorted(edges.items())},
        "strong_edges": {k: sorted(v) for k, v in sorted(strong_edges.items())},
        "weights": [], "call_order": {}, "branches": {},
        "module_refs": {k: sorted(v) for k, v in sorted((module_refs or {}).items())},
        "strong_module_refs": {}, "roots": list(roots or []),
        "product_roots": [], "reasons": {}, "roots_by_reason": {},
        "levels": {}, "pagerank": [],
    }


def trace_json(r: dict) -> dict:
    if "error" in r:
        return {"error": r["error"]}
    return {
        "src": r["src"], "dst": r["dst"],
        "inside": sorted(r["inside"]),
        "origin": sorted(r["origin"]), "sink": sorted(r["sink"]),
        "symbols": r["symbols"], "projects": r["projects"],
        "chokepoints": r["chokepoints"], "seams": r["seams"],
        "shortest_path": r["shortest_path"],
    }


# --- fixture sintético de locks/route -------------------------------------
# Cadena start→choke→finish con guardián hermano de `start`, un segundo
# arranque (start2) que no llama al guardián, un desvío que solo existe en
# el grafo completo (detour) y un símbolo aislado (unrelated).
SYNTH_SYMBOLS = [
    ("entry.py:10:start", "start", "entry.py", 10),
    ("entry.py:20:start2", "start2", "entry.py", 20),
    ("mid.py:5:choke", "choke", "mid.py", 5),
    ("guard.py:3:guard", "guard", "guard.py", 3),
    ("sink.py:7:finish", "finish", "sink.py", 7),
    ("alt.py:5:detour", "detour", "alt.py", 5),
    ("other.py:1:unrelated", "unrelated", "other.py", 1),
]
SYNTH_STRONG = {
    "entry.py:10:start": ["mid.py:5:choke", "guard.py:3:guard"],
    "entry.py:20:start2": ["mid.py:5:choke"],
    "mid.py:5:choke": ["sink.py:7:finish"],
}
SYNTH_EDGES = {**{k: list(v) for k, v in SYNTH_STRONG.items()},
               "entry.py:10:start": SYNTH_STRONG["entry.py:10:start"] + ["alt.py:5:detour"],
               "alt.py:5:detour": ["sink.py:7:finish"]}
SYNTH_LOCKS = [
    {"name": "crosses held", "src": "entry.py:start2", "dst": "sink.py:finish",
     "crosses": "mid.py:choke"},
    {"name": "crosses suspect", "src": "entry.py:start", "dst": "sink.py:finish",
     "crosses": "mid.py:choke"},
    {"name": "crosses broken", "src": "entry.py:start", "dst": "sink.py:finish",
     "crosses": "guard.py:guard"},
    {"name": "requires held", "src": "entry.py:start", "dst": "sink.py:finish",
     "requires": "guard.py:guard"},
    {"name": "requires broken", "src": "entry.py", "dst": "sink.py:finish",
     "requires": "guard.py:guard"},
    {"name": "cannot_reach held", "src": "other.py:unrelated", "dst": "sink.py:finish",
     "cannot_reach": True},
    {"name": "cannot_reach broken", "src": "entry.py:start2", "dst": "sink.py:finish",
     "cannot_reach": True},
    {"name": "crosses swallows sink", "src": "entry.py:start2", "dst": "sink.py:finish",
     "crosses": "sink.py:finish"},
    {"src": "entry.py:start", "dst": "sink.py:finish"},
    {"name": "two kinds", "src": "entry.py:start", "dst": "sink.py:finish",
     "crosses": "mid.py:choke", "requires": "guard.py:guard"},
]
SYNTH_RANK = {"mid.py:5:choke": 0.123456, "guard.py:3:guard": 0.05,
              "entry.py:10:start": 0.01, "alt.py:5:detour": 0.02}
SYNTH_SEAM = {"kind": "rpc", "literal": "/finish",
              "from": "entry.py:10:start", "to": "sink.py:7:finish"}

# --- fixture sin candidatos para propose ----------------------------------
# aa llega a bb por mm y por la directa; aa2 llega directo. Ningún nodo
# interpone ni es precondición de todos los caminos a bb.
NONE_SYMBOLS = [
    ("a.py:1:aa", "aa", "a.py", 1),
    ("a.py:2:aa2", "aa2", "a.py", 2),
    ("m.py:1:mm", "mm", "m.py", 1),
    ("b.py:1:bb", "bb", "b.py", 1),
]
NONE_EDGES = {"a.py:1:aa": ["m.py:1:mm"], "a.py:2:aa2": ["b.py:1:bb"],
              "m.py:1:mm": ["b.py:1:bb"]}

# --- fixture de services: dos entrypoints que comparten código ------------
SVC_SYMBOLS = [
    ("a.py:1:main_a", "main_a", "a.py", 1),
    ("b.py:1:main_b", "main_b", "b.py", 1),
    ("b.py:5:util_b", "util_b", "b.py", 5),
    ("b.py:9:hidden_b", "hidden_b", "b.py", 9),
    ("shared.py:1:common", "common", "shared.py", 1),
    ("shared.py:9:helper", "helper", "shared.py", 9),
    ("shared.py:20:framework_hook", "framework_hook", "shared.py", 20),
    ("deep.py:1:deep_fn", "deep_fn", "deep.py", 1),
]
SVC_EDGES = {
    "a.py:1:main_a": ["shared.py:1:common"],
    "b.py:1:main_b": ["shared.py:1:common", "b.py:5:util_b"],
    "shared.py:1:common": ["shared.py:9:helper"],
    "shared.py:20:framework_hook": ["deep.py:1:deep_fn"],
}
SVC_MODULE_REFS = {"b.py": ["shared.py:9:helper"]}
SVC_ROOTS = ["shared.py:20:framework_hook", "b.py:9:hidden_b"]
SVC_SERVICES = {"svc_a": "a.py", "svc_b": "b.py"}


def generate(ctx: Ctx) -> dict[str, bytes]:
    import heatmap as _heatmap
    import locks as _locks
    import route as _route
    import services as _services

    g = ctx.read_json("crates/facts/tests/golden/graph.json")
    cfg = ctx.corpus_config()
    p = stub_from(g, cfg)
    p.resolve = lambda target: _locks._resolve(p, target)

    strong = _services.reach(p, True)
    weak = _services.reach(p, False)
    probe_files = {"views/route.py", "graph/contracts.py", "nope.py"}
    out: dict = {
        "config": {
            "name": cfg.name,
            "root_dirs": list(cfg.root_dirs),
            "product_dirs": list(cfg.product_dirs),
            "modules": {k: list(v) for k, v in sorted(cfg.modules.items())},
            "areas": {k: list(v) for k, v in sorted(cfg.areas.items())},
            "surfaces": {k: list(v) for k, v in sorted(cfg.surfaces.items())},
            "crosscutting_modules": list(cfg.crosscutting_modules),
            "observability": list(cfg.observability),
            "transport": list(cfg.transport),
            "dispatch": dict(sorted(getattr(cfg, "dispatch", {}).items())),
            "seams": {k: list(v) for k, v in sorted(getattr(cfg, "seams", {}).items())},
            "services": dict(sorted(cfg.services.items())),
            "locks": [dict(r) for r in cfg.locks],
        },
        "services_real": {
            "strong": {k: sorted(v) for k, v in sorted(strong.items())},
            "weak": {k: sorted(v) for k, v in sorted(weak.items())},
            "shared_strong": sorted(_services.shared(strong)),
            "shared_weak": sorted(_services.shared(weak)),
            "from_files": _services.from_files(strong, probe_files),
        },
        "locks_real": _locks.verify(p, cfg),
    }

    route_pairs = {
        "main": ("graph/contracts.py:verify", "graph/contracts.py:reaches"),
        "no_choke": ("views/route.py:trace", "graph/contracts.py:reaches"),
        "no_path": ("views/heatmap.py:pagerank", "views/heatmap.py:_is_product"),
    }
    out["route_real"] = {}
    for key, (src, dst) in route_pairs.items():
        r = _route.trace(p, src, dst)
        out["route_real"][key] = {
            "src": src, "dst": dst,
            "trace": trace_json(r),
            "report": _route.report(p, r),
        }

    rank = _heatmap.pagerank(p)
    out["propose_real"] = _locks.propose(
        p, rank, "views/route.py:trace", "graph/contracts.py:reaches")

    # --- fixtures sintéticos ---
    sg = graph_json(SYNTH_SYMBOLS, SYNTH_EDGES, SYNTH_STRONG)
    synth_cfg = SimpleNamespace(
        name="synth", modules={}, surfaces={}, seams={},
        locks=tuple(dict(r) for r in SYNTH_LOCKS), services={})
    sp = stub_from(sg, synth_cfg)
    sp.resolve = lambda target: _locks._resolve(sp, target)
    sp.applied_seams = [dict(SYNTH_SEAM)]
    sr = _route.trace(sp, "entry.py:start", "sink.py:finish")

    ng = graph_json(NONE_SYMBOLS, NONE_EDGES, NONE_EDGES)
    np_ = stub_from(ng, synth_cfg)
    np_.resolve = lambda target: _locks._resolve(np_, target)

    vg = graph_json(SVC_SYMBOLS, SVC_EDGES, SVC_EDGES,
                    module_refs=SVC_MODULE_REFS, roots=SVC_ROOTS)
    svc_cfg = SimpleNamespace(
        name="synthsvc", modules={}, surfaces={}, seams={},
        locks=(), services=dict(SVC_SERVICES))
    vp = stub_from(vg, svc_cfg)
    svc_map = _services.reach(vp, True)
    svc_weak = _services.reach(vp, False)

    out["synth_locks"] = {
        "graph": sg,
        "locks": [dict(r) for r in SYNTH_LOCKS],
        "verify": _locks.verify(sp, synth_cfg),
        "propose": _locks.propose(sp, SYNTH_RANK, "entry.py:start", "sink.py:finish"),
        "propose_error": _locks.propose(sp, SYNTH_RANK, "entry.py:start", "alt.py:detour"),
        "route": {
            "src": "entry.py:start", "dst": "sink.py:finish",
            "trace": trace_json(sr),
            "report": _route.report(sp, sr),
        },
    }
    out["synth_none"] = {
        "graph": ng,
        "propose": _locks.propose(np_, {"m.py:1:mm": 0.5}, "a.py", "b.py:bb"),
    }
    out["synth_services"] = {
        "graph": vg,
        "services": dict(sorted(SVC_SERVICES.items())),
        "strong": {k: sorted(v) for k, v in sorted(svc_map.items())},
        "weak": {k: sorted(v) for k, v in sorted(svc_weak.items())},
        "shared": sorted(_services.shared(svc_map)),
        "from_files": _services.from_files(
            svc_map, {"shared.py", "deep.py", "zzz.py"}),
    }
    return {"crates/views/tests/golden/services_route_locks.json": dump(out)}
