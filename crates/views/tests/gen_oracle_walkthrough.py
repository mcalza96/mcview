#!/usr/bin/env python3
"""Genera el golden del oráculo para T-RUST-06C (walkthrough).

Procedencia
-----------
Cada valor esperado lo computan las funciones Python bajo prueba
(`render/walkthrough.py`) importadas vía `_layers`, sobre las fixtures
versionadas junto a los tests (`golden/walkthrough_valid.toml` y
`golden/walkthrough_bad_cut.toml`):

* `failures_valid` / `failures_bad`: `verify` contra el proyecto REAL
  de este repo (`_factory.make_project` + `_locks._resolve`, el mismo
  camino que `mcview --walkthrough` recorre), no contra un stub;
* `cuts` / `caveats`: el blueprint REAL (`_bp.build` + PageRank), en
  el orden de inserción que `draw` recibe;
* `svg`: `_wt.draw(spec_valid, cuts, caveats)`.

Uso (desde la raíz del repo)::

    python3 crates/views/tests/gen_oracle_walkthrough.py

Escribe `crates/views/tests/golden/walkthrough.json`. No modifica el
árbol Python ni `selfcheck/oracle_dump.py`.
"""
from __future__ import annotations

import json
import os
import sys

AQUI = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(AQUI)))
sys.path.insert(0, ROOT)
import _layers  # noqa: E402,F401  — monta extraction/, views/ y render/

import factory as _factory  # noqa: E402
import config as _config  # noqa: E402
import heatmap as _heatmap  # noqa: E402
import walkthrough as _wt  # noqa: E402
import blueprint as _bp  # noqa: E402
import locks as _locks  # noqa: E402

GOLDEN = os.path.join(AQUI, "golden")


def resolver(project):
    def _resolve(target: str):
        if hasattr(project, "resolve"):
            return project.resolve(target)
        return _locks._resolve(project, target)

    return _resolve


def main() -> int:
    cfg = _config.load(os.path.join(ROOT, "mcview.toml"))
    project = _factory.make_project(cfg)
    resolve = resolver(project)
    rank = _heatmap.pagerank(project)
    r = _bp.build(project, rank)

    valid_path = os.path.join(GOLDEN, "walkthrough_valid.toml")
    bad_path = os.path.join(GOLDEN, "walkthrough_bad_cut.toml")
    spec_valid = _wt.load(valid_path)
    spec_bad = _wt.load(bad_path)

    failures_valid = _wt.verify(project, spec_valid)
    failures_bad = _wt.verify(project, spec_bad)
    svg = _wt.draw(spec_valid, r["cuts"], r["caveats"])

    payload = {
        "cuts": r["cuts"],
        "caveats": [[k, v] for k, v in r["caveats"].items()],
        "svg": svg,
        "failures_valid": failures_valid,
        "failures_bad": failures_bad,
    }
    path = os.path.join(GOLDEN, "walkthrough.json")
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(json.dumps(payload, sort_keys=True, indent=2,
                             ensure_ascii=False) + "\n")
    print("crates/views/tests/golden/walkthrough.json")
    print("cuts:", len(r["cuts"]), "caveats:", len(r["caveats"]))
    print("failures_valid:", failures_valid)
    print("failures_bad:", failures_bad)
    print("svg:", len(svg), "bytes,",
          svg.count("<text"), "texts,",
          svg.count("<rect"), "rects,",
          svg.count("<path"), "paths")
    return 0


if __name__ == "__main__":
    sys.exit(main())
