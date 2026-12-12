#!/usr/bin/env python3
"""The strict gate (D-5 + D-8): every `check_*.py` except `check_external_index.py`,
plus `backtest.py 2` and `cargo test --workspace`, each as a subprocess from the tree root.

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
EXCLUDED = "check_external_index.py"


def _runs() -> list[tuple[str, list[str]]]:
    """(label, argv) per run. Python checks keep their historic argv; the Cargo
    workspace exists since T-RUST-01, so its testcase is always present."""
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


def main() -> int:
    results: list[tuple[str, int]] = []
    for rel, argv in _runs():
        code = subprocess.run(
            argv,
            cwd=ROOT, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        ).returncode
        print(f"{code} {rel}")
        results.append((rel, code))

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
