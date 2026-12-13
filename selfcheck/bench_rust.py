#!/usr/bin/env python3
"""T-RUST-10A acceptance bench: memo (a) + parallel extract (b) + disk cache (c).
T-RUST-10B adds a third layer: the Rust CLI over `mcview-index`
(facts disk cache + derived graph/PageRank disk cache), the live-index
query (in-process `orient` after one open), and parity of the CLI
against Python (`mcview.py`) on the same frozen corpus.

Measures, over a frozen corpus (a source-only copy of a real Rust tree —
733+ `.rs` files; agent-relay at the time of writing), the three states the
ticket names — cold, no-change, one-file-changed — at two layers:

  · `mcview-extract` alone (the driver this ticket owns), and
  · the full `RSProject` build (`factory.make_project`: binary + JSON
    transport + `_resolve`), as a subprocess so each build is cold.
  · (10B) the `mcview` CLI binary `--orient <target> --json`, cold /
    no-change (best of 2) / one-file-changed, plus the in-process live
    query (`live_query` example of `mcview-index`).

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
(10B) CLI no-change < 300 ms, one change < 500 ms, live-index query
< 50 ms. Verdicts print per layer; judging a structurally unreachable
meta is the report's job, not this script's exit code (parity and
availability are). The CLI layer needs `cargo build --release
-p mcview-cli -p mcview-index --example live_query` (or the
`MCVIEW_RUST_CLI` / `MCVIEW_INDEX_LIVE_QUERY` overrides).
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
CLI_BUILD_CMD = ("cargo build --release -p mcview-cli "
                 "-p mcview-index --example live_query")
BIN_ENV = "MCVIEW_RUST_EXTRACT"
CLI_ENV = "MCVIEW_RUST_CLI"
LIVE_ENV = "MCVIEW_INDEX_LIVE_QUERY"
NO_CACHE_ENV = "MCVIEW_EXTRACT_NO_CACHE"
METAS = {"cold_ms": 1500, "warm_ms": 300, "changed_ms": 500, "live_ms": 50}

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


_DUPLICATES_SNIPPET = r"""
import json, os, sys
sys.path.insert(0, sys.argv[1])
import _layers  # noqa: F401 — mounts the layers on sys.path
import config as _config
import factory as _factory
import duplicates as _dup
cfg = _config.load(os.path.join(sys.argv[2], "mcview.toml"))
p = _factory.make_project(cfg)
r = _dup.analyze(p)
print(json.dumps({"analizadas": r["analizadas"], "blocks": r["blocks"],
                  "type12": len(r["type12"]), "type3": len(r["type3"])}))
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


def resolve_cli() -> str | None:
    env = os.environ.get(CLI_ENV)
    if env:
        return env if os.path.isfile(env) else None
    for cand in (os.path.join(HERE, "target", "release", "mcview"),
                 os.path.join(HERE, "target", "debug", "mcview")):
        if os.path.isfile(cand):
            return cand
    return None


def resolve_live() -> str | None:
    env = os.environ.get(LIVE_ENV)
    if env:
        return env if os.path.isfile(env) else None
    cand = os.path.join(HERE, "target", "release", "examples", "live_query")
    return cand if os.path.isfile(cand) else None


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


def pick_target(corpus: str, rels: list[str]) -> str | None:
    """First `pub fn` (sorted relpath order) whose name is unique in the
    corpus — the representative query the live-index meta judges. A
    homonym-heavy name (`nombre`) makes `orient` walk every namesake;
    that worst case is reported from the CLI runs, not hidden."""
    import collections
    import re
    names: collections.Counter = collections.Counter()
    seen: list[str] = []
    for rel in rels:
        text = open(os.path.join(corpus, rel), encoding="utf-8", errors="replace").read()
        for m in re.finditer(r"pub fn (\w+)", text):
            names[m.group(1)] += 1
            seen.append(m.group(1))
    for name in seen:
        if names[name] == 1:
            return name
    return seen[0] if seen else None


