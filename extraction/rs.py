# -----------------------------------------------------------------------------
# mcview/ — portable entropy module
# -----------------------------------------------------------------------------
"""Rust projects through the disposable extraction binary (D-14).

`RSProject` is the same contract as `core.Project` with the graph built from
Rust facts: it runs the `mcview-extract` binary once, adapts the JSON facts
(`relpath → FileFacts`, the `crates/facts` contract) into the structures the
superclass consumes (inventory, sources and views are reused from
`Project`; resolution is the superclass `_refer` narrowed for Rust — same
file first, then the file's `use`s, never a crate outside the caller
crate's `Cargo.toml` deps, the rest weak-only — kept here in the disposable
bridge so `core.py` stays untouched), and leaves the project ready for the
current views. No tree lives here (`tree` never crosses the border): the
binary already computed the fingerprints (T-RUST-04S) and the bridge only
transports them into `skeleton()`/`blocks()` — never any normalization here.

Binary resolution, in one place (nothing else looks for it):
`MCVIEW_RUST_EXTRACT` first; otherwise `target/release/mcview-extract`
under this mcview installation (the repo root above this file, so it works
from any cwd); otherwise `mcview-extract` on the `PATH`; otherwise the
`target/release/mcview-extract` walk up from the current directory (the
executing repo's tree). `RSProject` never invokes cargo and nothing compiles
on the hot path: without a binary the error names the exact build command
and every path it tried.

puente desechable (D-14); se retira en el corte a Rust.
"""
from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
from functools import lru_cache

from core import BUILTIN_METHODS, FileFacts, Project, Symbol

BIN_ENV = "MCVIEW_RUST_EXTRACT"
BUILD_CMD = "cargo build --release -p mcview-extract"

# A `use` statement, one per line start (`pub use` included). The body runs to
# `;` and may span lines (`use a::{B,\n C};`). Commented lines never match:
# after the indent they start with `/`, not with `pub`/`use`.
_USE_STMT = re.compile(r"(?m)^[ \t]*(?:pub(?:\s*\([^)]*\))?\s*)?use\s+([^;]+);")
_USE_ALIAS = re.compile(r"(\w+)\s+as\s+(\w+)")
_USE_IDENT = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
# Path keywords bind no name: `use super::x` imports `x`, not `super`.
_USE_SKIP = {"self", "super", "crate"}


def _parse_use_names(src: str) -> tuple[set[str], bool]:
    """Names a Rust file brings into scope with `use` + whether it has a glob.

    Both the introduced name and the path's own last segment count: the
    extractor collapses paths (`red::ayuda(... ahead)` → site `ayuda`), so a
    path call through a declared module and the `as` form (`use red::ayuda as
    auxilio` → sites `auxilio`, via alias) both have to match. A glob
    (`use foo::*;`) names nothing we can list, so it only raises the flag and
    the caller stays fail-open for that file.
    """
    names: set[str] = set()
    glob = False
    for m in _USE_STMT.finditer(src):
        stmt = m.group(1)
        if "*" in stmt:
            glob = True
        for orig, alias in _USE_ALIAS.findall(stmt):
            names.add(alias)
            names.add(orig)
        tmp = _USE_ALIAS.sub(" ", stmt).replace("{", " ").replace("}", " ")
        for part in tmp.split(","):
            segs = [s.strip() for s in part.split("::") if s.strip()]
            if segs and _USE_IDENT.fullmatch(segs[-1]) and segs[-1] not in _USE_SKIP:
                names.add(segs[-1])
    return names, glob


def _cargo_section_value(txt: str, section: str, key: str) -> str | None:
    """`name = "..."` under an exact `[section]` header (line-based, no TOML lib)."""
    in_sec = False
    for ln in txt.splitlines():
        s = ln.strip()
        if s.startswith("["):
            in_sec = (s == f"[{section}]")
            continue
        if in_sec:
            m = re.match(rf"^{re.escape(key)}\s*=\s*\"([^\"]+)\"\s*$", s)
            if m:
                return m.group(1)
    return None


