#!/usr/bin/env python3
"""Does the Rust bridge (T-RUST-04P) carry real symbols into the views?

A lock over the disposable path `factory.make_project` → `RSProject` →
`mcview-extract`: it runs the full Rust route over `selfcheck/rust_fixture`
and asserts, on the EXPECTED RESULT, that the inventory and at least one view
name the fixture's real symbols (`mod`, `use` with alias, `impl`, `trait`).
An empty check ("it did not blow up") would pass with an empty project, so
every assertion below names names: if the bridge breaks, this falls.

T-RUST-04L extends the same file (no new `check_*.py`: `check_view` measures
the largest module and `selfcheck/` ties `views/`, so one more file flips its
target): the language chokepoint (`language='go'` fails loud), the rust
route with no binary (the `RuntimeError`, never Python), the install slot of
`resolve_binary` from a foreign cwd, the error listing its tried paths, and
the python/typescript no-regressions. Those need no binary and run first.

The binary it measures is the one the gate tree already compiled: the
`MCVIEW_RUST_EXTRACT` env var when set, else `target/debug/mcview-extract`
under the repo root (`cargo test --workspace` builds it there). With neither,
it FAILS naming the exact build command — it never passes green unmeasured.

    mcview/selfcheck/check_rust_bridge.py        # 0 = pass
"""
from __future__ import annotations

import os
import shutil
import sys
import tempfile

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = HERE
FIXTURE = os.path.join(HERE, "selfcheck", "rust_fixture")
HOMONYM = os.path.join(HERE, "selfcheck", "rust_homonym")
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
    # T-RUST-04L: no binary needed (resolution is stubbed), so these run
    # before `_resolve()` gates the rest.
    failures += _t04l_unknown_language()
    failures += _t04l_rust_without_binary()
    failures += _t04l_install_order()
    failures += _t04l_error_lists_paths()
    failures += _t04l_py_ts_untouched()
    if _resolve() is None:
        for f in failures:
            print(f"  ✗ {f}")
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

    if not failures:
        print("  ✓ rust bridge: 9/9 symbols, 3/3 edges, dead={sin_uso}, "
              "orient on ayuda names src/lib.rs as its caller")

    # (a) T-RUST-04P retorno 1: two homonymous functions in different modules
    # must not cross. Without the Rust scoping (same file → `use`s → weak
    # only) every `gemela()` site resolves to both and the cross edge exists.
    failures += _homonym_case()
    # (b) T-RUST-04P retorno 1, PO's repro: `orient extract_rust` over the
    # repo's own `crates/` must not list `seams.rs` (crate `mcview-views`,
    # never imported by `mcview-extract`) among its firm dependencies.
    failures += _real_tree_case()
    # (c) T-RUST-10A (a): the `lru_cache` memo on `_rs_crate_dir` /
    # `_rs_crate_ok` must be a pure shortcut — same answers with the cache
    # cold, warm and cleared, against the pre-memo bodies as oracle.
    failures += _memo_parity_case()

    for f in failures:
        print(f"  ✗ {f}")
    if not failures:
        print("  ✓ rust bridge: homonyms do not cross; "
              "orient extract_rust is clean of seams.rs")
    return 1 if failures else 0


def _homonym_case() -> list[str]:
    """Two `gemela` in `alfa.rs`/`beta.rs`: no edge may cross modules."""
    failures: list[str] = []
    import config as _config  # noqa: E402
    import factory as _factory  # noqa: E402

    cfg = _config.load(os.path.join(HOMONYM, "mcview.toml"))
    try:
        p = _factory.make_project(cfg)
    except Exception as e:  # noqa: BLE001
        return [f"homonym fixture did not build: {type(e).__name__}: {e}"]
    if type(p).__name__ != "RSProject":
        return [f"homonym fixture did not build an RSProject "
                f"(got {type(p).__name__})"]

    names = sorted(s.name for s in p.symbols.values())
    if names != ["gemela", "gemela", "llama_alfa", "llama_beta"]:
        failures.append(f"homonym inventory is not the fixture's: {names}")
        return failures

    # The only legitimate edges stay inside each file: `llama_alfa` calls
    # ITS `gemela`, `llama_beta` calls ITS `gemela`. Any alfa↔beta edge is
    # the homonym crossing the fix must kill.
    cruzados = sorted(
        f"{p.symbols[o].file}:{p.symbols[o].name}"
        f" -> {p.symbols[d].file}:{p.symbols[d].name}"
        for o, targets in p.edges.items() for d in targets
        if {p.symbols[o].file, p.symbols[d].file} == {"src/alfa.rs", "src/beta.rs"}
    )
    if cruzados:
        failures.append(f"homonyms cross modules (orient must not): {cruzados}")

    # Same question through the view: `orient llama_alfa` lives in alfa.rs
    # and must not list beta.rs as a firm dependency.
    import heatmap as _heatmap  # noqa: E402
    import orient as _orient  # noqa: E402

    r = _orient.orient(p, _heatmap.pagerank(p), p.levels(), None, "llama_alfa")
    if r.get("target") != "llama_alfa":
        failures.append(f"orient did not resolve llama_alfa: {r.get('error', r)!r}")
    elif any("beta.rs" in x["file"] for x in r.get("outgoing", [])):
        failures.append(f"orient llama_alfa depends on beta.rs: {r['outgoing']}")
    if not failures:
        print("  ✓ rust homonyms: gemela×2 stay in their module, "
              "no alfa↔beta edge, orient llama_alfa clean")
    return failures


