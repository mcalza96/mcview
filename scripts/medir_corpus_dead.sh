#!/bin/sh
# medir_corpus_dead.sh — mide la precisión de DEAD contra un corpus externo
# con verdad conocida, sin que la medición sea gate (T-RUST-18Q, P-18 m6).
#
# Uso:
#   scripts/medir_corpus_dead.sh --manifiesto <ruta.toml> [--mcview-bin <bin>]
#
# El manifiesto (TOML, fuera del repo; ver scripts/corpus_ejemplo.toml)
# lista repos con su commit, sus raíces/exclusiones y las listas esperadas
# (dead_reales, dead_falsos, dup_utiles). Por cada repo el script trae el
# árbol a un dir temporal —fetch --depth 1 de un solo commit para URLs
# git, copia para árboles locales—, NO compila ni ejecuta el código
# clonado (solo git + el parser estático de mcview lo tocan), corre mcview
# y reporta: precisión de DEAD (reales hallados / candidatos), recall sobre
# dead_reales y grupos útiles hallados. Sale 0 aunque la precisión sea 0:
# es medición, no gate. Repo inaccesible ⇒ error claro por stderr y
# salida distinta de 0, sin métricas.
#
# Requiere: git, mcview (MCVIEW_BIN o --mcview-bin o en PATH), python3.11+
# (solo stdlib: tomllib/json/subprocess para el cómputo, sin red).
set -u

MANIFIESTO=""
MCVIEW_BIN="${MCVIEW_BIN:-mcview}"
while [ $# -gt 0 ]; do
    case "$1" in
        --manifiesto) MANIFIESTO="${2:-}"; shift 2;;
        --mcview-bin) MCVIEW_BIN="${2:-}"; shift 2;;
        -h|--help) sed -n '2,17p' "$0"; exit 0;;
        *) echo "medir_corpus_dead: argumento no reconocido: $1" >&2; exit 2;;
    esac
