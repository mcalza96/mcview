#!/bin/sh
# Tests de scripts/install.sh contra una release falsa servida en local
# (file://), sin red (T-RUST-19DO).
#
# Uso: sh scripts/tests/install_test.sh
#
# Nunca toca el HOME real: cada corrida usa un HOME y un prefijo temporales.
set -u

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
INSTALL=$ROOT/scripts/install.sh
UNINSTALL=$ROOT/scripts/uninstall.sh
TMP=$(mktemp -d "${TMPDIR:-/tmp}/mcview-install-test.XXXXXX")
trap 'rm -rf "$TMP"' EXIT INT TERM HUP

fallos=0
ok() { echo "ok - $*"; }
falla() { echo "FALLA - $*"; fallos=$((fallos + 1)); }

case $(uname -s)/$(uname -m) in
  Darwin/arm64|Darwin/aarch64) TRIPLE=aarch64-apple-darwin ;;
  Darwin/x86_64) TRIPLE=x86_64-apple-darwin ;;
  Linux/x86_64|Linux/amd64)
    # La elección según la libc se prueba en el caso 6c con raíces falsas.
    if [ -e /lib64/ld-linux-x86-64.so.2 ]; then TRIPLE=x86_64-unknown-linux-gnu; else TRIPLE=x86_64-unknown-linux-musl; fi ;;
  Linux/arm64|Linux/aarch64) TRIPLE=aarch64-unknown-linux-musl ;;
  *) echo "install_test: sin release falsa para $(uname -s)/$(uname -m)"; exit 0 ;;
esac

# PATH acotado pero con todo lo que usan el instalador y el test.
PATH_BASE=/usr/bin:/bin:/usr/sbin:/sbin
HOME_DIR=$TMP/home
mkdir -p "$HOME_DIR"

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | cut -d' ' -f1
  else
    openssl dgst -sha256 "$1" | sed 's/.*= *//'
  fi
}

REL=$TMP/releases
mkdir -p "$REL"
printf '0.3.0\n' > "$REL/LATEST"

# Hasta la 0.3.2 los paquetes traían también mcview-extract.
make_release() { # <version> [triple]
  _v=$1
  _t=${2:-$TRIPLE}
  _dir=$REL/v$_v
  _stage=$TMP/stage/mcview-$_v-$_t
  mkdir -p "$_dir" "$_stage"
  cat > "$_stage/mcview" <<EOF
#!/bin/sh
if [ "\${1:-}" = "--version" ]; then
  echo "$_v"
  exit 0
fi
echo "mcview falso $_v"
EOF
  chmod 755 "$_stage/mcview"
  if [ "$_v" = 0.2.0 ]; then
    printf '#!/bin/sh\necho "{}"\n' > "$_stage/mcview-extract"
    chmod 755 "$_stage/mcview-extract"
  fi
  ( cd "$TMP/stage" && tar -czf "$_dir/mcview-$_v-$_t.tar.gz" "mcview-$_v-$_t" )
  _h=$(sha256_of "$_dir/mcview-$_v-$_t.tar.gz")
  printf '%s  %s\n' "$_h" "mcview-$_v-$_t.tar.gz" > "$_dir/mcview-$_v-$_t.tar.gz.sha256"
}

make_release 0.3.0
make_release 0.2.0
make_release 0.3.0 aarch64-unknown-linux-musl
for t in gnu musl; do [ "$TRIPLE" = x86_64-unknown-linux-$t ] || make_release 0.3.0 x86_64-unknown-linux-$t; done

OUT=$TMP/out.txt

# Una corrida del instalador con HOME y release falsos (prefijo por --prefix).
instala() { # <args...>
  HOME=$HOME_DIR MCVIEW_INSTALL_PREFIX='' MCVIEW_VERSION='' MCVIEW_TARGET='' \
    MCVIEW_RELEASE_BASE="file://$REL" PATH=${TEST_PATH:-$PATH_BASE} \
    sh "$INSTALL" "$@"
}

