#!/usr/bin/env python3
"""The strict gate (D-5 + D-8, corte T-RUST-12C): every remaining `check_*.py`
in `selfcheck/`, plus `cargo test --workspace`, each as a subprocess from the
tree root.

El testcase `oracle-dump` salió en el corte final del retiro de Python
(D-17): el oráculo se borró y los goldens de `crates/*/tests/golden/` quedan
como especificación congelada, ejercida por `cargo test`.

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
import xml.etree.ElementTree as ET

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SELFCHECK = os.path.join(ROOT, "selfcheck")


def _runs() -> list[tuple[str, list[str]]]:
    """(label, argv) per run. Python checks keep their historic argv; the Cargo
    workspace exists since T-RUST-01, so its testcase is always present.
    `check_python_ratchet.py` (T-RUST-11A) entra por este mismo glob `check_*.py`;
    su techo vive en `python_ceiling.txt`. `check_portability.py` (T-RUST-12E)
    entra igual: escanea rutas absolutas de usuario en lo versionado y corre
    `--map` desde una copia desechable del repo en otro directorio."""
    checks = sorted(glob.glob(os.path.join(SELFCHECK, "check_*.py")))
    runs = [("cargo-test", ["cargo", "test", "--workspace"])]
    runs.extend([
        (os.path.relpath(p, ROOT), [sys.executable, "-B", os.path.relpath(p, ROOT)])
        for p in checks
    ])
    return runs


def _no_crate_generators_code() -> int:
    """Regla anti-repetición (M-124): ningún generador vive en `crates/`.

    Los goldens de `crates/*/tests/golden/` son especificación congelada
    desde el corte T-RUST-12C (D-17); un `crates/*/tests/gen_*.py` sería una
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
