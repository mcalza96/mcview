"""weave.json: paridad de `graph/weave.py` y `graph/runtime.py` (T-RUST-03E).

El corpus congelado es UN proyecto sin `[seams]`: sobre él el weave no
puede cruzar ninguna costura (medido: catálogo vacío). Este módulo arma
un workspace sintético mínimo en un tempdir —backend + frontend, Python
puro— y lo pasa por el `weave.build` REAL, con un tercer rótulo
(`backendcopy`) que apunta a la misma raíz que `backend` con menos
seams declarados, para ejercitar la deduplicación por raíz. Las fuentes
del fixture viven como literales acá (mismo criterio que los stubs de
`oracle_seams`/`oracle_sequence`): ningún input nuevo entra a
`crates/*/tests/golden/`, así que el gate no necesita tocar sus listas.

Exporta las ENTRADAS del weave (grafo + cfg + catálogo de seams de cada
proyecto conservado, tal como `seams.detect` los produce) y las SALIDAS
del weave ya construido. El test de Rust reconstruye las entradas,
corre el port y compara campo a campo.

Canonicidad (el gate regenera con dos semillas y compara byte a byte):
* Todo lo que Python guarda en `set` sale ordenado.
* Los locs de cada literal del catálogo salen ordenados: el orden de
  inserción sigue el walk del tempdir, que no es contrato.
* `applied_seams` sale ordenado por (kind, literal, from, to); el port
  itera literales ordenados (Python itera el dict de `detect`), así que
  el orden de la lista no es comparable y sí el multiconjunto.
* Las rutas del tempdir nunca se exportan: la raíz de cada cfg sale
  como token relativo (el basename: backend/frontend se distinguen).

El censo de runtime se escribe sobre la raíz de backend con las líneas
reales de sus símbolos (leídas del proyecto ya construido): cubre el
término de línea cortado, el `t` más temprano entre `.mcview`/`.salud`,
el tolerado ±3, el fuera de tolerancia, el archivo no-liveness ignorado
y `observed` sobre el weave (donde el sufijo del censo nunca calza con
el archivo prefijado: "{}"", que es lo que el algoritmo da, sin trato
especial).
"""
from __future__ import annotations

import json
import os
import tempfile

AQUI = os.path.dirname(os.path.abspath(__file__))

from _ctx import Ctx, dump  # noqa: E402  (lo carga oracle_dump por ruta)

BACKEND_TOML = """[project]
name = "backend"

[roots]
dirs = ["api.py", "svc/", "tools.py", "tests/"]
product_dirs = ["api.py", "svc/", "tools.py"]
decorators = ["tool"]

[modules]
"Backend" = ["api.py", "tools.py"]
"Svc" = ["svc/"]

[areas]
auxiliary = ["tests/"]

[surfaces]
door = "svc/handlers.py:handle"

[duplicates]
exclude = ["tests/"]

[seams]
exports_tool = ["tool"]
exports_route = ["router"]
consumes_tool = ["billing__[a-z_]+"]
consumes_route = ["/billing/"]
"""

# Misma raíz que backend, cero seams: la deduplicación lo descarta.
BACKEND_COPY_TOML = """[project]
name = "backendcopy"

[roots]
dirs = ["api.py", "svc/", "tools.py", "tests/"]
product_dirs = ["api.py", "svc/", "tools.py"]
"""

FRONTEND_TOML = """[project]
name = "frontend"

[roots]
dirs = ["api.py", "web.py", "tools.py"]
product_dirs = ["api.py", "web.py", "tools.py"]
decorators = ["tool"]

[modules]
"Web" = ["web.py"]
"ApiE" = ["api.py"]

[seams]
exports_tool = ["tool"]
exports_route = ["router"]
consumes_tool = ["retrieval__[a-z_]+"]
consumes_route = ["/api/"]
"""

BACKEND_API = '''from fastapi import APIRouter

from tools import query

router = APIRouter()


@router.get("/api/items")
def list_items():
    return query("/billing/charge")


def ping():
    return "pong"
'''

BACKEND_TOOLS = '''def tool(name=None):
    def deco(fn):
        return fn
    return deco


@tool(name="retrieval__query")
def query(q):
    return q


def call_billing():
    return invoke("billing__charge")
'''

