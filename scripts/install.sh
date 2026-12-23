#!/bin/sh
# Instala mcview sin compilar: descarga la última release publicada para
# este sistema, verifica su sha256 y la deja en $PREFIX/bin (T-RUST-19DO).
#
# Uso:
#   curl -fsSL https://raw.githubusercontent.com/mcalza96/mcview/main/scripts/install.sh | sh
#   sh scripts/install.sh [opciones]
#
# Opciones:
#   --version X.Y.Z   release a instalar (default: la última publicada)
#   --prefix DIR      prefijo; el binario va a DIR/bin (default ~/.local)
#   --target TRIPLE   objetivo a descargar (default: detectado con uname)
#   --base URL        base de las descargas (default: releases de GitHub)
#   --from-source     compila este checkout con cargo e instala (como antes)
#   -h, --help        esta ayuda
#
# Variables equivalentes: MCVIEW_VERSION, MCVIEW_INSTALL_PREFIX,
# MCVIEW_TARGET, MCVIEW_RELEASE_BASE, MCVIEW_FROM_SOURCE=1.
#
# No pide privilegios de administrador, no envía datos y no toca la
# configuración de ningún agente.
set -eu

REPO=mcalza96/mcview
RELEASES_PAGE=https://github.com/$REPO/releases
DEFAULT_BASE=https://github.com/$REPO/releases/download
BASE=${MCVIEW_RELEASE_BASE:-$DEFAULT_BASE}
VERSION=${MCVIEW_VERSION:-}
TARGET=${MCVIEW_TARGET:-}
PREFIX_ARG=
FROM_SOURCE=${MCVIEW_FROM_SOURCE:-0}
SUPPORTED_TARGETS="aarch64-apple-darwin x86_64-apple-darwin x86_64-unknown-linux-gnu x86_64-pc-windows-msvc"

log() { echo "mcview-install: $*"; }
err() { echo "mcview-install: $*" >&2; }
die() { err "$@"; exit 1; }

usage() {
  cat <<'EOF'
Instala mcview sin compilar: descarga la última release publicada para
este sistema, verifica su sha256 y la deja en $PREFIX/bin.

Uso:
  curl -fsSL https://raw.githubusercontent.com/mcalza96/mcview/main/scripts/install.sh | sh
  sh scripts/install.sh [opciones]

Opciones:
  --version X.Y.Z   release a instalar (default: la última publicada)
  --prefix DIR      prefijo; el binario va a DIR/bin (default ~/.local)
  --target TRIPLE   objetivo a descargar (default: detectado con uname)
  --base URL        base de las descargas (default: releases de GitHub)
  --from-source     compila este checkout con cargo e instala (como antes)
  -h, --help        esta ayuda

Variables equivalentes: MCVIEW_VERSION, MCVIEW_INSTALL_PREFIX,
MCVIEW_TARGET, MCVIEW_RELEASE_BASE, MCVIEW_FROM_SOURCE=1.
EOF
}

# --- Argumentos.
while [ $# -gt 0 ]; do
  case $1 in
    --version)
      [ $# -ge 2 ] || die "falta el valor de --version"
      VERSION=$2; shift 2 ;;
    --version=*) VERSION=${1#*=}; shift ;;
    --prefix)
      [ $# -ge 2 ] || die "falta el valor de --prefix"
      PREFIX_ARG=$2; shift 2 ;;
    --prefix=*) PREFIX_ARG=${1#*=}; shift ;;
    --target)
      [ $# -ge 2 ] || die "falta el valor de --target"
      TARGET=$2; shift 2 ;;
    --target=*) TARGET=${1#*=}; shift ;;
    --base)
      [ $# -ge 2 ] || die "falta el valor de --base"
      BASE=$2; shift 2 ;;
    --base=*) BASE=${1#*=}; shift ;;
    --from-source) FROM_SOURCE=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) die "opción desconocida: $1 (usa --help)" ;;
  esac
done

PREFIX=${PREFIX_ARG:-${MCVIEW_INSTALL_PREFIX:-}}
if [ -z "$PREFIX" ]; then
  [ -n "${HOME:-}" ] || die "HOME no está definido; fija --prefix DIR"
  PREFIX=$HOME/.local
fi
BIN_DIR=$PREFIX/bin
STATE_DIR=$PREFIX/share/mcview-rust

is_http() { case $1 in http://*|https://*) return 0 ;; esac; return 1; }

# Descarga una URL http(s)/file:// o copia una ruta local.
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
        err "no hay curl ni wget para descargar $_url"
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

detect_target() {
  if [ -n "$TARGET" ]; then
    echo "$TARGET"
    return 0
  fi
  _os=$(uname -s 2>/dev/null || echo desconocido)
  _arch=$(uname -m 2>/dev/null || echo desconocida)
  case $_os/$_arch in
    Darwin/arm64|Darwin/aarch64) echo aarch64-apple-darwin ;;
    Darwin/x86_64) echo x86_64-apple-darwin ;;
    Linux/x86_64|Linux/amd64) echo x86_64-unknown-linux-gnu ;;
    *) return 1 ;;
  esac
}

