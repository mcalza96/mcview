#!/usr/bin/env python3
"""Guarda de portabilidad del gate sin importar `mcview` (T-RUST-12E, M-351).

El `check_portability.py` histórico salió con el Python (T-RUST-12C) y el gate
perdió esta guarda. Esta versión no importa el paquete `mcview`: solo usa la
stdlib, `git ls-files` y el binario ya compilado por `cargo test` en el gate.

QUÉ PRUEBA, CADA CORRIDA
------------------------
1. En el índice: ningún archivo versionado contiene una ruta absoluta de
   usuario (los dos prefijos/macOS y Linux de la constante `PATRONES`, acá
   construidos por partes para que este archivo no se dispare a sí mismo).
   La excepción es solo los `.md` de reportes —una ruta con un componente
   `report*`— porque un reporte cita salidas literales con rutas de esta
   máquina; el resto de los `.md` sí se escanea. Mensaje con archivo y línea.
2. En otro directorio: copia los archivos versionados del repo a un temporal
   desechable fuera del árbol, corre el binario `mcview --map` sobre el
   fixture `selfcheck/rust_fixture` ahí, y exige exactamente la misma salida
   (stdout, stderr y código) que corriéndolo en el fixture del árbol original.

Los candados viajan dentro (`_candados`, como en `check_python_ratchet.py`):
un árbol sintético prueba que la ruta absoluta da rojo con archivo y línea,
que el `.md` de reporte está exento y el `.md` común no, que la copia sale de
`git ls-files` (lo versionado sí, lo suelto no), y que el comparador de
salidas detecta una diferencia de texto o de código.

    selfcheck/check_portability.py        # 0 = pasa, 1 = hallazgo/candado, 2 = error de entorno
"""
from __future__ import annotations

import difflib
import os
import shutil
import subprocess
import sys
import tempfile
from collections.abc import Iterable
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FIXTURE_REL = Path("selfcheck") / "rust_fixture"

# Construidos por partes: la cadena literal con la barra inicial dispararía
# el propio escaneo sobre este archivo versionado.
PATRONES = ("/" + "Users" + "/", "/" + "home" + "/")
PATRONES_B = tuple(p.encode("ascii") for p in PATRONES)


def _ls_files(root: Path) -> list[str]:
    """Archivos versionados (el índice) de `root`, vía `git ls-files -z`."""
    r = subprocess.run(
        ["git", "ls-files", "-z"], cwd=root, capture_output=True, text=True,
    )
    if r.returncode:
        detalle = (r.stderr or r.stdout).strip()
        raise RuntimeError(f"`git ls-files` falló en {root}: {detalle}")
    return [p for p in r.stdout.split("\0") if p]


def _es_reporte_md(rel: str) -> bool:
    """True solo para `.md` de reportes: algún componente de la ruta trae `report`."""
    if not rel.lower().endswith(".md"):
        return False
    partes = [p.lower() for p in rel.replace("\\", "/").split("/")]
    return any("report" in p for p in partes)


def _hallazgos(root: Path, archivos: Iterable[str]) -> list[str]:
    """`archivo:línea` por cada ruta absoluta de usuario en los versionados."""
    out: list[str] = []
    for rel in archivos:
        if _es_reporte_md(rel):
            continue
        ruta = root / rel
        if not ruta.is_file():
            continue  # en el índice pero borrado del árbol: nada que escanear
        datos = ruta.read_bytes()
        for patron_b, patron in zip(PATRONES_B, PATRONES):
            desde = 0
            idx = datos.find(patron_b, desde)
            while idx != -1:
                linea = datos.count(b"\n", 0, idx) + 1
                out.append(
                    f"{rel}:{linea}: ruta absoluta de usuario {patron!r} — "
                    f"un repo público no puede traer rutas de una máquina"
                )
                desde = idx + 1
                idx = datos.find(patron_b, desde)
    return out


def _copia_versionada(root: Path, destino: Path) -> list[str]:
    """Copia a `destino` solo los archivos versionados de `root` (un clon limpio)."""
    archivos = _ls_files(root)
    for rel in archivos:
        origen = root / rel
        copia = destino / rel
        copia.parent.mkdir(parents=True, exist_ok=True)
        if origen.is_symlink():
            os.symlink(os.readlink(origen), copia)
        elif origen.is_file():
            shutil.copy2(origen, copia)
    return archivos


