"""composed.json: paridad de `views/decisions.py` y `views/workshop.py`
(T-RUST-05I) sobre un workspace sintético mínimo de dos proyectos.

El tejido sale del `weave.build` REAL sobre fuentes escritas en un
tempdir (alpha + beta, más `alphacopy`: misma raíz que alpha y cero
seams declarados, para ejercitar la deduplicación por raíz en ambos
`combine`). Se exporta CANÓNICO (símbolos/pesos/costuras ordenados,
raíces como token basename: ninguna ruta del tempdir se versiona) y
las salidas esperadas de decisions se calculan sobre un stub
reconstruido desde esa exportación en orden del golden, con la cfg
del tejido real — mismo patrón que `oracle_atlas` /
`oracle_services_route_locks`. Así los desempates que Python deja al
orden de inserción coinciden con el orden canónico (`BTreeMap`) del
puerto Rust, declarado en `crates/graph/src/markov.rs`.

El caso de workshop corre el `combine` REAL sobre los configs del
tempdir. Sus entradas exportadas (modelo de atlas módulo y catálogo
de seams por proyecto, cfg y token de raíz) van con nodos, aristas y
locs ordenados: el orden de Python ahí sigue el walk del tempdir, que
no es contrato (medido: `beta▸Web` antes que `beta▸Beta`). La salida
esperada se ordena igual (nodos por id, aristas por extremos), así que
la regeneración byte a byte no depende del filesystem; los VALORES
(niveles, columnas, pesos, marca de seam) no se tocan.

Cobertura del fixture, a propósito:
- `handle` reparte 25% entre pick/choose/extra/finish; `pick`
  llama dos veces a `left` y una a `right` (67/33); `choose` es la
  bifurcación PROBADA (ramas `si`/`no` del mismo condicional).
- La ruta handle→beta_sink cruza UNA costura declarada
  (`/beta/finish`, fuera de la matriz de Markov: el bloque beta
  queda con visitas 0 y la arista se dibuja marcada `seam`).
- `annotate_with_runtime`: sin observaciones, con la rama `si`
  vista, y con ambas vistas.
- Workshop: la costura de test (`tests/test_api.py`, área auxiliary)
  NO cuenta como seam de producción; las tablas/RPC compartidos van
  a `shared_resources`, nunca como arista; `alphacopy` pierde la
  deduplicación contra `alpha` (declara menos seams).
"""
from __future__ import annotations

import os
import tempfile
from types import SimpleNamespace

AQUI = os.path.dirname(os.path.abspath(__file__))

from _ctx import Ctx, dump  # noqa: E402  (lo carga oracle_dump por ruta)

ALPHA_TOML = """[project]
name = "alpha"

[roots]
dirs = ["api.py", "svc.py", "tools.py", "tests/"]
product_dirs = ["api.py", "svc.py", "tools.py"]
decorators = ["tool"]

[modules]
"Alpha" = ["api.py", "tools.py"]
"Svc" = ["svc.py"]

[areas]
auxiliary = ["tests/"]

[surfaces]
door = "svc.py:choose"

[seams]
exports_tool = ["tool"]
exports_route = ["router"]
touches_table = ["table"]
touches_rpc = ["rpc"]
consumes_tool = ["beta__[a-z_]+"]
consumes_route = ["/beta/"]
"""

ALPHA_COPY_TOML = """[project]
name = "alphacopy"

[roots]
dirs = ["api.py", "svc.py", "tools.py", "tests/"]
product_dirs = ["api.py", "svc.py", "tools.py"]
decorators = ["tool"]

[modules]
"Alpha" = ["api.py", "tools.py"]
"Svc" = ["svc.py"]
"""