def _real_tree_case() -> list[str]:
    """PO's repro: `orient extract_rust` over `crates/` without `seams.rs`."""
    failures: list[str] = []
    import config as _config  # noqa: E402
    import factory as _factory  # noqa: E402
    import heatmap as _heatmap  # noqa: E402
    import orient as _orient  # noqa: E402

    cfg = _config.Config(name="crates-rust", root=HERE, language="rust",
                         root_dirs=("crates/",), product_dirs=("crates/",))
    try:
        p = _factory.make_project(cfg)
    except Exception as e:  # noqa: BLE001
        return [f"crates tree did not build: {type(e).__name__}: {e}"]

    rank = _heatmap.pagerank(p)
    r = _orient.orient(p, rank, p.levels(), None, "extract_rust")
    if r.get("target") != "extract_rust":
        return [f"orient did not resolve extract_rust: {r.get('error', r)!r}"]
    salientes = [x["file"] for x in r.get("outgoing", [])]
    if any("seams.rs" in f for f in salientes):
        failures.append(f"orient extract_rust still depends on seams.rs: {salientes}")
    if not any(f.endswith("facts/src/facts.rs") for f in salientes):
        failures.append(f"orient extract_rust lost its true dep "
                        f"facts/src/facts.rs: {salientes}")

    # Graph level, the ticket's crate rule: no firm edge may leave
    # `crates/extract/` for `crates/views/` (`mcview-extract` never depends
    # on `mcview-views`). `push` (Vec::push vs the free `push` in seams.rs)
    # was the 7-refs row the PO returned.
    fuertes = sorted(
        {f"{p.symbols[o].file} -> {p.symbols[d].file}"
         for o, blancos in p.strong_edges.items() for d in blancos
         if p.symbols[o].file.startswith("crates/extract/")
         and p.symbols[d].file.startswith("crates/views/")}
        | {f"{rel} -> {p.symbols[d].file}"
           for rel, blancos in p.strong_module_refs.items() for d in blancos
           if rel.startswith("crates/extract/")
           and p.symbols[d].file.startswith("crates/views/")}
    )
    if fuertes:
        failures.append(f"firm extract → views edges survive: {fuertes[:6]}")
    if not failures:
        print(f"  ✓ real tree: orient extract_rust outgoing={salientes}, "
              f"no firm extract → views edge")
    return failures