def _binario(root: Path) -> Path:
    """El binario `mcview` del árbol; lo compila si el gate aún no lo hizo."""
    for nombre in ("mcview", "mcview.exe"):
        candidato = root / "target" / "debug" / nombre
        if candidato.is_file():
            return candidato
    r = subprocess.run(
        ["cargo", "build", "-p", "mcview-cli"],
        cwd=root, capture_output=True, text=True,
    )
    if r.returncode:
        detalle = (r.stderr or r.stdout).strip()[-400:]
        raise RuntimeError(f"`cargo build -p mcview-cli` falló: {detalle}")
    for nombre in ("mcview", "mcview.exe"):
        candidato = root / "target" / "debug" / nombre
        if candidato.is_file():
            return candidato
    raise RuntimeError("tras compilar, no apareció target/debug/mcview")


def _corre(binario: Path, fixture: Path) -> tuple[int, str, str]:
    """`mcview --map` sobre el fixture, con cwd en el fixture y sin config heredada."""
    entorno = dict(os.environ)
    entorno.pop("MCVIEW_CONFIG", None)
    entorno.pop("PYTHONPATH", None)
    r = subprocess.run(
        [str(binario), "--config", str(fixture / "mcview.toml"), "--map"],
        cwd=fixture, capture_output=True, text=True, timeout=120, env=entorno,
    )
    return r.returncode, r.stdout, r.stderr


def _diferencia(
    original: tuple[int, str, str], copia: tuple[int, str, str],
) -> str | None:
    """None si las salidas son idénticas; si no, el detalle (con diff acotado)."""
    if original == copia:
        return None
    partes: list[str] = []
    if original[0] != copia[0]:
        partes.append(f"código de salida: original {original[0]} vs copia {copia[0]}")
    for etiqueta, i in (("stdout", 1), ("stderr", 2)):
        if original[i] != copia[i]:
            diff = difflib.unified_diff(
                original[i].splitlines(), copia[i].splitlines(),
                fromfile=f"original/{etiqueta}", tofile=f"copia/{etiqueta}",
                lineterm="",
            )
            partes.append("\n".join(list(diff)[:40]))
    return "\n".join(partes) if partes else "las salidas difieren"


def _git(root: Path, *args: str) -> None:
    r = subprocess.run(["git", *args], cwd=root, capture_output=True, text=True)
    if r.returncode:
        raise RuntimeError(f"`git {' '.join(args)}` falló: {r.stderr.strip()}")


