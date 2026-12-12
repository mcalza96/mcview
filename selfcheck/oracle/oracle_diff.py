"""diff/duplicates.json + diff/snapshots.json sobre el corpus (T-RUST-03C).

Movido desde `crates/views/tests/gen_oracle_diff.py` (borrado), con tres
cambios declarados:

1. El caso repo se analiza sobre el proyecto del corpus, no sobre el
   árbol vivo (los esqueletos salen de los AST del snapshot). El par de
   snapshots es historia fijada (`75bf096^`/`75bf096`): `snapshot_of`
   carga el toml histórico en el worktree, así que tampoco se mueve con
   el árbol vivo.
2. Sin procedencia versionada (`oracle_commit`/`python` cambiaban en cada
   commit e intérprete y romperían el candado del gate). Los refs del par
   de snapshots (`75bf096^`/`75bf096`) sí se versionan: son historia
   fijada, no el árbol vivo.
3. Orden canónico donde Python iteraba sets (el gate regenera con dos
   semillas; la paridad de Rust ya canonicaliza estos mismos listados
   antes de comparar, así que el contrato no cambia):
   entradas por (file, line, name); pares type3 con desempate total;
   `duplicacion_introducida`/`huerfanos_nuevos` ordenados; listas
   exportadas de snapshots ordenadas; la suma de `heat` ordenada
   (redondeada a 2dp como siempre).

Calcular esqueletos desde el AST y `snapshot_of` siguen fuera del puerto:
el exportador los corre aquí, en el lado Python.
"""
from __future__ import annotations

import os

AQUI = os.path.dirname(os.path.abspath(__file__))

from _ctx import Ctx, dump  # noqa: E402  (lo carga oracle_dump por ruta)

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


def _pair_key(p):
    a, b = p["a"], p["b"]
    return (a["file"], a["name"], a["line"],
            b["file"], b["name"], b["line"],
            p["jaccard"], p["tokens"])


def _analyze_json(res):
    type3 = [
        {"jaccard": p["jaccard"], "a": _sym_json(p["a"]),
         "b": _sym_json(p["b"]), "tokens": p["tokens"]}
        for p in res["type3"]
    ]
    # Desempate total: el descubrimiento itera sets de ints (estable) pero
    # el sort por volumen deja empates en orden de inserción; el test de
    # Rust canonicaliza con esta misma clave.
    type3.sort(key=lambda p: (
        -(p["jaccard"] * p["tokens"]), _pair_key(p)))
    return {
        "analizadas": res["analizadas"],
        "blocks": res["blocks"],
        "type12": [
            {"fingerprint": g["fingerprint"],
             "symbols": [_sym_json(s) for s in g["symbols"]]}
            for g in res["type12"]
        ],
        "type3": type3,
    }


def duplicates_case(ctx: Ctx):
    import duplicates as _dup

    project = ctx.corpus_project()
    cfg = ctx.corpus_config()
    # Orden canónico de símbolos: fingerprints, grupos y entradas salen en
    # este orden en vez del orden del walk (el test deriva el mismo orden
    # first-seen desde las entradas del golden).
    project.symbols = dict(sorted(
        project.symbols.items(),
        key=lambda kv: (kv[1].file, kv[1].line, kv[1].name)))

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
    entries.sort(key=lambda e: (e["file"], e["line"], e["name"]))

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
    symbols = [{"file": f, "name": n, "area": a}
               for (f, n, a) in snap.symbols.values()]
    symbols.sort(key=lambda e: (e["file"], e["name"]))
    esqueleletos = [{"file": f, "name": n, "fingerprint": h}
                    for (f, n), h in snap.esqueletos.items()]
    esqueleletos.sort(key=lambda e: (e["file"], e["name"]))
    grams = [{"file": f, "name": n, "grams": sorted(g)}
             for (f, n), g in snap.grams.items()]
    grams.sort(key=lambda e: (e["file"], e["name"]))
    return {
        "symbols": symbols,
        "dead": [{"file": f, "name": n} for (f, n) in sorted(snap.dead)],
        "weak": [{"file": f, "name": n} for (f, n) in sorted(snap.weak)],
        "rows": snap.rows,
        "conc": snap.conc,
        "esqueletos": esqueleletos,
        "grams": grams,
        "jaccard_threshold": snap.cfg.jaccard_threshold,
    }


def snapshots_case(ctx: Ctx):
    import diff as _diff

    # Historia fijada, no corpus: los refs son inmutables y `snapshot_of`
    # carga el `mcview.toml` histórico dentro del worktree (el path vivo
    # es solo el puntero; con estos refs el histórico existe, así que un
    # cambio al toml vivo no mueve el golden).
    toml = ctx.live_toml
    before = _diff.snapshot_of(ctx.root, BEFORE_REF, toml)
    after = _diff.snapshot_of(ctx.root, AFTER_REF, toml)
    comp = _diff.compare(before, after)
    label, signals = _diff.verdict(comp)
    # Orden canónico de los listados que `compare` arma iterando sets (el
    # test de Rust canonicaliza con este mismo orden antes de comparar).
    comp = dict(comp)
    comp["duplicacion_introducida"] = sorted(
        comp["duplicacion_introducida"],
        key=lambda e: (e["file"], e["name"], e["twin"]))
    comp["huerfanos_nuevos"] = sorted(
        comp["huerfanos_nuevos"], key=lambda e: (e["file"], e["name"]))
    return {
        "before_ref": BEFORE_REF,
        "after_ref": AFTER_REF,
        "before": _snapshot_json(before),
        "after": _snapshot_json(after),
        "expected_compare": comp,
        "expected_verdict": {"label": label, "signals": signals},
    }


def generate(ctx: Ctx) -> dict[str, bytes]:
    return {
        "crates/views/tests/golden/diff/duplicates.json":
            dump(duplicates_case(ctx)),
        "crates/views/tests/golden/diff/snapshots.json":
            dump(snapshots_case(ctx)),
    }
