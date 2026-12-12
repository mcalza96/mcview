#!/usr/bin/env python3
"""Genera los golden de paridad de crates/views (duplicates + diff) desde
el oráculo Python vivo.

Uso (desde la raíz del repo):  python3 crates/views/tests/gen_oracle_diff.py

Exporta, determinista (claves ordenadas; listas en el orden de inserción
del oráculo, que es el orden que consume el puerto Rust):
- `golden/diff/duplicates.json`: entradas candidatas (funciones ya
  filtradas por kind/exclusión/mínimo de statements, con su esqueleto y
  sus bloques anidados — tokens del esqueleto, sin fuentes) tomadas de
  este repo, la salida exacta de `duplicates.analyze` (con y sin
  bloques), y un caso sintético con un par de gemelos estructurales
  declarado (dos funciones con el mismo esqueleto, una casi-gemela
  Type-3 y bloques gemelos) medido con el mismo `analyze`.
- `golden/diff/snapshots.json`: dos `Snapshot` serializados en refs
  reales de este repo (antes/después del purge 75bf096) con la salida
  exacta de `diff.compare` y `diff.verdict`.

La procedencia (comando + commits del oráculo) queda en el propio JSON.
El cálculo de esqueletos desde el AST y `snapshot_of` quedan fuera del
puerto: el exportador los corre aquí, en el lado Python.
"""
from __future__ import annotations

import json
import os
import platform
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
OUT_DIR = os.path.join(HERE, "golden", "diff")

sys.path.insert(0, ROOT)
import _layers  # noqa: E402  — monta extraction/ y views/ en sys.path

import config as _config  # noqa: E402
import duplicates as _dup  # noqa: E402
import diff as _diff  # noqa: E402
import factory as _factory  # noqa: E402

BEFORE_REF = "75bf096^"
AFTER_REF = "75bf096"

_BASE = ("FunctionDef ( Arguments ) Assign ( Name ( Load ) "
         "Call ( Attribute ( Load ) ) Return ( Name ( Load ) )")
_NEAR = _BASE[: _BASE.rfind(")")] + "Pass"
_BLOCK = "Alpha ( Beta ( Gamma ( Delta ( Epsilon ( Zeta ( Eta ( Theta )"
_SOLO = ("ClassDef ( Name ( Store ) For ( Name ( Iter ) "
         "Break Continue Yield ( YieldFrom )")


def _sym_json(s):
    return {"name": s.name, "file": s.file, "line": s.line, "kind": s.kind}


def _analyze_json(res):
    return {
        "analizadas": res["analizadas"],
        "blocks": res["blocks"],
        "type12": [
            {"fingerprint": g["fingerprint"],
             "symbols": [_sym_json(s) for s in g["symbols"]]}
            for g in res["type12"]
        ],
        "type3": [
            {"jaccard": p["jaccard"], "a": _sym_json(p["a"]),
             "b": _sym_json(p["b"]), "tokens": p["tokens"]}
            for p in res["type3"]
        ],
    }


def _revparse(ref):
    return subprocess.run(
        ["git", "-C", ROOT, "rev-parse", ref],
        capture_output=True, text=True, check=True,
    ).stdout.strip()


def _provenance():
    return {
        "command": "python3 crates/views/tests/gen_oracle_diff.py",
        "python": platform.python_version(),
        "oracle_commit": _revparse("HEAD"),
        "generator": "crates/views/tests/gen_oracle_diff.py",
    }