BACKEND_HANDLERS = '''class Handler:
    def handle(self):
        return self._inner("billing__charge")

    def _inner(self, lit):
        return invoke(lit)
'''

BACKEND_TEST = '''def test_charge_path():
    return fetch("/billing/charge")
'''

FRONTEND_API = '''from fastapi import APIRouter

router = APIRouter()


@router.get("/billing/charge")
def charge():
    return do_charge()


@router.get("/api/status")
def status():
    return "ok"
'''

FRONTEND_WEB = '''def fetch_items():
    return http_get("/api/items")


def ask_retrieval():
    return invoke("retrieval__query")


def ask_other():
    return invoke("retrieval__other")
'''

FRONTEND_TOOLS = '''def tool(name=None):
    def deco(fn):
        return fn
    return deco


@tool(name="billing__charge")
def charge_tool(amount):
    return amount
'''

BACKEND_FILES = {
    "api.py": BACKEND_API,
    "tools.py": BACKEND_TOOLS,
    "svc/handlers.py": BACKEND_HANDLERS,
    "tests/test_api.py": BACKEND_TEST,
}
FRONTEND_FILES = {
    "api.py": FRONTEND_API,
    "web.py": FRONTEND_WEB,
    "tools.py": FRONTEND_TOOLS,
}

RESOLVE_CASES = [
    "backend▸Svc",                    # módulo declarado
    "backend▸door",                   # superficie -> símbolo exacto
    "backend▸svc/handlers.py:handle",  # file:symbol
    "backend▸tools.py",               # path
    "frontend▸fetch_items",           # nombre de símbolo -> su archivo
    "frontend▸retrieval__query",      # literal de seam -> archivos
    "backend",                        # sin separador: error con proyectos
    "nosuch▸x",                       # rótulo desconocido: mismo error
    "backend▸nonexistent_thing_xyz",  # pasa el error de _resolve tal cual
]

CFG_PROBES = {
    "module_of_backend_svc": ("module_of", "backend▸svc/handlers.py"),
    "module_of_frontend_web": ("module_of", "frontend▸web.py"),
    "module_of_unknown_label": ("module_of", "zz▸web.py"),
    "area_of_backend_tests": ("area_of", "backend▸tests/test_api.py"),
    "area_of_unknown_label": ("area_of", "zz▸x.py"),
    "is_product_backend_tests": ("is_product_dir", "backend▸tests/test_api.py"),
    "is_product_backend_api": ("is_product_dir", "backend▸api.py"),
    "is_product_unknown_label": ("is_product_dir", "zz▸x.py"),
    "is_root_backend_tests": ("is_root_dir", "backend▸tests/test_api.py"),
    "is_root_unknown_label": ("is_root_dir", "zz▸x.py"),
    "excluded_backend_tests": ("excluded_from_duplicates", "backend▸tests/test_api.py"),
    "excluded_unknown_label": ("excluded_from_duplicates", "zz▸tests/test_api.py"),
}


def _write(root: str, files: dict) -> None:
    for rel, content in files.items():
        path = os.path.join(root, rel)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as fh:
            fh.write(content)


def _graph_input(project) -> dict:
    syms = project.symbols
    return {
        "symbols": [
            {"id": sid, "name": s.name, "kind": s.kind, "file": s.file,
             "line": s.line, "end": s.end}
            for sid, s in sorted(syms.items())
        ],
        "edges": {o: sorted(ds) for o, ds in sorted(project.edges.items())},
        "strong_edges": {o: sorted(ds)
                         for o, ds in sorted(project.strong_edges.items())},
        "weights": [
            {"from": o, "to": d, "weight": w}
            for (o, d), w in sorted(project.weights.items())
        ],
        "call_order": {o: [[ln, d] for ln, d in calls]
                       for o, calls in sorted(project.call_order.items())},
        "branches": dict(sorted(project.branches.items())),
        "roots": sorted(getattr(project, "roots", ())),
        "product_roots": sorted(project.product_roots),
        "reasons": dict(sorted(getattr(project, "reasons", {}).items())),
        "roots_by_reason": {r: sorted(ids)
                            for r, ids in sorted(project.roots_by_reason.items())},
        "module_refs": {f: sorted(ds)
                        for f, ds in sorted(project.module_refs.items())},
        "strong_module_refs": {f: sorted(ds)
                               for f, ds in sorted(
                                   project.strong_module_refs.items())},
    }


