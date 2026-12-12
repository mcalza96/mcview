"""seams/repo.json + seams/synthetic.json sobre el corpus (T-RUST-03C).

Movido desde `crates/views/tests/oracle_seams.py` (borrado) con un solo
cambio: el caso repo se analiza sobre el proyecto del corpus (con su
conteo de literales), no sobre el árbol vivo. El caso sintético no cambia:
los stubs se arman desde los fixtures versionados bajo
`golden/seams/synthetic/` y las entradas de Rust son los literales crudos
exportados; la clasificación bajo prueba es la del crate.

Salida byte-estable: claves ordenadas, observaciones en el orden exacto
de `ast.walk` / del walk TS que usan los colectores, listas ordenadas
donde Python devuelve sets.
"""
from __future__ import annotations

import ast
import os
import sys
from types import SimpleNamespace

AQUI = os.path.dirname(os.path.abspath(__file__))

from _ctx import Ctx, dump  # noqa: E402  (lo carga oracle_dump por ruta)

BACKEND_FILES = ["api.py", "routes/__init__.py", "routes/ops.py",
                 "tests/test_api.py", "worker.py"]
FRONTEND_FILES = ["app/api/grants/route.ts", "app/api/status/route.ts",
                  "app/page.ts"]


def _py_observations(project) -> dict:
    """Literales crudos de un proyecto Python, en orden `ast.walk` por archivo.

    La partición espeja `seams.detect`: un FunctionDef produce sus llamadas
    de decorador; un Call con función atributo produce una observación de
    llamada (las llamadas de decorador se visitan de nuevo como nodos
    propios, como en Python); una constante string produce una observación
    de string.
    """
    import seams as _seams

    decs, calls, strings = [], [], []
    for rel, tree in project._arboles.items():
        for n in ast.walk(tree):
            if isinstance(n, (ast.FunctionDef, ast.AsyncFunctionDef)):
                for d in n.decorator_list:
                    if not isinstance(d, ast.Call):
                        continue
                    f = d.func
                    decs.append({
                        "file": rel, "line": n.lineno,
                        "func_name": f.id if isinstance(f, ast.Name) else None,
                        "attr_value": (f.value.id if isinstance(f, ast.Attribute)
                                       and isinstance(f.value, ast.Name) else None),
                        "kwarg_name": _seams._kwarg(d, "name"),
                        "arg_literal": _seams._literal(d.args[0]) if d.args else None,
                    })
            elif isinstance(n, ast.Call) and isinstance(n.func, ast.Attribute):
                calls.append({
                    "file": rel, "line": n.lineno, "attr": n.func.attr,
                    "arg_literal": _seams._literal(n.args[0]) if n.args else None,
                })
            elif isinstance(n, ast.Constant) and isinstance(n.value, str):
                strings.append({"file": rel,
                                "line": getattr(n, "lineno", 0),
                                "value": n.value})
    return {
        "decorators": decs,
        "calls": calls,
        "strings": strings,
        "route_prefixes": [
            {"file": f, "var": v, "prefix": p}
            for (f, v), p in sorted(_seams.route_prefixes(project).items())
        ],
        "is_product": {rel: _seams._is_product(project, rel)
                       for rel in project._arboles},
    }


def _ts_observations(roots) -> list:
    """Observaciones crudas de un proyecto TS: llamadas miembro y nodos
    string/template, con los fragmentos que `seams._ts_strings` extrae."""
    import ts as _ts

    import seams as _seams

    files = []
    for rel in sorted(roots):
        calls, strings = [], []
        for n in _ts._walk(roots[rel]):
            if n.type == "call_expression":
                fn = n.child_by_field_name("function")
                prop = None
                if fn is not None and fn.type == "member_expression":
                    p = fn.child_by_field_name("property")
                    prop = _seams._ts_text(p) if p is not None else None
                args = n.child_by_field_name("arguments")
                calls.append({
                    "line": n.start_point[0] + 1, "prop": prop,
                    "arg_child_strings": ([_seams._ts_strings(h) for h in args.children]
                                          if args is not None else []),
                })
            elif n.type in ("string", "template_string"):
                strings.append({"line": n.start_point[0] + 1,
                                "lits": _seams._ts_strings(n)})
        files.append({"rel": rel, "calls": calls, "strings": strings})
    return files


def _backend_stub(synth: str):
    import config as _config

    root = os.path.join(synth, "backend")
    cfg = _config.Config(
        name="backend", root=root, language="python",
        root_dirs=("api.py", "worker.py", "routes/", "tests/"),
        product_dirs=("api.py", "worker.py", "routes/"),
        modules={"Backend": ("api.py", "worker.py", "routes/")},
        seams={
            "exports_tool": ["tool"],
            "exports_route": ["router"],
            "touches_table": ["table"],
            "touches_rpc": ["rpc"],
            "consumes_route": ["/api/"],
            "consumes_tool": ["frontend__[a-z_]+"],
        },
    )
    arboles = {}
    for rel in BACKEND_FILES:
        with open(os.path.join(root, rel), encoding="utf-8") as fh:
            arboles[rel] = ast.parse(fh.read())
    return SimpleNamespace(cfg=cfg, _arboles=arboles, by_file=dict(arboles))