def _cargo_dep_names(txt: str) -> set[str]:
    """Names under the exact `[dependencies]` header (as declared, no norm)."""
    out: set[str] = set()
    in_dep = False
    for ln in txt.splitlines():
        s = ln.strip()
        if s.startswith("["):
            in_dep = (s == "[dependencies]")
            continue
        if in_dep:
            m = re.match(r"^([A-Za-z0-9_-]+)\s*=", s)
            if m:
                out.add(m.group(1))
    return out


# T-RUST-10A (a): memo by route. `_resolve` asks `_rs_crate_dir` for every
# ref-site candidate and each unmemoized call re-stats `crates/` (1.45 s of
# the 5.4 s profile). Both helpers are pure functions of their key (the
# root, the relpaths and — for the deps check — the package maps frozen into
# tuples), so the cache cannot change a result; the parity lock lives in
# `selfcheck/check_rust_bridge.py`.
@lru_cache(maxsize=None)
def _rs_crate_dir_memo(root: str, rel: str) -> str | None:
    """Which `crates/<dir>` a file belongs to, or None outside the layout."""
    if rel.startswith("crates/"):
        if not os.path.isdir(os.path.join(root, "crates")):
            return None
        return rel.split("/")[1] if "/" in rel else None
    if os.path.basename(os.path.normpath(root)) == "crates":
        return rel.split("/")[0]
    return None


@lru_cache(maxsize=None)
def _rs_crate_ok_memo(
    root: str, rel: str, target_rel: str,
    pkgs: tuple[tuple[str, str], ...],
    deps: tuple[tuple[str, tuple[str, ...]], ...],
) -> bool:
    """True unless the target lives in a crate the caller never declared."""
    a = _rs_crate_dir_memo(root, rel)
    b = _rs_crate_dir_memo(root, target_rel)
    if a is None or b is None:
        return True
    if a == b:
        return True
    pkg_of = dict(pkgs)
    deps_of = {k: set(v) for k, v in deps}
    return pkg_of.get(b, b) in deps_of.get(a, set())


def _package_maps(root: str) -> tuple[dict[str, str], dict[str, set[str]]]:
    """({crate_dir: package}, {crate_dir: {dep packages}}) from the layout.

    Empty when root holds no `crates/` tree (a fixture): then nothing is
    limited and every check below fails open.
    """
    if os.path.isdir(os.path.join(root, "crates")):
        base = os.path.join(root, "crates")
    elif os.path.basename(os.path.normpath(root)) == "crates":
        base = root
    else:
        return {}, {}
    pkgs: dict[str, str] = {}
    deps: dict[str, set[str]] = {}
    for d in sorted(os.listdir(base)):
        toml = os.path.join(base, d, "Cargo.toml")
        if not os.path.isfile(toml):
            continue
        try:
            txt = open(toml, encoding="utf-8").read()
        except OSError:
            continue
        pkgs[d] = _cargo_section_value(txt, "package", "name") or d
        deps[d] = _cargo_dep_names(txt)
    return pkgs, deps


def _install_binary() -> str:
    """`target/release/mcview-extract` under this mcview installation.

    The repo root above this file — not the cwd — so resolving works from a
    foreign directory (T-RUST-04L, PO M-258). `rs.py` lives in
    `<instalación>/extraction/`, hence two `dirname`s.
    """
    return os.path.join(
        os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
        "target", "release", "mcview-extract",
    )