def _candados() -> list[str]:
    """Candados permanentes sobre árboles sintéticos (nada toca este repo):

    1. la ruta absoluta de usuario da hallazgo con archivo y línea;
    2. el `.md` de reporte está exento y el `.md` común no;
    3. la copia sale del índice: lo versionado viaja, lo suelto no;
    4. el comparador detecta diferencia de texto y de código, y acepta la igualdad.
    """
    fallos: list[str] = []
    try:
        with tempfile.TemporaryDirectory() as td:
            base = Path(td)
            (base / "limpio.txt").write_text("sin rutas de máquina\n", encoding="utf-8")
            (base / "sucio.txt").write_text(
                "primera\n" + PATRONES[0] + "alguien/suelto.txt\n", encoding="utf-8")
            (base / "reports").mkdir()
            (base / "reports" / "nota.md").write_text(
                PATRONES[1] + "alguien/nota\n", encoding="utf-8")
            (base / "docs").mkdir()
            (base / "docs" / "nota.md").write_text(
                PATRONES[1] + "alguien/nota\n", encoding="utf-8")
            hallazgos = _hallazgos(
                base,
                ["limpio.txt", "sucio.txt", "reports/nota.md", "docs/nota.md"],
            )
            if not any(h.startswith("sucio.txt:2:") for h in hallazgos):
                fallos.append(f"candado 1: faltó el hallazgo en la línea 2 de "
                              f"sucio.txt; hallazgos={hallazgos}")
            if any(h.startswith("reports/nota.md") for h in hallazgos):
                fallos.append("candado 2: el .md de reporte debió estar exento")
            if not any(h.startswith("docs/nota.md:1:") for h in hallazgos):
                fallos.append(f"candado 2: el .md común debió dar hallazgo; "
                              f"hallazgos={hallazgos}")
            if any(h.startswith("limpio.txt") for h in hallazgos):
                fallos.append("candado 1: el archivo limpio dio un hallazgo falso")

            repo = base / "repo"
            (repo / "fixture").mkdir(parents=True)
            (repo / "fixture" / "mcview.toml").write_text("x = 1\n", encoding="utf-8")
            (repo / "suelto.txt").write_text("no versionado\n", encoding="utf-8")
            _git(repo, "init", "-q")
            _git(repo, "add", "fixture/mcview.toml")
            destino = base / "copia"
            copiados = _copia_versionada(repo, destino)
            if copiados != ["fixture/mcview.toml"]:
                fallos.append(f"candado 3: la copia listó {copiados}, "
                              f"se esperaba ['fixture/mcview.toml']")
            if not (destino / "fixture" / "mcview.toml").is_file():
                fallos.append("candado 3: el fixture versionado no viajó a la copia")
            if (destino / "suelto.txt").exists():
                fallos.append("candado 3: un archivo no versionado viajó a la copia")

            igual = (0, "salida\n", "")
            if _diferencia(igual, igual) is not None:
                fallos.append("candado 4: salidas idénticas dieron diferencia")
            if _diferencia(igual, (0, "otra salida\n", "")) is None:
                fallos.append("candado 4: un stdout distinto no dio diferencia")
            if _diferencia(igual, (1, "salida\n", "")) is None:
                fallos.append("candado 4: un código distinto no dio diferencia")
    except (RuntimeError, OSError) as exc:
        fallos.append(f"candados: no se pudieron correr ({exc})")
    return fallos


def main() -> int:
    fallos = _candados()
    for f in fallos:
        print(f"  ✗ candado: {f}")

    if not (ROOT / ".git").exists():
        print(f"  ✗ {ROOT} no es un repo git (sin `.git` no hay índice "
              f"versionado que escanear); este check corre solo en el repo.")
        return 2
    try:
        archivos = _ls_files(ROOT)
    except RuntimeError as exc:
        print(f"  ✗ {exc}")
        return 2

    hallazgos = _hallazgos(ROOT, archivos)
    for h in hallazgos:
        print(f"  ✗ {h}")

    try:
        binario = _binario(ROOT)
    except RuntimeError as exc:
        print(f"  ✗ {exc}")
        return 2

    fixture_original = ROOT / FIXTURE_REL
    if not (fixture_original / "mcview.toml").is_file():
        print(f"  ✗ falta el fixture {FIXTURE_REL / 'mcview.toml'}")
        return 2
    try:
        original = _corre(binario, fixture_original)
        with tempfile.TemporaryDirectory(prefix="mcview-portability-") as td:
            copia_repo = Path(td) / "repo"
            _copia_versionada(ROOT, copia_repo)
            fixture_copia = copia_repo / FIXTURE_REL
            if not (fixture_copia / "mcview.toml").is_file():
                fallos.append("la copia versionada no trajo el fixture del --map")
            else:
                corrida = _corre(binario, fixture_copia)
                diferencia = _diferencia(original, corrida)
                if diferencia is not None:
                    fallos.append(
                        "el --map desde la copia en otro directorio no dio la "
                        f"misma salida que en el árbol original:\n{diferencia}")
    except (RuntimeError, OSError, subprocess.TimeoutExpired) as exc:
        print(f"  ✗ la corrida de portabilidad no se pudo completar: {exc}")
        return 2

    if hallazgos or fallos:
        return 1
    print("  ✓ portabilidad: sin rutas absolutas de usuario en lo versionado "
          f"({len(archivos)} archivos, salvo .md de reportes)")
    print("  ✓ portabilidad: --map sobre el fixture dio la misma salida "
          "desde una copia del repo en otro directorio")
    return 0


if __name__ == "__main__":
    sys.exit(main())
