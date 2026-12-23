#!/bin/sh
# Rollback of scripts/install.sh: returns to the pipx `mcview`.
#
# Restore order:
#   1. Backup made by install.sh in $PREFIX/share/mcview-rust/prev-*
#      (a previous symlink or python script): restored as it was.
#   2. If there is no backup, re-links the `mcview` of the pipx venv
#      ($HOME/.local/pipx/venvs/mcview/bin/mcview), which install.sh
#      never touched.
#   3. If the venv does not exist either, there was no previous version:
#      the removal is complete and it exits 0.
# It exits 1 only if removing the binary or restoring fails.
#
# It only deletes $PREFIX/bin/mcview if it is a regular file that is not
# a python script (a Rust binary); if there is already a pipx symlink, it
# does nothing. Test override: MCVIEW_INSTALL_PREFIX (same as install.sh).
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
    echo "mcview-rust: removed $dest (Rust binary)"
  elif [ -L "$dest" ] || [ -f "$dest" ]; then
    echo "mcview-rust: $dest is not a Rust binary installed by install.sh; left as it is"
    return 0
  fi
  # dest no longer exists (or never did): restore.
  if [ -L "$backup" ] || [ -f "$backup" ]; then
    cp -P "$backup" "$dest" || return 1
    echo "mcview-rust: restored backup $backup -> $dest"
  elif [ "$name" = mcview ] && [ -x "$HOME/.local/pipx/venvs/mcview/bin/mcview" ]; then
    ln -s "$HOME/.local/pipx/venvs/mcview/bin/mcview" "$dest" || return 1
    echo "mcview-rust: re-linked the pipx venv -> $dest"
  elif [ "$name" = mcview ]; then
    # Installation from a release: there is no previous version to
    # restore, so the removal is complete.
    echo "mcview-rust: no backup and no pipx venv; there was no previous version to restore."
  else
    echo "mcview-rust: $name removed (it had no previous pipx version)"
  fi
}

# The `|| status=1` turns off `set -e` inside restore_one: each step that
# can fail returns 1 on its own.
status=0
restore_one mcview || status=1
# Until 0.3.2 the installer also put mcview-extract there; since then it
# leaves installed-files.txt and, if that file is there, it did not put it.
extract=$BIN_DIR/mcview-extract
if [ -e "$extract" ] || [ -L "$extract" ]; then
  if [ -f "$STATE_DIR/installed-version.txt" ] && [ ! -f "$STATE_DIR/installed-files.txt" ]; then
    restore_one mcview-extract || status=1
  else
    echo "mcview-rust: $extract is not recorded as installed by install.sh; left as it is"
  fi
elif [ -f "$STATE_DIR/prev-mcview-extract" ] || [ -L "$STATE_DIR/prev-mcview-extract" ]; then
  restore_one mcview-extract || status=1
fi
rm -f "$STATE_DIR/installed-version.txt" "$STATE_DIR/installed-sha.txt" \
  "$STATE_DIR/installed-origin.txt" "$STATE_DIR/installed-files.txt"

echo
echo "State in $BIN_DIR:"
ls -l "$BIN_DIR/mcview" "$BIN_DIR/mcview-extract" 2>/dev/null || true
if [ -x "$BIN_DIR/mcview" ]; then
  echo "mcview --help (first lines):"
  "$BIN_DIR/mcview" --help 2>&1 | head -n 3 || true
fi
exit $status