done
[ -n "$MANIFIESTO" ] || { echo "error: falta --manifiesto <ruta.toml>" >&2; exit 2; }
[ -f "$MANIFIESTO" ] || { echo "error: manifiesto no encontrado: $MANIFIESTO" >&2; exit 2; }
command -v python3 >/dev/null 2>&1 || { echo "error: se necesita python3 (stdlib)" >&2; exit 2; }
command -v git >/dev/null 2>&1 || { echo "error: se necesita git" >&2; exit 2; }
case "$MCVIEW_BIN" in
    */*) [ -x "$MCVIEW_BIN" ] || { echo "error: binario mcview no ejecutable: $MCVIEW_BIN" >&2; exit 2; };;
    *) command -v "$MCVIEW_BIN" >/dev/null 2>&1 || { echo "error: binario mcview no encontrado: $MCVIEW_BIN (MCVIEW_BIN o --mcview-bin)" >&2; exit 2; };;
esac

python3 - "$MANIFIESTO" "$MCVIEW_BIN" <<'PY'
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

try:
    import tomllib
except ImportError:
    print("error: se necesita python3.11+ (tomllib)", file=sys.stderr)
    raise SystemExit(2)


def falla(msg):
    print(f"error: {msg}", file=sys.stderr)
    raise SystemExit(1)


manifiesto = Path(sys.argv[1])
mcview = sys.argv[2]
try:
    with open(manifiesto, "rb") as f:
        datos = tomllib.load(f)
except Exception as e:
    falla(f"manifiesto ilegible: {manifiesto}: {e}")
repos = datos.get("repos", [])
if not repos:
    falla("manifiesto sin [[repos]]: nada que medir")
base = manifiesto.parent


def arr(xs):
    return "[" + ", ".join('"' + str(x) + '"' for x in xs) + "]"


def config_toml(nombre, r):
    roots = r.get("roots", [])
    if not roots:
        falla(f"repo '{nombre}': falta 'roots'")
    prod = r.get("product_roots", roots)
    excl = r.get("exclude_dirs", [])
    lang = r.get("language", "rust")
    texto = (
        f'[project]\nname = "{nombre}"\nroot = "."\nlanguage = "{lang}"\n\n'
        f"[roots]\ndirs = {arr(roots)}\nproduct_dirs = {arr(prod)}\n\n"
        f"[modules]\nMedicion = {arr(roots)}\n"
    )
    if excl:
        texto += f"\n[exclude]\ndirs = {arr(excl)}\n"
    return texto


def git(tmp, *args):
    env = dict(os.environ, GIT_TERMINAL_PROMPT="0")
    return subprocess.run(
        ["git", "-C", tmp, *args], capture_output=True, text=True, env=env
    )


def obtener(nombre, r, tmp):
    tiene_repo = "repo" in r
    tiene_local = "origen_local" in r
    if tiene_repo == tiene_local:
        falla(f"repo '{nombre}': da exactamente uno de 'repo' u 'origen_local'")
    if tiene_local:
        src = base / r["origen_local"]
        if not src.is_dir():
            falla(f"repo '{nombre}': origen_local no existe: {src}")
        shutil.copytree(src, tmp, dirs_exist_ok=True)
        return
    repo = r["repo"]
    commit = r.get("commit", "HEAD")
    if git(tmp, "init", "-q").returncode != 0:
        falla(f"repo '{nombre}': no se pudo iniciar el dir temporal")
    if git(tmp, "remote", "add", "origin", repo).returncode != 0:
        falla(f"no se pudo clonar '{repo}': remote inválido")
    traida = git(tmp, "fetch", "--depth", "1", "origin", commit)
    if traida.returncode != 0:
        lineas = traida.stderr.strip().splitlines()
        detalle = lineas[0] if lineas else "fetch falló"
        falla(f"no se pudo clonar '{repo}': {detalle}")
    if git(tmp, "checkout", "-q", "--detach", "FETCH_HEAD").returncode != 0:
        falla(f"no se pudo clonar '{repo}': checkout falló")


def corre(tmp, args):
    p = subprocess.run([mcview, *args], cwd=tmp, capture_output=True, text=True)
    if p.returncode != 0:
        lineas = p.stderr.strip().splitlines()
        detalle = lineas[-1] if lineas else f"exit {p.returncode}"
        falla(f"mcview falló: {detalle}")
    try:
        return json.loads(p.stdout)
    except Exception as e:
        falla(f"mcview devolvió JSON ilegible: {e}")


def fmt(num, den):
    return f"{num / den:.2f}" if den else "n/a"


tot_h = tot_n = tot_m = 0
for r in repos:
    nombre = r.get("nombre", "?")
    tmp = tempfile.mkdtemp(prefix="corpus-dead-")
    try:
        obtener(nombre, r, tmp)
        (Path(tmp) / "mcview.toml").write_text(config_toml(nombre, r))
        # Solo lectura estática: el árbol clonado jamás se compila ni ejecuta.
        filas = corre(tmp, ["--config", "mcview.toml", "--status",
                            "DEAD_CANDIDATE", "--json", "--limit", "1000000"])
        candidatos = sorted({f["name"] for f in filas})
        dups = corre(tmp, ["--config", "mcview.toml", "--duplicates", "--json"])
        en_dup = set()
        for g in dups.get("type12", []):
            for s in g.get("symbols", []):
                en_dup.add(s["name"])
        for p in dups.get("type3", []):
            en_dup.add(p["a"]["name"])
            en_dup.add(p["b"]["name"])
        reales = list(r.get("dead_reales", []))
        falsos = list(r.get("dead_falsos", []))
        utiles = list(r.get("dup_utiles", []))
        hall = [n for n in reales if n in candidatos]
        fh = sorted(n for n in falsos if n in candidatos)
        uh = sorted(n for n in utiles if n in en_dup)
        n, m, g, y = len(candidatos), len(reales), len(falsos), len(utiles)
        tot_h += len(hall)
        tot_n += n
        tot_m += m
        print(f"repo: {nombre}")
        print(f"  candidatos: {n}")
        print(f"  reales: {len(hall)}/{m}")
        print(f"  precision: {fmt(len(hall), n)}")
        print(f"  recall: {fmt(len(hall), m)}")
        extra = f" ({', '.join(fh)})" if fh else ""
        print(f"  falsos_conocidos: {len(fh)}/{g}{extra}")
        extra = f" ({', '.join(uh)})" if uh else ""
        print(f"  dup_utiles: {len(uh)}/{y}{extra}")
        print(f"RESULTADO {nombre} candidatos={n} reales={len(hall)}/{m} "
              f"precision={fmt(len(hall), n)} recall={fmt(len(hall), m)} "
              f"falsos={len(fh)}/{g} dups={len(uh)}/{y}")
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
print(f"TOTAL precision={fmt(tot_h, tot_n)} recall={fmt(tot_h, tot_m)}")
PY
