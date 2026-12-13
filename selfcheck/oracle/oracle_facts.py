"""facts.json + graph.json (+ el par TS) sobre el corpus (T-RUST-03C).

Movido desde `selfcheck/oracle_dump.py` sin cambiar el formato: el único
cambio es que el proyecto se construye con `corpus.toml` sobre el snapshot
congelado, no con el `mcview.toml` vivo. El fixture TS se arma en código
(como antes) y se omite sin `tree_sitter`, con el mismo aviso a stderr.
"""
from __future__ import annotations

import os
import sys

AQUI = os.path.dirname(os.path.abspath(__file__))

from _ctx import Ctx, dump  # noqa: E402  (lo carga oracle_dump por ruta)


def _facts_json(facts) -> dict:
    """`FileFacts` menos `src`/`tree`, en el contrato JSON.

    `symbols`/`ref_sites` guardan el orden del walk (ese orden es
    información); `locales`/`branches`/`decorators` son mapas y salen como
    listas de entradas ordenadas para que ningún orden de dict/set se
    filtre a la salida. `module`/`path` (T-RUST-04Q) viajan con `""`: solo
    la fila de Rust resuelve módulos y el corpus no trae `.rs`.
    """
    return {
        "symbols": [
            {"name": name, "kind": kind, "line": line, "end": end, "module": ""}
            for name, kind, line, end in facts.symbols
        ],
        "locales": [
            {"line": line, "name": name, "names": sorted(names)}
            for (line, name), names in sorted(facts.locales.items())
        ],
        "alias": dict(sorted(facts.alias.items())),
        "branches": [
            {"line": line, "mark": mark}
            for line, mark in sorted(facts.branches.items())
        ],
        "ref_sites": [
            {"line": line, "name": name, "fuerza": fuerza, "lexico": lexico, "path": ""}
            for line, name, fuerza, lexico in facts.ref_sites
        ],
        "decorators": [
            {"line": line, "name": name, "decorators": list(decs)}
            for (line, name), decs in sorted(facts.decorators.items())
        ],
    }


def _graph_json(project) -> dict:
    """El grafo resuelto, cada colección en un orden declarado.

    Solo `call_order` guarda orden de inserción por fuente: ese orden es la
    secuencia de llamadas, no ruido de iteración.
    """
    import heatmap as _heatmap

    symbols = sorted(project.symbols)
    # PageRank suma floats en orden de dict, y el orden de inserción de
    # `symbols`/`weights` sigue el os.walk del árbol: barajar esos dicts
    # movió 180-263 de 316 masas en <=8.4e-17 al medirlo, suficiente para
    # cambiar los bytes. El orden canónico ordenado hace las masas
    # independientes del orden del directorio; el proyecto construido aquí
    # es scratch propiedad del dump, así que reordenar sus dicts no cambia
    # nada más.
    project.symbols = dict(sorted(project.symbols.items()))
    project.weights = dict(sorted(project.weights.items()))
    rank = _heatmap.pagerank(project)
    return {
        "symbols": [
            {
                "id": sid,
                "name": project.symbols[sid].name,
                "kind": project.symbols[sid].kind,
                "file": project.symbols[sid].file,
                "line": project.symbols[sid].line,
                "end": project.symbols[sid].end,
            }
            for sid in symbols
        ],
        "edges": {sid: sorted(project.edges.get(sid, ())) for sid in symbols},
        "strong_edges": {
            sid: sorted(project.strong_edges.get(sid, ())) for sid in symbols
        },
        "weights": [
            {"from": origin, "to": target, "weight": weight}
            for (origin, target), weight in sorted(project.weights.items())
        ],
        "call_order": {
            sid: [[line, target] for line, target in project.call_order.get(sid, ())]
            for sid in symbols
        },
        "branches": dict(sorted(project.branches.items())),
        "module_refs": {
            rel: sorted(targets) for rel, targets in sorted(project.module_refs.items())
        },
        "strong_module_refs": {
            rel: sorted(targets)
            for rel, targets in sorted(project.strong_module_refs.items())
        },
        "roots": sorted(project.roots),
        "product_roots": sorted(project.product_roots),
        "reasons": dict(sorted(project.reasons.items())),
        "roots_by_reason": {
            reason: sorted(ids) for reason, ids in sorted(project.roots_by_reason.items())
        },
        "levels": {
            level: sorted(ids) for level, ids in sorted(project.levels().items())
        },
        "pagerank": [
            {"id": sid, "mass": mass}
            for sid, mass in sorted(rank.items(), key=lambda kv: (-kv[1], kv[0]))
        ],
    }


