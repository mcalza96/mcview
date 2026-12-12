# -----------------------------------------------------------------------------
# mcview/ — portable entropy module
# -----------------------------------------------------------------------------
"""Rust projects through the disposable extraction binary (D-14).

`RSProject` is the same contract as `core.Project` with the graph built from
Rust facts: it runs the `mcview-extract` binary once, adapts the JSON facts
(`relpath → FileFacts`, the `crates/facts` contract) into the structures the
superclass consumes (inventory, sources, resolution/graph are reused from
`Project`, never reimplemented), and leaves the project ready for the current
views. No tree lives here (`tree` never crosses the border): fingerprints
stay empty, which only silences duplicates, never liveness.

Binary resolution, in one place (nothing else looks for it): the
`MCVIEW_RUST_EXTRACT` environment variable first; otherwise
`target/release/mcview-extract` walking up from the current directory (the
executing repo's tree). `RSProject` never invokes cargo and nothing compiles
on the hot path: without a binary the error names the exact build command.

puente desechable (D-14); se retira en el corte a Rust.
"""
from __future__ import annotations

import json
import os
import subprocess

from core import FileFacts, Project, Symbol

BIN_ENV = "MCVIEW_RUST_EXTRACT"
BUILD_CMD = "cargo build --release -p mcview-extract"


def resolve_binary() -> str:
    """Where the extractor lives, or a `RuntimeError` telling how to get it.

    `MCVIEW_RUST_EXTRACT` wins when set (it must point at an existing file);
    otherwise the first `target/release/mcview-extract` found walking up from
    the current directory. The miss message carries the literal build command
    and the env override — it is the whole diagnosis.
    """
    env = os.environ.get(BIN_ENV)
    if env:
        if os.path.isfile(env):
            return env
        raise RuntimeError(
            f"mcview: {BIN_ENV} apunta a {env}, que no existe. "
            f"Compila con `{BUILD_CMD}` o corrige la ruta."
        )
    d = os.path.abspath(os.getcwd())
    while True:
        cand = os.path.join(d, "target", "release", "mcview-extract")
        if os.path.isfile(cand):
            return cand
        parent = os.path.dirname(d)
        if parent == d:
            break
        d = parent
    raise RuntimeError(
        "mcview: no hay binario de extracción Rust. "
        f"Compila con `{BUILD_CMD}` o apunta con {BIN_ENV}=<ruta-a-mcview-extract>."
    )


def _run_binary(binary: str, root: str) -> dict:
    """One binary call → the `{rel: facts-dict}` map. No cargo here, ever."""
    try:
        r = subprocess.run(
            [binary, root], capture_output=True, text=True, timeout=300,
        )
    except OSError as e:
        raise RuntimeError(f"mcview: no se pudo ejecutar {binary}: {e}") from e
    if r.returncode != 0:
        raise RuntimeError(
            f"mcview: mcview-extract falló (exit {r.returncode}): "
            f"{(r.stderr or '').strip()[-500:]}"
        )
    try:
        return json.loads(r.stdout or "{}")
    except ValueError as e:
        raise RuntimeError(f"mcview: mcview-extract no devolvió JSON: {e}") from e


class RSProject(Project):
    """Same contract as `Project`, with the graph built from Rust facts."""

    def _files(self):
        for dirpath, dirnames, filenames in os.walk(self.cfg.root):
            dirnames[:] = [d for d in dirnames
                            if d != "target" and d not in self.cfg.ignored_dirs]
            for fn in filenames:
                if not fn.endswith(".rs"):
                    continue
                abs_p = os.path.join(dirpath, fn)
                rel = os.path.relpath(abs_p, self.cfg.root)
                if self.cfg.excluded(rel):
                    continue
                yield abs_p, rel

    # -- graph construction ------------------------------------------------
    def _build(self):
        facts_map = _run_binary(resolve_binary(), self.cfg.root)

        # step 1 — inventory, from the binary's facts; the filter is the same
        # `_files` walk the Python side uses, so config exclusions apply here
        # with full regex fidelity.
        facts_by_file: dict[str, FileFacts] = {}
        for abs_p, rel in self._files():
            entry = facts_map.get(rel)
            if not isinstance(entry, dict):
                continue                    # the binary did not emit it: skip, fail-open
            try:
                src = open(abs_p, encoding="utf-8").read()
            except (OSError, UnicodeDecodeError):
                continue
            facts = FileFacts(
                src=src,
                tree=None,
                symbols=[(str(s["name"]), str(s["kind"]),
                          int(s["line"]), int(s["end"]))
                         for s in entry.get("symbols", [])],
                locales={(int(e["line"]), str(e["name"])): set(map(str, e.get("names", [])))
                         for e in entry.get("locales", [])},
                alias={str(k): str(v) for k, v in entry.get("alias", {}).items()},
                branches={int(e["line"]): str(e["mark"])
                          for e in entry.get("branches", [])},
                ref_sites=[(int(e["line"]), str(e["name"]),
                            float(e.get("fuerza", 1.0)), bool(e.get("lexico", True)))
                           for e in entry.get("ref_sites", [])],
                decorators={(int(e["line"]), str(e["name"])): [str(d) for d in e.get("decorators", [])]
                            for e in entry.get("decorators", [])},
            )
            # The binary only emits non-empty decorator entries; Python's
            # `_extract` emits one per def (empty most of the time), and
            # `_resolve` seeds `root_module` from exactly those. Without the
            # empty ones a root dir would seed nothing — same shape, no new logic.
            for name, _kind, line, _end in facts.symbols:
                facts.decorators.setdefault((line, name), [])
            facts_by_file[rel] = facts

            # compose — the same cheap dict filling `core._build` does; the ids
            # carry `rel`, which the facts do not know.
            self.sources[rel] = facts.src
            for name, kind, line, end in facts.symbols:
                s = Symbol(name, kind, rel, line, end)
                self.symbols[s.id] = s
                self.by_file[rel].append(s)
                self.by_name[name].append(s.id)
            for (line, name), bound in facts.locales.items():
                self._locales[f"{rel}:{line}:{name}"] = bound
            if facts.alias:
                self._alias[rel] = facts.alias
            for ln, mark in facts.branches.items():
                self.branches[f"{rel}:{ln}"] = mark

        for lst in self.by_file.values():
            lst.sort(key=lambda s: s.end - s.line)   # the tightest one first

        # step 2 — roots and name resolution: the ONLY cross-file work, reused
        # from the superclass untouched.
        for rel, facts in facts_by_file.items():
            self._resolve(rel, facts)