def resolve_binary() -> str:
    """Where the extractor lives, or a `RuntimeError` telling how to get it.

    Order: `MCVIEW_RUST_EXTRACT` when set (it must point at an existing
    file); otherwise the installation binary (vía (2)); otherwise
    `mcview-extract` on the `PATH`; otherwise the first
    `target/release/mcview-extract` found walking up from the current
    directory. The miss error carries the literal build command, the env
    override, and every path it tried — it is the whole diagnosis.
    """
    env = os.environ.get(BIN_ENV)
    if env:
        if os.path.isfile(env):
            return env
        raise RuntimeError(
            f"mcview: {BIN_ENV} apunta a {env}, que no existe. "
            f"Compila con `{BUILD_CMD}` o corrige la ruta."
        )
    tried: list[str] = []
    instal = _install_binary()
    tried.append(instal)
    if os.path.isfile(instal):
        return instal
    en_path = shutil.which("mcview-extract")
    if en_path is not None:
        tried.append(f"mcview-extract en PATH ({en_path})")
        return en_path
    tried.append("mcview-extract en PATH (no encontrado)")
    d = os.path.abspath(os.getcwd())
    while True:
        cand = os.path.join(d, "target", "release", "mcview-extract")
        tried.append(cand)
        if os.path.isfile(cand):
            return cand
        parent = os.path.dirname(d)
        if parent == d:
            break
        d = parent
    raise RuntimeError(
        "mcview: no hay binario de extracción Rust. "
        f"Compila con `{BUILD_CMD}` o apunta con {BIN_ENV}=<ruta-a-mcview-extract>. "
        f"Rutas probadas: {'; '.join(tried)}."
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
        self._rs_symmod: dict[str, str] = {}
        self._rs_sitepath: dict[str, list[str]] = {}
        # T-RUST-04S: the binary already computed the fingerprints; the
        # bridge only transports them (field mapping, never normalization):
        # skeleton per symbol id, blocks per symbol id.
        self._rs_skeleton: dict[str, str | None] = {}
        self._rs_blocks: dict[str, list[tuple[int, str, str]]] = {}
        for abs_p, rel in self._files():
            entry = facts_map.get(rel)
            if not isinstance(entry, dict):
                continue                    # the binary did not emit it: skip, fail-open
            try:
                src = open(abs_p, encoding="utf-8").read()
            except (OSError, UnicodeDecodeError):
                continue
            sym_entries = entry.get("symbols", [])
            facts = FileFacts(
                src=src,
                tree=None,
                symbols=[(str(s["name"]), str(s["kind"]),
                          int(s["line"]), int(s["end"]))
                         for s in sym_entries],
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

            # T-RUST-04Q: the binary carries the qualified routes; the bridge
            # only consumes them (parallel to the tuples above, never new
            # resolution): `module` per symbol, resolved `path` per site.
            symmods = [str(s.get("module", "")) for s in sym_entries]
            self._rs_sitepath[rel] = [str(e.get("path", ""))
                                      for e in entry.get("ref_sites", [])]
            # T-RUST-04S: same shape for the fingerprints (never computed
            # here): `skeleton` per function symbol (`None` without a body),
            # `(start, label, skeleton)` blocks per symbol id. Both keyed by
            # the symbol's `(line, name)`, like `decorators` — the binary
            # emits skeletons for functions only, so position zipping would
            # misalign on files with types.
            skel_by_key: dict[tuple[int, str], str | None] = {}
            for e in entry.get("skeletons", []):
                if not isinstance(e, dict):
                    continue
                raw = e.get("skeleton")
                skel_by_key[(int(e["line"]), str(e["name"]))] = \
                    raw if isinstance(raw, str) else None
            blocks_by_key: dict[tuple[int, str], list[tuple[int, str, str]]] = {}
            for b in entry.get("blocks", []):
                if not isinstance(b, dict):
                    continue
                blocks_by_key.setdefault(
                    (int(b["line"]), str(b["name"])), []).append(
                    (int(b["start"]), str(b["label"]), str(b["skeleton"])))
            # compose — the same cheap dict filling `core._build` does; the ids
            # carry `rel`, which the facts do not know.
            self.sources[rel] = facts.src
            for (name, kind, line, end), mod in zip(facts.symbols, symmods):
                s = Symbol(name, kind, rel, line, end)
                self.symbols[s.id] = s
                self.by_file[rel].append(s)
                self.by_name[name].append(s.id)
                if mod:
                    self._rs_symmod[s.id] = mod
                if (line, name) in skel_by_key:
                    self._rs_skeleton[s.id] = skel_by_key[(line, name)]
                if (line, name) in blocks_by_key:
                    self._rs_blocks[s.id] = blocks_by_key[(line, name)]
            for (line, name), bound in facts.locales.items():
                self._locales[f"{rel}:{line}:{name}"] = bound
            if facts.alias:
                self._alias[rel] = facts.alias
            for ln, mark in facts.branches.items():
                self.branches[f"{rel}:{ln}"] = mark

        for lst in self.by_file.values():
            lst.sort(key=lambda s: s.end - s.line)   # the tightest one first

        # step 2 — roots and name resolution: the ONLY cross-file work. The
        # loop calls this class's `_resolve` (Rust-scoped, below), never the
        # superclass's: same shape, crate/`use` limits added.
        self._rs_uses: dict[str, tuple[set[str], bool]] = {
            rel: _parse_use_names(self.sources[rel])
            for rel in facts_by_file if rel in self.sources
        }
        self._rs_pkgs, self._rs_deps = _package_maps(self.cfg.root)
        # Frozen once (T-RUST-10A (a)): the memo key for `_rs_crate_ok`.
        # Freezing per call would re-sort both maps at every ref site.
        self._rs_pkgs_key = tuple(sorted(self._rs_pkgs.items()))
        self._rs_deps_key = tuple(sorted(
            (k, tuple(sorted(v))) for k, v in self._rs_deps.items()
        ))
        for rel, facts in facts_by_file.items():
            self._resolve(rel, facts)

    def _rs_crate_dir(self, rel: str) -> str | None:
        """Which `crates/<dir>` a file belongs to, or None outside the layout."""
        return _rs_crate_dir_memo(self.cfg.root, rel)

    def _rs_crate_ok(self, rel: str, target_rel: str) -> bool:
        """True unless the target lives in a crate the caller never declared.

        Same crate always passes; a declared `[dependencies]` entry passes by
        package name; anything without crate info (fixture, std, generated)
        fails open. A crate the caller's `Cargo.toml` does not list never
        passes — not even as weak evidence.
        """
        pkgs = getattr(self, "_rs_pkgs_key", None)
        if pkgs is None:
            pkgs = tuple(sorted(getattr(self, "_rs_pkgs", {}).items()))
        deps = getattr(self, "_rs_deps_key", None)
        if deps is None:
            deps = tuple(sorted(
                (k, tuple(sorted(v)))
                for k, v in getattr(self, "_rs_deps", {}).items()
            ))
        return _rs_crate_ok_memo(self.cfg.root, rel, target_rel, pkgs, deps)

    def _resolve(self, rel: str, facts: FileFacts):
        """Roots (same block as the superclass) + Rust-scoped references.

        An unqualified call resolves first to the same file, then to what the
        file's `use`s name, never to a crate outside the caller crate's
        `Cargo.toml` deps; what is left over counts as weak (`ambiguous
        name`) evidence, never as a firm edge. The override lives here, in
        the disposable bridge: `core.py` is untouched.
        """
        is_root_module = self.cfg.is_root_dir(rel)
        index = {s.name: s.id for s in self.by_file[rel]}

        for (line, name), decs in facts.decorators.items():
            reason = None
            for d in decs:
                reason = self.cfg.root_reason(d)
                if reason:
                    break
            if reason is None and is_root_module:
                reason = "root_module"
            if reason is None and "test" in decs and name in index:
                # T-RUST-04Q: the binary marks `#[test]`/`#[cfg(test)]` code
                # (T2); test code is an entrance, product only under product
                # dirs — the `root_module` rule, not a new reason.
                reason = "root_module"
            if reason and name in index:
                self.roots.add(index[name])
                self.reasons[reason] += 1
                self.roots_by_reason[reason].add(index[name])
                if reason != "root_module" or self.cfg.is_product_dir(rel):
                    self.product_roots.add(index[name])

        uses, glob = self._rs_uses.get(rel, (set(), False))
        paths = self._rs_sitepath.get(rel, [])
        for i, (line, name, fuerza, lexico) in enumerate(facts.ref_sites):
            path = paths[i] if i < len(paths) else ""
            self._refer_rust(rel, line, name, fuerza, lexico, uses, glob, path)

    def _refer_rust(self, rel: str, line: int, name: str, fuerza: float = 1.0,
                    lexico: bool = True, uses: set[str] = frozenset(),  # type: ignore[assignment]
                    has_glob: bool = False, path: str = ""):
        """One site, Rust-scoped. Mirrors the superclass `_refer` step by step;
        only the candidate set changes (same file → `use`s → weak-only).

        T-RUST-04Q: when the binary resolved the site's qualified `path`,
        the candidates narrow to the symbols that path names (module +
        name); a single hit is the referent the path pinpoints — a firm
        edge, still gated by the caller crate's `Cargo.toml` deps (never a
        crate the caller never declared, not even weakly). An empty or
        unmatched path keeps the old behaviour untouched (fail-open).
        """
        targets = self.by_name.get(name)
        if not targets:
            real = self._alias.get(rel, {}).get(name)
            targets = self.by_name.get(real) if real else None
            key = real or name
        else:
            key = name
        if not targets:
            return                       # external symbol (stdlib, dependency)
        qhits: list[str] = []
        qname = name
        if path:
            parts = path.split("::")
            qmods, qname = parts[:-1], parts[-1]
            for t in targets:
                mod = self._rs_symmod.get(t, "")
                tmods = mod.split("::") if mod else []
                if tmods == qmods and self.symbols[t].name == qname:
                    qhits.append(t)
        source = self._owner(rel, line)
        if qhits and qname == name and "::" in path:
            # A module-absolute path (the binary already resolved
            # `super::`/`self::`/`crate::`): no local shadows it. A bare or
            # `use`-imported name keeps the lexical check below.
            pass
        elif lexico and source and name in self._locales.get(source, ()):
            return
        allowed = [t for t in (qhits or targets)
                   if self._rs_crate_ok(rel, self.symbols[t].file)]
        if not allowed:
            return                       # a crate the caller never declared
        same = [t for t in allowed if self.symbols[t].file == rel]
        if same:
            chosen, weak_only = same, False
        elif qhits and len(qhits) == 1:
            chosen, weak_only = qhits, False
        elif key in uses or has_glob:
            chosen, weak_only = allowed, False
        else:
            # Ambiguous name: it still counts (fail-open), but weakly — it
            # never becomes a firm edge, so `orient` lists it as ambiguous,
            # never as a dependency.
            chosen, weak_only = allowed, True
        unambiguous = len(chosen) == 1 and not weak_only
        if source:
            self.edges[source].update(chosen)
            cuota = fuerza / len(chosen)
            for t in chosen:
                self.weights[(source, t)] += cuota
            metodo_nativo = not lexico and name in BUILTIN_METHODS
            if unambiguous and not metodo_nativo:
                self.strong_edges[source].update(chosen)
                self.call_order[source].append((line, next(iter(chosen))))
        else:
            # module-level code: it EXECUTES on import
            self.module_refs[rel].update(chosen)
            cuota = fuerza / len(chosen)
            for t in chosen:
                self.weights[(rel, t)] += cuota
            if unambiguous:
                self.strong_module_refs[rel].update(chosen)

    # -- huellas estructurales (T-RUST-04S) ---------------------------------
    @staticmethod
    def _piezas(esq: str) -> int:
        """Top-level statements in a transported skeleton: the binary joins
        one shape per statement with `|`, so pieces = separators + 1."""
        return esq.count("|") + 1 if esq else 0

    def skeleton(self, s, min_statements: int) -> str | None:
        """The transported fingerprint, `None` under the minimum — the same
        rule as the Python/TS rows, with the count read off the transport."""
        esq = self._rs_skeleton.get(getattr(s, "id", ""))
        if not esq or self._piezas(esq) < min_statements:
            return None
        return esq

    def blocks(self, s, min_statements: int) -> list[tuple[int, str, str]]:
        """The transported nested blocks under the minimum, in walk order."""
        return [(line, label, esq)
                for line, label, esq in self._rs_blocks.get(getattr(s, "id", ""), [])
                if esq and self._piezas(esq) >= min_statements]