# --- 1. Instalación correcta de la última release, sin compilar.
P1=$TMP/p1
instala --prefix "$P1" > "$OUT" 2>&1
code=$?
echo "## instala la última release (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] || falla "instalar la última release salió $code"
[ -x "$P1/bin/mcview" ] && ok "deja $P1/bin/mcview ejecutable" || falla "no quedó mcview en $P1/bin"
v=$("$P1/bin/mcview" --version 2>&1)
[ "$v" = "0.3.0" ] && ok "mcview --version = 0.3.0" || falla "mcview --version dio '$v'"
grep -q 'is not in your PATH' "$OUT" && ok "warns that the folder is not in PATH" || falla "did not warn about PATH"
grep -q "export PATH=\"$P1/bin:" "$OUT" && ok "prints the exact PATH line" || falla "did not print the PATH line"
grep -q "$P1/bin/mcview setup" "$OUT" && ok "ends with the full-path setup command" || falla "does not end with the full-path setup command"

# --- 2. La carpeta ya está en el PATH.
HOME=$HOME_DIR MCVIEW_INSTALL_PREFIX='' MCVIEW_VERSION='' MCVIEW_TARGET='' \
  MCVIEW_RELEASE_BASE="file://$REL" PATH=$P1/bin:$PATH_BASE \
  sh "$INSTALL" --prefix "$P1" > "$OUT" 2>&1
code=$?
echo "## con la carpeta ya en el PATH (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] || falla "reinstalar con PATH correcto salió $code"
grep -q 'PATH: OK' "$OUT" && ok "reconoce el PATH correcto" || falla "no reconoció el PATH correcto"

# --- 3. Otro mcview delante en el PATH.
mkdir -p "$TMP/otro"
printf '#!/bin/sh\necho 9.9.9\n' > "$TMP/otro/mcview"
chmod 755 "$TMP/otro/mcview"
TEST_PATH=$TMP/otro:$PATH_BASE
instala --prefix "$P1" > "$OUT" 2>&1
code=$?
echo "## con otro mcview delante (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] || falla "instalar con otro mcview delante salió $code"
grep -q "$TMP/otro/mcview" "$OUT" && ok "nombra el mcview que tapa" || falla "no nombró el mcview que tapa"
grep -q "export PATH=\"$P1/bin:" "$OUT" \
  && ok "con otro mcview delante, da la línea para poner la carpeta nueva primero" \
  || falla "no dio la línea del PATH con otro mcview delante"
TEST_PATH=

# PATH sin una herramienta: enlaces a todo lo demás, para probar como en
# una máquina que no la tiene instalada.
path_sin() { # <dir destino> <herramientas a excluir...>
  _dst=$1
  shift
  mkdir -p "$_dst"
  _ifs=$IFS
  IFS=:
  for _d in $PATH; do
    IFS=$_ifs
    [ -n "$_d" ] || continue
    for _f in "$_d"/*; do
      [ -f "$_f" ] || continue
      _n=${_f##*/}
      case " $* " in *" $_n "*) continue ;; esac
      [ -e "$_dst/$_n" ] && continue
      ln -s "$_f" "$_dst/$_n" 2>/dev/null || true
    done
    IFS=:
  done
  IFS=$_ifs
}

# --- 3b. Sin curl, con wget: la última versión se averigua con wget.
WGET_FALSO=$TMP/wget-falso
mkdir -p "$WGET_FALSO"
cat > "$WGET_FALSO/wget" <<'EOF'
#!/bin/sh
url= dest=
while [ $# -gt 0 ]; do
  case $1 in
    -O) dest=$2; shift 2 ;;
    -S|-q) shift ;;
    *) url=$1; shift ;;
  esac
done
case $url in
  */LATEST) echo "wget: 404" >&2; exit 8 ;;
esac
case $url in
  *releases/latest)
    echo "  HTTP/1.1 302 Found" >&2
    echo "  Location: ${url%/latest}/tag/v0.3.0" >&2
    exit 0 ;;
esac
case $url in
  */download/*)
    rel=${url#*/download/}
    cp "$FAKE_REL/$rel" "$dest" ;;
  *) echo "wget falso: URL inesperada $url" >&2; exit 8 ;;
esac
EOF
chmod 755 "$WGET_FALSO/wget"
path_sin "$TMP/sin-curl" curl
FAKE_REL=$REL
export FAKE_REL
TEST_PATH=$WGET_FALSO:$TMP/sin-curl
P8W=$TMP/p8w
instala --prefix "$P8W" --base "http://ejemplo.invalid/releases/download" > "$OUT" 2>&1
code=$?
TEST_PATH=
unset FAKE_REL
echo "## sin curl, con wget (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] && ok "instala con wget solo" || falla "con wget solo salió $code"
v=$("$P8W/bin/mcview" --version 2>&1)
[ "$v" = "0.3.0" ] && ok "con wget instala la última versión" || falla "con wget quedó '$v'"
grep -q 'could not find the latest version' "$OUT" \
  && falla "with wget it could not find the version" \
  || ok "with wget it does not say it could not find the version"

