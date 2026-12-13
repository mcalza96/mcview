# -----------------------------------------------------------------------------
# mcview/ — portable entropy module
# -----------------------------------------------------------------------------
"""`--init`: derive a starter `mcview.toml` from what the project already declares.

Declaring the roots is half the work and it is the only mandatory part — without them,
reachability declares the entire project dead. But that does not mean it has to be done from
memory: **the project already says how it starts**, in `[project.scripts]`, in the Dockerfile's
`CMD`, in the decorators that register into a dispatch dict, in the single `uvicorn.run`.

Until now that procedure lived in a skill — which is to say, in a prompt somebody had to read,
remember and not get wrong. This module moves it into the tool. It is the same trade the whole
project is built on: given two designs, the one that moves a guarantee out of the prompt and
into the construction wins.

IT PROPOSES, IT DOES NOT RULE — and the output says so line by line.

Every root it writes carries **where it came from**, as a comment, because a config whose roots
came out of `[project.scripts]` can be audited and one that came out of a heuristic cannot. Six
months from now that comment is the difference between knowing why a directory is declared and
guessing.

THE EXPENSIVE MISTAKE IS DECLARING DIRECTORIES, so this prefers real roots and only falls back
to `dirs` when it found nothing else — loudly. Measured on a 448-file project: declaring
directories gave 649 roots and the flow stopped saying anything; declaring what actually starts
—eight files— and it began to answer. A `--init` that quietly emitted `dirs = ["src/"]` would
produce a config that runs, reports numbers, and measures nothing.

WHAT IT DOES NOT DO. It does not name the lines of work (`[modules]`), and it does not name the
surfaces. Those are statements about what the project *is*, not about how it starts.

It does PROPOSE the surface candidates, commented out, because the two halves of that question
are not equally hard: which files declare routes is in the AST, and which of them is "the web
app" against "the Telegram webhook" is a statement about the product. Emitting the first as a
commented block turns naming them into a decision somebody makes rather than a section nobody
knew existed. The header is commented too — an empty `[surfaces]` would be a DECLARATION that
this project has no doors, and the tool would believe it.
"""
from __future__ import annotations

import ast
import os
import re
import sys

from config import DEFAULT_IGNORED
from core import _decorator_name

if sys.version_info >= (3, 11):
    import tomllib
else:  # pragma: no cover — mismo amparo que `config.py` bajo el piso 3.11
    import tomli as tomllib

# Decorators that wrap a function without REGISTERING it anywhere. A registry decorator makes
# its target reachable by name; these only change how it is called. Treating them as roots
# would mark half the codebase as an entry point.
NOT_A_ROOT = frozenset({
    "property", "staticmethod", "classmethod", "abstractmethod", "cached_property",
    "dataclass", "wraps", "lru_cache", "cache", "override", "overload", "contextmanager",
    "asynccontextmanager", "singledispatch", "total_ordering", "final", "runtime_checkable",
    # Test registries ARE registries, but their targets are tests: they belong in `dirs`, not
    # in `[roots] decorators`, or the census counts the suite as product.
    "fixture", "pytest.fixture", "parametrize", "pytest.mark.parametrize",
})

# Names that look like an HTTP verb on a router/app object: `@router.get(...)`.
HTTP_METHODS = frozenset({
    "get", "post", "put", "patch", "delete", "head", "options", "trace",
    "route", "api_route", "websocket", "add_api_route",
})

TEST_DIRS = ("tests", "test", "__tests__", "spec", "specs", "e2e")
AUX_DIRS = ("scripts", "tools", "bench", "benchmarks", "eval", "evals", "examples")
SRC_DIRS = ("src", "app", "lib", "source")


def _walk(root: str):
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames
                       if d not in DEFAULT_IGNORED and not d.startswith(".")]
        yield dirpath, filenames


def _is_aux(rel: str) -> bool:
    """A path belonging to the suite, to tooling, or to a scratch pad.

    They are not product: their entrypoints do not start the system and their decorators
    register tests. They still become `dirs` —otherwise everything only they touch comes out
    dead— but never `product_dirs`, and never a root reason.
    """
    parts = rel.replace(os.sep, "/").split("/")
    return any(p in TEST_DIRS or p in AUX_DIRS or p.startswith("scratch") for p in parts)


def _read(path: str) -> str:
    try:
        return open(path, encoding="utf-8").read()
    except (OSError, UnicodeDecodeError):
        return ""