BETA_TOML = """[project]
name = "beta"

[roots]
dirs = ["api.py", "web.py", "tools.py"]
product_dirs = ["api.py", "web.py", "tools.py"]
decorators = ["tool"]

[modules]
"Beta" = ["api.py", "tools.py"]
"Web" = ["web.py"]

[seams]
exports_tool = ["tool"]
exports_route = ["router"]
touches_table = ["table"]
touches_rpc = ["rpc"]
consumes_tool = ["alpha__[a-z_]+"]
consumes_route = ["/alpha/"]
"""

ALPHA_API = '''from fastapi import APIRouter

router = APIRouter()


def handle(flag):
    chosen = pick()
    picked = choose(flag)
    tail = extra()
    return finish(picked)


@router.get("/alpha/items")
def items():
    return handle(True)


def bill():
    return invoke("beta__charge")


def poke_tables():
    store.table("shared_t")
    store.rpc("shared_r")
'''

ALPHA_SVC = '''def choose(flag):
    if flag:
        out = left()
    else:
        out = right()
    return out


def pick():
    a = left()
    b = left()
    c = right()
    return a


def left():
    return finish()


def right():
    return finish()


def finish(x=None):
    return invoke("/beta/finish")


def extra():
    return finish()
'''

ALPHA_TOOLS = '''def tool(name=None):
    def deco(fn):
        return fn
    return deco


@tool(name="alpha__query")
def query(q):
    return q


def local_touch():
    store.table("shared_t")
'''

ALPHA_TEST = '''def test_finish_path():
    return fetch("/beta/finish")
'''

BETA_API = '''from fastapi import APIRouter

router = APIRouter()


@router.get("/beta/finish")
def beta_finish():
    return beta_tail()


def beta_tail():
    store.table("shared_t")
    store.rpc("shared_r")
    return beta_sink()


def beta_sink():
    return "done"
'''

BETA_WEB = '''def fetch_items():
    return http_get("/alpha/items")


def ask_query():
    return invoke("alpha__query")
'''

BETA_TOOLS = '''def tool(name=None):
    def deco(fn):
        return fn
    return deco


@tool(name="beta__charge")
def charge_tool(amount):
    return amount
'''

SRC = "alpha▸api.py:handle"
DST = "beta▸api.py:beta_sink"
DST_NO_PATH = "alpha▸tools.py:query"


def _write(root: str, files: dict) -> None:
    for rel, content in files.items():
        path = os.path.join(root, rel)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as fh:
            fh.write(content)


def _string_lists(table) -> dict:
    out = {}
    for k, v in sorted((table or {}).items()):
        if isinstance(v, list):
            out[k] = [x for x in v if isinstance(x, str)]
        elif isinstance(v, str):
            out[k] = [v]
        else:
            out[k] = []
    return out


def _string_values(table) -> dict:
    return {k: v for k, v in sorted((table or {}).items()) if isinstance(v, str)}


def _cfg_views(cfg) -> dict:
    """La cfg tal como la lee el puerto Rust (`views::config`)."""
    return {
        "name": cfg.name,
        "root_dirs": list(getattr(cfg, "root_dirs", [])),
        "product_dirs": list(getattr(cfg, "product_dirs", [])),
        "modules": {k: list(v) for k, v in sorted(cfg.modules.items())},
        "areas": {k: list(v) for k, v in sorted(cfg.areas.items())},
        "surfaces": {k: list(v) for k, v in sorted(cfg.surfaces.items())},
        "crosscutting_modules": list(getattr(cfg, "crosscutting_modules", [])),
        "observability": list(getattr(cfg, "observability", [])),
        "transport": list(getattr(cfg, "transport", [])),
        "dispatch": _string_values(getattr(cfg, "dispatch", {})),
        "seams": _string_lists(getattr(cfg, "seams", {})),
        "services": _string_values(getattr(cfg, "services", {})),
        "locks": [dict(r) for r in getattr(cfg, "locks", ())],
    }


