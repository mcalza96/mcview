#!/usr/bin/env python3
"""Additive oracle for the Rust `seams` port (T-RUST-05E).

Writes the versioned goldens under `crates/views/tests/golden/seams/`:

* `repo.json` — this repository: the real project (factory) has no `[seams]`
  in `mcview.toml`, so the Python `detect` output is the documented empty
  catalog, with the literal counts the scan would have walked.
* `synthetic.json` — two fixture projects under `golden/seams/synthetic/`
  (backend: Python sources; frontend: TypeScript sources). For each project
  the file carries the RAW exported literals (decorators/calls/string
  constants and the reconstructed route prefixes for Python; call/string
  observations for TypeScript) as the Rust input, plus the expected catalog
  computed by the real `views/seams.py` over a stub project built from the
  fixture files — the same stub pattern as `heatmap_parity.rs`. Also the
  expected `join`, `crossings`, `search`, `scan_mentions` + `reachability`
  results, all computed by the real Python functions.

This script changes no behaviour of anything existing and does not modify
`selfcheck/oracle_dump.py`. Regenerate from the repository root with
tree-sitter available (the frontend fixture needs it; without it this
script exits 2 and writes nothing):

    uv run --no-project --with tomli --with tree-sitter \
        --with tree-sitter-typescript \
        python crates/views/tests/oracle_seams.py

Output is byte-stable: sorted keys, observations in the exact `ast.walk` /
tree walk order the Python collectors use, lists sorted where Python
returns sets. Two runs must produce identical files (diff is the check).
"""
from __future__ import annotations

import ast
import json
import os
import sys
from types import SimpleNamespace

AQUI = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(AQUI, "..", "..", ".."))
sys.path.insert(0, ROOT)
import _layers  # noqa: E402,F401  — mounts the layers on sys.path

import seams as _seams  # noqa: E402

GOLDEN = os.path.join(AQUI, "golden", "seams")
SYNTH = os.path.join(GOLDEN, "synthetic")
BACKEND_FILES = ["api.py", "routes/__init__.py", "routes/ops.py",
                 "tests/test_api.py", "worker.py"]
FRONTEND_FILES = ["app/api/grants/route.ts", "app/api/status/route.ts",
                  "app/page.ts"]


def _write(name: str, payload: dict) -> None:
    path = os.path.join(GOLDEN, name)
    os.makedirs(GOLDEN, exist_ok=True)
    text = json.dumps(payload, sort_keys=True, indent=2, ensure_ascii=False) + "\n"
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(text)
    print(f"crates/views/tests/golden/seams/{name}")


def _py_observations(project) -> dict:
    """Raw literals of a Python project, in `ast.walk` order per file.

    The partition mirrors `seams.detect`: a FunctionDef node yields its
    decorator calls; a Call node with an attribute function yields a call
    observation (decorator calls are visited again as their own nodes, as
    in Python); a string constant yields a string observation.
    """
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
    """Raw observations of a TS project: member calls and string/template
    nodes, with the string fragments `seams._ts_strings` extracts."""
    import ts as _ts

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


def _backend_stub():
    import config as _config

    root = os.path.join(SYNTH, "backend")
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


def _frontend_stub():
    import config as _config
    import ts as _ts

    root = os.path.join(SYNTH, "frontend")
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


def main() -> int:
    try:
        import tree_sitter  # noqa: F401
        import tree_sitter_typescript  # noqa: F401
    except ImportError as exc:
        print(f"  ~ seams oracle not generated (delta): tree_sitter unavailable ({exc}); "
              "install it (see the module docstring) instead of inventing the export.",
              file=sys.stderr)
        return 2

    backend = _backend_stub()
    frontend = _frontend_stub()
    cat_backend = _seams.detect(backend)
    cat_frontend = _seams.detect(frontend)
    catalogs = {"backend": cat_backend, "frontend": cat_frontend}

    bases = [os.path.relpath(os.path.join(SYNTH, d), ROOT)
             for d in ("backend", "frontend")]
    tool_lits = sorted(cat_backend.get("exports", {}).get("tool", {}))
    mentions = _seams.scan_mentions(tool_lits, bases, ())

    # `workspace_catalogs` selection replicated over the stubs: the real
    # function loads mcview*.toml files and builds live projects, whose
    # `_arboles` order is the filesystem walk order (see the heatmap
    # parity note); over exported inputs the port applies the same filter
    # (declared seams, name != excepto) to these same catalogs.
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
        # Selectors win over inert when present (see seams.reachability):
        # page.ts is the live artifact that makes retrieval__query
        # selectable; the other tools are mentioned only in inert places.
        "reachability_expected": _seams.reachability(
            cat_backend, mentions, inert=("docs/", "tests/"),
            selectors=("page.ts",)),
        "workspace_expected": {
            "all": declared,
            "except_backend": [n for n in declared if n != "backend"],
        },
    }
    _write("synthetic.json", synthetic)

    import config as _config
    import factory as _factory

    cfg = _config.load(os.path.join(ROOT, "mcview.toml"))
    project = _factory.make_project(cfg)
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
            "name": cfg.name, "language": cfg.language,
            "seams": cfg.seams or None,
            "py": {"decorators": [], "calls": [], "strings": [],
                   "route_prefixes": [], "is_product": {}},
            "ts": {"files": []},
        },
        "expected": _seams.detect(project),
    }
    _write("repo.json", repo)
    print(f"backend in_product: {cat_backend.get('in_product')}")
    print(f"frontend in_product: {cat_frontend.get('in_product')}")
    print(f"bridges: {len(synthetic['join_expected'])}; "
          f"crossings sale={len(synthetic['crossings_expected']['sale'])} "
          f"entra={len(synthetic['crossings_expected']['entra'])}; "
          f"reachability rows: {len(synthetic['reachability_expected'])}")
    print(f"repo meta: {repo['meta']}; repo expected: {repo['expected']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