def detect(root: str) -> dict:
    """Everything the project already says about how it starts.

    Returns findings with PROVENANCE attached — each one carries the file that stated it, so
    `render` can write the comment. A finding without its source is a heuristic wearing the
    costume of a declaration.
    """
    py: list[str] = []
    ts: list[str] = []
    rs: list[str] = []
    has_cargo = os.path.isfile(os.path.join(root, "Cargo.toml"))
    for dirpath, filenames in _walk(root):
        for f in filenames:
            p = os.path.join(dirpath, f)
            if f.endswith(".py"):
                py.append(p)
            elif f.endswith((".ts", ".tsx")):
                ts.append(p)
            elif f.endswith(".rs"):
                rs.append(p)
            elif f == "Cargo.toml":
                has_cargo = True

    out: dict = {
        "language": "typescript" if len(ts) > len(py) else "python",
        "n_py": len(py), "n_ts": len(ts), "n_rs": len(rs),
        "decorators": [], "maybe_decorators": [], "route_methods": [], "route_objects": [],
        "maybe_route_objects": [],
        "entrypoints": [], "test_dirs": [], "aux_dirs": [], "scratch_dirs": [],
        "src_root": ".",
        "notes": [],
    }

    # -- where the source lives -------------------------------------------------
    # Only if it is a REAL container: a `src/` holding two files while the root holds two
    # hundred is not the source root, and getting this wrong scopes every later number.
    files = py or ts
    for cand in SRC_DIRS:
        d = os.path.join(root, cand)
        if not os.path.isdir(d):
            continue
        inside = sum(1 for f in files if f.startswith(d + os.sep))
        if inside >= max(3, len(files) * 0.5):
            out["src_root"] = cand
            out["notes"].append(f"`{cand}/` holds {inside} of {len(files)} source files")
            break

    # -- the directories that exist ---------------------------------------------
    base = os.path.join(root, out["src_root"]) if out["src_root"] != "." else root
    for dirpath, _ in _walk(root):
        name = os.path.basename(dirpath)
        rel = os.path.relpath(dirpath, base)
        if rel.startswith(".."):
            rel = os.path.relpath(dirpath, root)
        if name.startswith("scratch") and rel not in out["scratch_dirs"]:
            out["scratch_dirs"].append(rel)
        elif name in TEST_DIRS and rel not in out["test_dirs"]:
            out["test_dirs"].append(rel)
        elif name in AUX_DIRS and rel not in out["aux_dirs"]:
            out["aux_dirs"].append(rel)

    # A Rust workspace declares itself: a `Cargo.toml` in the tree plus more
    # `.rs` than `.py` and than `.ts`. Either signal alone is not enough — a
    # Python repo vendoring one Rust tool is still Python, and a stray
    # `Cargo.toml` with no Rust sources proposes nothing.
    if has_cargo and rs and len(rs) > len(py) and len(rs) > len(ts):
        out["language"] = "rust"

    if out["language"] == "rust":
        _detect_rs(root, out)
        return out
    if out["language"] == "typescript":
        _detect_ts(root, out)
        return out
    _detect_py(root, py, out)
    return out


def _rust_crates(root: str) -> list[str]:
    """Member crate dirs (repo-relative, `""` = the root crate itself), sorted.

    The root manifest names them: `[workspace] members` (globs) minus
    `exclude`, plus the root itself when it carries `[package]` (a lone crate,
    or a workspace root that is also a package). Without a root manifest each
    `Cargo.toml` found in the tree is its own crate, outermost only, so a
    vendored crate nested inside another does not count twice. Fail-open: an
    unreadable manifest means no crates, never an exception.
    """
    import glob as _glob

    try:
        with open(os.path.join(root, "Cargo.toml"), "rb") as fh:
            top = tomllib.load(fh)
    except (OSError, ValueError):
        top = {}
    if not isinstance(top, dict):
        top = {}
    ws = top.get("workspace", {})
    if not isinstance(ws, dict):
        ws = {}

    if os.path.isfile(os.path.join(root, "Cargo.toml")):
        excluded: set[str] = set()
        for g in ws.get("exclude") or []:
            for hit in _glob.glob(os.path.join(root, g)):
                if os.path.isdir(hit):
                    excluded.add(os.path.relpath(hit, root))
        crates: list[str] = []
        if isinstance(top.get("package"), dict):
            crates.append("")
        for g in ws.get("members") or ws.get("default-members") or []:
            for hit in sorted(_glob.glob(os.path.join(root, g))):
                if os.path.isdir(hit) and os.path.isfile(os.path.join(hit, "Cargo.toml")):
                    rel = os.path.relpath(hit, root)
                    if rel not in excluded and rel not in crates:
                        crates.append(rel)
        # Members are authoritative: a root that is also a package coexists
        # with them (path deps), so no nesting filter applies here.
        return sorted(crates)

    # No root manifest: every `Cargo.toml` in the tree is a crate candidate.
    found: list[str] = []
    for dirpath, filenames in _walk(root):
        if "Cargo.toml" in filenames:
            rel = os.path.relpath(dirpath, root)
            found.append("" if rel == "." else rel)
    crates = [d for d in sorted(found) if _has_package(os.path.join(root, d))]
    return _outermost(crates)


