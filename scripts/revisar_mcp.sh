#!/bin/sh
# Revisa a qué mcview apuntan los clientes MCP de esta máquina (issue #163).
#
# Uso: scripts/revisar_mcp.sh <BIN_DIR>
#
# Lee los archivos que de verdad leen los clientes y dice, para cada uno,
# lo que encontró en sus servidores MCP (`mcpServers` de Claude Code, por
# proyecto incluido, y de Claude Desktop; `mcp` de opencode, `.jsonc` con
# comentarios incluido). Solo afirma "apunta a <BIN_DIR>/mcview" cuando la
# entrada lo nombra; nunca modifica nada. Una entrada que apunta a otro
# mcview (por ejemplo el servidor Python antiguo, `mcp_server.py`) se
# muestra con el fragmento para corregirla, porque ese servidor entrega
# números de otro índice sin avisar.
#
# Necesita python3 para leer JSON; sin él lo dice y no afirma nada.
# Respeta $HOME y $XDG_CONFIG_HOME, así que se prueba con un HOME temporal.
set -u

BIN_DIR=${1:?uso: revisar_mcp.sh <BIN_DIR>}
XDG=${XDG_CONFIG_HOME:-$HOME/.config}
case $(uname -s 2>/dev/null) in
  Darwin) DESKTOP="$HOME/Library/Application Support/Claude/claude_desktop_config.json" ;;
  *) DESKTOP="$XDG/Claude/claude_desktop_config.json" ;;
esac

echo "Configuración MCP (revisada en los archivos, no supuesta):"
if ! command -v python3 >/dev/null 2>&1; then
  echo "  ? sin python3 no se pueden leer los archivos de configuración;"
  echo "    revisa a mano que la entrada \"mcview\" de cada cliente sea:"
  echo "      \"command\": \"$BIN_DIR/mcview\", \"args\": [\"--mcp\"]"
  exit 0
fi

python3 -I - "$BIN_DIR/mcview" \
  "claude:$HOME/.claude.json" \
  "opencode:$XDG/opencode/opencode.json" \
  "opencode:$XDG/opencode/opencode.jsonc" \
  "claude:$DESKTOP" <<'PY'
import json, os, re, sys

mcview = sys.argv[1]
frag = {
    "claude": '"mcview": { "command": "%s", "args": ["--mcp"] }' % mcview,
    "opencode": '"mcview": { "type": "local", "command": ["%s", "--mcp"], "enabled": true }' % mcview,
}


def sin_comentarios(texto):
    # JSONC: quita // y /* */ fuera de strings, y las comas finales.
    out, i, n, en_str = [], 0, len(texto), False
    while i < n:
        c = texto[i]
        if en_str:
            out.append(c)
            if c == "\\" and i + 1 < n:
                out.append(texto[i + 1])
                i += 1
            elif c == '"':
                en_str = False
        elif c == '"':
            en_str = True
            out.append(c)
        elif texto.startswith("//", i):
            while i < n and texto[i] != "\n":
                i += 1
            continue
        elif texto.startswith("/*", i):
            fin = texto.find("*/", i + 2)
            i = n if fin < 0 else fin + 2
            continue
        else:
            out.append(c)
        i += 1
    return re.sub(r",(\s*[}\]])", r"\1", "".join(out))


def entradas(tipo, datos):
    # (dónde, entrada) de cada servidor llamado mcview.
    if not isinstance(datos, dict):
        return
    if tipo == "opencode":
        e = (datos.get("mcp") or {}).get("mcview")
        if e is not None:
            yield "mcp.mcview", e
        return
    e = (datos.get("mcpServers") or {}).get("mcview")
    if e is not None:
        yield "mcpServers.mcview", e
    for ruta, proyecto in (datos.get("projects") or {}).items():
        if isinstance(proyecto, dict):
            e = (proyecto.get("mcpServers") or {}).get("mcview")
            if e is not None:
                yield "projects[%s].mcpServers.mcview" % ruta, e


def comando(e):
    if not isinstance(e, dict):
        return []
    c = e.get("command")
    partes = list(c) if isinstance(c, list) else ([c] if c else [])
    partes += list(e.get("args") or [])
    return [str(p) for p in partes]


for arg in sys.argv[2:]:
    tipo, ruta = arg.split(":", 1)
    if not os.path.isfile(ruta):
        print("  - %s: no existe" % ruta)
        continue
    try:
        with open(ruta, encoding="utf-8") as f:
            texto = f.read()
        datos = json.loads(sin_comentarios(texto) if ruta.endswith(".jsonc") else texto)
    except (OSError, ValueError) as err:
        print("  ? %s: no se pudo leer como JSON (%s); revísalo a mano" % (ruta, err))
        continue
    halladas = list(entradas(tipo, datos))
    if not halladas:
        print("  - %s: sin entrada mcview; para agregarla:" % ruta)
        print("      " + frag[tipo])
        continue
    for donde, e in halladas:
        cmd = comando(e)
        if cmd[:1] == [mcview] and "--mcp" in cmd:
            print("  - %s (%s): apunta a %s --mcp" % (ruta, donde, mcview))
        else:
            print("  ! %s (%s): apunta a otro mcview: %s" % (ruta, donde, " ".join(cmd) or "(sin comando)"))
            print("    para usar este binario, deja la entrada así:")
            print("      " + frag[tipo])
print("  (reinicia los clientes que apuntan a este binario para que tomen la versión nueva)")
PY