def _graph_views(w) -> dict:
    return {
        "symbols": [
            {"id": sid, "name": s.name, "kind": s.kind, "file": s.file,
             "line": s.line, "end": s.end}
            for sid, s in sorted(w.symbols.items())
        ],
        "edges": {o: sorted(ds) for o, ds in sorted(w.edges.items())},
        "strong_edges": {o: sorted(ds)
                         for o, ds in sorted(w.strong_edges.items())},
        "weights": [
            {"from": o, "to": d, "weight": wt}
            for (o, d), wt in sorted(w.weights.items())
        ],
        "call_order": {o: [[ln, d] for ln, d in calls]
                       for o, calls in sorted(w.call_order.items())},
        "branches": dict(sorted(w.branches.items())),
        "module_refs": {},
        "strong_module_refs": {},
        "roots": [],
        "product_roots": sorted(w.product_roots),
        "reasons": {},
        "roots_by_reason": {r: sorted(ids)
                            for r, ids in sorted(w.roots_by_reason.items())},
        "levels": {lvl: sorted(ids) for lvl, ids in sorted(w.levels().items())},
        "pagerank": [],
    }


class _Sym:
    def __init__(self, d):
        self.id, self.name, self.kind = d["id"], d["name"], d["kind"]
        self.file, self.line, self.end = d["file"], d["line"], d["end"]

    @property
    def loc(self):
        return f"{self.file}:{self.line}"


def _stub_from(graph: dict, cfg, applied: list, resolve) -> SimpleNamespace:
    """El tejido exportado como objeto en orden del golden (decisions)."""
    p = SimpleNamespace()
    p.symbols = {d["id"]: _Sym(d) for d in graph["symbols"]}
    p.weights = {(w["from"], w["to"]): w["weight"] for w in graph["weights"]}
    p.edges = {k: set(v) for k, v in graph["edges"].items()}
    p.strong_edges = {k: set(v) for k, v in graph["strong_edges"].items()}
    p.call_order = {k: [(ln, d) for ln, d in v]
                    for k, v in graph["call_order"].items()}
    p.branches = dict(graph["branches"])
    p.applied_seams = [dict(c) for c in applied]
    p.cfg = cfg
    p.resolve = resolve
    return p


def _catalog_views(cat: dict) -> dict:
    def side(m):
        return {k: {lit: sorted(locs) for lit, locs in sorted(mapping.items())}
                for k, mapping in sorted(m.items())}

    return {
        "exports": side(cat.get("exports", {})),
        "touches": side(cat.get("touches", {})),
        "consumes": side(cat.get("consumes", {})),
        "declarado": bool(cat.get("declarado", False)),
        "in_product": sorted([list(p) for p in cat.get("in_product", ())]),
    }


def _sort_level(nodes: list, edges: list) -> None:
    nodes.sort(key=lambda n: n["id"])
    edges.sort(key=lambda a: (a["from"], a["to"], a["weight"], bool(a.get("seam"))))