def _memo_parity_case() -> list[str]:
    """T-RUST-10A (a) lock: memo == pre-memo bodies, cold, warm and cleared.

    The oracles below are the original (pre-memo) method bodies, kept here
    as the definition of truth. A bare `RSProject` shell carries a fake
    root with a real `crates/` tree so both branches of `_rs_crate_dir`
    (the `crates/` prefix and the root-named-`crates` layout) run.
    """
    import shutil
    import tempfile
    import types

    import rs as _rs

    failures: list[str] = []

    def oracle_crate_dir(root: str, rel: str):
        if rel.startswith("crates/"):
            if not os.path.isdir(os.path.join(root, "crates")):
                return None
            return rel.split("/")[1] if "/" in rel else None
        if os.path.basename(os.path.normpath(root)) == "crates":
            return rel.split("/")[0]
        return None

    def oracle_crate_ok(root, rel, target, pkgs, deps):
        a = oracle_crate_dir(root, rel)
        b = oracle_crate_dir(root, target)
        if a is None or b is None:
            return True
        if a == b:
            return True
        return pkgs.get(b, b) in deps.get(a, set())

    tmp = tempfile.mkdtemp(prefix="mcview-memo-")
    try:
        os.makedirs(os.path.join(tmp, "crates", "alfa"))
        os.makedirs(os.path.join(tmp, "crates", "beta"))
        rels = ["crates/alfa/src/lib.rs", "crates/beta/src/m.rs",
                "crates/suelta.rs", "src/lib.rs", "lib.rs"]
        roots = [tmp, os.path.join(tmp, "crates"), os.path.join(tmp, "nope")]
        pkgs = {"alfa": "pkg-alfa", "beta": "pkg-beta"}
        deps = {"alfa": {"pkg-beta"}, "beta": set()}

        ok_hits_warm = 0
        for root in roots:
            shell = object.__new__(_rs.RSProject)
            shell.cfg = types.SimpleNamespace(root=root)
            shell._rs_pkgs = pkgs
            shell._rs_deps = deps
            for phase in ("cold", "warm", "cleared"):
                if phase == "cleared":
                    ok_hits_warm = _rs._rs_crate_ok_memo.cache_info().hits
                if phase == "cleared":
                    _rs._rs_crate_dir_memo.cache_clear()
                    _rs._rs_crate_ok_memo.cache_clear()
                for rel in rels:
                    got = shell._rs_crate_dir(rel)
                    want = oracle_crate_dir(root, rel)
                    if got != want:
                        failures.append(
                            f"memo parity ({phase}): _rs_crate_dir({rel!r}) "
                            f"root={root!r}: got {got!r}, oracle {want!r}")
                    for target in rels:
                        got = shell._rs_crate_ok(rel, target)
                        want = oracle_crate_ok(root, rel, target, pkgs, deps)
                        if got != want:
                            failures.append(
                                f"memo parity ({phase}): _rs_crate_ok"
                                f"({rel!r}, {target!r}) root={root!r}: "
                                f"got {got!r}, oracle {want!r}")
        info = _rs._rs_crate_dir_memo.cache_info()
        if info.hits == 0:
            failures.append("memo parity: the dir memo never hit — "
                            "the lock did not exercise the cache")
        if ok_hits_warm == 0:
            failures.append("memo parity: the ok memo never hit in the warm "
                            "phase — the lock did not exercise the cache")
        if not failures:
            print(f"  ✓ memo parity (T-RUST-10A a): dir memo hits={info.hits}, "
                  f"ok memo hits (warm)={ok_hits_warm}, "
                  f"cold == warm == cleared == pre-memo oracle")
        return failures
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
def _t04l_unknown_language() -> list[str]:
    """`language='go'` must raise listing the valid ones (red in main)."""
    import config as _config  # noqa: E402
    import factory as _factory  # noqa: E402

    with tempfile.TemporaryDirectory() as tmp:
        with open(os.path.join(tmp, "a.py"), "w", encoding="utf-8") as fh:
            fh.write("def hola():\n    return 1\n")
        try:
            p = _factory.make_project(
                _config.Config(name="x-go", root=tmp, language="go"))
        except ValueError as e:
            out = [f"go error hides {v}: {e}" for v in
                   ("python", "typescript", "rust", "go") if v not in str(e)]
            if not out:
                print("  ✓ unknown language fails loud, listing the three valid ones")
            return out
        return [f"language='go' built {type(p).__name__} in silence: "
                "expected the ValueError listing python, typescript, rust"]


def _t04l_rust_without_binary() -> list[str]:
    """Rust with no binary anywhere: the `RuntimeError`, never Python."""
    import config as _config  # noqa: E402
    import factory as _factory  # noqa: E402
    import rs as _rs  # noqa: E402

    back, out = os.getcwd(), []
    old_env = os.environ.pop(_rs.BIN_ENV, None)
    old_install, old_which = _rs._install_binary, shutil.which
    with tempfile.TemporaryDirectory() as tmp:
        _rs._install_binary = lambda: os.path.join(  # type: ignore[attr-defined]
            tmp, "no-instalado", "mcview-extract")
        shutil.which = lambda *a, **k: None  # type: ignore[assignment]
        os.chdir(tmp)
        try:
            try:
                p = _factory.make_project(
                    _config.Config(name="x-rs-nobin", root=tmp, language="rust"))
            except RuntimeError as e:
                if "no hay binario de extracci" not in str(e):
                    out.append(f"rust-no-binary error lost its diagnosis: {e}")
            else:
                out.append(
                    f"rust without binary built {type(p).__name__}: "
                    "it must fall into resolve_binary's RuntimeError, never Python")
        finally:
            os.chdir(back)
            _rs._install_binary, shutil.which = old_install, old_which
            if old_env is not None:
                os.environ[_rs.BIN_ENV] = old_env
    if not out:
        print("  ✓ rust without binary raises resolve_binary's RuntimeError")
    return out


