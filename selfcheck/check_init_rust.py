#!/usr/bin/env python3
"""`mcview --init` proposes Rust for Rust workspaces (T-RUST-04I).

Over the fake workspace `selfcheck/rust_init_fixture/` (workspace `Cargo.toml`,
majority `.rs`), `detect` must answer `language = "rust"` with the crates'
real entry points as roots — `alfa`'s declared `[[bin]]` path, its
`src/bin/tool.rs`, `beta`'s `src/main.rs` fallback, every `tests/` dir plus
`alfa`'s `examples/` and `beta`'s `benches/`, and the `src/lib.rs` of `gamma`
(a library crate no binary reaches) but never `delta`'s (an internal lib:
`alfa` path-depends on it) — and never `['./']`. Without the fix the same
fixture answers python, which is the red this locks: every assertion below
names the EXPECTED result, so on main it fails on an assertion, never on an
exception (no `rust_*` key is ever read directly).

Three tmp trees lock the unchanged paths: a Python tree, a TypeScript tree and
a Python tree with a stray `Cargo.toml` but no Rust majority still propose
exactly what main proposes.

M-441 (T3) locks the `--init` summary itself: a real CLI run reports the
Rust counts (crates, bins, tests/examples/benches) and the declared
product-vs-test split, with NO fallback warning on the fixture (bins were
found) and WITH the warning on a no-bin/no-lib tree (really fell back).

    mcview/selfcheck/check_init_rust.py   # 0 = pass
"""
from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FIXTURE = os.path.join(HERE, "selfcheck", "rust_init_fixture")

sys.path.insert(0, HERE)
import _layers  # noqa: E402,F401  — mounts the layers on sys.path


def _write(tree: str, rel: str, content: str) -> None:
    path = os.path.join(tree, rel)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(content)


def _dirs_line(text: str) -> str:
    for ln in text.splitlines():
        if ln.startswith("dirs = "):
            return ln
    return ""


def _init_summary(tree: str) -> str:
    """stdout of a real `mcview --init` run in `tree` (the summary is CLI
    output, so the lock has to read the CLI, not just `detect`/`render`)."""
    r = subprocess.run([sys.executable, "-B", os.path.join(HERE, "mcview.py"), "--init"],
                       cwd=tree, capture_output=True, text=True, timeout=60)
    return r.stdout + r.stderr


