#!/bin/sh
# Prueba de humo de los binarios compilados, en cualquier sistema.
#
# Uso: scripts/humo.sh <carpeta con mcview y mcview-extract>
#
# Ejecuta los binarios tal como los recibe un usuario (en Windows,
# `mcview.exe`; el shell de Git para Windows los encuentra sin la
# extensión) y comprueba cuatro cosas:
#   1. `mcview --version` es la versión del workspace;
#   2. `mcview --mcp` responde initialize + tools/list con todas las
#      herramientas de crates/cli/src/mcp_tools.json;
#   3. `mcview-extract` sobre una carpeta vacía emite {};
#   4. `mcview --map` sobre selfcheck/rust_fixture sale 0 y nombra un
#      archivo del fixture (mcview encuentra a mcview-extract a su lado).
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BIN=${1:?uso: humo.sh <carpeta de binarios>}
BIN=$(CDPATH= cd -- "$BIN" && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

fail() {
  echo "humo: FALLA: $*" >&2
  exit 1
}

esperada=$(grep -m1 '^version *=' "$ROOT/Cargo.toml" | sed 's/.*"\(.*\)".*/\1/')
version=$("$BIN/mcview" --version | tr -d '\r')
[ "$version" = "$esperada" ] || fail "--version dio '$version', se esperaba '$esperada'"
echo "humo: --version $version"

printf '%s\n%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}' \
  | "$BIN/mcview" --mcp > "$TMP/mcp.out" 2> "$TMP/mcp.err" \
  || fail "mcview --mcp salió != 0: $(cat "$TMP/mcp.err")"
n=0
for tool in $(grep -o '"name": *"mcview_[a-z_]*"' "$ROOT/crates/cli/src/mcp_tools.json" | sed 's/.*"\(mcview_[a-z_]*\)"/\1/'); do
  grep -q "\"$tool\"" "$TMP/mcp.out" || fail "tools/list no incluye $tool"
  n=$((n + 1))
done
[ "$n" -gt 0 ] || fail "no se leyó ninguna herramienta de mcp_tools.json"
echo "humo: --mcp tools/list con las $n herramientas"

mkdir "$TMP/vacio"
salida=$("$BIN/mcview-extract" "$TMP/vacio" | tr -d '[:space:]')
[ "$salida" = "{}" ] || fail "mcview-extract sobre vacío emitió: $salida"
echo "humo: mcview-extract sobre vacío -> {}"

F="$ROOT/selfcheck/rust_fixture"
(cd "$F" && "$BIN/mcview" --config mcview.toml --map) > "$TMP/map.out" 2> "$TMP/map.err" \
  || fail "--map sobre el fixture salió != 0: $(tail -5 "$TMP/map.err")"
grep -q '\.rs' "$TMP/map.out" || fail "--map no nombró ningún archivo .rs: $(head -5 "$TMP/map.out")"
echo "humo: --map sobre el fixture OK ($(wc -l < "$TMP/map.out" | tr -d ' ') líneas)"
echo "humo: todo OK"