def generate(ctx: Ctx) -> dict[str, bytes]:
    import atlas as _atlas
    import config as _config
    import decisions as _decisions
    import factory as _factory
    import heatmap as _heatmap
    import seams as _seams
    import weave as _weave
    import workshop as _workshop

    with tempfile.TemporaryDirectory() as tmp:
        alpha_root = os.path.join(tmp, "alpha")
        beta_root = os.path.join(tmp, "beta")
        _write(alpha_root, {"mcview.toml": ALPHA_TOML,
                            "mcview.copy.toml": ALPHA_COPY_TOML,
                            "api.py": ALPHA_API, "svc.py": ALPHA_SVC,
                            "tools.py": ALPHA_TOOLS,
                            "tests/test_api.py": ALPHA_TEST})
        _write(beta_root, {"mcview.toml": BETA_TOML, "api.py": BETA_API,
                           "web.py": BETA_WEB, "tools.py": BETA_TOOLS})
        configs = {
            "alpha": os.path.join(alpha_root, "mcview.toml"),
            "alphacopy": os.path.join(alpha_root, "mcview.copy.toml"),
            "beta": os.path.join(beta_root, "mcview.toml"),
        }

        weave = _weave.build(configs)
        graph = _graph_views(weave)
        applied = sorted(
            ({"kind": c["kind"], "literal": c["literal"],
              "from": c["from"], "to": c["to"]} for c in weave.applied_seams),
            key=lambda c: (c["kind"], c["literal"], c["from"], c["to"]))
        cfgs = {e: _cfg_views(weave.cfg._cfgs[e]) for e in sorted(weave._projects)}
        statuses = {}
        for label, project in weave._projects.items():
            for lvl, ids in project.levels().items():
                for s in ids:
                    statuses[f"{label}▸{s}"] = lvl

        stub = _stub_from(graph, weave.cfg, applied, weave.resolve)
        left_id = "alpha▸svc.py:16:left"
        right_id = "alpha▸svc.py:20:right"
        tail_id = "beta▸api.py:11:beta_tail"
        for sid in (left_id, right_id, tail_id):
            assert sid in stub.symbols, sid

        def case(obs=None, collapse=True, dst=DST):
            m = _decisions.build(stub, SRC, dst, statuses, obs=obs,
                                 collapse=collapse)
            return {"model": m, "report": _decisions.report(m)}

        decisions = {
            "main": case(),
            "no_collapse": case(collapse=False),
            "obs_empty": case(obs={}),
            "obs_fixture": case(obs={left_id: 100, tail_id: 200}),
            "obs_both": case(obs={left_id: 100, right_id: 200}),
            "error": case(dst=DST_NO_PATH),
        }

        # --- workshop: entradas por proyecto y salida del combine real ---
        loaded = {e: _config.load(p) for e, p in configs.items()}
        projects = {}
        for label in sorted(configs):
            cfg = loaded[label]
            project = _factory.make_project(cfg)
            rank = _heatmap.pagerank(project)
            st = {s: e for e, ss in project.levels().items() for s in ss}
            roots = {s for s in project.product_roots
                     if _heatmap._is_product(project, project.symbols[s].file)}
            model = _atlas.build(project, rank, st, roots)
            level = model["levels"][_atlas.MODULO]
            _sort_level(level["nodes"], level["edges"])
            projects[label] = {
                "root": os.path.basename(cfg.root),
                "cfg": _cfg_views(cfg),
                "module": level,
                "catalog": _catalog_views(_seams.detect(project)),
            }

        combined = _workshop.combine(configs)
        level = combined["levels"][_atlas.MODULO]
        _sort_level(level["nodes"], level["edges"])

        golden = {
            "provenance": {
                "oracle": "selfcheck/oracle/oracle_composed.py "
                          "(python3 selfcheck/oracle_dump.py)",
                "workspace": "synthetic alpha/beta plus alphacopy "
                             "(same root as alpha, no [seams]) in a "
                             "tempdir, woven with graph/weave.py; roots "
                             "exported as basename tokens",
                "weave": "exported sorted; decisions expected computed "
                         "on a stub rebuilt from the export in golden "
                         "order with the real weave cfg",
                "workshop": "expected from views/workshop.combine over "
                            "the tempdir configs; atlas/seam inputs and "
                            "the expected level exported with nodes, "
                            "edges and locs sorted (Python order there "
                            "follows the tempdir walk)",
                "sources": [
                    "alpha/api.py", "alpha/svc.py", "alpha/tools.py",
                    "alpha/tests/test_api.py", "beta/api.py",
                    "beta/web.py", "beta/tools.py",
                ],
            },
            "weave": {
                "graph": graph,
                "cfgs": cfgs,
                "applied_seams": applied,
                "statuses": statuses,
                "src": SRC,
                "dst": DST,
                "dst_no_path": DST_NO_PATH,
                "obs_fixture": {left_id: 100, tail_id: 200},
                "obs_both": {left_id: 100, right_id: 200},
            },
            "decisions": decisions,
            "workshop": {
                "projects": projects,
                "expected": combined,
            },
        }
    return {"crates/views/tests/golden/composed/fixture.json": dump(golden)}