# --- 3c. Sin curl ni wget: el mensaje lo dice.
path_sin "$TMP/sin-curl-ni-wget" curl wget
TEST_PATH=$TMP/sin-curl-ni-wget
instala --prefix "$TMP/p8x" --base "http://ejemplo.invalid/releases/download" > "$OUT" 2>&1
code=$?
TEST_PATH=
echo "## sin curl ni wget (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -ne 0 ] && ok "falla sin curl ni wget" || falla "no falló sin curl ni wget"
grep -q 'no curl or wget' "$OUT" && ok "says there is no curl or wget" || falla "did not say curl and wget are missing"

# --- 4. sha256 que no coincide: falla y el binario anterior queda intacto.
P2=$TMP/p2
instala --prefix "$P2" > "$OUT" 2>&1 || falla "instalación previa para el caso sha"
antes=$(sha256_of "$P2/bin/mcview")
printf '%064d  mcview-0.3.0-%s.tar.gz\n' 0 "$TRIPLE" > "$REL/v0.3.0/mcview-0.3.0-$TRIPLE.tar.gz.sha256"
instala --prefix "$P2" > "$OUT" 2>&1
code=$?
echo "## sha256 malo (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -ne 0 ] && ok "falla con exit != 0" || falla "no falló con sha256 malo"
grep -q 'sha256 mismatch' "$OUT" && ok "says the sha256 does not match" || falla "did not say what happened with the sha256"
despues=$(sha256_of "$P2/bin/mcview")
[ "$antes" = "$despues" ] && ok "el binario anterior queda intacto" || falla "el binario anterior cambió"
make_release 0.3.0

# --- 5. Descarga cortada: falla sin instalar nada.
P3=$TMP/p3
mkdir -p "$P3/bin"
printf '#!/bin/sh\necho 0.1.0\n' > "$P3/bin/mcview"
chmod 755 "$P3/bin/mcview"
antes=$(sha256_of "$P3/bin/mcview")
dd if="$REL/v0.3.0/mcview-0.3.0-$TRIPLE.tar.gz" of="$TMP/cortado.tar.gz" bs=1 count=200 2>/dev/null
cp "$TMP/cortado.tar.gz" "$REL/v0.3.0/mcview-0.3.0-$TRIPLE.tar.gz"
h=$(sha256_of "$REL/v0.3.0/mcview-0.3.0-$TRIPLE.tar.gz")
printf '%s  %s\n' "$h" "mcview-0.3.0-$TRIPLE.tar.gz" > "$REL/v0.3.0/mcview-0.3.0-$TRIPLE.tar.gz.sha256"
instala --prefix "$P3" > "$OUT" 2>&1
code=$?
echo "## descarga cortada (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -ne 0 ] && ok "falla con exit != 0" || falla "no falló con la descarga cortada"
grep -qi 'truncated\|unpack' "$OUT" && ok "says it arrived truncated" || falla "did not say it arrived truncated"
despues=$(sha256_of "$P3/bin/mcview")
[ "$antes" = "$despues" ] && ok "el binario anterior queda intacto" || falla "el binario anterior cambió"
make_release 0.3.0

# --- 6. Sistema sin binario publicado.
mkdir -p "$TMP/fakeuname"
cat > "$TMP/fakeuname/uname" <<'EOF'
#!/bin/sh
case $1 in
  -m) echo sparc ;;
  *) echo SunOS ;;
esac
EOF
chmod 755 "$TMP/fakeuname/uname"
TEST_PATH=$TMP/fakeuname:$PATH_BASE
instala --prefix "$TMP/p6" > "$OUT" 2>&1
code=$?
TEST_PATH=
echo "## sistema sin binario publicado (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -ne 0 ] && ok "falla con exit != 0" || falla "no falló en un sistema sin binario"
grep -q 'no published binary' "$OUT" && ok "says there is no published binary" || falla "did not say there is no binary"
grep -q 'x86_64-unknown-linux-gnu' "$OUT" && ok "lista los objetivos publicados" || falla "no listó los objetivos"
grep -q 'x86_64-unknown-linux-musl' "$OUT" && ok "lista el x86_64 musl entre los publicados" || falla "no listó el x86_64 musl"
grep -q 'aarch64-unknown-linux-musl' "$OUT" && ok "lista el ARM64 musl entre los publicados" || falla "no listó el ARM64 musl"
[ ! -e "$TMP/p6/bin/mcview" ] && ok "no dejó nada instalado" || falla "dejó algo instalado"

