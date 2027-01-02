#!/bin/sh
# Installs mcview without building: downloads the latest published release
# for this system, verifies its sha256 and puts it in $PREFIX/bin.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/mcalza96/mcview/main/scripts/install.sh | sh
#   sh scripts/install.sh [options]
#
# Options:
#   --version X.Y.Z   release to install (default: the latest published)
#   --prefix DIR      prefix; the binary goes to DIR/bin (default ~/.local)
#   --target TRIPLE   target to download (default: detected with uname)
#   --base URL        download base (default: GitHub releases)
#   --from-source     builds this checkout with cargo and installs it (as before)
#   -h, --help        this help
#
# Equivalent variables: MCVIEW_VERSION, MCVIEW_INSTALL_PREFIX,
# MCVIEW_TARGET, MCVIEW_RELEASE_BASE, MCVIEW_FROM_SOURCE=1.
#
# It asks for no administrator privileges, sends no data and does not
# touch any agent's configuration.
set -eu

REPO=mcalza96/mcview
RELEASES_PAGE=https://github.com/$REPO/releases
DEFAULT_BASE=https://github.com/$REPO/releases/download
BASE=${MCVIEW_RELEASE_BASE:-$DEFAULT_BASE}
VERSION=${MCVIEW_VERSION:-}
TARGET=${MCVIEW_TARGET:-}
PREFIX_ARG=
FROM_SOURCE=${MCVIEW_FROM_SOURCE:-0}
SUPPORTED_TARGETS="aarch64-apple-darwin aarch64-unknown-linux-musl x86_64-apple-darwin x86_64-unknown-linux-gnu x86_64-unknown-linux-musl x86_64-pc-windows-msvc"

log() { echo "mcview-install: $*"; }
err() { echo "mcview-install: $*" >&2; }
die() { err "$@"; exit 1; }

usage() {
  cat <<'EOF'
Installs mcview without building: downloads the latest published release
for this system, verifies its sha256 and puts it in $PREFIX/bin.

Usage:
  curl -fsSL https://raw.githubusercontent.com/mcalza96/mcview/main/scripts/install.sh | sh
  sh scripts/install.sh [options]

Options:
  --version X.Y.Z   release to install (default: the latest published)
  --prefix DIR      prefix; the binary goes to DIR/bin (default ~/.local)
  --target TRIPLE   target to download (default: detected with uname)
  --base URL        download base (default: GitHub releases)
  --from-source     builds this checkout with cargo and installs it (as before)
  -h, --help        this help

Equivalent variables: MCVIEW_VERSION, MCVIEW_INSTALL_PREFIX,
MCVIEW_TARGET, MCVIEW_RELEASE_BASE, MCVIEW_FROM_SOURCE=1.
EOF
}

# --- Arguments.
while [ $# -gt 0 ]; do
  case $1 in
    --version)
      [ $# -ge 2 ] || die "missing value for --version"
      VERSION=$2; shift 2 ;;
    --version=*) VERSION=${1#*=}; shift ;;
    --prefix)
      [ $# -ge 2 ] || die "missing value for --prefix"
      PREFIX_ARG=$2; shift 2 ;;
    --prefix=*) PREFIX_ARG=${1#*=}; shift ;;
    --target)
      [ $# -ge 2 ] || die "missing value for --target"
      TARGET=$2; shift 2 ;;
    --target=*) TARGET=${1#*=}; shift ;;
    --base)
      [ $# -ge 2 ] || die "missing value for --base"
      BASE=$2; shift 2 ;;
    --base=*) BASE=${1#*=}; shift ;;
    --from-source) FROM_SOURCE=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) die "unknown option: $1 (use --help)" ;;
  esac
done

PREFIX=${PREFIX_ARG:-${MCVIEW_INSTALL_PREFIX:-}}
if [ -z "$PREFIX" ]; then
  [ -n "${HOME:-}" ] || die "HOME is not set; set --prefix DIR"
  PREFIX=$HOME/.local
fi
BIN_DIR=$PREFIX/bin
STATE_DIR=$PREFIX/share/mcview-rust

is_http() { case $1 in http://*|https://*) return 0 ;; esac; return 1; }

# Download an http(s)/file:// URL, or copy a local path.
fetch() {
  _url=$1
  _dest=$2
  case $_url in
    http://*|https://*|file://*)
      if command -v curl >/dev/null 2>&1; then
        curl -fsSL --retry 2 -o "$_dest" "$_url"
      elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$_dest" "$_url"
      else
        err "no curl or wget to download $_url"
        return 1
      fi
      ;;
    *) cp "$_url" "$_dest" ;;
  esac
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | cut -d' ' -f1
  elif command -v openssl >/dev/null 2>&1; then
    openssl dgst -sha256 "$1" | sed 's/.*= *//'
  else
    return 1
  fi
}

