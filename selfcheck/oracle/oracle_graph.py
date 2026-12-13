"""ast.json: lo que la paridad del grafo necesita fuera del contrato compartido.

Movido desde `crates/graph/tests/gen_oracle.py` (borrado): los hechos y el
grafo esperado hoy viven en el golden compartido (`facts.json`/`graph.json`
+ el `mcview.toml` vivo que `parity.rs` ya carga), así que este módulo solo
exporta lo que ningún otro golden trae:

* el árbol AST de los archivos del corpus de fingerprints con la forma
  serializada que consume `astx`, y los skeleton/blocks esperados;
* la lista de métodos builtin del intérprete que corre el oráculo;
* un caso fijo de `graph.blocks.condense` con su salida esperada.

Sin procedencia versionada: el commit que contiene el golden sería
autorreferencial y rompería el candado del gate en cada commit. Sin
floats del proyecto (los skeleton/blocks son strings; condense es fijo),
así que no hay nada que ordenar por semilla.
"""
from __future__ import annotations

import ast
import builtins
import os

AQUI = os.path.dirname(os.path.abspath(__file__))

from _ctx import Ctx, dump  # noqa: E402  (lo carga oracle_dump por ruta)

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


def condense_case():
    from graph.blocks import condense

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


def generate(ctx: Ctx) -> dict[str, bytes]:
    project = ctx.corpus_project()
    cfg = ctx.corpus_config()
    sources = ctx.corpus_sources()

    corpus_files = {}
    for rel in AST_CORPUS:
        exp = {}
        for s in project.by_file[rel]:
            exp[s.id] = {
                "skeleton": project.skeleton(s, cfg.min_statements),
                "blocks": [
                    [l, label, h]
                    for (l, label, h) in project.blocks(s, cfg.min_statements_block)
                ],
            }
        tree = conv_node(ast.parse(sources[rel]))
        corpus_files[rel] = {"tree": tree, "expected": exp}

    golden = {
        "builtin_methods": sorted(
            m for kind in (str, bytes, dict, list, set, frozenset, tuple,
                           int, float, bool)
            for m in dir(kind) if not m.startswith("__")
        ),
        "ast": {"meta": ast_meta(), "files": corpus_files},
        "condense_case": condense_case(),
    }
    return {"crates/facts/tests/golden/ast.json": dump(golden)}