def _cfg_input(cfg, label_root_token: str) -> dict:
    return {
        "name": cfg.name,
        "root_token": label_root_token,
        "language": cfg.language,
        "modules": {k: list(v) for k, v in sorted(cfg.modules.items())},
        "areas": {k: list(v) for k, v in sorted(cfg.areas.items())},
        "surfaces": {k: list(v) for k, v in sorted(cfg.surfaces.items())},
        "root_dirs": list(cfg.root_dirs),
        "product_dirs": list(cfg.product_dirs),
        "exclude_duplicates": list(cfg.exclude_duplicates),
        "seams_len": len(cfg.seams or {}),
    }


def _catalog_input(cat: dict) -> dict:
    def side(m):
        return {k: {lit: sorted(locs) for lit, locs in sorted(mapping.items())}
                for k, mapping in sorted(m.items())}
    return {
        "exports": side(cat.get("exports", {})),
        "touches": side(cat.get("touches", {})),
        "consumes": side(cat.get("consumes", {})),
        "declarado": bool(cat.get("declarado", False)),
    }


def _census_files(backend) -> dict:
    """Líneas del censo con las líneas reales de los símbolos (tolerancia
    ±3: query entra corrida en 1, list_items queda fuera por 7)."""
    line = {s.name: s.line for s in backend.symbols.values()}
    rows_main = [
        {"f": "/app/svc/handlers.py", "q": "svc.handlers.Handler.handle",
         "l": line["handle"], "t": 100},
        {"f": "/app/svc/handlers.py", "q": "svc.handlers.Handler._inner",
         "l": line["_inner"], "t": 90},
        {"f": "/app/api.py", "q": "api.list_items",
         "l": line["list_items"] + 7, "t": 50},
        {"f": "/app/api.py", "q": "api.ping", "l": line["ping"], "t": 120},
        {"f": "/app/api.py", "q": "ping", "l": line["ping"], "t": 115},
        {"f": "/app/tools.py", "q": "tools.query", "l": line["query"] - 1, "t": 110},
        {"f": "/app/tools.py", "q": "tools.call_billing",
         "l": line["call_billing"], "t": 130},
        {"f": "/app/tools.py", "q": "tools.call_billing",
         "l": line["call_billing"], "t": 140},
        {"f": "/app/nowhere.py", "q": "nowhere.fn", "l": 1, "t": 10},
        {"f": "", "q": "x.y", "l": 1, "t": 1},
        {"f": "/app/api.py", "l": 1, "t": 1},
    ]
    main = "".join(json.dumps(r) + "\n" for r in rows_main)
    main += '{"f": "/app/api.py", "q": "api.ping", "l":'  # cortada: se salta
    salud = "".join(json.dumps(r) + "\n" for r in [
        {"f": "/app/svc/handlers.py", "q": "svc.handlers.Handler.handle",
         "l": line["handle"], "t": 80},
    ])
    notes = json.dumps({"f": "/app/api.py", "q": "api.ping",
                        "l": line["ping"], "t": 1}) + "\n"
    return {
        ".mcview/liveness-2026.jsonl": main,
        ".mcview/notes.jsonl": notes,
        ".salud/liveness-2.jsonl": salud,
    }


