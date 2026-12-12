#!/usr/bin/env python3
"""Medición DEAD sobre agent-relay (T-RUST-04Q T3): mismo comando y config
antes/después. Uso: measure_q.py /tmp/arelay [MCVIEW_RUST_EXTRACT].
Puertas: binario relay-cli (surfaces) + dirs tests/ como roots no-producto;
producto: crates/*/src. Sin root_decorators: el marcado #[test]/#[cfg(test)]
lo trae el binario y rs.py lo mapea a root_module.
"""
import os
import sys
import json

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, HERE)
import _layers  # noqa: F401

BIN = sys.argv[2] if len(sys.argv) > 2 else os.path.join(
    HERE, "target", "release", "mcview-extract")
ROOT = sys.argv[1]
os.environ["MCVIEW_RUST_EXTRACT"] = BIN

import config as _config
import factory as _factory

members = sorted(
    d for d in os.listdir(os.path.join(ROOT, "crates"))
    if os.path.isfile(os.path.join(ROOT, "crates", d, "Cargo.toml")))
print(f"crates={len(members)}")

tests_dirs = []
for m in members:
    t = f"crates/{m}/tests/"
    if os.path.isdir(os.path.join(ROOT, t)):
        tests_dirs.append(t)

cfg = _config.Config(
    name="agent-relay-rust", root=ROOT, language="rust",
    root_dirs=tuple(["crates/relay-cli/src/"] + tests_dirs),
    product_dirs=tuple(f"crates/{m}/src/" for m in members),
    # Sin root_decorators: el marcado #[test]/#[cfg(test)] lo pone el
    # binario y rs.py lo mapea a root_module (test en src/ -> producto,
    # test en tests/ -> no producto). Poner "test" aqui productizaria
    # tambien los tests de integracion y cita@253 no seria NOT_PRODUCT.
    root_decorators=set(),
    excluded_patterns=(),
    ignored_dirs=set(),
    surfaces={"bin": ("crates/relay-cli/src/main.rs:main",)},
)
print(f"root_dirs={cfg.root_dirs}")
print(f"product_dirs={len(cfg.product_dirs)} dirs")
print(f"surfaces={cfg.surfaces}")

p = _factory.make_project(cfg)
lv = p.levels()
total = len(p.symbols)
for k in ("ALIVE_PRODUCT", "ALIVE_PRODUCT_WEAK", "ALIVE_NOT_PRODUCT",
          "ALIVE_BY_NESTING", "DEAD_CANDIDATE"):
    print(f"{k}={len(lv[k])}")
print(f"TOTAL={total} DEAD_PCT={100.0*len(lv['DEAD_CANDIDATE'])/max(total,1):.1f}%")

dead = lv["DEAD_CANDIDATE"]


def sid(rel, name):
    ids = [s for s, x in p.symbols.items()
           if x.file == rel and x.name == name]
    return ids


def status(rel, name):
    ids = sid(rel, name)
    if not ids:
        return f"{rel}::{name} AUSENTE"
    out = []
    for i in ids:
        s = p.symbols[i]
        niv = [k for k, v in lv.items() if i in v]
        out.append(f"L{s.line} {niv}")
    return f"{rel}::{name} -> {out}"


print("--- 4 casos ---")
print(status("crates/relay-engine/src/lanzador/real.rs", "cita"))
print(status("crates/relay-avisos/src/autorizacion.rs", "cita"))
print(status("crates/relay-avisos/src/autorizacion.rs", "Tipo"))
for ln, nm in ((397, "?"), (403, "?")):
    pass
for s, x in p.symbols.items():
    if (x.file == "crates/relay-avisos/src/autorizacion.rs"
            and x.line in (397, 403)):
        niv = [k for k, v in lv.items() if s in v]
        print(f"autorizacion.rs:{x.line}::{x.name} -> {niv}")

# aristas entrantes a los 3 símbolos foco
for rel, name in (
    ("crates/relay-engine/src/lanzador/real.rs", "cita"),
    ("crates/relay-avisos/src/autorizacion.rs", "cita"),
    ("crates/relay-avisos/src/autorizacion.rs", "Tipo"),
):
    ids = sid(rel, name)
    print(f"--- entrantes a {rel}::{name} ---")
    for i in ids:
        ent = [(p.symbols[o].file, p.symbols[o].line, p.symbols[o].name,
                i in p.strong_edges.get(o, set()))
               for o in p.edges if i in p.edges[o]]
        for e in sorted(ent):
            print(f"  {e[0]}:{e[1]} {e[2]} strong={e[3]}")
        if not ent:
            print("  (sin entrantes)")