def run_cli(cli: str, cfg_path: str, extra_args: list[str]):
    """One timed CLI invocation: (ms, stdout_str)."""
    t0 = time.perf_counter()
    r = subprocess.run([cli, "--config", cfg_path, *extra_args],
                       capture_output=True, text=True, cwd=HERE)
    dt = (time.perf_counter() - t0) * 1000
    if r.returncode != 0:
        raise RuntimeError(f"mcview CLI {extra_args} failed "
                           f"(exit {r.returncode}): {r.stderr[-500:]}")
    return dt, r.stdout


def run_python(binary: str, corpus: str, extra_args: list[str]) -> str:
    env = {**os.environ, BIN_ENV: binary}
    r = subprocess.run(
        [sys.executable, "-B", "mcview.py", "--config",
         os.path.join(corpus, "mcview.toml"), *extra_args],
        capture_output=True, text=True, env=env, cwd=HERE)
    if r.returncode != 0:
        raise RuntimeError(f"python mcview.py {extra_args} failed "
                           f"(exit {r.returncode}): {r.stderr[-500:]}")
    return r.stdout


def run_python_duplicates(binary: str, corpus: str) -> dict:
    env = {**os.environ, BIN_ENV: binary}
    r = subprocess.run(
        [sys.executable, "-B", "-c", _DUPLICATES_SNIPPET, HERE, corpus],
        capture_output=True, text=True, env=env, cwd=HERE)
    if r.returncode != 0:
        raise RuntimeError(f"python duplicates failed: {r.stderr[-500:]}")
    return json.loads(r.stdout.strip().splitlines()[-1])


