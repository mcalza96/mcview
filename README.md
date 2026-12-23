# mcview

[![CI](https://github.com/mcalza96/mcview/actions/workflows/ci.yml/badge.svg)](https://github.com/mcalza96/mcview/actions/workflows/ci.yml)

You have to change code you have not read. Documentation describes the system as it was when
somebody wrote it down, and reading your way in does not scale — five files to answer one
question, and the answer is only as good as which five you happened to open.

mcview computes the answer instead. From today's AST, in seconds, so it cannot be stale.

One binary, one `.toml` in the project you measure. Python, TypeScript, Rust and Go. Usable as a
CLI or as an MCP server (`mcview --mcp`).

### What it is for, and what it is not

It exists to **orient whoever is about to work** — increasingly, an agent that does not hold the
repository in its head. It says what is there so you build and audit with more discipline and
less flailing, and faster than by opening twenty files to find the three that matter.

That is the whole purpose. Everything it deliberately does *not* do follows from it:

- **It is not a health check.** It has no opinion about quality. It reports mass, reachability,
  duplication and cohesion; whether any of that is a *problem* depends on what the project is
  for, and it does not know that.
- **It does not decide, and it never authorises a change.** `DEAD_CANDIDATE` is a hypothesis,
  not a deletion order. A duplicate is a shape, not debt.
- **It does not replace reading the code.** It tells you *which* code to read — every view ends
  pointing at a concrete path, precisely so you go and verify it.

The decisions stay with the person. What this moves is the **cost of being disciplined**: what
used to mean holding the repo in your head, or trusting documentation that drifted, becomes a
measurement you can take in one command and cite.

### When you would actually reach for it

Six situations. If none of them is yours, you do not need this tool.

**1 · I have to touch an area I do not know.** What is in there, who uses it, what it depends
on, what breaks if I change it, and whether something like it already exists. This is the
common case, and it replaces opening twenty files hoping three are the right ones.

**2 · I am about to write something new.** Does this already exist under another name? A hook
asks it for you before the write lands, in milliseconds. It is how you avoid adding the third
function that does the same thing.

**3 · I want to know what happens when something happens.** A user sends a message: what does
it traverse, in what order, where does it branch, where does it jump to another repository —
and, if the probe is on, how much of that actually ran. A graph tells you who calls whom; this
tells you what happens first.

**4 · I have to explain it to somebody who will not read the code.** Diagrams where every box
and every arrow came from a measurement instead of from what you believe happens. For a
manager, for someone joining, or for yourself reviewing work an AI produced.

**5 · I want to clean up.** What nothing uses, what is duplicated, whether a file should be
split, and whether the change you just made added or removed disorder.

**6 · Operational questions.** Which process do I restart if I touch this. How do my
repositories actually join — through HTTP routes, tool names, shared tables — which is exactly
where call-graph analysis stops, because the junction is a string, not a call.

### For agents: three moments, and evidence in every ticket

An agent loses the repository twice: when the session starts, and every time its context is
compacted. And it is about to write code at the moment it knows least about what is already
there. mcview is built for those three moments:

| moment | what the agent runs | what it gets |
|---|---|---|
| session start | `mcview` and `mcview --map` (or the `SessionStart` hook) | where the system goes, and whether the numbers are credible |
| after a compaction | the hook's reminder, then `mcview --orient TARGET --no-twins` on the areas in play | the users and dependencies the compaction erased |
| before a ticket | `mcview --orient TARGET --flow`, `mcview --exists FILE`, `mcview --duplicates TARGET`, `mcview --locks` | proof that it searched for duplicates and read the architecture before changing anything |

The third moment leaves a trace. A ticket that changes code carries an **mcview evidence**
block: each command and its pasted output, plus what mcview did not resolve and how that was
covered instead. A structural figure in a ticket ("N callers", "reaches K symbols") comes from
the query on the exact symbol, never from a grep of importers. The skill
(`skills/mcview/SKILL.md`, "Ticket evidence") has the block to copy.

Why the block and not a promise: on 2026-12-17, in a multi-agent repository, one ticket was
scoped from "14 enqueue decisions" counted from importers of a module; the query on the symbol
gave one decision called from three places, and a developer agent had been launched on the
wrong scope. The same day, a session reported "I followed it with mcview" on a fix where the
tool had in fact failed to resolve the target. Pasted output makes both visible.

---

## How it works

This section moved to [docs/design-notes.md](docs/design-notes.md); the formulas and the parameters measured rather than chosen are in [docs/THEORY.md](docs/THEORY.md).

---

## How fast

Full table in [docs/measurements.md](docs/measurements.md), regenerated with `cargo run -p xtask -- latencia`.

---

## What it answers

Full table in [docs/commands.md](docs/commands.md).

---

## A complement, not a replacement

Moved to [docs/design-notes.md](docs/design-notes.md).

---

## Install

The tool is one Rust binary, `mcview`. Running it
needs no interpreter and no package-manager modules — the Python, TypeScript,
Rust and Go parsers are compiled into it, including for
TypeScript projects.

### One command (release binary, no Rust toolchain)

macOS and Linux:

```bash
curl -fsSL https://raw.githubusercontent.com/mcalza96/mcview/main/scripts/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://raw.githubusercontent.com/mcalza96/mcview/main/scripts/install.ps1 | iex
```

Options (pin a version or a prefix, compile from source, manual download and update), the `mcview` skill (`skills/mcview/`) and first-run setup: [docs/install.md](docs/install.md).

### As an MCP server

The server is the same `mcview` binary over stdio (`mcview --mcp`), so any
agent registers it the same way: one local server, then `projectPath` per
call when it serves more than one repository.

```bash
claude mcp add -s user mcview -- mcview --mcp
```

The same registration in each agent's own config file. Claude Code
(`.mcp.json`):

```json
{"mcpServers": {"mcview": {"command": "mcview", "args": ["--mcp"]}}}
```

opencode (`opencode.json`):

```json
{"mcp": {"servers": {"mcview": {"type": "local", "command": ["mcview", "--mcp"]}}}}
```

Codex (`~/.codex/config.toml`):

```toml
[mcp_servers.mcview]
command = "mcview"
args = ["--mcp"]
```

Verify it answers (one line over stdio returns the tool list):

```bash
echo '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | mcview --mcp
```

---

## First run

Moved to [docs/install.md](docs/install.md).

---

## Reading the output

Moved to [docs/reading-output.md](docs/reading-output.md).

---

## Locking a connection

Moved to [docs/locks-and-seams.md](docs/locks-and-seams.md).

## Crossing the repository boundary

Moved to [docs/locks-and-seams.md](docs/locks-and-seams.md).

---

## The runtime census

Moved to [docs/runtime-census.md](docs/runtime-census.md).

---

## The pre-write gate

Moved to [docs/agent-hooks.md](docs/agent-hooks.md).

## Agent hooks: orientation before the first read or edit

Moved to [docs/agent-hooks.md](docs/agent-hooks.md).

---

## Design notes

Moved to [docs/design-notes.md](docs/design-notes.md).

## Measured results

Moved to [docs/measurements.md](docs/measurements.md).

---

## Limits

Moved to [docs/design-notes.md](docs/design-notes.md).

---

## License

MIT. The vendored diagram renderer (`vendor/mermaid.min.js.gz`, mermaid 11) is MIT as well.
