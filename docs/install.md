# Install

## One command (release binary, no Rust toolchain)

macOS and Linux:

```bash
curl -fsSL https://raw.githubusercontent.com/mcalza96/mcview/main/scripts/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://raw.githubusercontent.com/mcalza96/mcview/main/scripts/install.ps1 | iex
```

Both download the latest release for this system, check its `sha256` and
install it in `~/.local/bin` (`MCVIEW_INSTALL_PREFIX` changes the prefix;
on Windows the folder is added to your user `PATH`). They end by printing
the installed version, the path, whether `PATH` finds it (and the exact
line to add if not), whether another `mcview` shadows it, and the next
step: the full path to `mcview setup` (since 0.5.0), quoted when the path
needs it. The installer prints that command; it never runs setup for you.

With the script saved on disk you can pin a version, a prefix or compile:

```bash
sh scripts/install.sh --version X.Y.Z     # a fixed release
sh scripts/install.sh --prefix /opt/mcview  # binaries go to /opt/mcview/bin
sh scripts/install.sh --from-source       # compile this checkout with cargo
scripts/uninstall.sh                     # remove what it installed
```

`install.ps1` takes the same options as `-Version`, `-Prefix`, `-FromSource`,
and `scripts/uninstall.ps1` takes `-Prefix`.
`install.sh` is POSIX shell and does not run on Windows: there, use
`install.ps1`.

Already installed? `mcview update` (since 0.4.0) updates the binary itself
to the latest release (downloaded with the system `curl`, `sha256`
verified, replaced atomically; it is the only command that uses the
network), and `mcview update --check` (since 0.4.0) only reports whether
an update is available. It also refreshes the skill copies and the opencode
plugin it installed, even when that release is already the latest.
A binary the installer did not put there is not replaced: it says where it
came from and how to update it. `mcview skill --setup claude|codex|opencode|grok`
installs the skill below from inside the binary (`--project` for the
project folder, `--force` to overwrite a copy modified by hand;
`mcview skill --remove <agent>` deletes only manifest-intact files), and
`update` refreshes the skill copies it installed, renews the global
opencode plugin when it is from an earlier published version (with a
backup), and ends naming what is left (open MCP servers to restart,
copies and a modified or foreign plugin it did not touch).

## Set up your project in one command

Inside your project, run `mcview setup` (since 0.5.0): it detects the
project and your agents, shows the plan and applies it after one
confirmation (`--yes` skips it). It writes `mcview.toml`, installs the
skill in each agent it finds, registers the MCP server with each agent's
own CLI using this binary's full path, and adds this binary's folder to
your shell profile; `mcview setup --no-path` (since 0.5.0) skips that
last step. `mcview setup` (since 0.5.0) also installs the hooks of each detected
agent (Claude Code, Codex, Grok and opencode; the option was
`--hooks` since 0.5.0 and is now the default, so `--no-hooks` leaves
them out and `--hooks` is still accepted and changes nothing), and
adds a short block for mcview between markers
(`<!-- mcview:start -->` / `<!-- mcview:end -->`) to the project's
`AGENTS.md`, creating it if needed, so an agent that never opens the
skill still learns to orient with mcview before anything else; the plan shows the file
and the full block before applying. The same block also goes to the
project's `CLAUDE.md` when Claude Code is detected, unless `CLAUDE.md`
is a link to the project's `AGENTS.md` or already imports it with a
line `@AGENTS.md`. `mcview setup --no-agents-md` leaves both files
untouched, and `--agents-md` is still accepted and changes nothing.
Outside a project, no `AGENTS.md` or `CLAUDE.md` is written.
`mcview doctor` (since 0.5.0)
only reads and says what is missing, one line per check, with the command
that fixes it, the MCP registration of Claude Code, Codex and opencode
included (since 0.6.0).

To undo it, run `mcview setup --remove` (since 0.5.0) in the project: it
shows the plan, asks once and removes the skill copies, the MCP
registrations, the hooks, the `PATH` block, the `AGENTS.md` block
(since 0.7.0; the file is deleted if it only held the block), the
`CLAUDE.md` block, and the
project's index. It
edits the current files, so your later changes stay; it leaves and names
whatever you modified by hand, and keeps `mcview.toml` and your runtime
censuses. Then `scripts/uninstall.sh`, or `scripts/uninstall.ps1` on
Windows, removes the binary: in that order, because `--remove` needs it.

---

## First run

`mcview setup` (since 0.5.0) already derived `mcview.toml` from what the
project declares, installed the skill and registered the MCP server:

```bash
cd your-project
mcview setup       # (since 0.5.0) config, skill, MCP and PATH, after one confirmation
mcview             # the census
mcview --map       # where the system goes
```

