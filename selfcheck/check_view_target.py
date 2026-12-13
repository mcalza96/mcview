#!/usr/bin/env python3
"""`check_view._largest_target` must not pick a module with mass 0.

The largest module by file count can be a root-only, non-product area
(`Selfcheck` in this repo: declared a root, never `product_dirs`, so the
product-only PageRank gives its symbols no mass at all). Picking it made
`check_view` report an empty brief (`calientes` empty, mass 0) on a healthy
tree — any new `.py` under `selfcheck/` could flip the file-count podium.
The lock: the chosen target's mass, measured the same way `orient` reports
it (`heatmap.by_module` over the product rank), must be > 0. On the
pre-fix code this fails on that assertion (the old `_largest_target`
returns `Selfcheck`), never on an exception.

    mcview/selfcheck/check_view_target.py   # 0 = pass
"""
from __future__ import annotations

import os
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import _layers  # noqa: E402,F401 — mounts the layers on sys.path


def main() -> int:
    import check_view as _cv
    import config as _config
    import factory as _factory
    import heatmap as _heatmap

    if not _cv.TOML or not os.path.exists(_cv.TOML):
        print("  ~ SKIPPED: mcview.toml is missing — nothing was measured")
        return 2
    cfg = _config.load(_cv.TOML)
    if not os.path.isdir(cfg.root):
        print(f"  ~ SKIPPED: {cfg.root} is missing — nothing was measured")
        return 2

    project = _factory.make_project(cfg)
    # One-argument call on purpose: the pre-fix signature, so this lock
    # fails on the assertion below against the old code, not on a TypeError.
    target = _cv._largest_target(project)
    rank = _heatmap.pagerank(project)
    mass_pct = {r["module"]: r["pct"] for r in _heatmap.by_module(project, rank)}

    failures: list[str] = []
    if not target:
        failures.append("_largest_target returned no target on a project with modules")
    else:
        if target not in cfg.modules:
            failures.append(f"_largest_target picked {target!r}, not a declared module")
        if mass_pct.get(target, 0.0) <= 0:
            failures.append(
                f"_largest_target picked {target!r} with mass 0 "
                f"(modules by mass: {sorted(mass_pct.items(), key=lambda kv: -kv[1])})")

    for msg in failures:
        print(f"  ✗ {msg}")
    if not failures:
        print(f"  ✓ largest target {target!r} carries mass {mass_pct[target]:.2f}% (> 0)")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
