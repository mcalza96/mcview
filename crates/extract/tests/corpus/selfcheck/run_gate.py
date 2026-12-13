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


def _oracle_dump_code() -> int:
    """Regenerate the Python oracle twice into temp dirs — PYTHONHASHSEED 0 and
    12345, the seeds `check_determinism.py` uses — and compare every generated
    file byte for byte against the versioned goldens and against each other.
    Files the dump does not generate in this environment (the TS pair without
    `tree_sitter`) are not compared; where the parser runs they are generated
    and compared like the rest."""
    golden = os.path.join(ROOT, "crates", "facts", "tests", "golden")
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
        if sorted(os.listdir(dests[0])) != sorted(os.listdir(dests[1])):
            return 1
        try:
            for name in sorted(os.listdir(dests[0])):
                blobs = []
                for dest in dests:
                    with open(os.path.join(dest, name), "rb") as fh:
                        blobs.append(fh.read())
                with open(os.path.join(golden, name), "rb") as fh:
                    blobs.append(fh.read())
                if len(set(blobs)) != 1:
                    return 1
        except OSError:
            return 1
    return 0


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