def generate(ctx: Ctx) -> dict[str, bytes]:
    import runtime as _rt
    import seams as _seams
    import weave as _weave
    import config as _config

    with tempfile.TemporaryDirectory() as tmp:
        backend_root = os.path.join(tmp, "backend")
        frontend_root = os.path.join(tmp, "frontend")
        _write(backend_root, {"mcview.toml": BACKEND_TOML,
                              "mcview.copy.toml": BACKEND_COPY_TOML,
                              **BACKEND_FILES})
        _write(frontend_root, {"mcview.toml": FRONTEND_TOML, **FRONTEND_FILES})

        configs = {
            "backend": os.path.join(backend_root, "mcview.toml"),
            "backendcopy": os.path.join(backend_root, "mcview.copy.toml"),
            "frontend": os.path.join(frontend_root, "mcview.toml"),
        }
        loaded = {e: _config.load(p) for e, p in configs.items()}
        all_meta = {
            e: {"root_token": os.path.basename(c.root),
                "seams_len": len(c.seams or {})}
            for e, c in loaded.items()
        }

        weave = _weave.build(configs)
        kept = sorted(weave._projects)

        inputs = {}
        for label in kept:
            project = weave._projects[label]
            cfg = weave.cfg._cfgs[label]
            inputs[label] = {
                "cfg": _cfg_input(cfg, os.path.basename(cfg.root)),
                "catalog": _catalog_input(_seams.detect(project)),
                "graph": _graph_input(project),
            }

        backend = weave._projects["backend"]
        census = _census_files(backend)
        _write(backend_root, census)
        rows = _rt.read_rows(backend_root)
        obs_backend = _rt.observed(backend, backend_root)
        obs_weave = _rt.observed(weave, backend_root)

        applied = sorted(
            ({"kind": c["kind"], "literal": c["literal"],
              "from": c["from"], "to": c["to"]} for c in weave.applied_seams),
            key=lambda c: (c["kind"], c["literal"], c["from"], c["to"]))

        resolve_cases = []
        for target in RESOLVE_CASES:
            ids, err = weave.resolve(target)
            resolve_cases.append({"target": target, "ids": sorted(ids),
                                  "error": err})

        probes = {}
        for name, (method, arg) in CFG_PROBES.items():
            probes[name] = {"method": method, "arg": arg,
                            "result": getattr(weave.cfg, method)(arg)}

        golden = {
            "labels": {"all": sorted(configs), "kept": kept, "meta": all_meta},
            "inputs": inputs,
            "expected": {
                "cfg": {
                    "name": weave.cfg.name,
                    "modules": {k: list(v)
                                for k, v in sorted(weave.cfg.modules.items())},
                    "surfaces": {k: list(v)
                                 for k, v in sorted(weave.cfg.surfaces.items())},
                    "root": weave.cfg.root,
                },
                "symbols": [
                    {"id": sid, "name": s.name, "kind": s.kind, "file": s.file,
                     "line": s.line, "end": s.end}
                    for sid, s in sorted(weave.symbols.items())
                ],
                "edges": {o: sorted(ds)
                          for o, ds in sorted(weave.edges.items())},
                "strong_edges": {o: sorted(ds) for o, ds in
                                 sorted(weave.strong_edges.items())},
                "weights": [
                    {"from": o, "to": d, "weight": w}
                    for (o, d), w in sorted(weave.weights.items())
                ],
                "call_order": {o: [[ln, d] for ln, d in calls]
                               for o, calls in sorted(weave.call_order.items())},
                "branches": dict(sorted(weave.branches.items())),
                "product_roots": sorted(weave.product_roots),
                "roots_by_reason": {r: sorted(ids) for r, ids in
                                    sorted(weave.roots_by_reason.items())},
                "seams": sorted([list(p) for p in
                                 {(c["from"], c["to"])
                                  for c in weave.applied_seams}]),
                "applied_seams": applied,
                "levels": {lvl: sorted(ids)
                           for lvl, ids in sorted(weave.levels().items())},
                "by_file": {f: sorted(s.id for s in ss)
                            for f, ss in sorted(weave.by_file.items())},
                "by_name": {n: sorted(ids)
                            for n, ids in sorted(weave.by_name.items())},
                "resolve": resolve_cases,
                "cfg_probes": probes,
            },
            "runtime": {
                "census_files": census,
                "read_rows": {
                    f: {n: {"line": r["line"], "t": r["t"]}
                        for n, r in sorted(names.items())}
                    for f, names in sorted(rows.items())
                },
                "observed_backend": dict(sorted(obs_backend.items())),
                "summary_backend": _rt.summary(backend, obs_backend),
                "observed_weave": dict(sorted(obs_weave.items())),
                "summary_weave": _rt.summary(weave, obs_weave),
            },
        }
    return {"crates/graph/tests/golden/weave.json": dump(golden)}