# Does this Linux use musl as its libc? Same check as `es_musl` in
# crates/cli/src/cmd_update.rs. libc.musl-* is Alpine's own name. Any
# other musl system only has the ld-musl-* loader, which a glibc system
# can also have (Debian's `musl` package), so there the glibc loader
# decides. MCVIEW_TEST_ROOT: another root, for the tests.
linux_musl() {
  _root=${MCVIEW_TEST_ROOT:-}
  for _libc in "$_root"/lib/libc.musl-* "$_root"/usr/lib/libc.musl-*; do
    [ -e "$_libc" ] && return 0
  done
  [ -e "$_root/lib64/ld-linux-x86-64.so.2" ] && return 1
  for _libc in "$_root"/lib/ld-musl-* "$_root"/usr/lib/ld-musl-*; do
    [ -e "$_libc" ] && return 0
  done
  return 1
}

# Keep this table in sync with objetivo_para in
# crates/cli/src/cmd_update.rs (a test fails if they drift): musl
# measured more than 10% slower than glibc (T-ONB-15), so glibc
# x86_64 keeps the gnu binary and musl is for musl systems and ARM64.
detect_target() {
  if [ -n "$TARGET" ]; then
    echo "$TARGET"
    return 0
  fi
  _os=$(uname -s 2>/dev/null || echo unknown)
  _arch=$(uname -m 2>/dev/null || echo unknown)
  case $_os/$_arch in
    Darwin/arm64|Darwin/aarch64) echo aarch64-apple-darwin ;;
    Darwin/x86_64) echo x86_64-apple-darwin ;;
    Linux/x86_64|Linux/amd64)
      if linux_musl; then echo x86_64-unknown-linux-musl; else echo x86_64-unknown-linux-gnu; fi ;;
    Linux/arm64|Linux/aarch64) echo aarch64-unknown-linux-musl ;;
    *) return 1 ;;
  esac
}

sin_binario() {
  _os=$(uname -s 2>/dev/null || echo unknown)
  _arch=$(uname -m 2>/dev/null || echo unknown)
  err "no published binary for this system ($_os/$_arch${TARGET:+, target $TARGET})."
  err "Published targets: $SUPPORTED_TARGETS"
  err "See $RELEASES_PAGE, or install from source:"
  err "  git clone https://github.com/$REPO && cd mcview && scripts/install.sh --from-source"
  exit 1
}

# The latest version, from the /releases/latest redirect: curl follows it
# and reports the final URL; wget prints the headers and the last Location
# is that same URL. With neither there is no way to find it out.
latest_tag() {
  _page=$1
  if command -v curl >/dev/null 2>&1; then
    _url=$(curl -fsSL -o /dev/null -w '%{url_effective}' "$_page/latest" 2>/dev/null || true)
  elif command -v wget >/dev/null 2>&1; then
    _url=$(wget -S -O /dev/null "$_page/latest" 2>&1 \
      | sed -n 's/^[[:space:]]*[Ll]ocation:[[:space:]]*//p' | tr -d '\r' | tail -n 1)
  else
    err "no curl or wget to find the latest version"
    return 1
  fi
  _tag=${_url##*/}
  _tag=${_tag#v}
  [ -n "$_tag" ] || return 1
  echo "$_tag"
}

latest_version() {
  if [ -n "$VERSION" ]; then
    echo "${VERSION#v}"
    return 0
  fi
  # A mirror may publish LATEST; GitHub does not, and there the redirect
  # of /releases/latest is followed (not the API, which is rate-limited).
  if fetch "$BASE/LATEST" "$TMP/latest" 2>/dev/null; then
    _v=$(head -n 1 "$TMP/latest" | sed 's/^v//' | tr -d ' \r')
    if [ -n "$_v" ]; then
      echo "$_v"
      return 0
    fi
  fi
  if is_http "$BASE"; then
    if _tag=$(latest_tag "${BASE%/download}"); then
      echo "$_tag"
      return 0
    fi
  fi
  return 1
}

# Are two paths the same file? Compare the resolved directory and the name.
same_file() {
  _d1=$(CDPATH= cd -- "$(dirname -- "$1")" 2>/dev/null && pwd -P) || return 1
  _d2=$(CDPATH= cd -- "$(dirname -- "$2")" 2>/dev/null && pwd -P) || return 1
  [ "$_d1/$(basename -- "$1")" = "$_d2/$(basename -- "$2")" ]
}

path_has() {
  case ":${PATH:-}:" in *":$1:"*) return 0 ;; esac
  return 1
}

# The next command to run: the full path to the installed binary, quoted
# when it holds characters a shell would split or expand on. It is only
# printed, never run: setup asks before it touches anything.
setup_cmd() {
  _bin=$BIN_DIR/mcview
  case $_bin in
    *[!A-Za-z0-9_@%+=:,./-]*)
      _quoted=$(printf '%s' "$_bin" | sed 's/\\/\\\\/g; s/"/\\"/g; s/`/\\`/g; s/\$/\\$/g')
      printf '"%s" setup' "$_quoted" ;;
    *) printf '%s setup' "$_bin" ;;
  esac
}