def _outermost(crates: list[str]) -> list[str]:
    """Drop crate dirs nested inside another crate dir. Sorted, deduplicated.

    Only for the no-root-manifest fallback, where nesting means vendoring.
    (The workspace path never filters: members are authoritative.)
    """
    out: list[str] = []
    for d in sorted(set(crates)):
        if not any(d == o or d.startswith(o + os.sep) for o in out):
            out = [o for o in out if not (o == d or o.startswith(d + os.sep))]
            out.append(d)
    return sorted(out)


def _has_package(crate_dir: str) -> bool:
    try:
        with open(os.path.join(crate_dir, "Cargo.toml"), "rb") as fh:
            d = tomllib.load(fh)
    except (OSError, ValueError):
        return False
    return isinstance(d, dict) and isinstance(d.get("package"), dict)


def _bin_targets(manifest: str) -> list[tuple[str, str | None]]:
    """`[[bin]]` targets of one crate manifest: (name, declared path or None)."""
    try:
        with open(manifest, "rb") as fh:
            d = tomllib.load(fh)
    except (OSError, ValueError):
        return []
    bins = d.get("bin", []) if isinstance(d, dict) else []
    if isinstance(bins, dict):
        bins = [bins]
    out: list[tuple[str, str | None]] = []
    for b in bins:
        if not isinstance(b, dict) or not b.get("name"):
            continue
        out.append((b["name"], b.get("path")))
    return out


def _path_dep_dirs(root: str, manifest: str, crate_dir: str) -> list[str]:
    """Repo-relative dirs this crate references via `path` dependencies.

    Any TOML table with a `path` key pointing at a directory counts: normal,
    dev and build deps (and target-specific ones) all make the target an
    internal crate. `[bin]`/`[lib]` `path`s point at files, never dirs, so
    the `isdir` filter drops them without special cases. Fail-open, like
    every other manifest read here.
    """
    try:
        with open(os.path.join(root, manifest), "rb") as fh:
            d = tomllib.load(fh)
    except (OSError, ValueError):
        return []
    out: list[str] = []

    def visit(node) -> None:
        if isinstance(node, dict):
            for k, v in node.items():
                if k == "path" and isinstance(v, str):
                    rel = os.path.normpath(os.path.join(crate_dir, v))
                    if os.path.isdir(os.path.join(root, rel)):
                        out.append(rel)
                else:
                    visit(v)
        elif isinstance(node, list):
            for v in node:
                visit(v)

    visit(d)
    return out