def _frontend_stub(synth: str):
    import config as _config
    import ts as _ts

    root = os.path.join(synth, "frontend")
    cfg = _config.Config(
        name="frontend", root=root, language="typescript",
        root_dirs=("app/page.ts",), product_dirs=("app/page.ts",),
        modules={"Frontend": ("app/",)},
        seams={
            "touches_table": ["table"],
            "touches_rpc": ["rpc"],
            "consumes_route": ["/api/v1/"],
            "consumes_tool": ["retrieval__[a-z_]+"],
            "exports_route_files": ["route.ts"],
            "exports_route_base": "app",
        },
    )
    parser = _ts._Parser.create()
    roots = {}
    for rel in FRONTEND_FILES:
        with open(os.path.join(root, rel), "rb") as fh:
            roots[rel] = parser.tree(fh.read()).root_node
    return SimpleNamespace(cfg=cfg, _ts_roots=roots)


def generate(ctx: Ctx) -> dict[str, bytes]:
    import seams as _seams

    try:
        import tree_sitter  # noqa: F401
        import tree_sitter_typescript  # noqa: F401
    except ImportError as exc:
        print(f"  ~ par de seams omitido (delta): tree_sitter no disponible ({exc})",
              file=sys.stderr)
        return {}

    synth = os.path.join(ctx.root, "crates", "views", "tests",
                         "golden", "seams", "synthetic")
    backend = _backend_stub(synth)
    frontend = _frontend_stub(synth)
    cat_backend = _seams.detect(backend)
    cat_frontend = _seams.detect(frontend)
    catalogs = {"backend": cat_backend, "frontend": cat_frontend}

    bases = [os.path.relpath(os.path.join(synth, d), ctx.root)
             for d in ("backend", "frontend")]
    tool_lits = sorted(cat_backend.get("exports", {}).get("tool", {}))
    mentions = _seams.scan_mentions(tool_lits, bases, ())

    # `workspace_catalogs` replicado sobre los stubs: la función real carga
    # archivos mcview*.toml y construye proyectos vivos, cuyo orden de
    # `_arboles` es el orden del walk (ver la nota de paridad de heatmap);
    # sobre entradas exportadas el port aplica el mismo filtro (seams
    # declarado, nombre != excepto) a estos mismos catálogos.
    declared = [name for name, p in (("backend", backend), ("frontend", frontend))
                if p.cfg.seams]

    synthetic = {
        "projects": {
            "backend": {
                "input": {"name": "backend", "language": "python",
                          "seams": backend.cfg.seams,
                          "py": _py_observations(backend),
                          "ts": {"files": []}},
                "expected": cat_backend,
            },
            "frontend": {
                "input": {"name": "frontend", "language": "typescript",
                          "seams": frontend.cfg.seams,
                          "py": {"decorators": [], "calls": [], "strings": [],
                                 "route_prefixes": [], "is_product": {}},
                          "ts": {"files": _ts_observations(frontend._ts_roots)}},
                "expected": cat_frontend,
            },
            "undeclared": {
                "input": {"name": "undeclared", "language": "python",
                          "seams": None,
                          "py": {"decorators": [], "calls": [], "strings": [],
                                 "route_prefixes": [], "is_product": {}},
                          "ts": {"files": []}},
            },
        },
        "join_expected": _seams.join(catalogs),
        "crossings_expected": _seams.crossings(
            cat_backend, {"api.py", "worker.py", "routes/ops.py"},
            {"frontend": cat_frontend}),
        "search_expected": {
            "backend|retrieval__query":
                _seams.search(cat_backend, "retrieval__query"),
            "backend|platform":
                _seams.search(cat_backend, "platform"),
            "frontend|/api/v1":
                _seams.search(cat_frontend, "/api/v1"),
        },
        "mentions_expected": {lit: sorted(paths)
                              for lit, paths in mentions.items()},
        # Los selectores ganan sobre lo inerte cuando existen (ver
        # seams.reachability): page.ts es el artefacto vivo que hace a
        # retrieval__query seleccionable; las demás herramientas solo se
        # mencionan en lugares inertes.
        "reachability_expected": _seams.reachability(
            cat_backend, mentions, inert=("docs/", "tests/"),
            selectors=("page.ts",)),
        "workspace_expected": {
            "all": declared,
            "except_backend": [n for n in declared if n != "backend"],
        },
    }

    project = ctx.corpus_project()
    obs = _py_observations(project)
    repo = {
        "meta": {
            "files": len(project._arboles),
            "decorator_calls": len(obs["decorators"]),
            "attr_calls": len(obs["calls"]),
            "string_constants": len(obs["strings"]),
            "route_prefixes": len(obs["route_prefixes"]),
        },
        "input": {
            "name": project.cfg.name, "language": project.cfg.language,
            "seams": project.cfg.seams or None,
            "py": {"decorators": [], "calls": [], "strings": [],
                   "route_prefixes": [], "is_product": {}},
            "ts": {"files": []},
        },
        "expected": _seams.detect(project),
    }
    base = "crates/views/tests/golden/seams"
    return {
        f"{base}/synthetic.json": dump(synthetic),
        f"{base}/repo.json": dump(repo),
    }