report_final() {
  _installed=$1
  echo
  log "mcview $_installed installed at $BIN_DIR/mcview"
  if [ -z "${PATH:-}" ]; then
    echo "PATH: PATH is not set. Add this line to your ~/.profile (or ~/.zshrc):"
    echo "  export PATH=\"$BIN_DIR:\$PATH\""
  else
    _found=$(command -v mcview 2>/dev/null || true)
    if [ -z "$_found" ]; then
      echo "PATH: $BIN_DIR is not in your PATH. Add this line to your ~/.profile (or ~/.zshrc):"
      echo "  export PATH=\"$BIN_DIR:\$PATH\""
      echo "  (in zsh, ~/.zshrc; in bash, ~/.bashrc or ~/.profile)"
    elif same_file "$_found" "$BIN_DIR/mcview"; then
      echo "PATH: OK ($BIN_DIR)"
    else
      echo "WARNING: another mcview at $_found shadows the newly installed one ($BIN_DIR/mcview)."
      echo "  Remove that folder from PATH, or uninstall that version."
      if ! path_has "$BIN_DIR"; then
        echo "  Or put the new folder first with this line:"
        echo "  export PATH=\"$BIN_DIR:\$PATH\""
      fi
    fi
  fi
  echo "Next step: $(setup_cmd) (in your project)"
}

# Backup of the previous binary (only the first time: reinstalling over
# Rust does not overwrite the Python/pipx backup). It backs up a previous
# symlink or python-shebang script; a previous Mach-O/ELF binary is not
# backed up (uninstall.sh then falls back to re-linking the pipx venv or
# reinstalling it editable).
backup_prev() {
  _name=$1
  _dest=$BIN_DIR/$_name
  _backup=$STATE_DIR/prev-$_name
  if [ -e "$_backup" ] || [ -L "$_backup" ]; then return 0; fi
  if [ -L "$_dest" ]; then
    cp -P "$_dest" "$_backup"
    log "backed up $_dest (symlink) -> $_backup"
  elif [ -f "$_dest" ] && head -n 1 "$_dest" 2>/dev/null | grep -q python; then
    cp -P "$_dest" "$_backup"
    log "backed up $_dest (python script) -> $_backup"
  elif [ -e "$_dest" ]; then
    log "$_dest already exists and is neither a symlink nor a python script; not backed up (pipx rollback, see uninstall.sh)"
  fi
}

# mcview-extract was retired after 0.3.2: it is no longer installed. Is
# the one in $BIN_DIR, byte for byte, the one this installer copied?
extract_propio() { # <carpeta temporal, sin crear>
  _viejo=$BIN_DIR/mcview-extract
  [ -f "$_viejo" ] && [ ! -L "$_viejo" ] || return 1
  _suma=$(sha256_of "$_viejo") || return 1
  # From source: it was recorded and came out of target/release.
  if [ "$FROM_SOURCE" = 1 ] && [ -f "$TARGET_DIR/mcview-extract" ] \
    && grep -q '^mcview-extract ' "$STATE_DIR/installed-version.txt" 2>/dev/null \
    && [ "$(sha256_of "$TARGET_DIR/mcview-extract")" = "$_suma" ]; then
    return 0
  fi
  # From a release: where it was downloaded from and its sha256 were
  # recorded. It is downloaded again and compared with the one it brought.
  [ -s "$STATE_DIR/installed-origin.txt" ] && [ -s "$STATE_DIR/installed-sha.txt" ] || return 1
  mkdir "$1" || return 1
  fetch "$(head -n 1 "$STATE_DIR/installed-origin.txt")" "$1/previo.tar.gz" 2>/dev/null || return 1
  [ "$(sha256_of "$1/previo.tar.gz")" = "$(head -n 1 "$STATE_DIR/installed-sha.txt")" ] || return 1
  tar -xzf "$1/previo.tar.gz" -C "$1" 2>/dev/null || return 1
  _previo=$(find "$1" -type f -name mcview-extract | head -n 1)
  [ -n "$_previo" ] && [ "$(sha256_of "$_previo")" = "$_suma" ]
}