def _ts_ref_sites(project, root) -> list[dict]:
    """Sitios de referencia de un archivo TS, espejo de `ts.TSProject._analyze_ts`.

    El lado TS de Python pliega las referencias en `_refer` y no guarda
    `FileFacts`; este colector recorre el mismo árbol con las mismas reglas
    de rama (los helpers de `ts.py`) solo para exportar los sitios. El
    grafo resuelto de al lado viene del propio `TSProject`.
    """
    import core as _core
    import ts as _ts

    sites: list[dict] = []

    def add(node, fuerza=1.0, lexico=True):
        sites.append({
            "line": node.start_point[0] + 1,
            "name": _ts._text(node),
            "fuerza": fuerza,
            "lexico": lexico,
            "path": "",
        })

    for n in _ts._walk(root):
        if n.type == "identifier":
            if n.parent is not None and n.parent.type in _ts._DECLARES:
                continue
            add(n)
        elif n.type in ("type_identifier", "nested_type_identifier"):
            if n.parent is None or n.parent.type not in _ts._DECLARES:
                add(n)
        elif n.type == "property_identifier":
            add(n, _core.ATTRIBUTE_WEIGHT, False)
        elif n.type == "shorthand_property_identifier":
            add(n)
        elif n.type in ("jsx_opening_element", "jsx_self_closing_element"):
            nm = n.child_by_field_name("name")
            if nm is not None:
                add(nm)
    return sites


def _ts_exports(ctx: Ctx, factory):
    """(facts, graph) del fixture TS, o None si no hay tree-sitter."""
    try:
        import tree_sitter  # noqa: F401
        import tree_sitter_typescript  # noqa: F401
    except ImportError as exc:
        print(f"  ~ TS golden omitido (delta): tree_sitter no disponible ({exc})",
              file=sys.stderr)
        return None

    import config as _config

    ts_fixture = os.path.join(ctx.root, "crates", "facts", "tests", "ts_fixture")
    # La config del fixture, en código (el mismo patrón que
    # `check_portability.py` usa para su propio proyecto de prueba): un
    # `mcview.toml` versionado dentro de la herramienta es lo que
    # `check_portability.py` prohíbe.
    cfg = _config.Config(
        name="ts_fixture",
        root=ts_fixture,
        language="typescript",
        root_dirs=("src/main.ts",),
        product_dirs=("src/main.ts",),
        modules={"Fixture": ("src/",)},
    )
    project = factory.make_project(cfg)

    facts: dict[str, dict] = {}
    for rel in sorted(project._ts_roots):
        symbols = [
            {"name": s.name, "kind": s.kind, "line": s.line, "end": s.end, "module": ""}
            for s in project.by_file.get(rel, [])
        ]
        locales = [
            {
                "line": project.symbols[sid].line,
                "name": project.symbols[sid].name,
                "names": sorted(names),
            }
            for sid, names in sorted(project._locales.items())
            if sid in project.symbols and project.symbols[sid].file == rel
        ]
        locales.sort(key=lambda e: (e["line"], e["name"]))
        branches = [
            {"line": int(key.rsplit(":", 1)[1]), "mark": mark}
            for key, mark in sorted(project.branches.items())
            if key.startswith(rel + ":")
        ]
        facts[rel] = {
            "symbols": symbols,
            "locales": locales,
            "alias": dict(sorted(project._alias.get(rel, {}).items())),
            "branches": branches,
            "ref_sites": _ts_ref_sites(project, project._ts_roots[rel]),
            "decorators": [],
        }
    return facts, _graph_json(project)


def generate(ctx: Ctx) -> dict[str, bytes]:
    import config as _config  # noqa: F401 (el cfg llega del corpus)
    import core as _core
    import factory as _factory

    project = ctx.corpus_project()

    # Hechos por archivo straight de `_extract` sobre cada árbol parseado:
    # la misma función que construye Python, no una reimplementación.
    facts = {
        rel: _facts_json(_core._extract(project.sources[rel], project._arboles[rel]))
        for rel in sorted(project._arboles)
    }
    out = {
        "crates/facts/tests/golden/facts.json": dump(facts),
        "crates/facts/tests/golden/graph.json": dump(_graph_json(project)),
    }

    exported = _ts_exports(ctx, _factory)
    if exported is not None:
        ts_facts, ts_graph = exported
        out["crates/facts/tests/golden/ts_fixture_facts.json"] = dump(ts_facts)
        out["crates/facts/tests/golden/ts_fixture_graph.json"] = dump(ts_graph)
    return out