def duplicates_case():
    cfg = _config.load(os.path.join(ROOT, "mcview.toml"))
    project = _factory.make_project(cfg)

    entries = []
    for s in project.symbols.values():
        if s.kind != "function" or cfg.excluded_from_duplicates(s.file):
            continue
        entries.append({
            "name": s.name,
            "file": s.file,
            "line": s.line,
            "kind": s.kind,
            "skeleton": project.skeleton(s, cfg.min_statements),
            "blocks": [
                {"line": line, "label": label, "skeleton": esq}
                for (line, label, esq) in project.blocks(s, cfg.min_statements_block)
            ],
        })

    # -- Synthetic case: a declared pair of structural twins ---------------
    class Sym:
        def __init__(self, name, file, line):
            self.name, self.file, self.line = name, file, line
            self.kind = "function"

    declared = [
        ("twin_a", "synth/a.py", 1, _BASE, [(3, "if", _BLOCK)]),
        ("twin_b", "synth/b.py", 1, _BASE, []),
        ("near_c", "synth/c.py", 1, _NEAR, [(5, "if", _BLOCK)]),
        ("solo_d", "synth/d.py", 1, _SOLO, []),
    ]

    class Stub:
        pass

    stub = Stub()
    stub.cfg = cfg
    stub.symbols = {f"{f}:{line}:{n}": Sym(n, f, line) for (n, f, line, _, _) in declared}
    skels = {n: sk for (n, _, _, sk, _) in declared}
    blks = {n: b for (n, _, _, _, b) in declared}
    stub.skeleton = lambda s, _min: skels[s.name]
    stub.blocks = lambda s, _min: blks[s.name]

    synthetic_entries = [
        {"name": n, "file": f, "line": line, "kind": "function",
         "skeleton": sk, "blocks": [{"line": bl, "label": lb, "skeleton": bs}
                                     for (bl, lb, bs) in b]}
        for (n, f, line, sk, b) in declared
    ]

    return {
        "config": {
            "jaccard_threshold": cfg.jaccard_threshold,
            "min_statements": cfg.min_statements,
            "min_statements_block": cfg.min_statements_block,
        },
        "entries": entries,
        "expected": _analyze_json(_dup.analyze(project, with_blocks=True)),
        "expected_no_blocks": _analyze_json(_dup.analyze(project, with_blocks=False)),
        "synthetic": {
            "entries": synthetic_entries,
            "expected": _analyze_json(_dup.analyze(stub, with_blocks=True)),
            "expected_no_blocks": _analyze_json(_dup.analyze(stub, with_blocks=False)),
        },
    }


def _snapshot_json(snap):
    return {
        "symbols": [{"file": f, "name": n, "area": a}
                    for (f, n, a) in snap.symbols.values()],
        "dead": [{"file": f, "name": n} for (f, n) in sorted(snap.dead)],
        "weak": [{"file": f, "name": n} for (f, n) in sorted(snap.weak)],
        "rows": snap.rows,
        "conc": snap.conc,
        "esqueletos": [{"file": f, "name": n, "fingerprint": h}
                       for (f, n), h in snap.esqueletos.items()],
        "grams": [{"file": f, "name": n, "grams": sorted(g)}
                  for (f, n), g in snap.grams.items()],
        "jaccard_threshold": snap.cfg.jaccard_threshold,
    }


def snapshots_case():
    toml = os.path.join(ROOT, "mcview.toml")
    before = _diff.snapshot_of(ROOT, BEFORE_REF, toml)
    after = _diff.snapshot_of(ROOT, AFTER_REF, toml)
    comp = _diff.compare(before, after)
    label, signals = _diff.verdict(comp)
    return {
        "before_ref": _revparse(BEFORE_REF),
        "after_ref": _revparse(AFTER_REF),
        "before": _snapshot_json(before),
        "after": _snapshot_json(after),
        "expected_compare": comp,
        "expected_verdict": {"label": label, "signals": signals},
    }


def _write(name, payload):
    path = os.path.join(OUT_DIR, name)
    os.makedirs(OUT_DIR, exist_ok=True)
    with open(path, "w", encoding="utf-8") as fh:
        json.dump(payload, fh, sort_keys=True, indent=2, ensure_ascii=False)
        fh.write("\n")
    return path


def main():
    dup = {"provenance": _provenance(), **duplicates_case()}
    snap = {"provenance": _provenance(), **snapshots_case()}

    p1 = _write("duplicates.json", dup)
    p2 = _write("snapshots.json", snap)

    exp = dup["expected"]
    sexp = dup["synthetic"]["expected"]
    comp = snap["expected_compare"]
    print(f"duplicates: entries={len(dup['entries'])} "
          f"analizadas={exp['analizadas']} blocks={exp['blocks']} "
          f"type12={len(exp['type12'])} type3={len(exp['type3'])}")
    print(f"synthetic: analizadas={sexp['analizadas']} blocks={sexp['blocks']} "
          f"type12={len(sexp['type12'])} type3={len(sexp['type3'])}")
    print(f"snapshots: {snap['before_ref'][:7]} -> {snap['after_ref'][:7]} "
          f"symbols={len(snap['before']['symbols'])}->{len(snap['after']['symbols'])} "
          f"net_total={comp['net_total']} dup_intro={len(comp['duplicacion_introducida'])} "
          f"huerfanos={len(comp['huerfanos_nuevos'])} heat={comp['change_heat_pct']} "
          f"verdict={snap['expected_verdict']['label']}")
    for name, path in (("duplicates", p1), ("snapshots", p2)):
        print(f"golden: {os.path.relpath(path, ROOT)} ({os.path.getsize(path)} bytes)")


if __name__ == "__main__":
    main()