# --- 6b. Linux ARM64: baja el asset aarch64 musl (uname falso).
mkdir -p "$TMP/fakeuname-arm"
cat > "$TMP/fakeuname-arm/uname" <<'EOF'
#!/bin/sh
case $1 in
  -m) echo aarch64 ;;
  *) echo Linux ;;
esac
EOF
chmod 755 "$TMP/fakeuname-arm/uname"
TEST_PATH=$TMP/fakeuname-arm:$PATH_BASE
instala --prefix "$TMP/p6arm" > "$OUT" 2>&1
code=$?
TEST_PATH=
echo "## Linux ARM64 (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] && ok "instala en ARM64" || falla "instalar en ARM64 salió $code"
grep -q 'for aarch64-unknown-linux-musl' "$OUT" && ok "en ARM64 baja el asset aarch64 musl" || falla "en ARM64 no bajó el asset aarch64 musl"
v=$("$TMP/p6arm/bin/mcview" --version 2>&1)
[ "$v" = "0.3.0" ] && ok "en ARM64 instala la última versión" || falla "en ARM64 quedó '$v'"

# --- 6c. Linux x86_64: gnu o musl según los archivos del sistema (raíces falsas).
mkdir -p "$TMP/fakeuname-x64"
sed 's/aarch64/x86_64/' "$TMP/fakeuname-arm/uname" > "$TMP/fakeuname-x64/uname"
chmod 755 "$TMP/fakeuname-x64/uname"
elige() { # <nombre> <gnu|musl> <archivos...>
  _n=$1; _libc=$2; shift 2
  for _a in "$@"; do mkdir -p "$TMP/raiz-$_n/${_a%/*}"; : > "$TMP/raiz-$_n/$_a"; done
  MCVIEW_TEST_ROOT=$TMP/raiz-$_n; export MCVIEW_TEST_ROOT
  TEST_PATH=$TMP/fakeuname-x64:$PATH_BASE
  instala --prefix "$TMP/p6-$_n" > "$OUT" 2>&1
  TEST_PATH=; unset MCVIEW_TEST_ROOT
  grep -q "for x86_64-unknown-linux-$_libc" "$OUT" && ok "$_n baja el $_libc" || falla "$_n no bajó el $_libc: $(cat "$OUT")"
}
GLIBC=lib64/ld-linux-x86-64.so.2
elige alpine musl lib/ld-musl-x86_64.so.1 lib/libc.musl-x86_64.so.1
elige alpine-gcompat musl lib/libc.musl-x86_64.so.1 "$GLIBC"
elige void-musl musl usr/lib/ld-musl-x86_64.so.1
elige debian gnu "$GLIBC"
elige debian-con-musl gnu lib/ld-musl-x86_64.so.1 "$GLIBC"

# --- 7. Reinstalar sobre una versión anterior.
P4=$TMP/p4
mkdir -p "$P4/bin"
printf '#!/bin/sh\necho 0.1.0\n' > "$P4/bin/mcview"
chmod 755 "$P4/bin/mcview"
instala --prefix "$P4" > "$OUT" 2>&1
code=$?
echo "## reinstalar sobre una versión anterior (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] || falla "reinstalar salió $code"
v=$("$P4/bin/mcview" --version 2>&1)
[ "$v" = "0.3.0" ] && ok "reemplaza 0.1.0 por 0.3.0" || falla "quedó la versión '$v'"

# --- 8. Versión fija.
P5=$TMP/p5
instala --prefix "$P5" --version 0.2.0 > "$OUT" 2>&1
code=$?
echo "## versión fija (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] || falla "instalar --version 0.2.0 salió $code"
v=$("$P5/bin/mcview" --version 2>&1)
[ "$v" = "0.2.0" ] && ok "instala la 0.2.0 aunque la última sea 0.3.0" || falla "instaló '$v'"
[ ! -e "$P5/bin/mcview-extract" ] && ok "no instala el mcview-extract que trae la 0.2.0" || falla "instaló mcview-extract"