sin_binario() {
  _os=$(uname -s 2>/dev/null || echo desconocido)
  _arch=$(uname -m 2>/dev/null || echo desconocida)
  err "no hay binario publicado para este sistema ($_os/$_arch${TARGET:+, objetivo $TARGET})."
  err "Objetivos publicados: $SUPPORTED_TARGETS"
  err "Revisa $RELEASES_PAGE o instala desde el código:"
  err "  git clone https://github.com/$REPO && cd mcview && scripts/install.sh --from-source"
  exit 1
}

# La última versión, desde el redirect de /releases/latest: curl lo sigue
# y dice la URL final; wget imprime las cabeceras y la última Location es
# esa misma URL. Con ninguno de los dos no hay forma de averiguarla.
latest_tag() {
  _page=$1
  if command -v curl >/dev/null 2>&1; then
    _url=$(curl -fsSL -o /dev/null -w '%{url_effective}' "$_page/latest" 2>/dev/null || true)
  elif command -v wget >/dev/null 2>&1; then
    _url=$(wget -S -O /dev/null "$_page/latest" 2>&1 \
      | sed -n 's/^[[:space:]]*[Ll]ocation:[[:space:]]*//p' | tr -d '\r' | tail -n 1)
  else
    err "no hay curl ni wget para averiguar la última versión"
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
  # Un espejo puede publicar LATEST; GitHub no, y ahí se sigue el redirect
  # de /releases/latest (sin la API, que tiene límite de peticiones).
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

# ¿Dos rutas son el mismo archivo? Compara el directorio resuelto y el nombre.
same_file() {
  _d1=$(CDPATH= cd -- "$(dirname -- "$1")" 2>/dev/null && pwd -P) || return 1
  _d2=$(CDPATH= cd -- "$(dirname -- "$2")" 2>/dev/null && pwd -P) || return 1
  [ "$_d1/$(basename -- "$1")" = "$_d2/$(basename -- "$2")" ]
}

path_has() {
  case ":${PATH:-}:" in *":$1:"*) return 0 ;; esac
  return 1
}

report_final() {
  _installed=$1
  echo
  log "mcview $_installed instalado en $BIN_DIR/mcview"
  if [ -z "${PATH:-}" ]; then
    echo "PATH: no está definido. Agrega esta línea a tu ~/.profile (o ~/.zshrc):"
    echo "  export PATH=\"$BIN_DIR:\$PATH\""
    return 0
  fi
  _found=$(command -v mcview 2>/dev/null || true)
  if [ -z "$_found" ]; then
    echo "PATH: $BIN_DIR no está en tu PATH. Agrega esta línea a tu ~/.profile (o ~/.zshrc):"
    echo "  export PATH=\"$BIN_DIR:\$PATH\""
    echo "  (en zsh, ~/.zshrc; en bash, ~/.bashrc o ~/.profile)"
  elif same_file "$_found" "$BIN_DIR/mcview"; then
    echo "PATH: OK ($BIN_DIR)"
  else
    echo "OJO: otro mcview en $_found tapa al recién instalado ($BIN_DIR/mcview)."
    echo "  Quita esa carpeta del PATH o desinstala esa versión."
    if ! path_has "$BIN_DIR"; then
      echo "  O ponlo primero con esta línea:"
      echo "  export PATH=\"$BIN_DIR:\$PATH\""
    fi
  fi
  echo "Siguiente paso: mcview --init (dentro de tu proyecto)"
}

# Respaldo del binario anterior (solo la primera vez: al reinstalar sobre
# Rust no se pisa el respaldo de Python/pipx). Se respalda si lo anterior es
# un symlink o un script con shebang de python; un binario Mach-O/ELF previo
# no se respalda (uninstall.sh cae entonces a re-enlazar el venv de pipx o a
# reinstalarlo editable).
backup_prev() {
  _name=$1
  _dest=$BIN_DIR/$_name
  _backup=$STATE_DIR/prev-$_name
  if [ -e "$_backup" ] || [ -L "$_backup" ]; then return 0; fi
  if [ -L "$_dest" ]; then
    cp -P "$_dest" "$_backup"
    log "respaldo $_dest (symlink) -> $_backup"
  elif [ -f "$_dest" ] && head -n 1 "$_dest" 2>/dev/null | grep -q python; then
    cp -P "$_dest" "$_backup"
    log "respaldo $_dest (script python) -> $_backup"
  elif [ -e "$_dest" ]; then
    log "$_dest ya existe y no es symlink ni script python; no se respalda (rollback vía pipx, ver uninstall.sh)"
  fi
}

