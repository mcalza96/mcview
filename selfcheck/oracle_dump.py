#!/usr/bin/env python3
"""Export the Python oracle as deterministic JSON goldens for the Rust port.

Additive only: this reads the existing extraction/graph code and writes files
under `crates/facts/tests/golden/`. It changes no behaviour of anything
existing.

    python3 selfcheck/oracle_dump.py [--dest DIR]

Outputs (JSON with sorted keys; lists built in sorted order):

* `facts.json` — per-file facts of this repository (the serializable fields
  of `extraction/core.py:FileFacts`; `src`/`tree` never cross the border).
* `graph.json` — the resolved graph of this repository (symbols, edges,
  strong_edges, weights, call_order, branches, module_refs, roots and
  reasons, levels, PageRank ranking).
* `ts_fixture_facts.json` / `ts_fixture_graph.json` — the same exports for the
  minimal TypeScript fixture under `crates/facts/tests/ts_fixture/`. Without
  `tree_sitter`/`tree_sitter_typescript` installed this pair is skipped with a
  delta line on stderr (the fixture itself is always shipped); generate it
  wherever the parser runs instead of inventing the export. The fixture ships
  only its `.ts` sources: a versioned `mcview.toml` inside the tool is what
  `check_portability.py` forbids (a copied tool must not carry another
  project's config), so the fixture's config is built in code below — the
  same pattern `check_portability.py` uses for its own test project.

Provenance (exact command + oracle commit) lives in the header of the report
and in a comment of the Rust golden tests, not in the JSON: embedding the
commit that contains the golden would be self-referential.
"""
from __future__ import annotations

import json
import os
import sys

AQUI = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(AQUI)
sys.path.insert(0, ROOT)
import _layers  # noqa: E402,F401  — mounts the layers on sys.path

GOLDEN = os.path.join(ROOT, "crates", "facts", "tests", "golden")
TS_FIXTURE = os.path.join(ROOT, "crates", "facts", "tests", "ts_fixture")


def _facts_json(facts) -> dict:
    """`FileFacts` minus `src`/`tree`, in the contract's JSON shape.

    `symbols`/`ref_sites` keep walk order (that order is information);
    `locales`/`branches`/`decorators` are maps in Python and become sorted
    entry lists so no dict/set iteration order leaks into the output.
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
    """The resolved graph, every collection in a stated sorted order.

    Only `call_order` keeps insertion order per source: that order is the
    call sequence, not iteration noise.
    """
    import heatmap as _heatmap

    symbols = sorted(project.symbols)
    # PageRank adds floats in dict order, and the insertion order of
    # `symbols`/`weights` follows the os.walk of the tree: shuffling those
    # dicts moved 180-263 of 316 masses by <=8.4e-17 when measured, enough
    # to change the bytes. Canonical sorted order makes the masses
    # independent of directory order; the project built here is dump-owned
    # scratch, so reordering its dicts changes nothing else.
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


def _write(name: str, payload: dict, dest: str = GOLDEN) -> None:
    path = os.path.join(dest, name)
    os.makedirs(dest, exist_ok=True)
    text = json.dumps(payload, sort_keys=True, indent=2, ensure_ascii=False) + "\n"
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(text)
    print(os.path.relpath(path, ROOT) if path.startswith(ROOT + os.sep) else path)


def _ts_ref_sites(project, root) -> list[dict]:
    """Reference sites for one TS file, mirroring `ts.TSProject._analyze_ts`.

    The Python TS side folds references straight into `_refer` and keeps no
    `FileFacts`; this collector re-walks the same tree with the same branch
    rules (using `ts.py`'s own helpers) purely to export the sites. The
    resolved graph next to it comes from `TSProject` itself.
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


def _ts_exports(factory):
    """(facts, graph) for the TS fixture, or None if tree-sitter is absent."""
    try:
        import tree_sitter  # noqa: F401
        import tree_sitter_typescript  # noqa: F401
    except ImportError as exc:
        print(f"  ~ TS golden omitted (delta): tree_sitter unavailable ({exc})",
              file=sys.stderr)
        return None

    import config as _config

    # The fixture's config, in code (see the module docstring): identical
    # fields to the toml `Config::load` reads in the Rust parity test —
    # language typescript, root = the fixture directory, src/main.ts as the
    # declared root/product dir, one "Fixture" module over src/.
    cfg = _config.Config(
        name="ts_fixture",
        root=TS_FIXTURE,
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


def main() -> int:
    dest = GOLDEN
    if "--dest" in sys.argv:
        at = sys.argv.index("--dest") + 1
        if at >= len(sys.argv):
            print("usage: oracle_dump.py [--dest DIR]", file=sys.stderr)
            return 2
        dest = os.path.abspath(sys.argv[at])

    import config as _config
    import core as _core
    import factory as _factory

    cfg = _config.load(os.path.join(ROOT, "mcview.toml"))
    project = _factory.make_project(cfg)

    # Per-file facts straight from `_extract` over each parsed tree: the same
    # function the Python build uses, not a reimplementation of it.
    facts = {
        rel: _facts_json(_core._extract(project.sources[rel], project._arboles[rel]))
        for rel in sorted(project._arboles)
    }
    _write("facts.json", facts, dest)
    _write("graph.json", _graph_json(project), dest)

    exported = _ts_exports(_factory)
    if exported is not None:
        ts_facts, ts_graph = exported
        _write("ts_fixture_facts.json", ts_facts, dest)
        _write("ts_fixture_graph.json", ts_graph, dest)
    return 0


if __name__ == "__main__":
    sys.exit(main())
