#!/usr/bin/env python3
"""Does the Rust bridge (T-RUST-04P) carry real symbols into the views?

A lock over the disposable path `factory.make_project` → `RSProject` →
`mcview-extract`: it runs the full Rust route over `selfcheck/rust_fixture`
and asserts, on the EXPECTED RESULT, that the inventory and at least one view
name the fixture's real symbols (`mod`, `use` with alias, `impl`, `trait`).
An empty check ("it did not blow up") would pass with an empty project, so
every assertion below names names: if the bridge breaks, this falls.

The binary it measures is the one the gate tree already compiled: the
`MCVIEW_RUST_EXTRACT` env var when set, else `target/debug/mcview-extract`
under the repo root (`cargo test --workspace` builds it there). With neither,
it FAILS naming the exact build command — it never passes green unmeasured.

    mcview/selfcheck/check_rust_bridge.py        # 0 = pass
"""
from __future__ import annotations

import os
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = HERE
FIXTURE = os.path.join(HERE, "selfcheck", "rust_fixture")
DEBUG_BIN = os.path.join(ROOT, "target", "debug", "mcview-extract")
BUILD_CMD = "cargo build --release -p mcview-extract"
BIN_ENV = "MCVIEW_RUST_EXTRACT"

sys.path.insert(0, HERE)
import _layers  # noqa: E402,F401  — mounts the layers on sys.path


def _resolve() -> str | None:
    """The binary the gate tree compiled, or None (a failure naming the build)."""
    env = os.environ.get(BIN_ENV)
    if env:
        if os.path.isfile(env):
            print(f"  · binary via {BIN_ENV}={env}")
            return env
        print(f"  ✗ {BIN_ENV}={env} does not exist. "
              f"Build it with `{BUILD_CMD}` or fix the path.")
        return None
    if os.path.isfile(DEBUG_BIN):
        os.environ[BIN_ENV] = DEBUG_BIN
        print(f"  · binary via gate build: {DEBUG_BIN}")
        return DEBUG_BIN
    print(f"  ✗ no Rust extractor in this tree (no {BIN_ENV}, "
          f"no target/debug/mcview-extract). Build it with `{BUILD_CMD}` "
          f"or point {BIN_ENV} at one — this lock never passes unmeasured.")
    return None


def main() -> int:
    failures: list[str] = []
    if _resolve() is None:
        return 1

    import config as _config  # noqa: E402
    import factory as _factory  # noqa: E402

    cfg = _config.load(os.path.join(FIXTURE, "mcview.toml"))
    if getattr(cfg, "language", None) != "rust":
        failures.append("the fixture config does not declare language = \"rust\"")
        print("  ✗ " + failures[-1])
        return 1
    try:
        p = _factory.make_project(cfg)
    except Exception as e:  # noqa: BLE001 — the bridge must raise answers, not traces
        print(f"  ✗ make_project raised instead of answering: {type(e).__name__}: {e}")
        return 1
    if type(p).__name__ != "RSProject":
        failures.append(f"language = \"rust\" did not build an RSProject "
                        f"(got {type(p).__name__})")

    names = {s.name for s in p.symbols.values()}
    for vivo in ("Dibujable", "dibujar", "Contador", "nuevo", "incrementar",
                 "entrada", "solo_interna", "ayuda", "sin_uso"):
        if vivo not in names:
            failures.append(f"inventory lost {vivo} "
                            f"(mod/use/impl/trait must all arrive)")
    if names != {"Dibujable", "dibujar", "Contador", "nuevo", "incrementar",
                 "entrada", "solo_interna", "ayuda", "sin_uso"}:
        failures.append(f"inventory is not exactly the fixture's: {sorted(names)}")

    edges: set[tuple[str, str]] = set()
    for origin, targets in p.edges.items():
        s = p.symbols.get(origin)
        if not s:
            continue
        for d in targets:
            edges.add((s.name, p.symbols[d].name))
    for origin, target_node, why in (
        ("entrada", "ayuda", "the `use … as` alias must resolve to the real symbol"),
        ("dibujar", "ayuda", "a trait-impl method calling through the alias is an edge"),
        ("nuevo", "Contador", "constructing the struct is a reference to the type"),
    ):
        if (origin, target_node) not in edges:
            failures.append(f"missing edge {origin} → {target_node} — {why}")
    if any(o == "solo_interna" for o, _ in edges):
        failures.append("solo_interna references nothing: a phantom edge appeared")
    if any(o == "sin_uso" or d == "sin_uso" for o, d in edges):
        failures.append("sin_uso touches nothing: a phantom edge appeared")

    dead = {p.symbols[s].name for s in p.levels()["DEAD_CANDIDATE"]}
    if dead != {"sin_uso"}:
        failures.append(f"DEAD_CANDIDATE should be exactly {{sin_uso}}, got {sorted(dead)}")

    # At least one view over the Rust graph, naming real symbols.
    import heatmap as _heatmap  # noqa: E402
    import orient as _orient  # noqa: E402

    rank = _heatmap.pagerank(p)
    r = _orient.orient(p, rank, p.levels(), None, "ayuda")
    if r.get("target") != "ayuda":
        failures.append(f"orient did not resolve ayuda: {r.get('error', r)!r}")
    else:
        entrantes = {x["file"] for x in r.get("incoming", [])}
        if entrantes != {"src/lib.rs"}:
            failures.append(f"orient on ayuda hides its callers: incoming={sorted(entrantes)}")
        if r.get("symbols", 0) != 2:
            failures.append(f"orient on ayuda should see 2 symbols "
                            f"(ayuda, sin_uso), saw {r.get('symbols')}")

    for f in failures:
        print(f"  ✗ {f}")
    if not failures:
        print("  ✓ rust bridge: 9/9 symbols, 3/3 edges, dead={sin_uso}, "
              "orient on ayuda names src/lib.rs as its caller")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