def _detect_rs(root: str, out: dict) -> None:
    """Real entry points of a Rust workspace (T2): each member crate's
    `[[bin]]` (declared path), `src/main.rs` and `src/bin/*.rs`, plus the
    `tests/` dirs from the generic pass and each crate's `examples/` and
    `benches/` dirs. `product_dirs` is binary mains only.

    A `pub` item of an internal lib is not a root: it is reached from the
    binaries (path-dependency closure from the crates with bins). Only a
    library crate nothing reaches — a published lib without binaries — falls
    back to its `src/lib.rs`.
    """
    crates = _rust_crates(root)
    manifests = {m: ("Cargo.toml" if not m else m + "/Cargo.toml") for m in crates}

    bins: list[tuple[str, str]] = []
    seen_bins: set[str] = set()
    crate_has_bin: set[str] = set()

    def add_bin(crate: str, rel: str, why: str) -> None:
        if rel not in seen_bins:
            seen_bins.add(rel)
            bins.append((rel, why))
        crate_has_bin.add(crate)

    for m in crates:
        manifest = manifests[m]
        for name, path in _bin_targets(os.path.join(root, manifest)):
            if not path:
                continue
            rel = os.path.normpath(os.path.join(m, path))
            if os.path.isfile(os.path.join(root, rel)):
                add_bin(m, rel, f"[[bin]] {name} in {manifest}")
        main_rs = os.path.normpath(os.path.join(m, "src", "main.rs"))
        if os.path.isfile(os.path.join(root, main_rs)):
            add_bin(m, main_rs, f"src/main.rs in {manifest}")
        bin_dir = os.path.join(root, m, "src", "bin")
        if os.path.isdir(bin_dir):
            for f in sorted(os.listdir(bin_dir)):
                if not f.endswith(".rs"):
                    continue
                rel = os.path.normpath(os.path.join(m, "src", "bin", f))
                if os.path.isfile(os.path.join(root, rel)):
                    add_bin(m, rel, f"src/bin/{f} in {manifest}")

    # Internal vs published lib: path-dependency closure from the bin crates.
    def owner(rel: str) -> str | None:
        """Deepest member crate containing `rel` (repo-relative)."""
        best: str | None = None
        for m in crates:
            if rel == m or (m and rel.startswith(m + os.sep)):
                if best is None or len(m) > len(best):
                    best = m
        return best

    edges: dict[str, set[str]] = {m: set() for m in crates}
    for m in crates:
        for dep in _path_dep_dirs(root, manifests[m], m):
            o = owner(dep)
            if o is not None and o != m:
                edges[m].add(o)
    reached: set[str] = set(crate_has_bin)
    stack = list(crate_has_bin)
    while stack:
        a = stack.pop()
        for b in edges[a]:
            if b not in reached:
                reached.add(b)
                stack.append(b)

    libs: list[tuple[str, str]] = []
    for m in sorted(crates):
        if m in reached:
            continue
        lib_rs = os.path.normpath(os.path.join(m, "src", "lib.rs"))
        if os.path.isfile(os.path.join(root, lib_rs)):
            libs.append((lib_rs, f"src/lib.rs in {manifests[m]} (no bins reach it)"))

    extra: list[tuple[str, str]] = []
    for m in crates:
        for d in ("examples", "benches"):
            rel = os.path.normpath(os.path.join(m, d))
            if os.path.isdir(os.path.join(root, rel)):
                extra.append((rel + "/", f"{d}/ in {manifests[m]}"))

    out["rust_crates"] = list(crates)
    out["rust_bins"] = bins
    out["rust_libs"] = libs
    out["rust_extra_dirs"] = extra
    out["notes"].append(
        f"Cargo workspace: {len(crates)} crate(s), {len(bins)} bin(s), "
        f"{out['n_rs']} .rs files")


def has_real_root(findings: dict) -> bool:
    """True when `detect` found a real entrance, so `render` does not fall
    back to whole directories. ONE definition, shared by the fallback in
    `render`, the `--init` summary and the MCP caveat: each copy that
    forgot a finder (the summary forgot `rust_bins`) told a project with
    real roots that nothing real was found."""
    return bool(findings.get("decorators") or findings.get("route_methods")
                or findings.get("entrypoints") or findings.get("convention_roots")
                or findings.get("rust_bins") or findings.get("rust_libs"))


def rust_root_counts(findings: dict) -> dict:
    """Declared Rust roots split product vs test (M-441).

    Product = everything declared that is NOT a test: binary mains,
    a published lib's `lib.rs`, and the `examples/`/`benches/` dirs.
    Test = the `tests/` dirs. Counts are of DECLARED entries (files and
    dirs in `dirs`), not of the symbols they expand to once extracted;
    that expansion is a measurement over the built project, not a
    property `detect` can know without running the extractor.
    """
    bins = findings.get("rust_bins") or []
    libs = findings.get("rust_libs") or []
    extra = findings.get("rust_extra_dirs") or []
    tests = findings.get("test_dirs") or []
    return {
        "crates": len(findings.get("rust_crates") or []),
        "bins": len(bins),
        "libs": len(libs),
        "extra_dirs": len(extra),
        "tests": len(tests),
        "product": len(bins) + len(libs) + len(extra),
        "test": len(tests),
    }


