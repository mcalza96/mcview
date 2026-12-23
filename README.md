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

Three steps produce a graph — inventory, scope, references — and **every view reads that graph
without looking at the code again**. A defect in one step therefore shows up in every view at
once, which is why fixes go to the step and never to the view.

The implementation is a Rust workspace of six crates, in dependency order:

- **`crates/facts`** — the per-file facts contract and the `mcview.toml` reader/discovery.
  Nothing else lives here, and nothing in it knows about extraction or graphs.
- **`crates/extract`** — source text to facts, one file at a time: Python, TypeScript,
  Rust and Go extractors behind one facts contract.
- **`crates/graph`** — cross-file resolution over those facts: lexical scope, reference
  resolution with grades of evidence, the graph itself, and the PageRank/Markov machinery
  the views share.
- **`crates/views`** — every view over that graph (heat map, orient, sequence, atlas,
  locks, seams, figures…). A view never looks at the code again.
- **`crates/index`** — the live index that ties them together: collect files, hold the
  per-file facts cache, build/resolve the graph, answer queries.
- **`crates/cli`** — the thin `mcview` binary over `crates/index`: flag parsing,
  presentation, mode dispatch — and the MCP server behind `mcview --mcp`.

That layering is the "three steps" above with names: inventory is `extract`, scope and
references are `graph`, and everything a person or an agent reads comes out of `views`
through `cli`/`index`.

A random walker starts at the **declared entry points** and follows references. Where it spends
its time is the usage mass (personalized PageRank); where it gets trapped are the modules (Markov
clustering); how often a route crosses a node is an absorbing chain. Same matrix, three
questions.

The personalization is what makes it correct. Classic PageRank teleports to any node — it models
someone who can start browsing on any page. A program cannot: it always starts at an entry point.
Seeding the jump at the roots is what turns generic centrality into "how much this is used when
the system runs".

That also explains the one thing you have to configure. Without declared roots there is nowhere
to seed, and reachability declares the whole project dead.

[`docs/THEORY.md`](docs/THEORY.md) has the formulas and the parameters that were measured rather
than chosen.

### Two decisions that shape everything downstream

**Paths run on unambiguous edges only.** A path is a stronger claim than a reference and needs
stronger evidence. On the reference project the complete graph has 124,531 edges against 8,058
unambiguous ones, and with the former everything reaches everything: a first attempt reported 351
of 402 roots "reaching" one subsystem, listing `client` and `get` from test files as what the flow
crosses. That is not a flow — it is noise shaped like one, which is worse than showing nothing.

**The AST, not a code index.** An index can have *silent holes*: calls that appear neither as
resolved nor as unresolved. A silent hole is worse than an unresolved reference — the unresolved
one is visible and can be rescued, the missing one is indistinguishable from "unused". Measured
against a real index over the same code: 112,476 edges against 9,770.

### Why every number carries a caveat

Because the measurements kept contradicting the readings. Mass looked like importance until it
was checked against a runtime probe and came out at AUC 0.506 — chance. A guard-detector looked
correct until it produced 64 false bypasses on routes that were in fact protected. A subsystem
measured 0.05% of mass and 50% of it had just run.

So every number ships with what it does *not* claim — printed on the CLI, and as a `caveat` field
on every MCP result. It is the most important content in this file, and it is [collected in one
table below](#what-each-number-does-not-claim).

## How fast

Release build, two Rayon threads, on a 10-core machine with 16 GB of RAM: one row per command,
one column per repository, each column named by what mcview measures in it (source files and
lines). The small side is this workspace; the large side is the biggest repository of the
regression corpus. The table is the verbatim output of `cargo run -p xtask -- latencia`, so it is
regenerated, not trusted:

| command | mcview (269 files · 102,678 lines) | openship (6,821 files · 1,379,795 lines) |
|---|---|---|
| `--json` (summary) | 0.10 s · 0.05 s CPU · 24 MB | 1.20 s · 0.73 s CPU · 226 MB |
| `--map` | 0.09 s · 0.04 s CPU · 23 MB | 0.90 s · 0.73 s CPU · 228 MB |
| `--orient` | 0.31 s · 0.15 s CPU · 35 MB | 2.66 s · 1.46 s CPU · 280 MB |
| `--sequence` | 0.15 s · 0.04 s CPU · 23 MB | 1.50 s · 0.79 s CPU · 234 MB |
| `--sequence --all` | 0.11 s · 0.04 s CPU · 23 MB | 4.93 s · 2.43 s CPU · 238 MB |
| `--status` | 0.20 s · 0.19 s CPU · 75 MB | 4.26 s · 2.93 s CPU · 852 MB |
| `--duplicates` | 0.05 s · 0.04 s CPU · 22 MB | 1.70 s · 0.64 s CPU · 223 MB |
| `--exists` | 1.06 s · 0.73 s CPU · 27 MB | 4.35 s · 4.21 s CPU · 88 MB |
| `--diff` | 0.24 s · 0.25 s CPU · 74 MB | 3.85 s · 2.55 s CPU · 781 MB |
| `--blueprint` | 0.13 s · 0.12 s CPU · 24 MB | 10.21 s · 6.78 s CPU · 237 MB |
| `--atlas` | 0.85 s · 0.39 s CPU · 55 MB | 44.12 s · 20.03 s CPU · 421 MB |
| `--services` | 0.09 s · 0.04 s CPU · 22 MB | 12.91 s · 5.17 s CPU · 248 MB |
| `--modules` | 0.06 s · 0.04 s CPU · 25 MB | 1.66 s · 0.91 s CPU · 237 MB |
| `--islands` | 0.05 s · 0.04 s CPU · 23 MB | 1.88 s · 0.89 s CPU · 229 MB |
| `--hierarchy` | 0.14 s · 0.04 s CPU · 22 MB | 2.46 s · 0.89 s CPU · 227 MB |
| cold analysis (first run) | 7.93 s · 6.17 s CPU · 94 MB | 325.54 s · 231.73 s CPU · 736 MB |

`--orient`, `--sequence`, `--sequence --all` and `--exists` run on the largest file of mcview: `crates/graph/src/lib.rs`.
`--orient`, `--sequence`, `--sequence --all` and `--exists` run on the largest file of openship: `packages/adapters/src/runtime/docker.ts`.

These times were taken while other processes were running on the machine: wall-clock time can be
lower on an idle one, and CPU time is the steadier figure to compare.

The first run in a new repository is the cold analysis (last row): there is no cache yet, so it
pays extraction and global resolution once — about five minutes on the 1.4M-line repository,
seconds here. Every other row runs warm, after one prior run: that is the cost of a query in an
agent's edit-ask loop. `--views` is the calibration mode (weights, the k sweep, the structural +
lexical + evolutionary pass) and costs more than any row here, so it is not in the table.