**Declaring the roots is half the work, and it is the only mandatory part.** `--init` will not
decide which entry points matter — that is a statement about the project, not about the file
system — but it stops you writing them from memory. It reads a Rust workspace's `[[bin]]` targets
and `main.rs` files, `[project.scripts]`, the Dockerfile `CMD`, the decorators that register
into a dispatch dict and the process entrypoints, and writes each root with its provenance
(the example below is the Python-project shape; a Rust workspace derives its binary `main.rs`
files instead):

```toml
[roots]
#   mcp_tool: 168 uses in 28 files (e.g. api/v1/mcp_tools/ast_tools.py)
decorators = ["mcp_tool"]
#   candidate — `mcp_prompt`: 4 uses but only in 1 file. One file is not enough
#   to declare a registry; look at it.
route_methods = ["post", "get", "delete", "patch", "put"]
route_objects = ["router", "app"]
dirs = ["entrypoints/worker.py", "entrypoints/main.py", "tests/"]
product_dirs = ["entrypoints/worker.py", "entrypoints/main.py"]
```

For Go, `--init` reads the `go.mod` module and declares each non-test, non-generated
`package main` file with `func main()` — `cmd/*/main.go` included — in `dirs` and
`product_dirs`, with its provenance in a comment, the same rule as Rust binaries (a `main`
under an `examples/` folder stays an example). A module with no `main` is a library: instead
of `dirs` it declares the new `[roots] go_packages` key, one entry per package folder with
no recursion (`go_packages = [".", "doc"]`), and the exported names of those packages —
methods included — are its public API; nothing under `internal/` is API.

A project with no manifest at the root and its `go.mod` files in subfolders is also set up as
Go when Go has more files than any other language (since 0.7.12), without counting test,
example, tool, generated and third-party Go files; the rule above then applies to each module. From the root, uses across packages are matched by name only: run `--init`
inside a module for exact ones.

`--init` also proposes `project.root` (since 0.7.0): it is `src/`, `app/`, `lib/` or `source/`
only when *every* counted source file lives there. Tests, examples, tooling (`scripts/` and
company), generated, external and excluded files do not count — and neither does loose root
configuration (`setup.py`, `conftest.py`, `*.config.ts`) — but one counted file outside does:
then the root stays `.` and the note says how many files are inside, how many would be left
outside, and one example. A hand-written `root = "app"` is never rewritten; instead, asking
(`--orient`, CLI and MCP) for a file that exists outside it now says so — the file exists, the
root is `app`, and it was not measured — and a file under the root that `[exclude]` keeps out
names the rule that keeps it out.

Checked against a config a human had written by hand for a 740-file backend, `--init` derived the
two large root classes exactly (169 tools, 171 routes) and the same 6,186 symbols. What it could
not decide it flagged as candidates, and the whole census difference was those flagged roots.

If it finds no registration decorators, no routes and no entrypoint, it says so and declares no
root: until you put the files that start the project in `dirs`, code nobody calls reads as dead.
Do not fill the gap with whole directories, which is the expensive mistake. On one 448-file
project, declaring directories gave 649 roots and the flow stopped discriminating: when everything
is an entrance, "how do you get in" has no answer.

### Before believing a number

1. **Root count against file count.** If they are close, you declared directories.
2. **Is `DEAD_CANDIDATE` plausible?** Hundreds in a healthy repo means missing roots — usually a
   registration decorator. Zero in an old repo means too many.
3. **Does the map look like your system?** If something marginal tops it, ask what an *edge*
   means in this codebase before reading the mass.
4. **Ask it something whose answer you already know.**

### The doors, and why they are worth declaring

`[roots]` says what STARTS. `[surfaces]` says where a **user comes in** — the Telegram handler,
the HTTP route, the CLI's `main`. They are not the same statement and the second is the one no
measurement can make: which files are "the web app" against "the Telegram webhook" is a fact
about the product.

It is worth the two minutes, and the number says why. A file listed in `dirs` makes **every**
symbol in it a root, which is right for a directory loaded by name and wrong for an entry point:
measured on a gateway, eight entry files contributed **1,234 roots** where the project's own
`[project.scripts]` declares eight `main`s. With everything an entrance there is no "how do you
get in", and the heat map ends up measuring the files you declared instead of where a message
arrives — its top three WERE the declared files, and became the three platform adapters once the
doors were exact.

```toml
[surfaces]
telegram = ["_handle_text_message", "_handle_command"]
cli      = ["crates/cli/src/main.rs:main"]   # `file:symbol` when the name is not unique
```

A surface seeds roots, resolves as a target (`--orient telegram`), and anchors a flow. Without
one, a walk that starts from a module begins at its heaviest symbol — an inference, and measured
once, that inference landed on the OUTPUT formatter. The views say so when it happens, and hand
you the candidate list so you can ask instead of guess.

`mcview --init` proposes the candidates commented out. Naming and grouping them is yours.