def _detect_py(root: str, py: list[str], out: dict) -> None:
    """Registration decorators and entrypoints, from the AST and from what declares startup."""
    from collections import Counter, defaultdict

    bare: Counter = Counter()
    where: defaultdict = defaultdict(set)
    objs: Counter = Counter()
    methods: Counter = Counter()
    proto: Counter = Counter()
    puertas: Counter = Counter()

    for p in py:
        rel = os.path.relpath(p, root)
        if _is_aux(rel):
            continue                      # a decorator used only by the suite registers tests
        try:
            tree = ast.parse(_read(p))
        except (SyntaxError, ValueError):
            continue
        # MODULE LEVEL ONLY, and this is the discriminator that matters — not a denylist.
        # A registry decorator makes a module-level function reachable by name from a dispatch
        # dict; `@field_validator` decorates a METHOD and registers it on its own class, which
        # is scoped and reaches nothing. Measured here: scanning every node made
        # `field_validator` and `model_validator` (20 uses) look like registries, and declaring
        # them as roots would have marked every Pydantic model method as an entry point —
        # reachability stops discriminating, which is the same failure as declaring whole
        # directories in a different costume.
        for n in tree.body:
            if not isinstance(n, (ast.FunctionDef, ast.AsyncFunctionDef)):
                continue
            for d in n.decorator_list:
                name = _decorator_name(d)
                if not name or name.split(".")[-1] in NOT_A_ROOT or name in NOT_A_ROOT:
                    continue
                if "." in name:
                    obj, _, meth = name.rpartition(".")
                    if meth in HTTP_METHODS:
                        objs[obj] += 1
                        methods[meth] += 1
                        # The FILE, not just the verb. A surface is a door, and a door is a
                        # file — without this the candidates for `[surfaces]` could not be
                        # proposed at all, which is why that section used to be listed as
                        # "nothing in the file system knows them".
                        puertas[rel] += 1
                    else:
                        # `@mcp_server.call_tool()` — the object is a registry but the method
                        # is not an HTTP verb: it is a PROTOCOL handler, which `config
                        # .root_reason` already knows how to classify once the object is
                        # declared. It is reported and not declared, because "an object with a
                        # decorator method" also describes `@app.middleware` and a dozen
                        # things that are not roots.
                        proto[obj] += 1
                    continue
                bare[name] += 1
                where[name].add(rel)

    # A REGISTRY is used across many files; a local helper decorator is used in one. The
    # threshold is on FILES and not on uses, because a decorator applied 40 times inside one
    # module is that module's plumbing, not the framework's registry.
    for name, n in bare.most_common():
        row = (name, n, len(where[name]), sorted(where[name])[0])
        if len(where[name]) >= 2:
            out["decorators"].append(row)
        else:
            # One file is not enough evidence to DECLARE a registry — but it is enough to say
            # it exists. Measured here: `mcp_prompt` and `mcp_resource` are real registries
            # used in exactly one file each, and a threshold that hides them silently is the
            # same class of error as one that declares a validator. They go out as candidates.
            out["maybe_decorators"].append(row)
    out["door_candidates"] = [(f, n) for f, n in puertas.most_common() if not _is_aux(f)]
    out["route_methods"] = [m for m, _ in methods.most_common()]
    out["route_objects"] = [o for o, _ in objs.most_common()]
    out["maybe_route_objects"] = [(o, n) for o, n in proto.most_common()
                                  if o not in objs and n >= 2]

    # -- what actually starts a process -----------------------------------------
    seen: set[str] = set()

    def add(rel: str, why: str) -> None:
        if rel not in seen:
            seen.add(rel)
            out["entrypoints"].append((rel, why))

    pyproject = os.path.join(root, "pyproject.toml")
    if os.path.exists(pyproject):
        src = _read(pyproject)
        block = re.search(r"\[project\.scripts\](.*?)(\n\[|\Z)", src, re.S)
        if block:
            for target in re.findall(r'=\s*"([\w.]+):', block.group(1)):
                rel = target.replace(".", os.sep) + ".py"
                if os.path.exists(os.path.join(root, rel)):
                    add(rel, "declared in [project.scripts]")

    for name in ("Dockerfile", "Procfile", "docker-compose.yml", "docker-compose.yaml"):
        p = os.path.join(root, name)
        if not os.path.exists(p):
            continue
        for m in re.finditer(r"([\w/]+\.py)", _read(p)):
            rel = m.group(1)
            if os.path.exists(os.path.join(root, rel)):
                add(rel, f"runs in {name}")

    for p in py:
        rel = os.path.relpath(p, root)
        # An `if __name__ == "__main__"` inside a test or a scratch file is not a process
        # entrypoint. Measured on a real backend: 158 files matched and 155 were tests,
        # scratch and scripts. Emitting all of them is the "649 roots" failure again — when
        # everything is an entrance, "how do you get in" has no answer.
        if _is_aux(rel):
            continue
        src = _read(p)
        if "uvicorn.run(" in src or re.search(r"\.run_forever\(|\.serve_forever\(", src):
            add(rel, "starts a server (uvicorn.run / serve_forever)")
        elif '__name__ == "__main__"' in src or "__name__ == '__main__'" in src:
            add(rel, "has an `if __name__ == \"__main__\"` block")


