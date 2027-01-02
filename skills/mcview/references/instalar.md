# Install, configure, register, verify

The tool is one Rust binary, `mcview`. Building it
needs a Rust toolchain (`cargo`); running it needs no interpreter and no
package-manager modules: the Python, TypeScript, Rust and Go parsers are
compiled into it, including for TypeScript projects.

## One command (no Rust toolchain)

macOS and Linux:

```bash
curl -fsSL https://raw.githubusercontent.com/mcalza96/mcview/main/scripts/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://raw.githubusercontent.com/mcalza96/mcview/main/scripts/install.ps1 | iex
```

It downloads the latest release for this system, verifies its `sha256` and
installs it in `~/.local/bin` (`MCVIEW_INSTALL_PREFIX` overrides the prefix;
on Windows the folder is added to the user `PATH`). It ends with the
installed version, the path, whether `PATH` finds it (and the exact line to
add if not), whether another `mcview` shadows it, and the next step
(`mcview --init`). A bad `sha256`, a truncated download or a system with no
published binary fails with a message and leaves the previous binary
untouched.

Options, with the scripts on disk (the ones that would collide with
`mcview`'s own flags are environment variables):

```bash
MCVIEW_VERSION=X.Y.Z sh scripts/install.sh              # a fixed release
MCVIEW_INSTALL_PREFIX=/opt/mcview sh scripts/install.sh # binaries go to /opt/mcview/bin
MCVIEW_FROM_SOURCE=1 sh scripts/install.sh              # compile this checkout with cargo
scripts/uninstall.sh                                  # remove what was installed
```

`install.ps1` takes the same options as `-Version`, `-Prefix`, `-FromSource`
(and the `MCVIEW_*` variables). `install.sh` is POSIX shell and does not run
on Windows.

## Manual download

Each `v*` tag publishes one archive per supported target with its `sha256`
(see the [releases page](https://github.com/mcalza96/mcview/releases)).
Targets: `aarch64-apple-darwin` (macOS ARM), `x86_64-apple-darwin` (macOS
Intel), `x86_64-unknown-linux-gnu` (Linux x86_64 with glibc),
`x86_64-unknown-linux-musl` (since 0.6.0) (Linux x86_64 with musl, such as
Alpine), `aarch64-unknown-linux-musl` (since 0.6.0) (Linux ARM64),
`x86_64-pc-windows-msvc` (Windows x86_64, a `.zip`).

macOS and Linux:

```bash
# the latest tag, without hard-coding a version
VERSION=$(curl -fsSL https://api.github.com/repos/mcalza96/mcview/releases/latest |
  sed -n 's/.*"tag_name": *"v\([^"]*\)".*/\1/p')
TRIPLE=aarch64-apple-darwin

curl -LO "https://github.com/mcalza96/mcview/releases/download/v${VERSION}/mcview-${VERSION}-${TRIPLE}.tar.gz"
curl -LO "https://github.com/mcalza96/mcview/releases/download/v${VERSION}/mcview-${VERSION}-${TRIPLE}.tar.gz.sha256"
sha256sum -c "mcview-${VERSION}-${TRIPLE}.tar.gz.sha256" \
  || shasum -a 256 -c "mcview-${VERSION}-${TRIPLE}.tar.gz.sha256"
tar -xzf "mcview-${VERSION}-${TRIPLE}.tar.gz"
./mcview-${VERSION}-${TRIPLE}/mcview --version   # prints the VERSION above
```

Windows (x86_64), in PowerShell:

```powershell
$Version = (Invoke-RestMethod https://api.github.com/repos/mcalza96/mcview/releases/latest).tag_name.TrimStart('v')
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

Move the binary somewhere on your `PATH` (e.g. `~/.local/bin`; on Windows,
the folder you add to your user `PATH`).

## Update, and install the skill from the binary

Once installed, `mcview update` updates the binary itself to the latest
release in one command: it downloads the release asset with the system
`curl`, verifies its `sha256` (a mismatch or a cut download installs
nothing and leaves the previous binary intact), and replaces `mcview`
atomically (on Windows the running `.exe` is renamed aside first). It is
the only command that uses the network.

```bash
mcview update --check   # only says whether an update is available
mcview update           # installs it; up to date exits 0 saying so, and refreshes older skill copies
mcview update --json    # the same, as one JSON object
```

`update` only replaces a binary the installer put there (the state under
`<prefix>/share/mcview-rust` says so). A binary from cargo, a package
manager or a local build newer than the release is never overwritten: the
output says where it came from and how to update it (re-run that tool, or
the `MCVIEW_FROM_SOURCE=1` mode of `scripts/install.sh`). An
`mcview-extract` left beside it by
an older installer is retired the same way `install.sh` retires it; one
whose origin cannot be proven is left and named.

```bash
mcview skill --setup claude      # personal: $CLAUDE_CONFIG_DIR/skills/mcview/ (default ~/.claude/skills/mcview/)
mcview skill --setup codex       # personal: ~/.agents/skills/mcview/
mcview skill --setup grok        # personal: $GROK_HOME/skills/mcview/ (default ~/.grok/skills/mcview/)
mcview skill --setup opencode --project
                                 # <project>/.opencode/skills/mcview/
mcview skill --setup claude --force   # overwrite a copy modified by hand
mcview skill --remove codex      # delete only manifest-intact files; names the rest
```

Personal folders honor their variables: `CLAUDE_CONFIG_DIR` (claude),
`XDG_CONFIG_HOME` (opencode: `$XDG_CONFIG_HOME/opencode/skills/mcview/`) and
`GROK_HOME` (grok). Codex installs to the current `~/.agents/skills/`; it
still reads a copy in the deprecated `$CODEX_HOME/skills/mcview/` (default
`~/.codex/skills/mcview/`), so `update` still refreshes an intact copy there
and `--remove codex` removes it too when intact. `--remove` never deletes a
file the manifest does not vouch for: modified by hand, added by hand, or in
a copy with no manifest (then nothing is deleted) — it names each one left.

The skill is written from inside the binary, with the version noted in
`.mcview-version` inside the copy. `update` refreshes the copies it
installed that nobody modified, and ends naming what is left to do: any
open MCP servers (they still run the previous binary until restarted) and
any skill copy modified by hand, which it does not touch (overwrite it
with `mcview skill --setup <agent> --force`).

## From source

```bash
git clone https://github.com/mcalza96/mcview
cd mcview

# build the release workspace and install the binary into ~/.local/bin
# (override with MCVIEW_INSTALL_PREFIX). MCVIEW_FROM_SOURCE=1 verifies the
# install: `mcview --mcp` answers tools/list.
MCVIEW_FROM_SOURCE=1 scripts/install.sh

# or build just the CLI and copy it into ~/.local/bin
cargo build -r -p mcview-cli
mkdir -p "$HOME/.local/bin"
install -m 755 target/release/mcview "$HOME/.local/bin/mcview"

# remove the installed Rust binary (restores a backup install.sh made, if any)
scripts/uninstall.sh
```

`cargo build -p mcview-cli` produces the same `mcview` binary;
`MCVIEW_FROM_SOURCE=1 scripts/install.sh` additionally
verifies the MCP tool list against the versioned
`crates/cli/src/mcp_tools.json`.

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

Claude Code, with user scope (`-s user`), so it is available in every
project and not only this one:

```bash
claude mcp add -s user mcview -- mcview --mcp
```

or in `.mcp.json`:

```json
{"mcpServers": {"mcview": {"command": "mcview", "args": ["--mcp"]}}}
```

opencode, in `opencode.json` (current opencode writes and reads this
`mcp.servers` shape; older versions that took the server directly under
`mcp` are normalized to it):

```json
{"mcp": {"servers": {"mcview": {"type": "local", "command": ["mcview", "--mcp"], "codemode": false}}}}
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
In opencode the plugin also makes `edit` take a list of changes; set
`MCVIEW_EDIT_LIST=0` to keep opencode's own.
`MCVIEW_HOOK_READS=0` turns the read hook off. No index, no config or a view
slower than `MCVIEW_HOOK_TIMEOUT_MS` (default 3000) adds nothing. Check it by
hand:

```bash
echo '{"hook_event_name":"SessionStart","cwd":"'"$PWD"'"}' | mcview hook
```

## Verify it answers

One line over stdio must return the tool list:

```bash
echo '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | mcview --mcp
```

An unknown tool answers `unknown tool: ...`. That error is about the call,
not about the repo. If the binary is missing from PATH, every registration
above fails the same way: fix the install, not the config.
