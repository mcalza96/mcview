#!/bin/sh
# Rollback de scripts/install.sh (T-RUST-12A): vuelve al `mcview` de pipx.
#
# Orden de restauración:
#   1. Respaldo hecho por install.sh en $PREFIX/share/mcview-rust/prev-*
#      (symlink o script python anterior): se restaura tal cual.
#   2. Si no hay respaldo, re-enlaza el `mcview` del venv de pipx
#      ($HOME/.local/pipx/venvs/mcview/bin/mcview), que install.sh nunca
#      tocó.
#   3. Si tampoco existe el venv, no había versión anterior: el retiro
#      queda completo y sale 0.
# Sale con código 1 solo si falla retirar el binario o restaurar.
#
# Solo borra $PREFIX/bin/mcview si es un archivo regular que no es un
# script python (un binario Rust); si ya hay un symlink de pipx, no hace
# nada. Override de pruebas: MCVIEW_INSTALL_PREFIX (mismo que install.sh).
set -eu

PREFIX=${MCVIEW_INSTALL_PREFIX:-$HOME/.local}
BIN_DIR=$PREFIX/bin
STATE_DIR=$PREFIX/share/mcview-rust

is_rust_regular() {
  # Regular file, not a symlink, not a python script.
  [ -f "$1" ] && [ ! -L "$1" ] || return 1
  head -n 1 "$1" 2>/dev/null | grep -q python && return 1
  return 0
}

restore_one() {
  name=$1
  dest=$BIN_DIR/$name
  backup=$STATE_DIR/prev-$name
  if is_rust_regular "$dest"; then
    rm -f "$dest" || return 1
    echo "mcview-rust: retirado $dest (binario Rust)"
  elif [ -L "$dest" ] || [ -f "$dest" ]; then
    echo "mcview-rust: $dest no es un binario Rust instalado por install.sh; se deja como está"
    return 0
  fi
  # dest ya no existe (o nunca existió): restaurar.
  if [ -L "$backup" ] || [ -f "$backup" ]; then
    cp -P "$backup" "$dest" || return 1
    echo "mcview-rust: restaurado respaldo $backup -> $dest"
  elif [ "$name" = mcview ] && [ -x "$HOME/.local/pipx/venvs/mcview/bin/mcview" ]; then
    ln -s "$HOME/.local/pipx/venvs/mcview/bin/mcview" "$dest" || return 1
    echo "mcview-rust: re-enlazado el venv de pipx -> $dest"
  elif [ "$name" = mcview ]; then
    # Instalación desde release (T-RUST-19DO): no hay versión anterior que
    # restaurar, así que el retiro quedó completo.
    echo "mcview-rust: sin respaldo ni venv de pipx; no había versión anterior que restaurar."
  else
    echo "mcview-rust: $name retirado (no tenía versión pipx previa)"
  fi
}

# El `|| status=1` apaga `set -e` dentro de restore_one: cada paso que
# puede fallar devuelve 1 por su cuenta.
status=0
restore_one mcview || status=1
# Hasta la 0.3.2 el instalador ponía también mcview-extract; desde entonces
# deja installed-files.txt y ese archivo, si está, no lo puso él.
extract=$BIN_DIR/mcview-extract
if [ -e "$extract" ] || [ -L "$extract" ]; then
  if [ -f "$STATE_DIR/installed-version.txt" ] && [ ! -f "$STATE_DIR/installed-files.txt" ]; then
    restore_one mcview-extract || status=1
  else
    echo "mcview-rust: $extract no consta como instalado por install.sh; se deja como está"
  fi
elif [ -f "$STATE_DIR/prev-mcview-extract" ] || [ -L "$STATE_DIR/prev-mcview-extract" ]; then
  restore_one mcview-extract || status=1
fi
rm -f "$STATE_DIR/installed-version.txt" "$STATE_DIR/installed-sha.txt" \
  "$STATE_DIR/installed-origin.txt" "$STATE_DIR/installed-files.txt"

echo
echo "Estado en $BIN_DIR:"
ls -l "$BIN_DIR/mcview" "$BIN_DIR/mcview-extract" 2>/dev/null || true
if [ -x "$BIN_DIR/mcview" ]; then
  echo "mcview --help (primeras líneas):"
  "$BIN_DIR/mcview" --help 2>&1 | head -n 3 || true
fi
exit $status