def _detect_ts(root: str, out: dict) -> None:
    """In a filesystem-routed framework the roots are free: the framework loads by FILE NAME.

    There is nothing to hunt here — no decorator escapes, unlike a Python backend where one
    did and only turned up with a runtime probe.
    """
    conv = []
    for dirpath, filenames in _walk(root):
        for f in filenames:
            if f in ("route.ts", "route.tsx", "page.tsx", "layout.tsx", "middleware.ts"):
                conv.append(os.path.relpath(os.path.join(dirpath, f), root))
    if conv:
        out["convention_roots"] = conv
        # In a filesystem-routed framework the doors are literally the file names, so the
        # surface candidates come for free — no counting of decorators needed.
        out["door_candidates"] = [(f, 1) for f in conv
                                  if os.path.basename(f) in ("page.tsx", "route.ts", "route.tsx")]
        out["notes"].append(
            f"{len(conv)} files loaded by framework convention (route/page/layout) — those "
            f"are the roots, and `ts.py` already declares them: nothing to write here")
    pkg = os.path.join(root, "package.json")
    if os.path.exists(pkg):
        for m in re.finditer(r'"(?:main|module|bin)"\s*:\s*"([^"]+)"', _read(pkg)):
            out["entrypoints"].append((m.group(1), "declared in package.json"))


