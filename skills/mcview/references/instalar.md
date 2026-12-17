# Install, configure, register, verify

The tool is the Rust binary pair `mcview` / `mcview-extract`. Building them
needs a Rust toolchain (`cargo`); running them needs no interpreter and no
package-manager modules: the Python, TypeScript, Rust and Go parsers are
compiled into `mcview-extract`, including for TypeScript projects.

## The binaries

```bash
git clone https://github.com/mcalza96/mcview
cd mcview

# recommended: build the release workspace and install both binaries
# into ~/.local/bin (override with MCVIEW_INSTALL_PREFIX). The script
# verifies the install: `mcview --mcp` answers tools/list and
# `mcview-extract` emits {} over an empty directory.
scripts/install.sh

# or install just the CLI binary (run cargo install from crates/cli)

# remove the installed Rust binaries (restores a backup install.sh made, if any)
scripts/uninstall.sh
```

Installing from `crates/cli` gives the same `mcview` binary;
`scripts/install.sh` additionally installs `mcview-extract` and verifies the
MCP tool list against the versioned `crates/cli/src/mcp_tools.json`.

## Windows (x86_64)

From the first release after 0.2.0, the Windows target ships as a `.zip`
(`x86_64-pc-windows-msvc`) with its `sha256`. In PowerShell:

```powershell
$Version = "X.Y.Z"   # a release that lists the Windows .zip
$Triple  = "x86_64-pc-windows-msvc"
$Base    = "https://github.com/mcalza96/mcview/releases/download/v$Version"
Invoke-WebRequest "$Base/mcview-$Version-$Triple.zip" -OutFile "mcview-$Version-$Triple.zip"
Invoke-WebRequest "$Base/mcview-$Version-$Triple.zip.sha256" -OutFile "mcview-$Version-$Triple.zip.sha256"
# the two hashes must match
(Get-FileHash "mcview-$Version-$Triple.zip" -Algorithm SHA256).Hash.ToLower()
(Get-Content "mcview-$Version-$Triple.zip.sha256").Split(" ")[0]
Expand-Archive "mcview-$Version-$Triple.zip" -DestinationPath .
.\mcview-$Version-$Triple\mcview.exe --version   # prints $Version
```

Put `mcview.exe` in a folder on your user `PATH`; it is self-contained (the
extractor is compiled in). `mcview-extract.exe` is the standalone extractor,
only needed if you call it yourself.
`scripts/install.sh` is POSIX shell and does not run on Windows; register
the MCP server with the full path to `mcview.exe`
(`"command": "C:\\Users\\you\\bin\\mcview.exe", "args": ["--mcp"]`).

## The config: `mcview --init`

```bash
cd your-project
mcview --init      # derives mcview.toml from what the project already declares
mcview             # the census
mcview --map       # where the system goes
```

`--init` will not decide which entry points matter (that is a statement about
the project, not about the file system), but it stops you writing them from
memory. It reads binary targets and entry files, route registrations,
Dockerfile commands, decorators that register into a dispatch dict, and
process entrypoints, and writes each root with its provenance. Review the
proposal before believing any number: `--init` flags what it could not decide
as candidates. `--force` rewrites an existing file. `--config PATH` pins the
file; `--project NAME` picks the project in a workspace.

## Register the MCP server, per agent

The server is the same binary: `mcview --mcp` over stdio. When it serves
globally, pass `projectPath`: one process serves many repositories, and
without it the answer depends on the directory the client launched it from.

Claude Code:

```bash
claude mcp add mcview -- mcview --mcp
```

or in `.mcp.json`:

```json
{"mcpServers": {"mcview": {"command": "mcview", "args": ["--mcp"]}}}
```

opencode, in `opencode.json`:

```json
{"mcp": {"servers": {"mcview": {"type": "local", "command": ["mcview", "--mcp"]}}}}
```

Codex, in `~/.codex/config.toml`:

```toml
[mcp_servers.mcview]
command = "mcview"
args = ["--mcp"]
```

## Optional: hooks that orient before each read or edit

The MCP server answers when the agent asks. To put the orientation in front of
the agent without asking, wire `mcview hook` (opt-in; it never blocks a tool):

```bash
mcview hook --setup claude     # merge into ~/.claude/settings.json
mcview hook --setup grok       # or ~/.grok/hooks/mcview.json (not both: Grok reads the Claude file too)
mcview hook --setup opencode   # save as ~/.config/opencode/plugin/mcview.js
```

The first read or edit of each file in a session gets who uses it, what it
depends on and same-name copies, at most 1500 characters with the caveat; one
registry per file, so a file oriented on read is not repeated on edit.
`MCVIEW_HOOK_READS=0` turns the read hook off. No index, no config or a view
slower than `MCVIEW_HOOK_TIMEOUT_MS` (default 3000) adds nothing. Check it by
hand:

```bash
echo '{"hook_event_name":"SessionStart","cwd":"'"$PWD"'"}' | mcview hook
```

## Verify it answers

One line over stdio must return the tool list (14 tools today; the count is
locked by the gate test, so if it ever drifts, the gate says so first):

```bash
echo '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | mcview --mcp
```

An unknown tool answers `unknown tool: ...`. That error is about the call,
not about the repo. If the binary is missing from PATH, every registration
above fails the same way: fix the install, not the config.