Regenerate with `cargo run -p xtask -- latencia`; it needs the corpus in the cache
(`cargo run -p xtask -- regresion --preparar`).

---

## What it answers

| question | command | MCP tool |
|---|---|---|
| Set this up on a repo nobody measured yet | `--init` | — |
| What is this area and how does it work? | `--orient <target> --flow` | `mcview_orient` |
| What happens, and in what order? | `--sequence <target> --to <dest>` | `mcview_process` |
| Which edges CAN the flow traverse? | `--sequence <target> --all` | `mcview_process` (`all: true`) |
| Draw how this works, for someone who will not read the code | `--blueprint` | `mcview_blueprint` |
| The JOURNEY as a figure, from a spec you write | `--walkthrough <spec.toml>` | — |
| What can a request traverse, across repos? | `--route "<name>"` | `mcview_route` |
| What waits in series before this route paints? | `--latency <route> [--depth N]` | `mcview_latency` |
| Where did this dead finding come from — which commit orphaned it, which copy of a diverged homonym fell behind? | `--status DEAD_CANDIDATE --procedencia` · `--orient <target> --procedencia` | — |
| Does this already exist? | `--exists <file>` | `mcview_exists` |
| Where does the system go? | `--map` | `mcview_map` |
| What code is unused? | `--status DEAD_CANDIDATE` | `mcview_status` |
| Does this connection still hold? | `--locks` · `--propose <a> <b>` | `mcview_locks` |
| How do my repositories join? | `--seams` · `--bridges` | `mcview_seams` |
| What did this change do to the repo? | `--diff <ref>` | `mcview_diff` |
| What do I have to restart? | `--services` | — |
| Is this well modularized? | `--k` · `--hierarchy` · `--islands` | — |
| What actually runs? | `--runtime` | — |

Every command accepts `--json` except `--reindex`, `--version`, `--walkthrough` and `--mcp`.

`--latency <route>` follows a single navigation — the proxy/middleware whose matcher covers
the route, then the layouts down to the leaf page or route handler — and reports three
sections over the seams declared in `[latency]`: (1) waits in series, consecutive `await`s in
a function the chain reaches that could run in parallel, each with the link that brings it
in; (2) repeated seams, the same seam reached more than once; (3) before the first boundary,
waits no `loading.tsx` or `<Suspense>` covers. Client modules (`"use client"`) are listed
apart: they run after paint. Structure, not execution: there are no timings, a conditional
wait shows up even when it never runs, and only unambiguous edges descend.

`--procedencia` is history, not verdict: it names the commit that left a
`DEAD_CANDIDATE` orphaned (or born unused) and, per diverged homonym group,
the last commit per variant plus which copy fell behind. On a shallow clone
— or with no git at all — the field says why it is missing: any git failure
degrades to `no disponible`, never to a nonzero exit.

**The two surfaces are not two products.** The MCP server is started as `mcview --mcp` — the
same Rust binary (`crates/cli`) over the same index (`crates/index`) the CLI answers from.
So the question is never "CLI or MCP": it is which shape the answer has to take.

|  | MCP (14 tools) | CLI (views with no MCP twin) |
|---|---|---|
| who asks | an agent, mid-task | a person, or a hook, or a script |
| what comes back | JSON, in one call | a figure, a page, a rendered report |
| the cost that matters | the warm query — ~0.1 s for `--orient` on this workspace, facts packed in one file (measured, see below) | the cold build — ~0.9 s for `--orient` here, paid per invocation unless the cache is used |

`--walkthrough`, `--atlas`, `--workshop` and `--cross` are CLI-only because an SVG or
an interactive page does not fit in a JSON-RPC result. `--k`, `--hierarchy` and `--islands`
are CLI-only because they still cost seconds. The rest —`--services`,
`--no-consumer`, `--reach`— are CLI-only for a reason that has **expired**: they were kept out
when the build cost dominated, and they now run in 0.1–20 ms. That is a scope decision waiting
to be made, not a measurement.

---

## A complement, not a replacement

