#!/usr/bin/env python3
"""Envoltorio fino del gate (T-RUST-14A): el gate vive en Rust (`xtask`, en
la raíz del workspace) y este archivo solo lo invoca, porque la config del
gate en `.agent-relay/proyecto.toml` de `main` apunta aquí y no se toca.

Propaga el código de salida de `xtask` y su stdout (las líneas
`<código> <check>`); el JUnit lo escribe `xtask` en `<raíz>/.gate/junit.xml`.
"""
from __future__ import annotations

import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

if __name__ == "__main__":
    sys.exit(subprocess.run(["cargo", "run", "--quiet", "-p", "xtask", "--", ROOT], cwd=ROOT).returncode)
