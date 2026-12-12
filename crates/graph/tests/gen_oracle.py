#!/usr/bin/env python3
"""Genera el golden de paridad de crates/graph desde el oráculo Python vivo.

Uso (desde la raíz del repo):  python3 crates/graph/tests/gen_oracle.py

Exporta, determinista (claves y listas ordenadas):
- los FileFacts serializables de cada .py que el Project analiza,
- el grafo resuelto esperado (symbols, edges, strong_edges, weights,
  call_order, branches, module_refs, raíces y razones, niveles, PageRank),
- los métodos builtin computados desde este intérprete,
- el árbol AST de los archivos del corpus de fingerprints con la forma
  serializada que consume `astx` y los skeleton/blocks esperados,
- un caso de `graph.blocks.condense` con su salida esperada.

La procedencia (comando + commit del oráculo) queda en el propio JSON.
El commit se toma de MCVIEW_ORACLE_COMMIT o de `git rev-parse HEAD`.
"""
from __future__ import annotations

import ast
import builtins
import json
import os
import platform
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
OUT = os.path.join(HERE, "golden", "oracle.json")

sys.path.insert(0, os.path.join(ROOT, "extraction"))
sys.path.insert(0, ROOT)

import config as cfgmod  # noqa: E402
import core  # noqa: E402
from graph.blocks import condense  # noqa: E402
from views.heatmap import pagerank  # noqa: E402

AST_CORPUS = ["extraction/core.py", "graph/blocks.py", "views/heatmap.py"]

_MISSING = object()


def conv_value(v):
    if isinstance(v, ast.AST):
        return conv_node(v)
    if isinstance(v, list):
        return [conv_value(x) for x in v]
    if isinstance(v, bytes):
        return {"__bytes__": v.hex()}
    if isinstance(v, complex):
        return {"__complex__": [v.real, v.imag]}
    if v is Ellipsis:
        return {"__ellipsis": True}
    return v


def conv_node(node):
    obj = {"t": type(node).__name__, "f": []}
    line = getattr(node, "lineno", None)
    if line is not None:
        obj["_line"] = line
    end = getattr(node, "end_lineno", None)
    if end is not None:
        obj["_end"] = end
    for name in node._fields:
        value = getattr(node, name, _MISSING)
        if value is _MISSING:
            obj["f"].append([name, {"__missing": True}])
        else:
            obj["f"].append([name, conv_value(value)])
    return obj


def ast_meta():
    sentinel = object()
    meta = {}
    for name in dir(ast):
        cls = getattr(ast, name)
        if not (isinstance(cls, type) and issubclass(cls, ast.AST)):
            continue
        none_defaults = [f for f in cls._fields if getattr(cls, f, sentinel) is None]
        field_types = getattr(cls, "_field_types", {}) or {}
        list_fields = [
            f for f in cls._fields
            if getattr(field_types.get(f, object), "__origin__", None) is list
        ]
        meta[name] = {"none_defaults": none_defaults, "list_fields": list_fields}
    return meta


def facts_json(facts):
    return {
        "symbols": [[n, k, l, e] for (n, k, l, e) in facts.symbols],
        "locales": [
            [[l, n], sorted(bound)]
            for (l, n), bound in sorted(facts.locales.items())
        ],
        "alias": dict(facts.alias),
        "branches": [[l, m] for l, m in sorted(facts.branches.items())],
        "ref_sites": [[l, n, f, b] for (l, n, f, b) in facts.ref_sites],
        "decorators": [
            [[l, n], list(decs)]
            for (l, n), decs in sorted(facts.decorators.items())
        ],
    }


def condense_case():
    nodes = [
        {"id": "a", "name": "a"},
        {"id": "b", "name": "b"},
        {"id": "c", "name": "c", "pct": 2.5},
        {"id": "d", "name": "d"},
        {"id": "e", "name": "e"},
        {"id": "f", "name": "f"},
        {"id": "g", "name": "g"},
        {"id": "h", "name": "h"},
        {"id": "i", "name": "i"},
        {"id": "j", "name": "j"},
        {"id": "p", "name": "p"},
        {"id": "q", "name": "q"},
        {"id": "x", "name": "x"},
        {"id": "y", "name": "y"},
    ]
    edges = [
        {"from": "a", "to": "b", "weight": 2.0, "p": 0.5},
        {"from": "b", "to": "c", "weight": 3.0},
        {"from": "c", "to": "d", "weight": 1.0, "seam": True},
        {"from": "d", "to": "e", "weight": 1.0},
        {"from": "e", "to": "f", "weight": 1.0},
        {"from": "e", "to": "g", "weight": 4.0},
        {"from": "h", "to": "j", "weight": 1.0},
        {"from": "i", "to": "j", "weight": 6.0, "seam": True},
        {"from": "p", "to": "q", "weight": 1.0},
        {"from": "x", "to": "y", "weight": 1.0},
        {"from": "y", "to": "x", "weight": 1.0},
    ]
    lanes = {n["id"]: "uno" for n in nodes}
    lanes["q"] = "dos"
    out_nodes, out_edges = condense(
        nodes, edges, lambda nid: lanes[nid], {"e"})
    return {
        "nodes": nodes,
        "edges": edges,
        "lane_of": lanes,
        "forking": ["e"],
        "expected_nodes": out_nodes,
        "expected_edges": out_edges,
    }