# --- 8b. Actualizar desde un instalador que ponía mcview-extract: quita el
# suyo, y deja con un aviso el que no consta que puso.
VIEJO=$TMP/stage/mcview-0.2.0-$TRIPLE/mcview-extract
con_extract() { # <prefijo> <archivo>: lo que dejaba el instalador de la 0.2.0
  instala --prefix "$1" --version 0.2.0 > /dev/null 2>&1 || falla "instalación previa en $1"
  rm -f "$1/share/mcview-rust/installed-files.txt"
  cp "$2" "$1/bin/mcview-extract"
}
printf '#!/bin/sh\necho ajeno\n' > "$TMP/ajeno"

P12=$TMP/p12
con_extract "$P12" "$VIEJO"
instala --prefix "$P12" > "$OUT" 2>&1
code=$?
echo "## actualizar con el mcview-extract del instalador (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] || falla "actualizar salió $code"
v=$("$P12/bin/mcview" --version 2>&1)
[ "$v" = "0.3.0" ] && ok "actualiza mcview" || falla "quedó la versión '$v'"
[ ! -e "$P12/bin/mcview-extract" ] && ok "quita el mcview-extract que puso el instalador" || falla "dejó el mcview-extract viejo"
grep -q 'removed .*/mcview-extract' "$OUT" && ok "says it removed it" || falla "did not say it removed it"

queda() { # <prefijo> <archivo original> <caso>
  sed 's/^/  /' "$OUT"
  [ "$code" -eq 0 ] || falla "$3: salió $code"
  cmp -s "$2" "$1/bin/mcview-extract" && ok "$3: queda intacto" || falla "$3: lo tocó"
  grep -q 'warning: .*mcview-extract' "$OUT" && ok "$3: warns" || falla "$3: did not warn"
}

P13=$TMP/p13
con_extract "$P13" "$TMP/ajeno"
instala --prefix "$P13" > "$OUT" 2>&1
code=$?
echo "## actualizar con un mcview-extract ajeno (exit=$code)"
queda "$P13" "$TMP/ajeno" "mcview-extract ajeno"
HOME=$HOME_DIR MCVIEW_INSTALL_PREFIX=$P13 PATH=$PATH_BASE sh "$UNINSTALL" > "$OUT" 2>&1
code=$?
echo "## uninstall.sh con un mcview-extract ajeno (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] && [ ! -e "$P13/bin/mcview" ] && ok "retira mcview" || falla "no retiró mcview (exit $code)"
cmp -s "$TMP/ajeno" "$P13/bin/mcview-extract" && ok "uninstall no toca el ajeno" || falla "uninstall tocó el ajeno"

P14=$TMP/p14
mkdir -p "$P14/bin"
cp "$VIEJO" "$P14/bin/mcview-extract"
instala --prefix "$P14" > "$OUT" 2>&1
code=$?
echo "## mcview-extract sin rastro de instalación (exit=$code)"
queda "$P14" "$VIEJO" "sin rastro"

P15=$TMP/p15
con_extract "$P15" "$VIEJO"
printf 'file://%s\n' "$TMP/no-existe.tar.gz" > "$P15/share/mcview-rust/installed-origin.txt"
instala --prefix "$P15" > "$OUT" 2>&1
code=$?
echo "## la release anterior ya no se puede bajar (exit=$code)"
queda "$P15" "$VIEJO" "sin la release anterior"

P16=$TMP/p16
con_extract "$P16" "$VIEJO"
HOME=$HOME_DIR MCVIEW_INSTALL_PREFIX=$P16 PATH=$PATH_BASE sh "$UNINSTALL" > "$OUT" 2>&1
code=$?
echo "## uninstall.sh sobre una instalación anterior (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] && ok "uninstall sale 0" || falla "uninstall salió $code"
[ ! -e "$P16/bin/mcview" ] && [ ! -e "$P16/bin/mcview-extract" ] \
  && ok "retira los dos binarios de la versión anterior" || falla "dejó un binario"

# --- 9. Prefijo por variable de entorno.
P6=$TMP/p6env
HOME=$HOME_DIR MCVIEW_INSTALL_PREFIX=$P6 MCVIEW_VERSION='' MCVIEW_TARGET='' \
  MCVIEW_RELEASE_BASE="file://$REL" PATH=$PATH_BASE sh "$INSTALL" > "$OUT" 2>&1
code=$?
echo "## prefijo por MCVIEW_INSTALL_PREFIX (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] && ok "acepta MCVIEW_INSTALL_PREFIX" || falla "MCVIEW_INSTALL_PREFIX salió $code"
[ -x "$P6/bin/mcview" ] && ok "instala en el prefijo pedido" || falla "no instaló en el prefijo pedido"