# Removes the mcview-extract of a previous version. If there is no record
# that the installer put it there, it is left and a warning is printed.
# Runs before $STATE_DIR is rewritten.
retirar_extract() { # <carpeta temporal, sin crear>
  _viejo=$BIN_DIR/mcview-extract
  [ -e "$_viejo" ] || [ -L "$_viejo" ] || return 0
  if extract_propio "$1" && rm -f "$_viejo"; then
    log "removed $_viejo: mcview no longer ships it"
  else
    log "warning: mcview no longer ships mcview-extract and $_viejo is left as it is:"
    log "  there is no record that this installer put it there. Delete it by hand if it is mcview's."
  fi
}

# What this installer put there. Without this file, it was put by 0.3.2 or
# earlier, which also installed mcview-extract (uninstall.sh reads it).
anotar_instalados() { printf 'mcview\n' > "$STATE_DIR/installed-files.txt"; }

install_from_release() {
  TMP=$(mktemp -d "${TMPDIR:-/tmp}/mcview-install.XXXXXX") \
    || die "could not create a temporary directory"
  trap 'rm -rf "$TMP"' EXIT INT TERM HUP

  TARGET=$(detect_target) || sin_binario
  VERSION=$(latest_version) || die "could not find the latest version (no network?).
  Pin one with --version X.Y.Z, or see $RELEASES_PAGE"

  ASSET=mcview-$VERSION-$TARGET.tar.gz
  URL=$BASE/v$VERSION/$ASSET

  log "downloading mcview $VERSION for $TARGET..."
  fetch "$URL" "$TMP/$ASSET" || die "could not download $URL
  Does version $VERSION exist for $TARGET? See $RELEASES_PAGE
  or pin another version with --version X.Y.Z"
  fetch "$URL.sha256" "$TMP/$ASSET.sha256" \
    || die "could not download the sha256: $URL.sha256"

  EXPECTED=$(cut -d' ' -f1 < "$TMP/$ASSET.sha256" | tr -d '\r' | tr 'A-F' 'a-f')
  [ -n "$EXPECTED" ] || die "the sha256 file is empty: $URL.sha256"
  case $EXPECTED in
    *[!0-9a-f]*) die "the published sha256 could not be read: '$EXPECTED'" ;;
  esac
  [ ${#EXPECTED} -eq 64 ] || die "the published sha256 is not 64 characters long: '$EXPECTED'"
  ACTUAL=$(sha256_of "$TMP/$ASSET") \
    || die "no sha256sum, shasum or openssl to verify the download"
  ACTUAL=$(echo "$ACTUAL" | tr 'A-F' 'a-f')
  if [ "$EXPECTED" != "$ACTUAL" ]; then
    die "sha256 mismatch for $ASSET
  expected: $EXPECTED
  got: $ACTUAL
  The download arrived truncated or corrupt. Nothing was installed: the
  previous mcview is untouched. Try again: $URL"
  fi

  mkdir "$TMP/x"
  tar -xzf "$TMP/$ASSET" -C "$TMP/x" 2>/dev/null \
    || die "could not unpack $ASSET (truncated download?). Nothing was installed."
  SRC=$(find "$TMP/x" -type f -name mcview | head -n 1)
  [ -n "$SRC" ] || die "$ASSET does not contain the mcview binary. Nothing was installed."

  mkdir -p "$BIN_DIR" "$STATE_DIR"
  backup_prev mcview
  stage_bin() { # <origen> <nombre>
    _tmp=$BIN_DIR/.$2.tmp.$$
    cp "$1" "$_tmp" || { rm -f "$_tmp"; die "could not copy $1 to $BIN_DIR"; }
    chmod 755 "$_tmp"
    if ! "$_tmp" --version > "$TMP/version.out" 2> "$TMP/version.err"; then
      rm -f "$_tmp"
      die "the downloaded binary does not run on this system: $(cat "$TMP/version.err")"
    fi
    mv -f "$_tmp" "$BIN_DIR/$2"
    log "installed $BIN_DIR/$2"
  }
  stage_bin "$SRC" mcview
  retirar_extract "$TMP/previo"

  INSTALLED=$(tr -d '\r\n' < "$TMP/version.out")
  printf '%s\n' "$ACTUAL" > "$STATE_DIR/installed-sha.txt"
  printf 'mcview %s\n' "$INSTALLED" > "$STATE_DIR/installed-version.txt"
  printf '%s\n' "$URL" > "$STATE_DIR/installed-origin.txt"
  anotar_instalados
  report_final "$INSTALLED"
}

install_from_source() {
  [ -f "$0" ] || die "--from-source needs the repo: clone it and run
  scripts/install.sh --from-source (curl | sh does not work)"
  ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
  TARGET_DIR=$ROOT/target/release

  command -v cargo >/dev/null 2>&1 || die "cargo is missing from PATH.
  Build from source with --from-source, or install the release binary:
  curl -fsSL https://raw.githubusercontent.com/$REPO/main/scripts/install.sh | sh"

  # The crate version, or the workspace one if the crate inherits it.
  version_de() {
    _v=$(grep -m1 '^version *=' "$1" | sed 's/.*"\(.*\)".*/\1/')
    [ -n "$_v" ] || _v=$(grep -m1 '^version *=' "$ROOT/Cargo.toml" | sed 's/.*"\(.*\)".*/\1/')
    echo "$_v"
  }
  CLI_VERSION=$(version_de "$ROOT/crates/cli/Cargo.toml")
  GIT_SHA=$(git -C "$ROOT" rev-parse HEAD 2>/dev/null || echo "no-git")

  log "building the release (mcview $CLI_VERSION, sha $GIT_SHA)..."
  cargo build --release --locked --manifest-path "$ROOT/Cargo.toml" -p mcview-cli

  [ -x "$TARGET_DIR/mcview" ] || die "missing $TARGET_DIR/mcview after building"

  mkdir -p "$BIN_DIR" "$STATE_DIR"

  PROBE=$(mktemp -d "${TMPDIR:-/tmp}/mcview-install-probe.XXXXXX")
  trap 'rm -rf "$PROBE"' EXIT INT TERM HUP
  backup_prev mcview
  retirar_extract "$PROBE/previo"
  printf '%s\n' "$GIT_SHA" > "$STATE_DIR/installed-sha.txt"
  printf 'mcview %s\n' "$CLI_VERSION" > "$STATE_DIR/installed-version.txt"
  anotar_instalados

  # Atomic installation (tmp + rename in the same directory).
  install_bin() {
    _name=$1
    _tmp=$BIN_DIR/.$_name.tmp.$$
    cp "$TARGET_DIR/$_name" "$_tmp"
    chmod 755 "$_tmp"
    mv -f "$_tmp" "$BIN_DIR/$_name"
    log "installed $BIN_DIR/$_name"
  }
  install_bin mcview

  # Verification.
  fail() { die "VERIFICATION FAILED: $1"; }
  [ -x "$BIN_DIR/mcview" ] || fail "$BIN_DIR/mcview is not executable"
  "$BIN_DIR/mcview" --help >/dev/null 2>&1 || fail "mcview --help exited != 0"

  printf '%s\n%s\n' \
    '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' \
    '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}' \
    | "$BIN_DIR/mcview" --mcp > "$PROBE/mcp.out" 2> "$PROBE/mcp.err" \
    || fail "mcview --mcp did not answer"
  TOOLS_EXPECTED=$(sed -n 's/.*"name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$ROOT/crates/cli/src/mcp_tools.json")
  [ -n "$TOOLS_EXPECTED" ] || fail "could not read the versioned tools"
  # tools/list offers part of them: the others answer a call by name.
  TOOL_COUNT=0
  for tool in $TOOLS_EXPECTED; do
    if grep -q "\"$tool\"" "$PROBE/mcp.out"; then TOOL_COUNT=$((TOOL_COUNT + 1)); fi
  done
  [ "$TOOL_COUNT" -gt 0 ] || fail "tools/list offers none of the versioned tools"
  log "mcview --mcp tools/list OK ($TOOL_COUNT tools)"

  report_final "$CLI_VERSION"
  echo
  echo "Rollback: scripts/uninstall.sh (restores the pipx backup or"
  echo "reinstalls it editable; it does not delete the pipx venv)."
  # Issue #163: what it says about the MCP clients comes from reading their files.
  if [ -f "$ROOT/scripts/revisar_mcp.sh" ]; then
    sh "$ROOT/scripts/revisar_mcp.sh" "$BIN_DIR"
  fi
}

if [ "$FROM_SOURCE" = 1 ]; then
  install_from_source
else
  install_from_release
fi
