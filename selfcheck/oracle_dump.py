#!/usr/bin/env python3
"""El único punto de entrada del oráculo (T-RUST-03C).

Regenera TODOS los goldens de `crates/*/tests/golden/` sobre el corpus
congelado (`selfcheck/oracle/corpus/`, con su propio `corpus.toml`): el
código analizado es el snapshot, no el árbol vivo. Un cambio en un `.py`
fuera del corpus no mueve ningún golden.

    python3 selfcheck/oracle_dump.py [--dest DIR]

Sin `--dest` escribe in place (la regeneración declarada). Con `--dest`
escribe la misma jerarquía bajo DIR (el gate regenera a tempdirs y
compara byte a byte contra lo versionado y entre corridas).

Módulos (`selfcheck/oracle/`, uno por vista/golden): facts (facts.json +
graph.json + par TS), graph (ast.json), heatmap, sequence, flow, orient
(orient.json + consumption_fixture.json), atlas (statuses + atlas +
blueprint), diff (duplicates + snapshots), render, seams (repo +
synthetic), numeric (numeric.json + git_log.txt), weave (weave.json:
`graph/weave.py` + `graph/runtime.py` sobre workspace sintético), walkthrough
(walkthrough.json; las fixtures TOML son entradas, no goldens),
composed (composed/fixture.json: `views/decisions.py` +
`views/workshop.py` sobre el tejido de un workspace sintético).

Determinismo: orden canónico en cada módulo, byte-estable entre corridas
y semillas `PYTHONHASHSEED`. Sin rutas absolutas versionadas: el gate lo
mide. Sin procedencia volátil en los JSON (commits, versión de Python):
el congelamiento lo dice git, no los bytes.

Proveniencia (comando + commit del oráculo) vive en el header de este
reporte y en un comentario de los tests de paridad de Rust, no en los
JSON: embeber el commit que contiene el golden sería autorreferencial.
"""
from __future__ import annotations

import os
import sys

AQUI = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(AQUI)
sys.path.insert(0, ROOT)
sys.path.insert(0, os.path.join(ROOT, "selfcheck", "oracle"))
import _layers  # noqa: E402,F401  — monta las capas sobre sys.path

import _ctx  # noqa: E402
import oracle_atlas  # noqa: E402
import oracle_diff  # noqa: E402
import oracle_facts  # noqa: E402
import oracle_graph  # noqa: E402
import oracle_flow  # noqa: E402
import oracle_graph_helpers  # noqa: E402
import oracle_heatmap  # noqa: E402
import oracle_numeric  # noqa: E402
import oracle_orient  # noqa: E402
import oracle_page  # noqa: E402
import oracle_render  # noqa: E402
import oracle_seams  # noqa: E402
import oracle_sequence  # noqa: E402
import oracle_services_route_locks  # noqa: E402
import oracle_composed  # noqa: E402
import oracle_weave  # noqa: E402
import oracle_walkthrough  # noqa: E402

# Orden de generación: facts/graph primero (los demás leen el graph.json
# recién generado del mismo dest, nunca el versionado viejo).
MODULES = (oracle_facts, oracle_graph_helpers, oracle_graph, oracle_heatmap, oracle_sequence,
           oracle_flow, oracle_orient, oracle_atlas, oracle_diff, oracle_render,
           oracle_seams, oracle_numeric, oracle_page, oracle_walkthrough,
           oracle_services_route_locks, oracle_composed, oracle_weave)


def generate_all(dest: str | None = None) -> dict[str, bytes]:
    ctx = _ctx.Ctx(ROOT, dest)
    out: dict[str, bytes] = {}
    for mod in MODULES:
        for rel, blob in mod.generate(ctx).items():
            if rel in out:
                raise AssertionError(f"golden duplicado: {rel} ({mod.__name__})")
            out[rel] = blob
            path = os.path.join(ctx.dest, rel)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "wb") as fh:
                fh.write(blob)
            print(os.path.relpath(path, ROOT)
                  if path.startswith(ROOT + os.sep) else path)
    return out


def main() -> int:
    dest = None
    if "--dest" in sys.argv:
        at = sys.argv.index("--dest") + 1
        if at >= len(sys.argv):
            print("uso: oracle_dump.py [--dest DIR]", file=sys.stderr)
            return 2
        dest = os.path.abspath(sys.argv[at])

    generate_all(dest)
    return 0


if __name__ == "__main__":
    sys.exit(main())
