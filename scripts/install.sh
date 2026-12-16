#!/bin/sh
# Instala los binarios Rust de mcview en el PATH del usuario (T-RUST-12A).
#
# Qué hace:
#   1. Compila el release del workspace (mcview + mcview-extract).
#   2. Guarda copia del `mcview` anterior (el symlink/script de pipx) en
#      $PREFIX/share/mcview-rust/prev-mcview, para que el rollback sea
#      restaurar esa copia (ver scripts/uninstall.sh). No toca el venv de
#      pipx: la instalación Python queda intacta.
#   3. Instala ambos binarios en $PREFIX/bin con reemplazo atómico
#      (tmp en el mismo directorio + mv): si `mcview` era un symlink a
#      pipx, el rename reemplaza el symlink, no su destino.
#   4. Verifica: ejecutables, `mcview --mcp` responde tools/list con las
#      herramientas del JSON versionado, y `mcview-extract` emite "{}"
#      sobre un directorio vacío.
#
# Sin rutas absolutas versionadas y sin privilegios: todo se deriva de la
# ubicación de este script y de $HOME. Override para pruebas o para otra
# máquina: MCVIEW_INSTALL_PREFIX=/ruta/prefix scripts/install.sh
# (los tests del ticket lo ejercitaron con un prefijo temporal, nunca
# sobre el PATH real; la ejecución real la hace el PO).
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
PREFIX=${MCVIEW_INSTALL_PREFIX:-$HOME/.local}
BIN_DIR=$PREFIX/bin
STATE_DIR=$PREFIX/share/mcview-rust
TARGET_DIR=$ROOT/target/release

command -v cargo >/dev/null 2>&1 || {
  echo "install.sh: falta cargo en el PATH" >&2
  exit 1
}

# La versión del crate, o la del workspace si el crate la hereda
# (`version.workspace = true`, desde la 0.2.0).
version_de() {
  v=$(grep -m1 '^version *=' "$1" | sed 's/.*"\(.*\)".*/\1/')
  [ -n "$v" ] || v=$(grep -m1 '^version *=' "$ROOT/Cargo.toml" | sed 's/.*"\(.*\)".*/\1/')
  echo "$v"
}
CLI_VERSION=$(version_de "$ROOT/crates/cli/Cargo.toml")
EXTRACT_VERSION=$(version_de "$ROOT/crates/extract/Cargo.toml")
GIT_SHA=$(git -C "$ROOT" rev-parse HEAD 2>/dev/null || echo "sin-git")

echo "mcview-rust: compilando release (mcview $CLI_VERSION, mcview-extract $EXTRACT_VERSION, sha $GIT_SHA)..."
cargo build --release --locked --manifest-path "$ROOT/Cargo.toml" -p mcview-cli -p mcview-extract

for bin in mcview mcview-extract; do
  [ -x "$TARGET_DIR/$bin" ] || { echo "install.sh: falta $TARGET_DIR/$bin tras compilar" >&2; exit 1; }
done

mkdir -p "$BIN_DIR" "$STATE_DIR"

# --- Respaldo del binario anterior (solo la primera vez: al reinstalar
# sobre Rust no se pisa el respaldo de Python/pipx). Se respalda si lo
# anterior es un symlink o un script con shebang de python; un binario
# Mach-O/ELF previo no se respalda (uninstall.sh cae entonces a
# re-enlazar el venv de pipx o a reinstalarlo editable).
backup_prev() {
  name=$1
  dest=$BIN_DIR/$name
  backup=$STATE_DIR/prev-$name
  [ -e "$backup" ] || [ -L "$backup" ] && return 0
  if [ -L "$dest" ]; then
    cp -P "$dest" "$backup"
    echo "mcview-rust: respaldo $dest (symlink) -> $backup"
  elif [ -f "$dest" ] && head -n 1 "$dest" 2>/dev/null | grep -q python; then
    cp -P "$dest" "$backup"
    echo "mcview-rust: respaldo $dest (script python) -> $backup"
  elif [ -e "$dest" ]; then
    echo "mcview-rust: $dest ya existe y no es symlink ni script python; no se respalda (rollback vía pipx, ver uninstall.sh)"
  fi
}
backup_prev mcview
backup_prev mcview-extract
printf '%s\n' "$GIT_SHA" > "$STATE_DIR/installed-sha.txt"
printf 'mcview %s\nmcview-extract %s\n' "$CLI_VERSION" "$EXTRACT_VERSION" > "$STATE_DIR/installed-version.txt"

# --- Instalación atómica (tmp + rename en el mismo directorio).
install_bin() {
  name=$1
  tmp=$BIN_DIR/.${name}.tmp.$$
  cp "$TARGET_DIR/$name" "$tmp"
  chmod 755 "$tmp"
  mv -f "$tmp" "$BIN_DIR/$name"
  echo "mcview-rust: instalado $BIN_DIR/$name"
}
install_bin mcview
install_bin mcview-extract

# --- Verificación.
fail() { echo "install.sh: VERIFICACIÓN FALLÓ: $1" >&2; exit 1; }
[ -x "$BIN_DIR/mcview" ] || fail "$BIN_DIR/mcview no es ejecutable"
[ -x "$BIN_DIR/mcview-extract" ] || fail "$BIN_DIR/mcview-extract no es ejecutable"
"$BIN_DIR/mcview" --help >/dev/null 2>&1 || fail "mcview --help salió != 0"

PROBE=$(mktemp -d "${TMPDIR:-/tmp}/mcview-install-probe.XXXXXX")
trap 'rm -rf "$PROBE"' EXIT INT TERM
printf '%s\n%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}' \
  | "$BIN_DIR/mcview" --mcp > "$PROBE/mcp.out" 2> "$PROBE/mcp.err" \
  || fail "mcview --mcp no respondió"
TOOLS_EXPECTED=$(sed -n 's/.*"name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$ROOT/crates/cli/src/mcp_tools.json")
[ -n "$TOOLS_EXPECTED" ] || fail "no se pudieron leer las herramientas versionadas"
for tool in $TOOLS_EXPECTED; do
  grep -q "\"$tool\"" "$PROBE/mcp.out" || fail "tools/list no incluye $tool"
done
TOOL_COUNT=$(printf '%s\n' "$TOOLS_EXPECTED" | wc -l | tr -d ' ')
echo "mcview-rust: mcview --mcp tools/list OK ($TOOL_COUNT herramientas)"

mkdir "$PROBE/empty"
"$BIN_DIR/mcview-extract" "$PROBE/empty" > "$PROBE/extract.out" 2> "$PROBE/extract.err" \
  || fail "mcview-extract sobre un directorio vacío salió != 0"
EXTRACT_OUT=$(tr -d '[:space:]' < "$PROBE/extract.out")
[ "$EXTRACT_OUT" = "{}" ] || fail "mcview-extract sobre vacío emitió: $EXTRACT_OUT"
echo "mcview-rust: mcview-extract OK (directorio vacío -> {})"

cat <<EOF

Instalación completa (mcview $CLI_VERSION / mcview-extract $EXTRACT_VERSION, sha $GIT_SHA):
  $BIN_DIR/mcview
  $BIN_DIR/mcview-extract

Rollback: scripts/uninstall.sh (restaura el respaldo de pipx o lo
reinstala editable; no borra el venv de pipx).
EOF
# Issue #163: lo que dice de los clientes MCP sale de leer sus archivos.
sh "$ROOT/scripts/revisar_mcp.sh" "$BIN_DIR"