# ---------------------------------------------------------------------- render
def render(root: str, findings: dict) -> str:
    """The `.toml`, with the provenance of every root written next to it."""
    name = os.path.basename(os.path.abspath(root)) or "project"

    # ONE PATH SPACE, and it is the config's. `[project] root = "src"` means every path in the
    # file is relative to `src/`, so writing `src/app/page.tsx` names something that does not
    # exist and matches nothing. It was mixed: the test and auxiliary directories were already
    # computed against `src`, while the entry points, the door candidates and the `dirs`
    # fallback carried the repo-relative prefix. Two visible consequences, both found by an
    # agent meeting a project for the first time: `root = "src"` next to `dirs = ["src/"]`, a
    # root declaration matching zero files; and a `[surfaces]` block that crashed when
    # uncommented exactly as the skill says to.
    src_root = findings.get("src_root", ".")
    pref = "" if src_root == "." else src_root.rstrip("/") + "/"

    def in_config(rel: str) -> str:
        return rel[len(pref):] if pref and rel.startswith(pref) else rel

    def door_label(rel: str) -> str:
        """A name for a door, from its ROUTE and not from its file name.

        In a filesystem-routed framework every door is called `page.tsx`, so the basename gave
        thirty candidates all named `page` — duplicate keys, and a block that cannot be
        uncommented as it stands.
        """
        parts = [x for x in os.path.dirname(in_config(rel)).split("/")
                 if x and not (x.startswith("(") and x.endswith(")"))]
        parts = [x for x in parts if x not in ("app", "src", "pages")]
        return "-".join(parts) or "root"
    L = [
        "# Generated by `mcview --init`. It is a PROPOSAL, not a verdict — review it.",
        "#",
        "# Every root below says where it came from. That comment is the point: a config whose",
        "# roots came out of `[project.scripts]` can be audited; one that came out of somebody's",
        "# judgement cannot, and in six months nobody knows whether a line is there for a reason.",
        "#",
        "# Before believing any number this produces, run the four checks in the `mcview-install`",
        "# skill — above all the first: if the root count approaches the file count, the roots",
        "# are wrong and every later measurement is noise wearing the shape of data.",
        "",
        "[project]",
        f'name = "{name}"',
        f'root = "{findings["src_root"]}"',
    ]
    if findings["language"] != "python":
        L.append(f'language = "{findings["language"]}"')
    for n in findings["notes"]:
        L.append(f"# {n}")

    L += ["", "[roots]"]

    if findings["decorators"]:
        L.append("# Decorators that REGISTER into a dispatch dict: their target is reachable by")
        L.append("# name and no call graph edge points at it. Each one below is used across")
        L.append("# several files, which is what tells a registry from a local helper.")
        for dec, uses, nfiles, example in findings["decorators"][:8]:
            L.append(f"#   {dec}: {uses} uses in {nfiles} files (e.g. {example})")
        names = ", ".join(f'"{d[0]}"' for d in findings["decorators"][:8])
        L.append(f"decorators = [{names}]")

    if findings["route_methods"]:
        L.append("# HTTP routes: `@<object>.<method>(...)`. The framework calls these; nothing")
        L.append("# in the code does.")
        L.append("route_methods = [" + ", ".join(f'"{m}"' for m in findings["route_methods"]) + "]")
        L.append("route_objects = [" + ", ".join(f'"{o}"' for o in findings["route_objects"][:6]) + "]")

    for dec, uses, nfiles, example in findings.get("maybe_decorators", [])[:6]:
        L.append(f"#   candidate — `{dec}`: {uses} uses but only in {nfiles} file "
                 f"({example}). One file is not enough to declare a registry; look at it.")
    for obj, n in findings.get("maybe_route_objects", [])[:4]:
        L.append(f"#   candidate — `{obj}` is decorated on with a NON-http method {n} times: "
                 f"if it registers protocol handlers, add it to route_objects.")

    if findings["entrypoints"]:
        L.append("# Processes that actually start. These are files, not directories — which is")
        L.append("# what keeps reachability able to discriminate.")
        for rel, why in findings["entrypoints"][:10]:
            L.append(f"#   {in_config(rel)} — {why}")

    if findings.get("rust_bins"):
        L.append("# Rust binaries that start a process: each workspace member's [[bin]]")
        L.append("# (declared path), src/main.rs or src/bin/*.rs. Files, not directories — the same rule.")
        for rel, why in findings["rust_bins"]:
            L.append(f"#   {in_config(rel)} — {why}")

    if findings.get("rust_libs"):
        L.append("# A library crate no binary reaches: its `src/lib.rs` is the entrance")
        L.append("# (a published lib without binaries — an internal lib is reached from")
        L.append("# the bins and needs no root).")
        for rel, why in findings["rust_libs"]:
            L.append(f"#   {in_config(rel)} — {why}")

    # THE ENTRYPOINT FILES, not their parent directory. `dirs` matches by prefix, so a file
    # path works — and that difference is the whole point. Deriving the parent looked tidier
    # and produced `dirs = ["src/"]` on a flat project, which makes EVERY module in the source
    # root a root: measured on a 3-symbol fixture, dead code came out ALIVE_PRODUCT. It is the
    # exact mistake this module's own header warns about, committed by this module.
    dirs = [in_config(rel) for rel, _ in findings["entrypoints"][:10]]
    if findings.get("rust_bins"):
        # Bins first, then the generic pass appends the `tests/` dirs below —
        # so `product_dirs` (snapshotted next) is bins only, tests not product.
        dirs = [in_config(rel) for rel, _ in findings["rust_bins"]] + dirs
    product = list(dirs)
    if findings.get("rust_libs"):
        # A published lib without binaries: a root, but not product — only
        # binary mains are product.
        dirs = dirs + [in_config(rel) for rel, _ in findings["rust_libs"]]
    for t in findings["test_dirs"]:
        if t + "/" not in dirs:
            dirs.append(t + "/")          # tests are roots, but NOT product
    for d, _why in findings.get("rust_extra_dirs", []):
        # `examples/` and `benches/`: entrances like tests — roots, not product.
        if d not in dirs:
            dirs.append(d)

    if findings.get("convention_roots"):
        # A filesystem-routed framework HAS declared its roots — they are the file names, and
        # `ts.py` walks from them without any help from this file. Emitting the "nothing was
        # found" panic here was false, and the config it produced was worse than false: the
        # fallback declared the source directory, whose files become roots but not product,
        # so everything reachable came out off-product. Both sides of that were fixed; what
        # `dirs` adds here is the code the framework does NOT load by name.
        L += [
            "#",
            f"# {len(findings['convention_roots'])} files are loaded BY NAME by the framework",
            "#   (page/layout/route/middleware). They are roots and they are product, and they",
            "#   are found by convention — nothing to declare. `dirs` below is the rest of the",
            "#   source: it is a root so that what only it touches is not read as dead, and it",
            "#   is product so it is not read as tests.",
        ]
        dirs = ["./"]
        product = list(dirs)

    if not has_real_root(findings):
        L += [
            "#",
            "# ⚠ NOTHING REAL WAS FOUND: no registration decorators, no HTTP routes, no process",
            "#   entrypoint. Falling back to whole directories, which is the EXPENSIVE mistake —",
            "#   measured on a 448-file project it gave 649 roots and the flow stopped saying",
            "#   anything, because when everything is an entrance there is no 'how do you get in'.",
            "#   Find what really starts this project and replace this line. See `mcview-install`.",
        ]
        dirs = ["./"]
        product = list(dirs)

    if dirs:
        L.append("dirs = [" + ", ".join(f'"{d}"' for d in dirs) + "]")
    if product:
        L.append("# …of those, the ones that are NOT tests. Without this second list the heat map")
        L.append("# and the paths fill up with tests and bury the real system.")
        L.append("product_dirs = [" + ", ".join(f'"{d}"' for d in product) + "]")

    if findings.get("scratch_dirs"):
        L += ["", "# A scratch pad is not the system: it is where things get tried. Measured",
              "# here, leaving it in added 33 symbols to the inventory and diluted every",
              "# percentage computed over it.", "[exclude]",
              "patterns = [" + ", ".join(f'"^{d}/"' for d in findings["scratch_dirs"]) + "]"]

    if findings["test_dirs"] or findings["aux_dirs"]:
        L += ["", "# An auxiliary directory is cold BY DESIGN: tooling, benchmarks, evaluation.",
              "# Without declaring it, the map reads it as dead periphery.", "[areas]"]
        if findings["aux_dirs"]:
            L.append("auxiliary = [" + ", ".join(f'"{d}/"' for d in findings["aux_dirs"]) + "]")
        if findings["test_dirs"]:
            L.append("test = [" + ", ".join(f'"{d}/"' for d in findings["test_dirs"]) + "]")

    if findings["test_dirs"]:
        L += ["", "[duplicates]",
              "# Tests MUST be roots (or everything only they touch comes out dead), but their",
              "# internal duplication is noise: two near-identical tests are normal, not debt.",
              "exclude = [" + ", ".join(f'"{d}/"' for d in findings["test_dirs"]) + "]"]

    # These two used to sit in the "nothing in the file system knows them" list below, and for
    # one of them that was simply false: a service IS its entrypoint, and the entrypoints were
    # already found, with their reason, a few lines up. The cost of not writing them was not
    # cosmetic — `--services` prints "no [services] in the .toml — nothing to derive" and the
    # whole view is dark on every freshly initialised project, with the data sitting right here.
    if findings["entrypoints"]:
        L += ["", "# One entry per process that starts. What each service REACHES is derived from",
              "# the graph, not declared — that is why a file can belong to several at once,",
              "# which is the truth about a shared `services/` directory.",
              "[services]"]
        for rel, why in findings["entrypoints"][:10]:
            svc = os.path.splitext(os.path.basename(rel))[0]
            L.append(f'{svc} = "{in_config(rel)}"'.ljust(46) + f"# {why}")

    if findings["decorators"]:
        L += ["", "# A registration decorator is also a SEAM: whoever consumes this project by",
              "# name comes in through the id it registers. Derived from the same finding that",
              "# produced `[roots] decorators` — the rest of the section cannot be derived.",
              "[seams]",
              "exports_tool = [" + ", ".join(f'"{d[0]}"' for d in findings["decorators"][:8]) + "]"]

    if findings.get("door_candidates"):
        # COMMENTED, header included, and that is the point. An empty `[surfaces]` would be a
        # DECLARATION that this project has no doors, and the tool would believe it. Commented
        # out, the absence stays an absence — which is the truth until somebody names them.
        #
        # It matters more than it looks: without surfaces, `--sequence` picks its origin as the
        # heaviest symbol of the module, so the Markov chain starts wherever mass points. And
        # mass is measured NOT to predict execution (AUC 0.506). Naming the doors replaces an
        # inferred origin with a real one.
        L += ["",
              "# THE DOORS A USER ENTERS THROUGH. Uncomment, GROUP and NAME them — the grouping",
              "# is the part no measurement can give you: these files declare routes, but which",
              "# ones are 'the web app' and which are 'the Telegram webhook' is a statement",
              "# about the product. Until this exists, any flow starting from a module begins at",
              "# its heaviest symbol, which is a guess dressed as an entry point.",
              "# [surfaces]"]
        for rel, n in findings["door_candidates"][:12]:
            cuenta = f"{n} routes" if n > 1 else "loaded by convention"
            linea = f'# "{door_label(rel)}" = ["{in_config(rel)}"]'
            L.append(f"{linea}{' ' * max(1, 62 - len(linea))}# {cuenta}")
        if len(findings["door_candidates"]) > 12:
            L.append(f"#   … and {len(findings['door_candidates']) - 12} more files declaring "
                     f"routes, left out to keep this readable — not because they are not doors.")

    L += [
        "",
        "# NOT written here, and not by omission — nothing in the file system knows them:",
        "#   [modules]   the lines of work. A module is NOT a directory: 'retrieval' can live",
        "#               in three at once. Declaring them by responsibility is what makes the",
        "#               map readable; declaring them by folder measures physical proximity.",
        "#               Not derivable, and this was MEASURED, not assumed: MCL over the call",
        "#               graph covers 33% of the symbols in groups of at most 40, which are",
        "#               SUB-modules. Proposing them gave 61 lines covering 16% of the files —",
        "#               worse than the directory fallback, which at least covers all of it.",
        "#               `mcview --modules` uses those groups for what they do measure: whether",
        "#               a line you declared is really one thing (SPLIT) or two names for one",
        "#               (MERGED).",
        "#   [seams]     the rest of it: the tables, the routes and the literals through which",
        "#               this project joins others.",
        "#   [[locks]]   the contracts over connections.",
        "# See the `mcview-install` skill.",
        "",
    ]
    return "\n".join(L)