# --- 10. Sin el repo: curl | sh (stdin), $0 no es un archivo.
P7=$TMP/p7
HOME=$HOME_DIR MCVIEW_INSTALL_PREFIX='' MCVIEW_VERSION='' MCVIEW_TARGET='' \
  MCVIEW_RELEASE_BASE="file://$REL" PATH=$PATH_BASE \
  sh -s -- --prefix "$P7" < "$INSTALL" > "$OUT" 2>&1
code=$?
echo "## por stdin: sh -s -- --prefix (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] && ok "funciona sin el repo (curl | sh)" || falla "por stdin salió $code"
[ -x "$P7/bin/mcview" ] && ok "instaló por stdin" || falla "no instaló por stdin"

# --- 11. --from-source por stdin: pide el repo.
HOME=$HOME_DIR PATH=$PATH_BASE sh -s -- --from-source < "$INSTALL" > "$OUT" 2>&1
code=$?
echo "## --from-source por stdin (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -ne 0 ] && ok "falla sin el repo" || falla "no falló sin el repo"
grep -q 'needs the repo' "$OUT" && ok "explains it needs the repo" || falla "did not explain"

# --- 12. --from-source sin compilar: árbol falso con cargo falso.
FAKE=$TMP/fake-repo
mkdir -p "$FAKE/scripts" "$FAKE/crates/cli/src" "$FAKE/target/release" "$TMP/fakebin"
cp "$INSTALL" "$FAKE/scripts/install.sh"
printf '[workspace]\nmembers = []\n\n[workspace.package]\nversion = "1.2.3"\n' > "$FAKE/Cargo.toml"
printf '[package]\nname = "mcview-cli"\nversion.workspace = true\n' > "$FAKE/crates/cli/Cargo.toml"
printf '{"tools": [{"name": "mcview_x"}]}\n' > "$FAKE/crates/cli/src/mcp_tools.json"
cat > "$FAKE/target/release/mcview" <<'EOF'
#!/bin/sh
case ${1:-} in
  --version) echo 1.2.3 ;;
  --help) echo "usage: mcview" ;;
  --mcp)
    while IFS= read -r linea; do
      case $linea in
        *tools/list*) echo '{"result": {"tools": [{"name": "mcview_x"}]}}' ;;
        *initialize*) echo '{"result": {}}' ;;
      esac
    done
    ;;
  *) echo "mcview falso" ;;
esac
EOF
printf '#!/bin/sh\nexit 0\n' > "$TMP/fakebin/cargo"
chmod 755 "$FAKE/target/release/mcview" "$TMP/fakebin/cargo"
desde_codigo() { # <prefijo>
  HOME=$HOME_DIR MCVIEW_INSTALL_PREFIX='' PATH=$TMP/fakebin:$PATH_BASE \
    sh "$FAKE/scripts/install.sh" --from-source --prefix "$1" > "$OUT" 2>&1
}
P10=$TMP/p10
desde_codigo "$P10"
code=$?
echo "## --from-source (cargo falso, sin compilar) (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] && ok "--from-source instala" || falla "--from-source salió $code"
[ -x "$P10/bin/mcview" ] && ok "deja mcview" || falla "no dejó mcview"
grep -q 'mcview --mcp tools/list OK' "$OUT" && ok "verifica el MCP" || falla "no verificó el MCP"
[ ! -e "$P10/bin/mcview-extract" ] && ok "no instala mcview-extract" || falla "instaló mcview-extract"

# --- 12b. --from-source sobre una instalación anterior desde el código, que
# dejaba mcview-extract en target/release y lo anotaba.
cp "$VIEJO" "$FAKE/target/release/mcview-extract"
cp "$VIEJO" "$P10/bin/mcview-extract"
printf 'mcview 0.2.0\nmcview-extract 0.2.0\n' > "$P10/share/mcview-rust/installed-version.txt"
desde_codigo "$P10"
code=$?
echo "## --from-source con el mcview-extract del instalador (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] || falla "--from-source salió $code"
[ ! -e "$P10/bin/mcview-extract" ] && ok "--from-source quita el que puso" || falla "--from-source dejó el viejo"
cp "$TMP/ajeno" "$P10/bin/mcview-extract"
printf 'mcview 0.2.0\nmcview-extract 0.2.0\n' > "$P10/share/mcview-rust/installed-version.txt"
desde_codigo "$P10"
code=$?
echo "## --from-source con un mcview-extract ajeno (exit=$code)"
queda "$P10" "$TMP/ajeno" "--from-source, ajeno"

