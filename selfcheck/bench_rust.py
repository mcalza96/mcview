#!/usr/bin/env python3
"""T-RUST-10A acceptance bench: memo (a) + parallel extract (b) + disk cache (c).

Measures, over a frozen corpus (a source-only copy of a real Rust tree —
733+ `.rs` files; agent-relay at the time of writing), the three states the
ticket names — cold, no-change, one-file-changed — at two layers:

  · `mcview-extract` alone (the driver this ticket owns), and
  · the full `RSProject` build (`factory.make_project`: binary + JSON
    transport + `_resolve`), as a subprocess so each build is cold.

Parity is byte-for-byte: the sha256 of the extractor stdout must agree
across serial-uncached / cold / warm / restored, and the one-changed
cached run must equal the one-changed serial-uncached run. A mismatch
exits 1. The serial-uncached mode (`MCVIEW_EXTRACT_NO_CACHE=1` +
`RAYON_NUM_THREADS=1`) is the pre-change driver reconstructed through the
new binary's own switches; during T-RUST-10A it was additionally checked
against the actual pre-change binary's output hash (equal).

This bench is NOT part of the gate (`run_gate.py` only runs `check_*.py`):
it needs a corpus that does not live in this tree. Without one it stops
with exit 2 naming the lack — it never invents numbers.

    python3 -B selfcheck/bench_rust.py --corpus /path/to/agent-relay
    # or: MCVIEW_BENCH_CORPUS=/path/to/agent-relay python3 -B selfcheck/bench_rust.py

Metas (ticket): cold < 1.5 s, no-change < 300 ms, one change < 500 ms.
Verdicts print per layer; judging a structurally unreachable meta is the
report's job, not this script's exit code (parity and availability are).
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BUILD_CMD = "cargo build --release -p mcview-extract"
BIN_ENV = "MCVIEW_RUST_EXTRACT"
NO_CACHE_ENV = "MCVIEW_EXTRACT_NO_CACHE"
METAS = {"cold_ms": 1500, "warm_ms": 300, "changed_ms": 500}

_PROJECT_SNIPPET = r"""
import json, os, sys, time
sys.path.insert(0, sys.argv[1])
import _layers  # noqa: F401 — mounts the layers on sys.path
import config as _config
import factory as _factory
cfg = _config.load(os.path.join(sys.argv[2], "mcview.toml"))
t0 = time.perf_counter()
p = _factory.make_project(cfg)
print(json.dumps({"ms": (time.perf_counter() - t0) * 1000,
                  "symbols": len(p.symbols),
                  "edges": sum(len(v) for v in p.edges.values())}))
