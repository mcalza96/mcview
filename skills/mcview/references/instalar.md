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

## Verify it answers

One line over stdio must return the tool list (14 tools today; the count is
locked by the gate test, so if it ever drifts, the gate says so first):

```bash
echo '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | mcview --mcp
```

An unknown tool answers `unknown tool: ...`. That error is about the call,
not about the repo. If the binary is missing from PATH, every registration
above fails the same way: fix the install, not the config.