mcview is **not a code retrieval engine, and it should not be your only one.** If you need to
find a symbol, read its source, or follow a call chain across 30 languages in milliseconds,
use an indexer built for that — [codegraph](https://github.com/colbymchenry/codegraph) is the
one this was measured against, and any similar pre-indexed graph serves the same role. They
persist to SQLite, watch the file system, and answer retrieval questions faster than anything
here will.

The two answer different questions, and the split is clean:

| | a code index | mcview |
|---|---|---|
| question | *show me the code, and who calls it* | *what shape is this, and what is rotting* |
| unit | the symbol | the judgment over the whole |
| gives you | verbatim source, call paths, blast radius | liveness with grades of evidence, structural duplication, usage mass, modularity, seams between repos, a pre-write gate |
| freshness | persistent index + watcher | recomputed from today's AST |

Run both. Ask the index *where things are*; ask mcview *whether the shape holds*.

### Why the pairing, and what would end it

**This is a scope decision, not a dependency.** mcview has none, runs alone, and the one
self-check that reads an index skips loudly when there is not one. Nothing here degrades if you
never install another tool.

What it does not do is retrieval, and that is on purpose. Answering *"show me this symbol's
source"* well means a persistent index, a file watcher and a parser per language — three things
whose cost is paid once by whoever specialises in them, and paid forever by anyone who bolts
them onto something else. Today that half is better bought than built, so the honest advice is
to run an index alongside and ask each for what it measures.

The half that is genuinely mine is the judgment: liveness with grades of evidence, structural
duplication, usage mass, the seams between repositories, the pre-write gate. That is where the
work goes.

**What would change the calculus.** If the extraction layer has to grow — more languages, or a
persistent graph so a large repository does not pay the parse on every call — that is a core of
its own and it will be written. It is not written yet because the measurement does not ask for
it. Measured on this workspace with the release binary built from this tree
(`mcview --orient crates/cli --no-twins`; census: 2,224 symbols in 208 files): **~0.9 s cold**
(empty `.mcview` cache; two runs 0.90 s and 1.03 s) and **~0.1 s warm** (two runs 0.10 s and
0.12 s; per-file facts packed on disk into the single file `.mcview/cache/pack.frm`, keyed
by content hash + extractor code hash, so a changed file simply misses and re-extracts). The floor of a warm query is not re-parsing — it is the
work that is global by definition: resolving names against the whole project and refilling the
dictionaries. That is also why the cache holds *per-file facts*, never the resolved graph: add
a homonym in another file and the cached file's facts stay valid, yet its strong edge must
degrade, which only happens if resolution truly re-runs globally. And the blocker for more
languages is not the parser: it is that each framework declares its entry points differently,
and a parser without those conventions produces a config that runs, reports numbers, and
measures nothing.

So: paired today, on evidence. Not paired on principle, and not paired forever.

**Measured on the same 6.2k-symbol repository, and this is why they are not interchangeable.**
Their inventories agree to within 0.3% — 6,168 symbols vs 6,186 — which is strong mutual
validation of both extractors. Their reference graphs do not: 62% of symbols have no incoming
edge in the index, against 1% that mcview reports as dead candidates. Feeding one tool's edges
to the other would turn 70 deletion hypotheses into 3,810. Neither number is wrong for its own
purpose — an index that drops an ambiguous reference is being conservative about *retrieval*,
where a wrong edge sends you to the wrong file; mcview cannot drop it, because a missing edge
is exactly how live code gets reported dead.

**And the two do not even count the same THINGS**, which is the cleanest way to see why one
cannot be built on the other. The same 115-line file, both tools:

```
mcview      7 entities   the 7 functions
codegraph  18 entities   the same 7 functions + 6 module variables + 4 imports + the file
```

The seven functions match exactly, same names, same lines — that is the mutual validation. The
rest is not disagreement, it is a different unit: codegraph indexes what you might want to
*find*, mcview indexes what can be reachable, duplicated or dead. Reading `logger` as a symbol
with no callers would report it as a deletion candidate.

The deeper reason mcview cannot borrow the index: **its views need what an index does not
store.** A `nodes` row holds name, line, docstring, signature, decorators — metadata *about* a
symbol, never its body. Without the body there is no lexical scope (the fix that removed 502
fabricated strong edges), no anonymised skeleton (no duplicate detection at all) and no branch
marks (no proven forks). So the cold construction (~0.9 s for `--orient` on this workspace,
measured above) is not a tax an index could refund: it is the price of holding the tree those
three things come out of.

So: use both, and do not cross the wires.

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

Both download the latest release for this system, check its `sha256` and
install it in `~/.local/bin` (`MCVIEW_INSTALL_PREFIX` changes the prefix;
on Windows the folder is added to your user `PATH`). They end by printing
the installed version, the path, whether `PATH` finds it (and the exact
line to add if not), whether another `mcview` shadows it, and the next
step: `mcview --init`.

With the script saved on disk you can pin a version, a prefix or compile:

```bash
sh scripts/install.sh --version X.Y.Z     # a fixed release
sh scripts/install.sh --prefix /opt/mcview  # binaries go to /opt/mcview/bin
sh scripts/install.sh --from-source       # compile this checkout with cargo
scripts/uninstall.sh                     # remove what it installed
```

`install.ps1` takes the same options as `-Version`, `-Prefix`, `-FromSource`.
`install.sh` is POSIX shell and does not run on Windows: there, use
`install.ps1`.

Already installed? `mcview update` updates the binary itself to the latest
release (downloaded with the system `curl`, `sha256` verified, replaced
atomically; it is the only command that uses the network), and
`mcview update --check` only reports whether an update is available.
A binary the installer did not put there is not replaced: it says where it
came from and how to update it. `mcview skill --setup claude|codex|opencode`
installs the skill below from inside the binary (`--project` for the
project folder, `--force` to overwrite a copy modified by hand), and
`update` refreshes the skill copies it installed and ends naming what is
left (open MCP servers to restart, copies it did not touch).

### Manual download

Each `v*` tag publishes one archive per supported target with its `sha256`
(see the [releases page](https://github.com/mcalza96/mcview/releases)).
Pick your target: `aarch64-apple-darwin` (macOS ARM), `x86_64-apple-darwin`
(macOS Intel), `x86_64-unknown-linux-gnu` (Linux x86_64) or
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

### From source

Building it needs a Rust toolchain (`cargo`):

```bash
git clone https://github.com/mcalza96/mcview
cd mcview

# build the release workspace and install the binary into ~/.local/bin
# (override with MCVIEW_INSTALL_PREFIX). --from-source is the old behavior:
# it verifies the install (`mcview --mcp` answers tools/list).
scripts/install.sh --from-source

# or install just the CLI binary from the workspace path
cargo install --path crates/cli

# remove the installed Rust binary (restores a backup install.sh made, if any)
scripts/uninstall.sh
```

`cargo install --path crates/cli` installs the same `mcview` binary; `scripts/install.sh --from-source`
additionally verifies the MCP tool list against the versioned
`crates/cli/src/mcp_tools.json`.

### As an MCP server

The server is the same `mcview` binary over stdio (`mcview --mcp`), so any
agent registers it the same way: one local server, then `projectPath` per
call when it serves more than one repository.

```bash
claude mcp add --scope user mcview -- mcview --mcp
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
copies). Install it per agent with `mcview skill --setup claude|codex|opencode`
(personal, or `--project` in the current project; a copy modified by hand is
not overwritten without `--force`), or by copying the directory:

| agent | personal | project |
|---|---|---|
| Claude Code | `~/.claude/skills/mcview/` | `<project>/.claude/skills/mcview/` |
| Codex | `~/.codex/skills/mcview/` | `<project>/.codex/skills/mcview/` |
| opencode | alongside `opencode.json`, under `skills/mcview/` | `<project>/.opencode/skills/mcview/` |

Fourteen tools, listed above, served by the Rust binary (`crates/cli/src/mcp.rs`). When the
server is global, pass `projectPath`: one process serves many repositories, and without it the
answer depends on the directory the client launched it from.

---

## First run

```bash
cd your-project
mcview --init      # derives mcview.toml from what the project already declares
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

## Reading the output

### Two shapes, both of them text

Everything below is mcview measuring **itself**, over this very workspace.

`--map` gives the usage mass, which answers *where does the system actually go*:

```
  HEAT MAP — mcview-rust
  expected usage mass, derived from structure (without executing anything)

  2 files concentrate 50% of usage · 9 hold 80%   (of 78)

  44.19% ██████████████████████████████████████████ crates/cli/src/main.rs
   7.99% ███████                                    crates/views/src/sequence.rs
   6.01% █████                                      crates/views/src/seams.rs
   5.00% ████                                       crates/graph/src/weave.rs
   4.34% ████                                       crates/views/src/views.rs
   4.16% ███                                        crates/extract/src/main.rs
   3.89% ███                                        crates/index/src/collect.rs
   3.03% ██                                         crates/cli/src/init.rs
   2.68% ██                                         crates/extract/src/cache.rs
   2.48% ██                                         crates/extract/src/rust_extract.rs
   2.11% ██                                         crates/facts/src/config.rs
   1.87% █                                          crates/views/src/exists.rs
   1.51% █                                          crates/views/src/flow.rs
   1.45% █                                          crates/cli/src/mcp.rs
   1.14% █                                          crates/graph/src/lib.rs
   0.80% █                                          crates/views/src/communities.rs
   0.74% █                                          crates/facts/src/facts.rs
   0.67% █                                          crates/extract/src/lib.rs
   0.66% █                                          crates/index/src/lib.rs
   0.58% █                                          crates/extract/src/py_ast.rs
   0.50% █                                          crates/extract/examples/rust_workspace.rs
   0.47% █                                          crates/views/src/page.rs
   0.44% █                                          crates/views/src/services.rs
   0.44% █                                          crates/views/src/consumption.rs
   0.38% █                                          crates/views/src/orient.rs
   0.38% █                                          crates/views/src/journey.rs
   0.37% █                                          crates/views/src/graph.rs
   0.35% █                                          crates/graph/src/contracts.rs
   0.28% █                                          crates/views/src/heatmap.rs
   0.23% █                                          crates/index/src/derived.rs

  37 product files with mass < 0.01% — cold periphery.
  They are not DEAD_CANDIDATE: they are referenced, but the system
  barely goes through them. It is where entropy piles up unsignalled.
```

Read it against the caveat, not around it: this is structural centrality, and it is *measured*
not to predict execution (AUC 0.506). `crates/cli/src/main.rs` holding 44% of the mass says
every command and MCP call goes through one dispatch in the CLI crate, not that it is the most
important file.

`--orient <target> --flow --mermaid map` gives the neighbourhood — who reaches a target, what
it reaches, and what every path crosses first:

```mermaid
flowchart TB
  subgraph USA["who uses it"]
    U0["Grafo<br/><i>28 refs</i>"]
    U1["CLI<br/><i>12 refs</i>"]
    U2["Hechos<br/><i>5 refs</i>"]
  end
  subgraph OBJ["crates/facts/src/config.rs"]
    P0["crates/facts/src/<br/><i>1 arch</i>"]
  end
  U0 --> OBJ
  U1 --> OBJ
  U2 --> OBJ
  GUARD["crosses first:<br/>Args 67% · run 33% · print_reach_rows 33%"]
  OBJ -.-> GUARD
  style GUARD stroke-dasharray:4 4
  style OBJ stroke-width:3px
```

**That diagram is the reason it is worth drawing.** It shows the `mcview.toml` reader
(`crates/facts/src/config.rs`, module `Hechos`) reached from `Grafo` and `CLI` — plumbing
every mode depends on, not product logic. Read it as a claim to go and verify, not a picture
to believe: when a box or an edge cannot be true, that impossibility names a concrete path to
read three functions in. A diagram is worth having when it makes a wrong answer look wrong.

And when the question is a JOURNEY rather than a map, `--walkthrough <spec.toml>` draws it: lanes
per process, stages in order, and the cuts as **bands** rather than arrows. It does not infer the
journey — it receives it, because the useful unit is a STAGE and a stage is a grouping a person
makes. What the tool does is refuse to draw a stage whose target does not resolve, so no box on
the figure was invented. SVG always; PNG only if a converter is already on the machine.

There is a third view, `--atlas`, and it is deliberately **not** shown here. It is an
interactive 2D canvas, so putting it in this file would mean a screenshot — and the position
of this project is that its output is text on purpose, because an image cannot be diffed and
goes stale without saying so. Run `mcview --atlas > atlas.html` and open that file.

### "Alive" is not a boolean

Collapsing it overestimated liveness by a factor of eight on the first project measured.

| status | means |
|---|---|
| `ALIVE_PROVEN` | ran at runtime |
| `ALIVE_PRODUCT` | reachable from a real root, unambiguous name |
| `ALIVE_PRODUCT_WEAK` | reachable **only** through an ambiguous name (homonyms) |
| `ALIVE_NOT_PRODUCT` | reachable, but never from a product root — a test, a script, or a `dirs` entry left out of `product_dirs` |
| `ALIVE_BY_NESTING` | alive only by being nested inside something alive |
| `DEAD_CANDIDATE` | no references at all |

`ALIVE_PRODUCT_WEAK` and `ALIVE_NOT_PRODUCT` are where entropy accumulates: code nobody deletes because
the graph says it is used, when what holds it up is a homonym or its own test.

### What each number does not claim

| number | what it does **not** say |
|---|---|
| **mass** | Not importance, not real frequency: structural centrality. Measured against a runtime probe it does **not** predict execution (AUC 0.506). Plumbing tops the map. |
| **`DEAD_CANDIDATE`** | Not a deletion order. A hypothesis with no *static* evidence of use. Names reached only through a string — a registry, `mock.patch`, config dispatch — are invisible to it. |
| **flow / paths** | Structure, not execution. A path here may never be walked; an absent one may exist through dynamic dispatch. The bias is toward the false negative: it never invents a path. |
| **sequence** | The *written* order. A call inside an `if` appears even if it never runs; a dynamically dispatched one does not appear even if it always runs. |
| **cohesion** | Below 0.15 does not mean "split it" — it means it is not a unit, it is crosscutting infrastructure. `--hierarchy` measures it without hubs and gives a different number. |
| **runtime** | Confirms, never rules out. "Not observed" may mean it sits behind an `if`, fell outside the window, or ran in a process with no probe. |
| **`--diff`** | Typed signals, never a single score. Only `net_symbols` is validated against history; change heat and concentration are not. |
| **duplicates** | Same shape is not the same responsibility. Ask what would happen if *one* copy diverged. |

The whole chain is fail-open: when in doubt, alive. False "dead" costs something; false "alive"
costs a review.

### The narrative, and the set it cuts out of

`--sequence` answers *what happens and in what order*. To stay readable it descends the heaviest
call at each level, so it is a **narrative with a cut**. `--all` answers the other question —
*which edges can this flow take at all* — and it is a **set**, not an order:

```
  REACHABLE FROM — crates/cli/src/main.rs   (39 entry symbol(s))
  1259 symbols · 5390 edges · 57% of the project
  393 of them through UNAMBIGUOUS names (31%) — the rest arrive only through a name
  several symbols share, which is reach you cannot stand on

  the narrative (`--sequence` without `--all`) shows 1 of them — 0.1%

  line of work   symbols   unamb  share
  ------------------------------------
  CLI              159     158   53.0%
  Vistas           483      73   28.2%
  Grafo            133       3    7.1%
  Indice            68       7    5.1%
  Extraccion       383     138    3.8%
  Hechos            29      14    2.8%
  docs               4       0    0.0%
```

Two things there are the point. **The cut is now a number**: the readable narrative shows 1 of
the 1,259 reachable symbols — 0.1% — and a cut whose size is unknown reads as if it were
everything. And the reach is reported at **two grades of evidence**, the same contract the
liveness census uses — the wide closure follows any resolved name, the narrow one only names
belonging to a single symbol. Look at `Grafo` in that table: 133 symbols reachable, **3** of
them unambiguously. That wide closure is shared names landing on namesakes, not 133 graph
functions on the CLI entry's path.

This is not a ranking problem, which is why mass does not solve it: PageRank is what *does* the
pruning, and it is measured not to predict execution. The set comes from reachability and the
share from the absorbing chain — both already in the tool. What was missing was an output.

---

## Locking a connection

A component is protected by a test — you call it and check what it returns. A connection is not:
*"every request crosses the tenant resolver before touching the database"* is a property of every
path, and there is no way to write it as an assertion about a function. Repositories tend to have
their components secured and their connections not.

One primitive: **remove what guarantees the connection and ask whether the sink is still
reachable. If it is, that path is the bypass** — and it is its own evidence, verifiable by reading
three functions.

```toml
[[locks]]
name     = "every route resolves the tenant before touching the database"
src      = "api/routers/"
dst      = "store/client.py"
requires = "get_tenant_id"
```

| contract | demands |
|---|---|
| `crosses G` | interposition — the data always goes through G |
| `requires G` | precondition — someone on the path called G first |
| `cannot_reach` | isolation — no path exists |

`requires` is not `crosses` renamed. A guard is not *on* the path: it is called before, as a
precondition with an early return, so in the graph it is a **sibling**. Treating it as an
interposition — what a dominator does — is what produced the 64 false bypasses mentioned earlier.

Verdicts are exact, not sampled. `--propose <a> <b>` ranks candidates by mass and emits the TOML
block; an empty result means nothing is interposed, so there is no chokepoint to put a guarantee
on — building one is design, not cleanup.

**Status, plainly: this is a capability, not yet a practice.** The primitive is verified against
the frozen golden graphs in `crates/graph/tests/` (contracts parity against the oracle dump,
kept as specification since the Python retirement), and this repo's `mcview.toml` declares no
contract yet — the half that gets used is `--propose`, and its finding so far has been *there is
no chokepoint here*. Read the section as "what this makes possible", not as "what teams do with
it".

---

## Crossing the repository boundary

**The seam between projects is made of strings, not symbols.** A gateway does not import a
function from the backend: it hits a route and asks for a tool by name. No call graph crosses
that, and no single-repo tool sees it.

Two relations that are not the same:

- **call** — one project writes the other's identifier. Listed with the exact line on both sides.
- **shared state** — two projects touch the same table without ever calling each other. It appears
  in no call graph, and it is usually where the authorization surface lives.

Routes are the hard case: a route is assembled across three files (`APIRouter(prefix=…)`, the
`include_router` that mounts it, and the decorator's literal). mcview follows that chain
through the imports and reconstructed 176 of 176 on the reference project.

---

## The runtime census

Where code is resolved by name — plugins, platform adapters, dispatch tables, an agent's tools —
no static analysis reaches, and a low number there means "I cannot see it", not "unused". This is
the 0.05%-of-mass subsystem from earlier: half of it had run.

**mcview ships no probe** (T-RUST-14C, D-18: zero `.py` files versioned in this repo). The
reference Python probe that lived in `docs/liveness_probe.py` was deleted with that decision.
What remains is the Rust reader — `--runtime` — because the contract was always the **format**,
never the probe: a producer has to run inside the measured project's deployed process, so if a
project wants a census it writes or copies its own probe there, and mcview reads only the JSONL
it leaves behind. Format: one JSON object per line, appended:

```json
{"f": "/app/api/routers/x.py", "q": "create_user", "l": 42, "t": 1786055053}
```

- `f` — absolute path inside the running process; mcview trims it to a project-relative path by
  the longest suffix that is a known file, with no declared prefix to age out.
- `q` — qualified name of the code object; mcview takes the last dotted segment, so methods
  match their own name.
- `l` — first line of the code object; matched against the inventory with ±3 tolerance, because
  a probe stamps the code object's first line and the inventory stamps the `def` line.
- `t` — unix seconds of first sighting; used for the observed window and ordering.

It only promotes to alive, never demotes to dead.

### What has to be true for anything to be recorded

That is the producer's side, and mcview cannot verify it from outside. Its failure modes —
probe not shipped in the image, switched off by default, running in a process the census never
sees — all fail **silently and identically**: an empty census, which reads as "nothing ran" when
it means "nothing was measured". Before believing a census, check that it MEASURED (the file
exists and has lines), not that a switch was set.

### What has to be true for mcview to read it

| condition | note |
|---|---|
| Files land in `<project root>/.mcview/` or `<project root>/.salud/` | the producer writes there, or copy them in. (`.salud/` is read too, for censuses predating the rename.) |
| Filename contains `liveness` | anything else in that directory is ignored. |
| The path resolves to a file in the project | the container path (`/app/api/x.py`) is trimmed by the longest suffix that is a known file — no declared prefix to age out. |
| Symbol matches file **+ name + line** (±3 tolerance) | by name alone, a project's 96 `main`s would all be confirmed by the one that ran. The tolerance exists because the probe stamps the code object's first line and the inventory stamps the `def` — with decorators those differ. |

### Two traps that produced an empty census, both measured

- **The probe was not in the baked image.** The variable was set, the service was up, the file was
  never written.
- **The container started the service in-process**, so the `main()` holding the call never ran.
  Wiring it at module import fixed it.

Both looked identical from outside: producer "on", census empty. A probe wired to never block
startup fails quietly by the same choice, so the cheap countermeasure is on the producer's side:
expose whether it is actually recording somewhere reachable.

### Reading it

Something absent may have run outside the observed window, sat behind an `if`, or run in a process
with no probe. And it is **one window**: a module that only runs in a scheduled task shows zero
and is not dead. For fine-margin decisions, leave it running for days, not minutes.

If a `DEAD_CANDIDATE` shows up as executed, that is not a detail: the static analysis was wrong and
a root is undeclared. Fix the `.toml` before reading anything else in that run.

---

## The pre-write gate

Detecting duplication means cleaning it up later; the gate is about it not happening. The query
behind it is the CLI's `--exists` (MCP `mcview_exists`): it checks a candidate file against the
index by name and by shape before the code reaches disk. It reads Python, TypeScript, Rust and
Go; pass `--lang ID` when the extension does not say which. The write hook asks it on its own
only for new Python files; for the other languages the agent asks it.

```bash
mcview --reindex          # build the cache
mcview --exists crates/cli/src/main.rs
```

The shape threshold (0.75 in `crates/views/src/exists.rs`) loses recall deliberately: lower would
catch more real duplication but fire far more often, and a gate that always shouts becomes
invisible. It is fixed: `[duplicates] jaccard_threshold` moves `--duplicates`, not this query.
`[duplicates] exclude` and `min_statements` do apply here.

## Agent hooks: orientation before the first read or edit

An agent that has mcview installed still has to remember to ask. `mcview hook` removes that
step: wired as a hook, it puts the orientation in front of the agent at the moment it reads or is
about to change a file.

| moment | what the agent gets |
|---|---|
| session start | a short guide: the index exists, which commands to use before writing code |
| first read of each file in a session | the same orientation an edit gets: who uses the file, what it depends on, same-name copies in other files; once per file, shared with the edit hook (a file oriented on read is not repeated on edit) |
| first edit of each file in a session | who uses the file, what it depends on, same-name copies in other files, liveness only when something is dead or weak, the caveat on the first orientation of the session |
| before a shell command that will write a file (`sed -i`, `>`, heredocs, python) | the same orientation for the first file the command names that the session has not seen yet |
| writing a new Python file | what already exists with that name or shape (`--exists`) |
| after a compaction | one line naming the files already oriented (at most 10, the latest), then they are shown again on their next edit, since the earlier context is gone |
| after a shell command that changed a file (`sed -i`, a heredoc, a script) | the orientation of the most recent file it changed, found with git (shell edits skip the edit tools, so the pre-edit hook never sees them) |

`PreCompact` prints nothing: it cannot add context to the model, so the reminder is delivered by
the `SessionStart` that follows the compaction.

The rules that keep it out of the way:

- **Fail-open.** Any error, no `mcview.toml`, no index, or a view slower than
  `MCVIEW_HOOK_TIMEOUT_MS` (default 3000) prints nothing and the edit goes on. The hook never
  blocks a tool and never builds the index; run `mcview --reindex` once.
- **Once per file per session**, at most 1500 characters. The caveat rides on the first
  orientation of the session only (the session guide already carries it);
  `MCVIEW_HOOK_VERBOSE=1` brings back the full format: the liveness line always and the caveat
  on every orientation; `MCVIEW_HOOK_READS=0` turns the read hook off (edits still orient). What
  a session was already shown lives in `.mcview/hooks/`.
- **Fast after the first time.** Each orientation is stored in `.mcview/hooks/orient/` next to
  the index and served without opening it (about 20 ms instead of 0.5 s or more) while the index
  is unchanged, or for `MCVIEW_HOOK_CACHE_SECS` (default 600) after it changed: while an agent
  edits, the index changes all the time, but who uses a file hardly does. The session start
  brings the index up to date in a background process, so the first edit does not pay for it.
- **Worktrees.** `.mcview/` is ignored by git, so a new worktree has no index. There the hook
  reads the main checkout's index (found with `git rev-parse --git-common-dir`). When your copy
  of the file differs from the indexed one, it drops from the orientation the symbols whose name
  no longer appears in your copy and the note says how many are gone, or that the file exists
  only in the worktree. A worktree with its own index uses it.

One entry serves every harness: `mcview hook` reads the event as JSON on stdin and replies in the
shape Claude Code reads. Print the config for yours and merge it by hand:

```bash
mcview hook --setup claude     # for ~/.claude/settings.json or <project>/.claude/settings.json
mcview hook --setup grok       # for ~/.grok/hooks/mcview.json
mcview hook --setup opencode   # a plugin for ~/.config/opencode/plugin/mcview.js
```

Grok also reads the hooks in `~/.claude/settings.json`, so install them in one of the two places,
not both. Claude Code resets what was shown on the `SessionStart` that follows a compaction, so
its setup has no `PreCompact`; Grok's compaction never fires `SessionStart`, so its setup uses
`PostCompact`. Grok shows a `SessionStart` reply to you, not to the model, so there the read, edit
and shell hooks add the context. The opencode plugin appends the orientation to the result of the
read, edit or shell command (opencode plugin API v2) and, after a compaction, orients each file
again; it has no session start, so it adds neither the guide nor the line that names the files
already oriented, and does not refresh the index in the background. If the opencode service does
not see your shell's `PATH`, set `MCVIEW_BIN` to the binary's path.

---

## Design notes

| decision | why |
|---|---|
| **One Rust binary, no interpreter on the main path** | `scripts/install.sh` / `cargo install --path crates/cli` build `mcview` from the workspace; a measured Python or TypeScript project needs no package installed for the tool to read it. Locked by `cargo test --workspace` against the frozen goldens, not by reading imports. |
| **Config lives outside the tool** | While `mcview.toml` sat inside the tool directory, extracting it carried the previous project's roots along. It now lives at the measured project's root (this repo's maps its Rust crates) and is discovered by walking up from the current directory. |
| **Crates are the layers, one dependency direction** | `facts` is the leaf contract; `extract` and `graph` build on it, `views` on `graph`, `index` on all of them, `cli` on top. No layer reaches back up, so a defect is fixed in the step that owns it (facts, extraction or resolution), never patched into the view that showed it. |
| **The skill travels inside** | `skills/mcview/` (one skill, in English, with its references). Shipping the engine without the manual is what lets somebody read a ranking as a conclusion. |
| **Expensive views are not MCP tools** | `--views` and the community views can cost seconds or more on a larger graph (measured `--views` on this workspace: ~11 s warm, see Limits). A call that blocks is one nobody makes twice mid-task. |

The gate that ships with the workspace is the Rust `xtask` binary — tooling, not product:

```bash
cargo run --quiet -p xtask -- .
```

That is the command `.agent-relay/proyecto.toml` declares (T-RUST-14B). It runs the checks from
the tree root and writes `.gate/junit.xml`. One run is `cargo test --workspace`, the remaining
three are the Rust selfchecks in `xtask/` (`check_golden_provenance`, `check_portability`,
`check_python_ratchet` — the last now demands zero versioned `.py` files, D-18; the JUnit
labels of the last two keep the historic `selfcheck/check_*.py` names so relay reads the same
payload). It exits nonzero if any of them does.

To contribute, also run the regression corpus — real repositories pinned by
commit, with hand-fixed truth:

```bash
cargo run -p xtask -- regresion --mcview-bin <bin>
```

It derives each repo's config with `mcview --init`, then checks homonym
divergence, alive and dead symbols against `xtask/regresion.toml`, plus
cold/warm/`NO_CACHE` determinism per repo. It exits 1 on any mismatch and is
a measurement apart, not part of the gate — everything must come back green.

The compiler oracle measures how many Rust calls mcview resolves, against
`rustc`'s MIR as independent truth, over the crates pinned in
`xtask/oraculo-rust.toml`:

```bash
cargo run -p xtask -- oraculo-rust --json target/oraculo-rust.json
```

It needs a Rust toolchain and network (the external crate is fetched to a
temporary directory and deleted at the end) and is a measurement apart, not
part of the gate: it only measures, it never changes call resolution.

Most of the lock now lives in the Rust tests against frozen goldens (`crates/*/tests/golden/`):
since the Python retirement (D-17, T-RUST-12C) those goldens are the specification the oracle
produced, exercised by `cargo test` — every view, figures included, is parity-locked against
its golden. A versioned `.py` generator is rejected by `check_python_ratchet`, because a second
source of truth is how a frozen spec quietly becomes a live one.

Four lessons from the locks that shaped this suite still govern the Rust ones:

- **Measured nothing is not passed.** A check that compared zero cases and exited green is
  indistinguishable, from the exit code alone, from one that compared them all — a fresh clone
  once ran the whole suite green while four checks had compared nothing. The gate therefore
  treats any nonzero exit, including a check that could not measure at all, as failure.
- **A value computed and then dropped is this codebase's favourite defect.** Nothing crashes;
  the only signal is an effect nobody was measuring. The check that guarded that shape read only
  Python and retired with it; in Rust the plain form is a compiler warning (`unused_variables`,
  `unused_assignments`), which the gate does not turn into a failure.
- **Determinism is a measurement property.** The same command over the same code must give the
  same answer, byte for byte. In Rust that is bought structurally — ordered (`BTreeMap`) maps
  and canonical accumulation order in `crates/views`/`crates/graph` — because floating-point
  addition is not associative: the same set summed in a different order can return a different
  last bit, enough to flip a rounded percentage on a boundary. A percentage that moves with
  iteration order is not a measurement.
- **The cache must survive a homonym.** The per-file facts cache makes a warm query cheap and
  buys exactly one new class of bug: an entry surviving a change it should not survive. It is
  sound only because resolution still re-runs globally — add a homonym in another file and the
  cached file's facts stay valid, yet its strong edge must degrade. The extract cache parity
  tests lock that behaviour; a cache that held the resolved graph instead could not.

## Measured results

What the tool measures is described above; how well it currently does is measured here. Each
figure below comes from an actual run, with its date and commit, and these figures are updated
when they change.

### Held-out validation

A set of 10 public repositories (Python, TypeScript and Rust, across libraries, CLIs and web
apps) is kept out of tuning: no change is designed against them, and every PR is measured
against them before merging. Their names are not published, precisely so nothing gets tuned to
them. Figures (2026-12-15, main after T-RUST-19AH):

- `DEAD_CANDIDATE`: when measurement started, 2 of 75 classified candidates were real dead
  code. Today it is 6 of 21 (29%). False positives went down from 73 to 15, and no known true
  finding was lost (6 of 6).
- Divergent homonyms: groups that are not copies went down from 21 to 4.
- Honest reading: `DEAD_CANDIDATE` precision is still low. That is why it is a hypothesis to
  read, never a deletion order, as the caveats section already says.

### Regression corpus

`cargo run -p xtask -- regresion` runs 20 checks over the 6 repositories of the versioned corpus
and compares against the expected results. Today it passes 20/20, and every PR runs it before
merging.

### Confirmed by maintainers

mcview findings that external maintainers reviewed in public:

- [agentrail-co/software-factory#148](https://github.com/agentrail-co/software-factory/pull/148):
  the hardened git environment was copied in four places and the copies had drifted. The PR
  unifying them was approved with green CI.
- [JetBrains/thinkrail#1685](https://github.com/JetBrains/thinkrail/issues/1685): an `isRecord`
  helper copied across many files, with two different behaviours. A maintainer confirmed the
  difference, noting it is an in-memory edge case (not reachable over the network), and agreed
  on a scoped fix with regression tests.

These are cited with a link and without exaggeration: they are findings of copies that
drifted, not vulnerabilities.

---

## Limits

- **Structure, not execution.** Dynamic dispatch and plugins loaded by name are invisible.
- **Method calls in Rust stay mostly ambiguous.** A call on `self` or on a trait resolves by name,
  and a name many `impl` blocks share is weak evidence. Measured on 2026-12-18 on a 416k-line
  Rust GUI workspace: from the key-dispatch entry, 7,461 symbols reached through unambiguous
  names and 25,185 more only through shared ones. `--sequence --all` prints both counts; when the
  second is several times the first, the set is not the reach, and the path you need may not be
  found at all (there, mcview found no path from the cursor handler to a function it
  does call, while `--orient` on that function listed its callers correctly).
- **Locks do not know the build graph.** On the same workspace, two locks came out BROKEN through
  a path from one crate into another that Cargo does not let it depend on. A broken lock across
  packages is checked against the manifest before it is reported.
- **`--primitives` over-counts.** A marker broad enough to catch the copies also catches
  unrelated calls, and same-named system calls show up as reimplementations; on 2026-12-17 one
  run gave inflated totals and one false positive. Each hit is opened before the total is
  quoted.
- **Mass does not predict execution** (AUC 0.506 against a probe).
- **The optimal partition `--k` returns is not identifiable**: exponentially many have almost equal
  Q. Q as a scalar compares well; "these are the N modules" does not hold.
- **It does not see argument filtering.** It finds "reaches the sink without crossing the guard",
  not "crossed the guard but forgot the tenant filter".
- **Nested blocks follow each extractor's skeleton.** Where an extractor emits no block
  skeleton, the report says `0 blocks` — not "no duplication inside functions", but "not looked
  for there".
- **No external validation** against bugs or maintainability.
- **Cost:** measured on this workspace (2,224 symbols, release binary): `--orient` ~0.9 s cold
  and ~0.1 s warm over the single-file pack; `--views` ~11 s warm. Cold cost grows with the
  graph — extraction plus global resolution — which is why the warm path is the one an agent's
  edit-ask loop lives on.

Dated measurements in this file are quoted because they happened and do not change. Anything
describing the current state of a repository is not quoted from memory — it is recomputed.

---

## License

MIT. The vendored diagram renderer (`vendor/mermaid.min.js.gz`, mermaid 11) is MIT as well.