"""


def resolve_binary() -> str | None:
    env = os.environ.get(BIN_ENV)
    if env:
        return env if os.path.isfile(env) else None
    for cand in (os.path.join(HERE, "target", "release", "mcview-extract"),
                 os.path.join(HERE, "target", "debug", "mcview-extract")):
        if os.path.isfile(cand):
            return cand
    return None


def copy_corpus(src: str, dst: str) -> int:
    """Source-only copy (`.rs` + `Cargo.toml`) — the frozen bench corpus."""
    n = 0
    for dirpath, dirnames, filenames in os.walk(src):
        dirnames[:] = [d for d in dirnames
                       if d not in (".git", "target", "dist", "node_modules")]
        for fn in filenames:
            if fn.endswith(".rs") or fn == "Cargo.toml":
                s = os.path.join(dirpath, fn)
                d = os.path.join(dst, os.path.relpath(s, src))
                os.makedirs(os.path.dirname(d), exist_ok=True)
                shutil.copy2(s, d)
                n += fn.endswith(".rs")
    return n


def run_binary(binary: str, root: str, env_extra: dict, runs: int = 2):
    """(best_ms, sha256, nbytes) over `runs` invocations of the driver.

    State-changing scenarios (cold, one-change) must pass runs=1: a second
    run would measure the warm state the first run created, not the state
    under test.
    """
    env = {**os.environ, **env_extra}
    best, digest, nbytes = None, None, 0
    for _ in range(runs):
        t0 = time.perf_counter()
        r = subprocess.run([binary, root], capture_output=True, env=env)
        dt = (time.perf_counter() - t0) * 1000
        if r.returncode != 0:
            raise RuntimeError(
                f"mcview-extract failed (exit {r.returncode}): "
                f"{r.stderr.decode(errors='replace')[-500:]}")
        digest = hashlib.sha256(r.stdout).hexdigest()
        nbytes = len(r.stdout)
        best = dt if best is None else min(best, dt)
    return best, digest, nbytes


def run_project(binary: str, corpus: str) -> tuple[float, int, int]:
    env = {**os.environ, BIN_ENV: binary}
    r = subprocess.run(
        [sys.executable, "-B", "-c", _PROJECT_SNIPPET, HERE, corpus],
        capture_output=True, text=True, env=env, cwd=HERE)
    if r.returncode != 0:
        raise RuntimeError(f"project build failed: {r.stderr[-500:]}")
    out = json.loads(r.stdout.strip().splitlines()[-1])
    return out["ms"], out["symbols"], out["edges"]


def verdict(ms: float, meta_ms: int) -> str:
    return "✓" if ms < meta_ms else "✗"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--corpus", default=os.environ.get("MCVIEW_BENCH_CORPUS"),
                    help="root of a real Rust tree to freeze-copy "
                         "(or $MCVIEW_BENCH_CORPUS)")
    ap.add_argument("--keep", action="store_true",
                    help="keep the temp corpus (prints its path)")
    args = ap.parse_args()

    binary = resolve_binary()
    if binary is None:
        print(f"✗ no mcview-extract binary. Build it with `{BUILD_CMD}` "
              f"o apunta con {BIN_ENV}=<ruta>.")
        return 2
    if not args.corpus or not os.path.isdir(args.corpus):
        print("✗ corpus no disponible: pasa --corpus <raíz-rust-real> "
              "(p. ej. un clon de agent-relay) o define MCVIEW_BENCH_CORPUS. "
              "El bench se detiene sin inventar números.")
        return 2

    tmp = tempfile.mkdtemp(prefix="mcview-bench-rust-")
    corpus = os.path.join(tmp, "corpus")
    os.makedirs(corpus)
    try:
        n_rs = copy_corpus(args.corpus, corpus)
        if n_rs == 0:
            print(f"✗ el corpus {args.corpus} no contiene archivos .rs")
            return 2
        with open(os.path.join(corpus, "mcview.toml"), "w") as f:
            f.write('[project]\nname = "bench-rust-frozen"\nlanguage = "rust"\n\n'
                    '[roots]\ndirs = ["crates"]\nproduct_dirs = ["crates"]\n')
        print(f"corpus congelado: {n_rs} .rs desde {args.corpus}")
        print(f"binario: {binary}")

        failures: list[str] = []

        def parity(label: str, got: str, want: str):
            ok = got == want
            print(f"  {'✓' if ok else '✗'} paridad {label}: "
                  f"{got[:12]} vs {want[:12]}")
            if not ok:
                failures.append(f"parity failed: {label}")

        serial_env = {NO_CACHE_ENV: "1", "RAYON_NUM_THREADS": "1"}
        ms_serial, h_serial, nbytes = run_binary(binary, corpus, serial_env)
        print(f"serie sin caché (referencia): {ms_serial:.0f} ms, "
              f"{nbytes} bytes, sha256={h_serial[:12]}")

        cache_dir = os.path.join(corpus, ".mcview", "cache")
        # Cold = cache cleared before the timed run; best of two cold
        # attempts (clearing between) so one noisy scheduler hiccup does
        # not decide the verdict.
        ms_cold, h_cold = None, None
        for _attempt in range(2):
            shutil.rmtree(os.path.join(corpus, ".mcview"), ignore_errors=True)
            ms, h_cold, _n = run_binary(binary, corpus, {}, runs=1)
            ms_cold = ms if ms_cold is None else min(ms_cold, ms)
        parity("frío == serie", h_cold, h_serial)
        n_entries = len(os.listdir(cache_dir)) if os.path.isdir(cache_dir) else 0
        print(f"  entradas en caché tras el frío: {n_entries}")

        ms_warm, h_warm, _ = run_binary(binary, corpus, {})
        parity("sin cambios == serie", h_warm, h_serial)

        # One changed file: the first .rs in sorted relpath order.
        rels = []
        for dirpath, _dirs, filenames in os.walk(corpus):
            rels += [os.path.relpath(os.path.join(dirpath, fn), corpus)
                     for fn in filenames if fn.endswith(".rs")]
        target = os.path.join(corpus, sorted(rels)[0])
        original = open(target, "rb").read()
        # A fact-altering change (a new symbol at EOF): a trailing comment
        # would leave every fact identical and prove nothing.
        with open(target, "ab") as f:
            f.write(b"\npub fn mcview_bench_cambio_10a() {}\n")
        try:
            ms_changed, h_changed, _ = run_binary(binary, corpus, {}, runs=1)
            _ms_ch_serial, h_ch_serial, _ = run_binary(
                binary, corpus, serial_env, runs=1)
            parity("un cambio (caché) == un cambio (serie)",
                   h_changed, h_ch_serial)
        finally:
            open(target, "wb").write(original)
        ms_restored, h_restored, _ = run_binary(binary, corpus, {}, runs=1)
        parity("restaurado == original", h_restored, h_serial)

        # Full RSProject build per state (fresh subprocess = cold memo).
        shutil.rmtree(os.path.join(corpus, ".mcview"), ignore_errors=True)
        ms_p_cold, syms, edges = run_project(binary, corpus)
        ms_p_warm, syms_w, edges_w = run_project(binary, corpus)
        with open(target, "ab") as f:
            f.write(b"\npub fn mcview_bench_cambio_10a() {}\n")
        try:
            ms_p_changed, _s, _e = run_project(binary, corpus)
        finally:
            open(target, "wb").write(original)
        if (syms, edges) != (syms_w, edges_w):
            failures.append("project symbols/edges differ cold vs warm")

        print()
        print("| capa | frío | sin cambios | un archivo cambiado |")
        print("|---|---|---|---|")
        print(f"| mcview-extract | {ms_cold:.0f} ms {verdict(ms_cold, METAS['cold_ms'])} "
              f"| {ms_warm:.0f} ms {verdict(ms_warm, METAS['warm_ms'])} "
              f"| {ms_changed:.0f} ms {verdict(ms_changed, METAS['changed_ms'])} |")
        print(f"| RSProject (build completo) | {ms_p_cold:.0f} ms "
              f"{verdict(ms_p_cold, METAS['cold_ms'])} "
              f"| {ms_p_warm:.0f} ms {verdict(ms_p_warm, METAS['warm_ms'])} "
              f"| {ms_p_changed:.0f} ms {verdict(ms_p_changed, METAS['changed_ms'])} |")
        print(f"referencia serie sin caché: {ms_serial:.0f} ms · "
              f"símbolos={syms} aristas={edges} · salida={nbytes} bytes")

        for f in failures:
            print(f"✗ {f}")
        if failures:
            return 1
        print("✓ paridad byte a byte en todos los estados; "
              "metas impresas arriba (juicio en el reporte).")
        return 0
    finally:
        if args.keep:
            print(f"corpus conservado en {tmp}")
        else:
            shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())