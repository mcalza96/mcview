#!/usr/bin/env python3
"""The strict gate (D-5 + D-8): every `check_*.py` except `check_external_index.py`,
plus `backtest.py 2`, `cargo test --workspace` and the `oracle-dump` testcase, each as a
subprocess from the tree root.

Prints one `<code> <path>` line per run and always writes the JUnit payload to
`<root>/.gate/junit.xml` (one testcase per run, `<failure>` when the run exits
nonzero) — in green and in red: every run completes even if one fails. Exits 1
if any run exits nonzero (2 included), 0 only if all exit 0.
"""
from __future__ import annotations

import glob
import os
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SELFCHECK = os.path.join(ROOT, "selfcheck")
EXCLUDED = "check_external_index.py"


def _runs() -> list[tuple[str, list[str]]]:
    """(label, argv) per run. Python checks keep their historic argv; the Cargo
    workspace exists since T-RUST-01, so its testcase is always present.
    `check_python_ratchet.py` (T-RUST-11A) entra por este mismo glob `check_*.py`;
    su techo vive en `python_ceiling.txt`."""
    checks = sorted(
        p for p in glob.glob(os.path.join(SELFCHECK, "check_*.py"))
        if os.path.basename(p) != EXCLUDED
    )
    runs = [("cargo-test", ["cargo", "test", "--workspace"])]
    runs.extend([
        (os.path.relpath(p, ROOT), [sys.executable, "-B", os.path.relpath(p, ROOT)])
        for p in checks
    ])
    runs.append((os.path.join("selfcheck", "backtest.py"),
                 [sys.executable, "-B", os.path.join("selfcheck", "backtest.py"), "2"]))
    return runs


def _oracle_dump_code() -> int:
    """Regenera el oráculo Python dos veces en temp dirs — PYTHONHASHSEED 0 y
    12345, las semillas que usa `check_determinism.py` — y compara cada
    golden versionado bajo `crates/*/tests/golden/` byte a byte contra lo
    regenerado y entre corridas.

    Cubre el árbol completo salvo los inputs que no se regeneran (el
    fixture sintético de seams: fuentes versionadas, no un golden) y los
    deltas declarados (el par TS y el par de seams sin `tree_sitter` en el
    intérprete que corre el gate: se generan donde el parser corre, en vez
    de inventar el export). Sin rutas absolutas versionadas: el repo raíz
    no puede aparecer en ningún golden."""
    golden_roots = [
        os.path.join(ROOT, "crates", "facts", "tests", "golden"),
        os.path.join(ROOT, "crates", "graph", "tests", "golden"),
        os.path.join(ROOT, "crates", "views", "tests", "golden"),
    ]
    # Inputs versionados que el oráculo no genera (fuentes del caso
    # sintético de seams bajo `synthetic/`, no goldens —la barra final
    # importa: `synthetic.json` SÍ es un golden y se compara— y las
    # fixtures TOML del walkthrough: el SPEC de entrada escrito a mano que
    # el oráculo lee para producir `walkthrough.json`, no una salida).
    INPUTS = ("crates/views/tests/golden/seams/synthetic/",
              "crates/views/tests/golden/walkthrough_valid.toml",
              "crates/views/tests/golden/walkthrough_bad_cut.toml")
    # Deltas declarados: pares que el dump omite sin su dependencia
    # opcional; donde el parser corre se generan y comparan como el resto.
    DELTA_OK = {
        "crates/facts/tests/golden/ts_fixture_facts.json",
        "crates/facts/tests/golden/ts_fixture_graph.json",
        "crates/views/tests/golden/seams/repo.json",
        "crates/views/tests/golden/seams/synthetic.json",
    }
    versioned: dict[str, bytes] = {}
    for base in golden_roots:
        for dirpath, _, filenames in os.walk(base):
            for fn in sorted(filenames):
                path = os.path.join(dirpath, fn)
                rel = os.path.relpath(path, ROOT)
                if rel.startswith(INPUTS):
                    continue
                with open(path, "rb") as fh:
                    versioned[rel] = fh.read()
    dests = []
    with tempfile.TemporaryDirectory() as tmp:
        for seed in ("0", "12345"):
            dest = os.path.join(tmp, f"seed-{seed}")
            code = subprocess.run(
                [sys.executable, "-B", os.path.join("selfcheck", "oracle_dump.py"),
                 "--dest", dest],
                cwd=ROOT, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                env=dict(os.environ, PYTHONHASHSEED=seed),
            ).returncode
            if code:
                return code
            dests.append(dest)
        regen: list[dict[str, bytes]] = []
        for dest in dests:
            got: dict[str, bytes] = {}
            for dirpath, _, filenames in os.walk(dest):
                for fn in filenames:
                    path = os.path.join(dirpath, fn)
                    got[os.path.relpath(path, dest)] = open(path, "rb").read()
            regen.append(got)
        if set(regen[0]) != set(regen[1]):
            return 1
        for rel, blob in regen[0].items():
            if rel not in versioned or regen[1][rel] != blob:
                return 1
        missing = set(versioned) - set(regen[0])
        if not missing <= DELTA_OK:
            return 1
        for blobs in (regen[0], regen[1]):
            for rel, blob in blobs.items():
                if rel not in versioned or versioned[rel] != blob:
                    return 1
                # Sin rutas absolutas versionadas: el repo raíz no puede
                # aparecer en ningún golden.
                if os.fsencode(ROOT) in blob:
                    return 1
    return 0


def _no_crate_generators_code() -> int:
    """Regla anti-repetición (M-124): ningún generador vive en `crates/`.

    Todo golden de `crates/*/tests/golden/` sale del punto de entrada único
    (`selfcheck/oracle_dump.py`); un `crates/*/tests/gen_*.py` es una
    segunda fuente de verdad y el gate lo rechaza.
    """
    hallados = sorted(
        p for p in glob.glob(os.path.join(ROOT, "crates", "*", "tests", "gen_*.py"))
    )
    for p in hallados:
        print(f"generador en crates: {os.path.relpath(p, ROOT)}")
    return 1 if hallados else 0


def main() -> int:
    results: list[tuple[str, int]] = []
    for rel, argv in _runs():
        code = subprocess.run(
            argv,
            cwd=ROOT, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        ).returncode
        print(f"{code} {rel}")
        results.append((rel, code))

    oracle_code = _oracle_dump_code()
    print(f"{oracle_code} oracle-dump")
    results.append(("oracle-dump", oracle_code))

    no_gen_code = _no_crate_generators_code()
    print(f"{no_gen_code} no-crate-generators")
    results.append(("no-crate-generators", no_gen_code))

    failures = sum(1 for _, code in results if code != 0)
    suite = ET.Element("testsuite", {
        "name": "selfcheck", "tests": str(len(results)),
        "failures": str(failures), "errors": "0", "skipped": "0",
    })
    for rel, code in results:
        case = ET.SubElement(suite, "testcase",
                             {"classname": "selfcheck", "name": rel})
        if code != 0:
            failure = ET.SubElement(case, "failure",
                                    {"message": f"exit {code}"})
            failure.text = f"{rel} exit {code}"
    root = ET.Element("testsuites", {
        "tests": str(len(results)), "failures": str(failures),
        "errors": "0", "skipped": "0",
    })
    root.append(suite)

    gate_dir = os.path.join(ROOT, ".gate")
    os.makedirs(gate_dir, exist_ok=True)
    ET.ElementTree(root).write(os.path.join(gate_dir, "junit.xml"),
                               encoding="UTF-8", xml_declaration=True)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