# mcview-extract se retiró después de la 0.3.2: ya no se instala. ¿El que
# está en $BIN_DIR es, byte a byte, el que copió este instalador?
extract_propio() { # <carpeta temporal, sin crear>
  _viejo=$BIN_DIR/mcview-extract
  [ -f "$_viejo" ] && [ ! -L "$_viejo" ] || return 1
  _suma=$(sha256_of "$_viejo") || return 1
  # Desde el código: quedó anotado y salió de target/release.
  if [ "$FROM_SOURCE" = 1 ] && [ -f "$TARGET_DIR/mcview-extract" ] \
    && grep -q '^mcview-extract ' "$STATE_DIR/installed-version.txt" 2>/dev/null \
    && [ "$(sha256_of "$TARGET_DIR/mcview-extract")" = "$_suma" ]; then
    return 0
  fi
  # Desde una release: quedó anotado de dónde se bajó y su sha256. Se baja
  # de nuevo y se compara con el que traía.
  [ -s "$STATE_DIR/installed-origin.txt" ] && [ -s "$STATE_DIR/installed-sha.txt" ] || return 1
  mkdir "$1" || return 1
  fetch "$(head -n 1 "$STATE_DIR/installed-origin.txt")" "$1/previo.tar.gz" 2>/dev/null || return 1
  [ "$(sha256_of "$1/previo.tar.gz")" = "$(head -n 1 "$STATE_DIR/installed-sha.txt")" ] || return 1
  tar -xzf "$1/previo.tar.gz" -C "$1" 2>/dev/null || return 1
  _previo=$(find "$1" -type f -name mcview-extract | head -n 1)
  [ -n "$_previo" ] && [ "$(sha256_of "$_previo")" = "$_suma" ]
}

# Quita el mcview-extract de una versión anterior. Si no consta que lo puso
# el instalador, lo deja y avisa. Va antes de reescribir $STATE_DIR.
retirar_extract() { # <carpeta temporal, sin crear>
  _viejo=$BIN_DIR/mcview-extract
  [ -e "$_viejo" ] || [ -L "$_viejo" ] || return 0
  if extract_propio "$1" && rm -f "$_viejo"; then
    log "retirado $_viejo: mcview ya no lo trae"
  else
    log "aviso: mcview ya no trae mcview-extract y $_viejo queda como está:"
    log "  no consta que lo pusiera este instalador. Si es de mcview, bórralo a mano."
  fi
}

# Lo que puso este instalador. Sin este archivo, lo puso uno de la 0.3.2 o
# anterior, que además instalaba mcview-extract (lo lee uninstall.sh).
anotar_instalados() { printf 'mcview\n' > "$STATE_DIR/installed-files.txt"; }