def main():
    cfg = cfgmod.load(os.path.join(ROOT, "mcview.toml"))
    project = core.Project(cfg)

    facts_by_file = {}
    for abs_p, rel in project._files():
        try:
            src = open(abs_p, encoding="utf-8").read()
            facts = core._extract(src, ast.parse(src))
        except (SyntaxError, UnicodeDecodeError, OSError):
            continue
        facts_by_file[rel] = facts_json(facts)

    expected = {
        "symbols": {
            sid: [s.name, s.kind, s.file, s.line, s.end]
            for sid, s in project.symbols.items()
        },
        "edges": {k: sorted(v) for k, v in project.edges.items()},
        "strong_edges": {k: sorted(v) for k, v in project.strong_edges.items()},
        # Floats como string repr(): el round-trip decimal->f64 del lector
        # nunca debe depender del algoritmo de parseo JSON del otro lado.
        "weights": {
            f"{o}\t{t}": repr(w) for (o, t), w in project.weights.items()
        },
        "call_order": {
            k: [[l, t] for (l, t) in v]
            for k, v in project.call_order.items()
        },
        "branches": dict(project.branches),
        "module_refs": {k: sorted(v) for k, v in project.module_refs.items()},
        "strong_module_refs": {
            k: sorted(v) for k, v in project.strong_module_refs.items()
        },
        "roots": sorted(project.roots),
        "product_roots": sorted(project.product_roots),
        "roots_by_reason": {
            k: sorted(v) for k, v in project.roots_by_reason.items()
        },
        "reasons": dict(project.reasons),
        "levels": {k: sorted(v) for k, v in project.levels().items()},
        "pagerank": {k: repr(v) for k, v in pagerank(project).items()},
    }

    corpus_files = {}
    for rel in AST_CORPUS:
        src = open(os.path.join(ROOT, rel), encoding="utf-8").read()
        exp = {}
        for s in project.by_file[rel]:
            exp[s.id] = {
                "skeleton": project.skeleton(s, cfg.min_statements),
                "blocks": [
                    [l, label, h]
                    for (l, label, h) in project.blocks(s, cfg.min_statements_block)
                ],
            }
        corpus_files[rel] = {"tree": conv_node(ast.parse(src)), "expected": exp}

    commit = os.environ.get("MCVIEW_ORACLE_COMMIT") or subprocess.run(
        ["git", "-C", ROOT, "rev-parse", "HEAD"],
        capture_output=True, text=True, check=False,
    ).stdout.strip() or "desconocida"

    golden = {
        "provenance": {
            "command": "python3 crates/graph/tests/gen_oracle.py",
            "python": platform.python_version(),
            "oracle_commit": commit,
            "generator": "crates/graph/tests/gen_oracle.py",
        },
        "builtin_methods": sorted(
            m for kind in (str, bytes, dict, list, set, frozenset, tuple,
                           int, float, bool)
            for m in dir(kind) if not m.startswith("__")
        ),
        "config": {
            "root_dirs": list(cfg.root_dirs),
            "product_dirs": list(cfg.product_dirs),
            "root_decorators": sorted(cfg.root_decorators),
            "route_methods": sorted(cfg.route_methods),
            "route_objects": sorted(cfg.route_objects),
            "route_object_prefixes": list(cfg.route_object_prefixes),
            "surfaces": {k: list(v) for k, v in cfg.surfaces.items()},
            "modules": {k: list(v) for k, v in cfg.modules.items()},
            "areas": {k: list(v) for k, v in cfg.areas.items()},
            "min_statements": cfg.min_statements,
            "min_statements_block": cfg.min_statements_block,
            "excluded_patterns": [p.pattern for p in cfg.excluded_patterns],
        },
        "facts_by_file": facts_by_file,
        "expected": expected,
        "ast_corpus": {"meta": ast_meta(), "files": corpus_files},
        "condense_case": condense_case(),
    }

    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w", encoding="utf-8") as fh:
        json.dump(golden, fh, sort_keys=True, ensure_ascii=True,
                  separators=(",", ":"))
        fh.write("\n")
    print(
        f"archivos={len(facts_by_file)} simbolos={len(expected['symbols'])} "
        f"edges={sum(len(v) for v in expected['edges'].values())} "
        f"strong={sum(len(v) for v in expected['strong_edges'].values())} "
        f"raices={len(expected['roots'])} "
        f"producto={len(expected['product_roots'])} "
        f"peso(maxdesvio=0) claves={len(expected['weights'])} "
        f"corpus_ast={sum(len(v['expected']) for v in corpus_files.values())}"
    )
    print(f"golden: {os.path.relpath(OUT, ROOT)} "
          f"({os.path.getsize(OUT)} bytes)")


if __name__ == "__main__":
    main()