What `--init` also derives, and why the counts move when you re-derive: a
Python library's public API — each package's `__init__.py` plus what it
re-exports (`__all__` when defined, the imported names otherwise); Rust
`build.rs` (seeded as `build_script`), `src/bin/` binaries and `examples/`;
and Rust constants used in expressions, which count as use sites even when
coarse parse recovery wraps the file. After upgrading the binary, regenerate
the config (`mcview --init --json` previews without overwriting): `--status`
warns on stderr when the config declares fewer convention roots than `--init`
detects today.

---

## Annex: manual download, source builds and per-agent setup

### Manual download

Each `v*` tag publishes one archive per supported target with its `sha256`
(see the [releases page](https://github.com/mcalza96/mcview/releases)).
Pick your target: `aarch64-apple-darwin` (macOS ARM), `x86_64-apple-darwin`
(macOS Intel), `x86_64-unknown-linux-gnu` (Linux x86_64 with glibc; the name
is unchanged, so installations from earlier releases keep updating to it),
`x86_64-unknown-linux-musl` (since 0.6.0) (Linux x86_64 with musl, such as
Alpine), `aarch64-unknown-linux-musl` (since 0.6.0) (Linux ARM64; it also runs
on glibc ARM systems) or `x86_64-pc-windows-msvc` (Windows x86_64, a `.zip`).

The installer and `mcview update` choose the same file on the same machine
(since 0.6.0): on Linux x86_64 with glibc, the gnu binary; on Linux x86_64
with musl, and on Linux ARM64, the musl binary. Musl measured more than 10%
slower than glibc on glibc x86_64 (T-ONB-15), so the gnu binary is kept
where glibc works.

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

### From source

Building it needs a Rust toolchain (`cargo`):

```bash
git clone https://github.com/mcalza96/mcview
cd mcview

# build the release workspace and install the binary into ~/.local/bin
# (override with MCVIEW_INSTALL_PREFIX). --from-source verifies the
# install (`mcview --mcp` answers tools/list).
scripts/install.sh --from-source

# or install just the CLI binary from the workspace path
cargo install --path crates/cli

# remove the installed Rust binary (restores a backup install.sh made, if any)
scripts/uninstall.sh
```

`cargo install --path crates/cli` installs the same `mcview` binary; `scripts/install.sh --from-source`
additionally verifies the MCP tool list against the versioned
`crates/cli/src/mcp_tools.json`.

### The `mcview` skill: `skills/mcview/`

The repo ships one skill, in English, for users of any agent: `SKILL.md`
(when to run what — session start, after a compaction, before a ticket, before delivering —,
the three doors, the ticket evidence block, how to read each number and what it does not
claim, when an answer is too weak to stand on, first time in a repository from
zero to a reliable answer, and update) plus seven references (`references/cli.md` commands and flags, `references/mcp.md`
tools, `references/instalar.md` install and per-agent MCP setup,
`references/primera-vez.md` first-time setup and update,
`references/procesos.md` processes in order, `references/diagramas.md`
diagrams, `references/copias-que-derivaron.md` duplicates and drifted
copies). Install it per agent with `mcview skill --setup claude|codex|opencode|grok`
(personal, or `--project` in the current project; a copy modified by hand is
not overwritten without `--force`), or by copying the directory.
`mcview skill --remove <agent>` deletes only the files intact under the
copy's manifest and names the rest.

| agent | personal | project |
|---|---|---|
| Claude Code | `$CLAUDE_CONFIG_DIR/skills/mcview/` (else `~/.claude/skills/mcview/`) | `<project>/.claude/skills/mcview/` |
| Codex | `~/.agents/skills/mcview/` | `<project>/.codex/skills/mcview/` |
| opencode | alongside `opencode.json`, under `skills/mcview/` (`$XDG_CONFIG_HOME/opencode/`, else `~/.config/opencode/`) | `<project>/.opencode/skills/mcview/` |
| Grok | `$GROK_HOME/skills/mcview/` (else `~/.grok/skills/mcview/`) | `<project>/.grok/skills/mcview/` |

Codex still reads a copy in the deprecated `$CODEX_HOME/skills/mcview/`
(default `~/.codex/skills/mcview/`): new installs go to `~/.agents/skills/`,
and `update` and `--remove` still handle an intact copy in the old folder.

The tools are served by the Rust binary (`crates/cli/src/mcp.rs`). When the
server is global, pass `projectPath`: one process serves many repositories, and without it the
answer depends on the directory the client launched it from.

### As an MCP server

The server is the same `mcview` binary over stdio (`mcview --mcp`), so any
agent registers it the same way: one local server, then `projectPath` per
call when it serves more than one repository. The per-agent registration
blocks live in the README's Install section, next to the one-command install.

Verify it answers (one line over stdio returns the tool list):

```bash
echo '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | mcview --mcp
```