install_from_release() {
  TMP=$(mktemp -d "${TMPDIR:-/tmp}/mcview-install.XXXXXX") \
    || die "no se pudo crear un directorio temporal"
  trap 'rm -rf "$TMP"' EXIT INT TERM HUP

  TARGET=$(detect_target) || sin_binario
  VERSION=$(latest_version) || die "no se pudo averiguar la última versión (¿sin red?).
  Fija una con --version X.Y.Z o revisa $RELEASES_PAGE"

  ASSET=mcview-$VERSION-$TARGET.tar.gz
  URL=$BASE/v$VERSION/$ASSET

  log "descargando mcview $VERSION para $TARGET..."
  fetch "$URL" "$TMP/$ASSET" || die "no se pudo descargar $URL
  ¿Existe la versión $VERSION para $TARGET? Revisa $RELEASES_PAGE
  o fija otra versión con --version X.Y.Z"
  fetch "$URL.sha256" "$TMP/$ASSET.sha256" \
    || die "no se pudo descargar el sha256: $URL.sha256"

  EXPECTED=$(cut -d' ' -f1 < "$TMP/$ASSET.sha256" | tr -d '\r' | tr 'A-F' 'a-f')
  [ -n "$EXPECTED" ] || die "el archivo sha256 está vacío: $URL.sha256"
  case $EXPECTED in
    *[!0-9a-f]*) die "el sha256 publicado no se entiende: '$EXPECTED'" ;;
  esac
  [ ${#EXPECTED} -eq 64 ] || die "el sha256 publicado no mide 64 caracteres: '$EXPECTED'"
  ACTUAL=$(sha256_of "$TMP/$ASSET") \
    || die "no hay sha256sum, shasum ni openssl para verificar la descarga"
  ACTUAL=$(echo "$ACTUAL" | tr 'A-F' 'a-f')
  if [ "$EXPECTED" != "$ACTUAL" ]; then
    die "sha256 no coincide para $ASSET
  esperado: $EXPECTED
  obtenido: $ACTUAL
  La descarga llegó cortada o corrupta. No se instaló nada: el mcview anterior
  sigue intacto. Reintenta: $URL"
  fi

  mkdir "$TMP/x"
  tar -xzf "$TMP/$ASSET" -C "$TMP/x" 2>/dev/null \
    || die "no se pudo descomprimir $ASSET (¿descarga cortada?). No se instaló nada."
  SRC=$(find "$TMP/x" -type f -name mcview | head -n 1)
  [ -n "$SRC" ] || die "$ASSET no trae el binario mcview. No se instaló nada."

  mkdir -p "$BIN_DIR" "$STATE_DIR"
  backup_prev mcview
  stage_bin() { # <origen> <nombre>
    _tmp=$BIN_DIR/.$2.tmp.$$
    cp "$1" "$_tmp" || { rm -f "$_tmp"; die "no se pudo copiar $1 a $BIN_DIR"; }
    chmod 755 "$_tmp"
    if ! "$_tmp" --version > "$TMP/version.out" 2> "$TMP/version.err"; then
      rm -f "$_tmp"
      die "el binario descargado no se ejecuta en este sistema: $(cat "$TMP/version.err")"
    fi
    mv -f "$_tmp" "$BIN_DIR/$2"
    log "instalado $BIN_DIR/$2"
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
  [ -f "$0" ] || die "--from-source necesita el repo: clónalo y corre
  scripts/install.sh --from-source (no sirve por curl | sh)"
  ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
  TARGET_DIR=$ROOT/target/release

  command -v cargo >/dev/null 2>&1 || die "falta cargo en el PATH.
  Compila desde el código con --from-source, o instala la release sin compilar:
  curl -fsSL https://raw.githubusercontent.com/$REPO/main/scripts/install.sh | sh"

  # La versión del crate, o la del workspace si el crate la hereda.
  version_de() {
    _v=$(grep -m1 '^version *=' "$1" | sed 's/.*"\(.*\)".*/\1/')
    [ -n "$_v" ] || _v=$(grep -m1 '^version *=' "$ROOT/Cargo.toml" | sed 's/.*"\(.*\)".*/\1/')
    echo "$_v"
  }
  CLI_VERSION=$(version_de "$ROOT/crates/cli/Cargo.toml")
  GIT_SHA=$(git -C "$ROOT" rev-parse HEAD 2>/dev/null || echo "sin-git")

  log "compilando release (mcview $CLI_VERSION, sha $GIT_SHA)..."
  cargo build --release --locked --manifest-path "$ROOT/Cargo.toml" -p mcview-cli

  [ -x "$TARGET_DIR/mcview" ] || die "falta $TARGET_DIR/mcview tras compilar"

  mkdir -p "$BIN_DIR" "$STATE_DIR"

  PROBE=$(mktemp -d "${TMPDIR:-/tmp}/mcview-install-probe.XXXXXX")
  trap 'rm -rf "$PROBE"' EXIT INT TERM HUP
  backup_prev mcview
  retirar_extract "$PROBE/previo"
  printf '%s\n' "$GIT_SHA" > "$STATE_DIR/installed-sha.txt"
  printf 'mcview %s\n' "$CLI_VERSION" > "$STATE_DIR/installed-version.txt"
  anotar_instalados

  # Instalación atómica (tmp + rename en el mismo directorio).
  install_bin() {
    _name=$1
    _tmp=$BIN_DIR/.$_name.tmp.$$
    cp "$TARGET_DIR/$_name" "$_tmp"
    chmod 755 "$_tmp"
    mv -f "$_tmp" "$BIN_DIR/$_name"
    log "instalado $BIN_DIR/$_name"
  }
  install_bin mcview

  # Verificación.
  fail() { die "VERIFICACIÓN FALLÓ: $1"; }
  [ -x "$BIN_DIR/mcview" ] || fail "$BIN_DIR/mcview no es ejecutable"
  "$BIN_DIR/mcview" --help >/dev/null 2>&1 || fail "mcview --help salió != 0"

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
  log "mcview --mcp tools/list OK ($TOOL_COUNT herramientas)"

  report_final "$CLI_VERSION"
  echo
  echo "Rollback: scripts/uninstall.sh (restaura el respaldo de pipx o lo"
  echo "reinstala editable; no borra el venv de pipx)."
  # Issue #163: lo que dice de los clientes MCP sale de leer sus archivos.
  if [ -f "$ROOT/scripts/revisar_mcp.sh" ]; then
    sh "$ROOT/scripts/revisar_mcp.sh" "$BIN_DIR"
  fi
}

if [ "$FROM_SOURCE" = 1 ]; then
  install_from_source
else
  install_from_release
fi