def _t04l_install_order() -> list[str]:
    """From a foreign cwd, the install slot (2) wins over the cwd walk (4)."""
    import rs as _rs  # noqa: E402

    back, out = os.getcwd(), []
    old_env = os.environ.pop(_rs.BIN_ENV, None)
    old_install, old_which = _rs._install_binary, shutil.which
    with tempfile.TemporaryDirectory() as box:
        stub = os.path.join(box, "instal", "target", "release", "mcview-extract")
        os.makedirs(os.path.dirname(stub))
        with open(stub, "w", encoding="utf-8") as fh:
            fh.write("stub")
        ajeno = os.path.join(box, "ajeno")
        os.makedirs(ajeno)
        _rs._install_binary = lambda: stub  # type: ignore[attr-defined]
        shutil.which = lambda *a, **k: None  # type: ignore[assignment]
        os.chdir(ajeno)
        try:
            try:
                got = _rs.resolve_binary()
            except RuntimeError as e:
                out.append(f"via (2) from a foreign cwd raised {e}: expected {stub}")
            else:
                if got != stub:
                    out.append(f"via (2) from a foreign cwd resolved {got}: "
                               f"expected the install slot {stub}")
        finally:
            os.chdir(back)
            _rs._install_binary, shutil.which = old_install, old_which
            if old_env is not None:
                os.environ[_rs.BIN_ENV] = old_env
    if not out:
        print("  ✓ install slot (2) resolves from a foreign cwd")
    return out


def _t04l_error_lists_paths() -> list[str]:
    """With nothing anywhere, the error lists every path it tried (red in main)."""
    import rs as _rs  # noqa: E402

    back, out = os.getcwd(), []
    old_env = os.environ.pop(_rs.BIN_ENV, None)
    old_install, old_which = _rs._install_binary, shutil.which
    with tempfile.TemporaryDirectory() as tmp:
        faltante = os.path.join(tmp, "nada", "mcview-extract")
        _rs._install_binary = lambda: faltante  # type: ignore[attr-defined]
        shutil.which = lambda *a, **k: None  # type: ignore[assignment]
        os.chdir(tmp)
        try:
            try:
                got = _rs.resolve_binary()
            except RuntimeError as e:
                for vivo in (faltante, "PATH", "target/release/mcview-extract",
                             _rs.BUILD_CMD, _rs.BIN_ENV):
                    if vivo not in str(e):
                        out.append(f"binary error hides {vivo!r}: {e}")
            else:
                out.append(f"binary error never raised (resolved {got}): "
                           "expected the RuntimeError listing the tried paths")
        finally:
            os.chdir(back)
            _rs._install_binary, shutil.which = old_install, old_which
            if old_env is not None:
                os.environ[_rs.BIN_ENV] = old_env
    if not out:
        print("  ✓ binary error lists the tried paths")
    return out


def _t04l_py_ts_untouched() -> list[str]:
    """`python` and `typescript` build exactly as in main (no binary needed)."""
    import config as _config  # noqa: E402
    import factory as _factory  # noqa: E402

    out = []
    with tempfile.TemporaryDirectory() as tmp:
        with open(os.path.join(tmp, "a.py"), "w", encoding="utf-8") as fh:
            fh.write("def hola():\n    return 1\n")
        p = _factory.make_project(_config.Config(name="x-py", root=tmp))
        if type(p).__name__ != "Project":
            out.append(f"python no longer builds core.Project (got {type(p).__name__})")
        elif {s.name for s in p.symbols.values()} != {"hola"}:
            out.append("python inventory moved")
        else:
            print("  ✓ python still builds core.Project")
    with tempfile.TemporaryDirectory() as tmp:
        with open(os.path.join(tmp, "hola.ts"), "w", encoding="utf-8") as fh:
            fh.write("export function hola() { return 1; }\n")
        try:
            p = _factory.make_project(
                _config.Config(name="x-ts", root=tmp, language="typescript"))
        except Exception as e:  # noqa: BLE001
            out.append(f"typescript did not build: {type(e).__name__}: {e}")
        else:
            if type(p).__name__ != "TSProject":
                out.append(f"typescript built {type(p).__name__}, not TSProject")
            elif "hola" not in {s.name for s in p.symbols.values()}:
                out.append("typescript lost the hola symbol")
            else:
                print("  ✓ typescript still builds TSProject")
    return out


if __name__ == "__main__":
    sys.exit(main())