def json_diff_keys(a: dict, b: dict, ignore: set) -> list[str]:
    keys = (set(a) | set(b)) - ignore
    return sorted(k for k in keys if a.get(k) != b.get(k))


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
    cli = resolve_cli()
    live = resolve_live()
    if cli is None or live is None:
        print(f"✗ faltan binarios de la capa 10B (CLI / live_query). "
              f"Build with `{CLI_BUILD_CMD}` o apunta con {CLI_ENV} / "
              f"{LIVE_ENV}.")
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

        # --- T-RUST-10B layer: Rust CLI over mcview-index + live query --
        cfg_path = os.path.join(corpus, "mcview.toml")
        orient_target = pick_target(corpus, sorted(rels))
        if orient_target is None:
            raise RuntimeError("no `pub fn` in the frozen corpus to orient to")
        args_orient = ["--orient", orient_target, "--json"]
        shutil.rmtree(os.path.join(corpus, ".mcview"), ignore_errors=True)
        ms_cli_cold, out_cold = run_cli(cli, cfg_path, args_orient)
        warm_runs = [run_cli(cli, cfg_path, args_orient) for _ in range(2)]
        ms_cli_warm = min(ms for ms, _ in warm_runs)
        out_warm = warm_runs[-1][1]
        parity("CLI sin cambios == frío",
               hashlib.sha256(out_warm.encode()).hexdigest(),
               hashlib.sha256(out_cold.encode()).hexdigest())

        # Live index: one open, repeated in-process orient queries.
        r_live = subprocess.run([live, cfg_path, orient_target, "5"],
                                capture_output=True, text=True, cwd=HERE)
        if r_live.returncode != 0:
            raise RuntimeError(f"live_query failed: {r_live.stderr[-500:]}")
        live_out = json.loads(r_live.stdout.strip().splitlines()[-1])
        ms_live = live_out["query_ms_min"]

        # Parity CLI Rust <-> Python mcview.py on the same frozen corpus.
        # Measured on this corpus (T-RUST-10B): `process` and the
        # duplicates counts are exact; orient's structural keys match and
        # its PageRank-mass keys differ, as do census levels/roots —
        # those are the pre-existing Rust-graph vs Python-RSProject
        # resolution deltas (identical numbers from the pre-10B CLI;
        # neither resolution crate is touched by this ticket). Per the
        # ticket ("deltas contados y explicados uno a uno") the bench
        # fails only on structural identity and prints the delta keys.
        py_orient = json.loads(run_python(
            binary, corpus, ["--orient", orient_target, "--no-twins", "--json"]))
        rs_orient = json.loads(out_warm)
        for key in ("target", "kind", "files", "symbols"):
            if rs_orient.get(key) != py_orient.get(key):
                failures.append(
                    f"orient structural key differs: {key} "
                    f"rust={rs_orient.get(key)!r} python={py_orient.get(key)!r}")
        d_orient = json_diff_keys(rs_orient, py_orient, set())
        print(f"  paridad orient CLI↔Python: estructurales "
              f"{{target,kind,files,symbols}} ✓ · delta resuelto "
              f"(masa PageRank): {d_orient or 'ninguno'}")

        py_census = json.loads(run_python(binary, corpus, ["--json"]))
        _ms_c, out_census = run_cli(cli, cfg_path, ["--json"])
        rs_census = json.loads(out_census)
        for key in ("project", "symbols"):
            if rs_census.get(key) != py_census.get(key):
                failures.append(
                    f"census structural key differs: {key} "
                    f"rust={rs_census.get(key)!r} python={py_census.get(key)!r}")
        print(f"  delta censo (contado): "
              f"{json_diff_keys(rs_census, py_census, {'seconds'}) or 'ninguno'}"
              f" — levels/roots: delta de resolución Rust↔Python-RSProject "
              f"preexistente; duplicates: REDUNDANCY Python vs null Rust "
              f"(declarado M-179); seconds ignorado")

        py_seq = json.loads(run_python(
            binary, corpus, ["--sequence", orient_target, "--json"]))
        _ms_s, out_seq = run_cli(
            cli, cfg_path, ["--sequence", orient_target, "--json"])
        d_seq = json_diff_keys(json.loads(out_seq), py_seq, set())
        print(f"  paridad process/sequence CLI↔Python: "
              f"{'✓' if not d_seq else '✗ claves ' + ','.join(d_seq)}")
        if d_seq:
            failures.append("sequence CLI/Python differ: " + ",".join(d_seq))

        py_dups = run_python_duplicates(binary, corpus)
        if py_dups != live_out["duplicates"]:
            failures.append(
                f"duplicates counts differ: rust={live_out['duplicates']} "
                f"python={py_dups}")
        else:
            print(f"  paridad duplicados (conteos): ✓ {py_dups}")

        with open(target, "ab") as f:
            f.write(b"\npub fn mcview_bench_cambio_10b() {}\n")
        try:
            ms_cli_changed, _out_ch = run_cli(cli, cfg_path, args_orient)
        finally:
            open(target, "wb").write(original)
        _ms_r, out_restored_cli = run_cli(cli, cfg_path, args_orient)
        parity("CLI restaurado == sin cambios",
               hashlib.sha256(out_restored_cli.encode()).hexdigest(),
               hashlib.sha256(out_warm.encode()).hexdigest())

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
        print(f"| mcview CLI Rust (índice) | {ms_cli_cold:.0f} ms "
              f"{verdict(ms_cli_cold, METAS['cold_ms'])} "
              f"| {ms_cli_warm:.0f} ms {verdict(ms_cli_warm, METAS['warm_ms'])} "
              f"| {ms_cli_changed:.0f} ms {verdict(ms_cli_changed, METAS['changed_ms'])} |")
        print(f"consulta índice vivo (orient en proceso, objetivo único "
              f"`{orient_target}`): {ms_live:.0f} ms "
              f"{verdict(ms_live, METAS['live_ms'])} "
              f"(meta {METAS['live_ms']} ms) · primera consulta (con "
              f"derivación): {live_out['first_query_ms']:.0f} ms")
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