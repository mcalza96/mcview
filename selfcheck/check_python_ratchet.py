#!/usr/bin/env python3
"""Trinquete de Python congelado (D-15): las líneas `.py` de producto solo bajan.

El dueño ordenó: «no quiero que siga creciendo». Python queda congelado —ninguna
funcionalidad nueva en `.py`— y este check lo fuerza en el gate: cuenta las líneas
de los `.py` de producto y las compara con el techo versionado
(`selfcheck/python_ceiling.txt`, hoy 12385). Si suben, sale 1; si bajan, sale 0
pero avisa que hay que bajar el techo (el número solo baja, igual que
`relay trinquete`).

QUÉ CUENTA Y QUÉ NO
-------------------
El conjunto se resuelve con `git ls-files -- '*.py'` (el índice, no el árbol
vivo): un `.py` suelto sin versionar no cuenta, y uno versionado cuenta aunque
su edición aún no esté commiteada. Quedan fuera `selfcheck/` (este check, el
oráculo y las demás herramientas de paridad se borran en el corte), `crates/`
(los `.py` de las fixtures de Rust no son producto Python) y cualquier ruta con
componente `tests`/`test` o archivo `test_*.py`/`*_test.py`.

Los candados viajan dentro del check (ver `_candados`): un repo git temporal
prueba que el conjunto sale del índice, que sumar una línea da rojo y que
quitarla da verde con el aviso de bajar el techo. Así el gate prueba el
trinquete en cada corrida, no solo el día en que se escribió.

    selfcheck/check_python_ratchet.py        # 0 = pass, 1 = sobre el techo, 2 = error
"""
from __future__ import annotations

import collections
import os
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CEILING_PATH = os.path.join(ROOT, "selfcheck", "python_ceiling.txt")
EXCLUIDOS = ("selfcheck", "crates")


def _es_producto(rel: str) -> bool:
    partes = rel.split("/")
    if partes[0] in EXCLUIDOS:
        return False
    if any(p in ("tests", "test") for p in partes):
        return False
    nombre = partes[-1]
    return not (nombre.startswith("test_") or nombre.endswith("_test.py"))


def _archivos_producto(root: str) -> list[str]:
    """Los `.py` de producto según el índice git de `root` (no el árbol vivo)."""
    r = subprocess.run(
        ["git", "ls-files", "-z", "--", "*.py"],
        cwd=root, capture_output=True, text=True,
    )
    if r.returncode:
        detalle = (r.stderr or r.stdout).strip()
        raise RuntimeError(f"`git ls-files` falló en {root}: {detalle}")
    return sorted(p for p in r.stdout.split("\0") if p and _es_producto(p))


def _conteo(root: str, archivos: list[str]) -> tuple[int, collections.Counter]:
    total = 0
    por_dir: collections.Counter = collections.Counter()
    for rel in archivos:
        try:
            with open(os.path.join(root, rel), "rb") as fh:
                n = sum(1 for _ in fh)
        except FileNotFoundError:
            n = 0  # borrado en el árbol pero aún en el índice: hoy aporta 0
        total += n
        por_dir[rel.split("/")[0] if "/" in rel else "."] += n
    return total, por_dir


def _veredicto(total: int, techo: int) -> tuple[int, list[str]]:
    if total > techo:
        return 1, [
            f"✗ Python de producto subió a {total} líneas, sobre el techo de "
            f"{techo} (+{total - techo}). D-15: Python está congelado; lo nuevo "
            f"va en Rust y las líneas `.py` de producto solo bajan."
        ]
    if total < techo:
        return 0, [
            f"✓ Python de producto: {total} líneas (techo {techo}).",
            f"  Aviso: bajó desde {techo}; baja el techo en "
            f"selfcheck/python_ceiling.txt a {total} (el número solo baja).",
        ]
    return 0, [f"✓ Python de producto: {total} líneas, igual al techo {techo}."]


def _git(root: str, *args: str) -> None:
    r = subprocess.run(["git", *args], cwd=root, capture_output=True, text=True)
    if r.returncode:
        raise RuntimeError(f"`git {' '.join(args)}` falló: {r.stderr.strip()}")


def _candados() -> list[str]:
    """Candados permanentes, en un repo git temporal (nada toca este árbol):

    1. el conjunto sale del índice y excluye `selfcheck/` y lo no versionado;
    2. agregar una línea a un `.py` de producto da rojo (exit 1);
    3. quitar una línea da verde (exit 0) con el aviso de bajar el techo.
    """
    fallos: list[str] = []
    try:
        with tempfile.TemporaryDirectory() as d:
            _git(d, "init", "-q")
            os.makedirs(os.path.join(d, "views"))
            os.makedirs(os.path.join(d, "selfcheck"))
            producto = os.path.join(d, "views", "producto.py")
            with open(producto, "w", encoding="utf-8") as fh:
                fh.write("a = 1\nb = 2\nc = 3\n")
            with open(os.path.join(d, "selfcheck", "herramienta.py"), "w",
                      encoding="utf-8") as fh:
                fh.write("x = 1\ny = 2\n")
            with open(os.path.join(d, "suelto.py"), "w", encoding="utf-8") as fh:
                fh.write("s = 1\n" * 9)
            _git(d, "add", "views/producto.py", "selfcheck/herramienta.py")

            archivos = _archivos_producto(d)
            if archivos != ["views/producto.py"]:
                fallos.append(f"candado 1: el conjunto fue {archivos}, "
                              f"se esperaba ['views/producto.py']")

            with open(producto, "a", encoding="utf-8") as fh:
                fh.write("d = 4\n")
            total, _ = _conteo(d, _archivos_producto(d))
            codigo, _ = _veredicto(total, 3)
            if codigo != 1:
                fallos.append(f"candado 2: con una línea de más el conteo dio "
                              f"{total} y el veredicto no fue rojo")

            with open(producto, "w", encoding="utf-8") as fh:
                fh.write("a = 1\nb = 2\n")
            total, _ = _conteo(d, _archivos_producto(d))
            codigo, lineas = _veredicto(total, 3)
            if codigo != 0 or not any("baja el techo" in linea for linea in lineas):
                fallos.append(f"candado 3: con una línea de menos el conteo dio "
                              f"{total} y faltó el aviso de bajar el techo")
    except (RuntimeError, OSError) as exc:
        fallos.append(f"candados: no se pudieron correr ({exc})")
    return fallos


def main() -> int:
    fallos_candados = _candados()
    for f in fallos_candados:
        print(f"  ✗ {f}")

    if not os.path.exists(os.path.join(ROOT, ".git")):
        print(f"  ✗ {ROOT} no es un repo git (sin `.git` no hay índice del "
              f"que resolver el conjunto); este check corre solo en el repo.")
        return 2
    try:
        with open(CEILING_PATH, encoding="utf-8") as fh:
            techo = int(fh.read().strip())
    except (OSError, ValueError) as exc:
        print(f"  ✗ no se pudo leer el techo en "
              f"selfcheck/python_ceiling.txt: {exc}")
        return 2
    try:
        total, por_dir = _conteo(ROOT, _archivos_producto(ROOT))
    except RuntimeError as exc:
        print(f"  ✗ {exc}")
        return 2

    codigo, lineas = _veredicto(total, techo)
    for linea in lineas:
        print(linea)
    if codigo == 1:
        detalle = ", ".join(f"{d}: {n}" for d, n in sorted(por_dir.items()))
        print(f"  Conteo por directorio: {detalle}")
    if fallos_candados:
        return 1
    return codigo


if __name__ == "__main__":
    sys.exit(main())
