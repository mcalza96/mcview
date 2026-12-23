#!/bin/sh
# Checks which mcview this machine's MCP clients point to (issue #163).
#
# Usage: scripts/revisar_mcp.sh <BIN_DIR>
#
# Reads the files the clients actually read and says, for each one, what
# it found in its MCP servers (`mcpServers` of Claude Code, per project
# included, and of Claude Desktop; `mcp` of opencode, `.jsonc` with
# comments included). It only claims "points to <BIN_DIR>/mcview" when
# the entry names it; it never modifies anything. An entry that points
# to a different mcview (for example the old Python server,
# `mcp_server.py`) is shown with the fragment to fix it, because that
# server hands out numbers from a different index without warning.
#
# It needs python3 to read JSON; without it, it says so and claims nothing.
# It respects $HOME and $XDG_CONFIG_HOME, so it can be tested with a temporary HOME.
set -u

BIN_DIR=${1:?uso: revisar_mcp.sh <BIN_DIR>}
XDG=${XDG_CONFIG_HOME:-$HOME/.config}
case $(uname -s 2>/dev/null) in
  Darwin) DESKTOP="$HOME/Library/Application Support/Claude/claude_desktop_config.json" ;;
  *) DESKTOP="$XDG/Claude/claude_desktop_config.json" ;;
esac

echo "MCP configuration (read from the files, not assumed):"
if ! command -v python3 >/dev/null 2>&1; then
  echo "  ? without python3 the configuration files cannot be read;"
  echo "    check by hand that each client's \"mcview\" entry is:"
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
    # (where, entry) of each server named mcview.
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
        print("  - %s: does not exist" % ruta)
        continue
    try:
        with open(ruta, encoding="utf-8") as f:
            texto = f.read()
        datos = json.loads(sin_comentarios(texto) if ruta.endswith(".jsonc") else texto)
    except (OSError, ValueError) as err:
        print("  ? %s: could not be read as JSON (%s); check it by hand" % (ruta, err))
        continue
    halladas = list(entradas(tipo, datos))
    if not halladas:
        print("  - %s: no mcview entry; to add one:" % ruta)
        print("      " + frag[tipo])
        continue
    for donde, e in halladas:
        cmd = comando(e)
        if cmd[:1] == [mcview] and "--mcp" in cmd:
            print("  - %s (%s): points to %s --mcp" % (ruta, donde, mcview))
        else:
            print("  ! %s (%s): points to a different mcview: %s" % (ruta, donde, " ".join(cmd) or "(no command)"))
            print("    to use this binary, make the entry look like this:")
            print("      " + frag[tipo])
print("  (restart the clients that point to this binary so they pick up the new version)")
PY