# --- 13. uninstall.sh retira lo instalado y sale 0.
HOME=$HOME_DIR MCVIEW_INSTALL_PREFIX=$P1 PATH=$PATH_BASE \
  sh "$UNINSTALL" > "$OUT" 2>&1
code=$?
echo "## uninstall.sh sobre lo instalado (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] && ok "uninstall sale 0" || falla "uninstall salió $code"
[ ! -e "$P1/bin/mcview" ] && ok "retira mcview" || falla "dejó mcview"
grep -q 'mcview setup --remove' "$OUT" && ok "dice que corra mcview setup --remove antes de borrar el binario" || falla "no dice que corra mcview setup --remove"
grep -q 'What remains in your agents' "$OUT" && ok "nombra lo que queda en los agentes" || falla "no nombra lo que queda en los agentes"
grep -q 'MCP server registration' "$OUT" && ok "nombra el registro MCP que queda" || falla "no nombra el registro MCP"
grep -q 'skill copy' "$OUT" && ok "nombra la skill que queda" || falla "no nombra la skill"
grep -q 'hook entries' "$OUT" && ok "nombra los hooks que quedan" || falla "no nombra los hooks"

# --- 13b. Si el respaldo no se puede copiar, uninstall.sh sale 1 y no dice
# que restauró.
P11=$TMP/p11
mkdir -p "$P11/bin" "$P11/share/mcview-rust" "$TMP/cpbin"
printf 'binario\n' > "$P11/bin/mcview"
printf '#!/usr/bin/env python\n' > "$P11/share/mcview-rust/prev-mcview"
printf '#!/bin/sh\nexit 1\n' > "$TMP/cpbin/cp"
chmod 755 "$TMP/cpbin/cp"
HOME=$HOME_DIR MCVIEW_INSTALL_PREFIX=$P11 PATH=$TMP/cpbin:$PATH_BASE \
  sh "$UNINSTALL" > "$OUT" 2>&1
code=$?
echo "## uninstall.sh sin poder restaurar (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 1 ] && ok "uninstall sale 1 si falla restaurar" || falla "uninstall salió $code"
grep -q 'restored backup' "$OUT" && falla "says it restored" || ok "does not say it restored"

# --- 14. --help sin HOME.
( unset HOME; sh "$INSTALL" --help ) > "$OUT" 2>&1
code=$?
echo "## --help sin HOME (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] && ok "--help sale 0 sin HOME" || falla "--help salió $code"
grep -q -- '--from-source' "$OUT" && ok "la ayuda lista las opciones" || falla "la ayuda no lista --from-source"

# --- 15. The final command carries the full path, quoted when it holds a
# space: the folder is not on PATH in this shell either.
PESP=$TMP/"con espacio"
instala --prefix "$PESP" > "$OUT" 2>&1
code=$?
echo "## prefijo con espacio: comando final entre comillas (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] && ok "installs with a spaced prefix" || falla "spaced prefix exited $code"
grep -q "\"$PESP/bin/mcview\" setup" "$OUT" \
  && ok "quotes the full-path setup command" \
  || falla "did not quote the full-path setup command"

# --- 16. With the folder already on PATH, the final command is still the
# full path (never a bare `mcview setup` that another mcview could shadow).
HOME=$HOME_DIR MCVIEW_INSTALL_PREFIX='' MCVIEW_VERSION='' MCVIEW_TARGET='' \
  MCVIEW_RELEASE_BASE="file://$REL" PATH=$P1/bin:$PATH_BASE \
  sh "$INSTALL" --prefix "$P1" > "$OUT" 2>&1
code=$?
echo "## con la carpeta ya en el PATH: el comando final sigue siendo la ruta completa (exit=$code)"
sed 's/^/  /' "$OUT"
[ "$code" -eq 0 ] || falla "reinstall with PATH ok exited $code"
grep -q "$P1/bin/mcview setup" "$OUT" \
  && ok "ends with the full-path setup command even with PATH ok" \
  || falla "does not end with the full-path setup command"

echo
if [ "$fallos" -eq 0 ]; then
  echo "install_test: todo OK"
  exit 0
fi
echo "install_test: $fallos fallas"
exit 1