def main() -> int:
    import bootstrap as _boot  # noqa: E402

    failures: list[str] = []

    # -- the fixture: a Rust workspace must propose rust ---------------------
    f = _boot.detect(FIXTURE)
    if f["language"] != "rust":
        failures.append(f"fixture language should be \"rust\", got {f['language']!r}")
    text = _boot.render(FIXTURE, f)
    if 'language = "rust"' not in text:
        failures.append("rendered toml does not declare language = \"rust\"")
    dirs = _dirs_line(text)
    for root in ("crates/alfa/src/main.rs", "crates/alfa/src/bin/tool.rs",
                 "crates/beta/src/main.rs",
                 "crates/alfa/tests/", "crates/beta/tests/",
                 "crates/alfa/examples/", "crates/beta/benches/",
                 "crates/gamma/src/lib.rs"):
        if root not in dirs:
            failures.append(f"rendered dirs miss {root}: {dirs}")
    if "crates/delta/src/lib.rs" in dirs:
        failures.append(f"rendered dirs root an internal lib: {dirs}")
    if '"./"' in dirs:
        failures.append(f"rendered dirs fall back to ./ on a Rust workspace: {dirs}")
    prod = [ln for ln in text.splitlines() if ln.startswith("product_dirs = ")]
    if not prod or "crates/alfa/src/main.rs" not in prod[0]:
        failures.append(f"product_dirs should be the bins: {prod}")
    if prod and "crates/alfa/src/bin/tool.rs" not in prod[0]:
        failures.append(f"product_dirs should include src/bin mains: {prod}")
    for non_product in ("tests/", "examples/", "benches/", "lib.rs"):
        if prod and non_product in prod[0]:
            failures.append(f"product_dirs must not contain {non_product}: {prod}")

    # -- M-441: declared roots split product vs test -------------------------
    # Via getattr so that, without the T3 fix (main and the pre-T3 tree), this
    # fails on the counts below, never on a missing attribute.
    root_counts = getattr(_boot, "rust_root_counts", lambda _f: {})(f)
    for key, expected in (("crates", 4), ("bins", 3), ("libs", 1),
                          ("extra_dirs", 2), ("tests", 2),
                          ("product", 6), ("test", 2)):
        if root_counts.get(key) != expected:
            failures.append(f"rust root counts[{key!r}] should be {expected}, "
                            f"got {root_counts.get(key)!r} (all: {root_counts})")

    # -- M-441 lock: the `--init` summary ------------------------------------
    # With bins found: Rust counts, product/test split, and NO fallback
    # warning. Without any bin/lib: the warning DOES come out.
    with tempfile.TemporaryDirectory() as tmp:
        ws = os.path.join(tmp, "ws")
        shutil.copytree(FIXTURE, ws)
        out = _init_summary(ws)
        if "nothing real was found" in out:
            failures.append(f"rust summary warns fallback despite bins found:\n{out}")
        for needle in ("3 bin(s)", "4 crate(s)",
                       "declared roots: 6 product · 2 test"):
            if needle not in out:
                failures.append(f"rust summary should carry {needle!r}:\n{out}")
    with tempfile.TemporaryDirectory() as tmp:
        _write(tmp, "Cargo.toml", '[workspace]\nresolver = "2"\nmembers = ["solo"]\n')
        _write(tmp, "solo/Cargo.toml", '[package]\nname = "solo"\nversion = "0.1.0"\n')
        _write(tmp, "solo/src/foo.rs", "pub fn f() {}\n")
        g = _boot.detect(tmp)
        if g["language"] != "rust":
            failures.append(f"no-bin tree language should be \"rust\", got {g['language']!r}")
        if _dirs_line(_boot.render(tmp, g)) != 'dirs = ["./"]':
            failures.append("no-bin tree should fall back to ./ in render")
        out = _init_summary(tmp)
        if "nothing real was found" not in out:
            failures.append(f"no-bin rust summary should warn fallback:\n{out}")
        if "0 bin(s)" not in out:
            failures.append(f"no-bin rust summary should count 0 bin(s):\n{out}")

    # -- no regression: plain Python still proposes python ------------------
    with tempfile.TemporaryDirectory() as tmp:
        _write(tmp, "a.py", "X = 1\n")
        _write(tmp, "b.py", "Y = 2\n")
        g = _boot.detect(tmp)
        if g["language"] != "python":
            failures.append(f"python tree language should be \"python\", got {g['language']!r}")
        if _dirs_line(_boot.render(tmp, g)) != 'dirs = ["./"]':
            failures.append("python tree dirs changed vs main")

    # -- no regression: plain TypeScript still proposes typescript ------------
    with tempfile.TemporaryDirectory() as tmp:
        _write(tmp, "package.json", '{"name": "x"}\n')
        _write(tmp, "a.ts", "export const x = 1;\n")
        _write(tmp, "b.ts", "export const y = 2;\n")
        g = _boot.detect(tmp)
        if g["language"] != "typescript":
            failures.append(f"ts tree language should be \"typescript\", got {g['language']!r}")

    # -- no regression: Cargo.toml without an .rs majority is not Rust --------
    with tempfile.TemporaryDirectory() as tmp:
        _write(tmp, "Cargo.toml", '[package]\nname = "x"\nversion = "0.1.0"\n')
        _write(tmp, "a.py", "X = 1\n")
        _write(tmp, "b.py", "Y = 2\n")
        _write(tmp, "c.py", "Z = 3\n")
        _write(tmp, "uno.rs", "pub fn f() {}\n")
        g = _boot.detect(tmp)
        if g["language"] != "python":
            failures.append(f"py-majority tree with Cargo.toml should stay \"python\", "
                            f"got {g['language']!r}")

    # -- single crate at the root (no [workspace]) proposes rust -------------
    with tempfile.TemporaryDirectory() as tmp:
        _write(tmp, "Cargo.toml", '[package]\nname = "solo"\nversion = "0.1.0"\n')
        _write(tmp, "src/main.rs", "fn main() {}\n")
        _write(tmp, "src/lib.rs", "pub fn f() {}\n")
        g = _boot.detect(tmp)
        if g["language"] != "rust":
            failures.append(f"lone-crate tree language should be \"rust\", got {g['language']!r}")
        elif "src/main.rs" not in _dirs_line(_boot.render(tmp, g)):
            failures.append("lone-crate dirs should contain src/main.rs")

    for msg in failures:
        print(f"  ✗ {msg}")
    if not failures:
        print("  ✓ init proposes rust on the fixture (real entry points, no ./); "
              "py/ts/stray-Cargo trees unchanged")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
