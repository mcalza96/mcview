# mcview

[![CI](https://github.com/mcalza96/mcview/actions/workflows/ci.yml/badge.svg)](https://github.com/mcalza96/mcview/actions/workflows/ci.yml)

You have to change code you have not read. **mcview computes, from today's AST, what is
there, who uses it and what breaks if you change it** — in seconds, so the answer cannot
be stale. One local binary; Python, TypeScript, Rust and Go; usable as a CLI or as an
MCP server (`mcview --mcp`) for agents.

Before you change a file, ask who uses it: `mcview --orient crates/views/src/figure.rs`
(real output on this repository, trimmed):

```
  ── WHO USES IT ── ordered by the mass of the other side (7 of 7) ──
      0.66%  crates/views/src/page.rs                                1.0 refs
      0.12%  crates/views/src/canvas.rs                              1.0 refs
      0.06%  crates/views/src/journey.rs                             6.0 refs
      0.01%  crates/views/src/walkthrough.rs                        11.0 refs
  … trimmed
  ── PUBLIC FUNCTIONS ── firm callers from outside, by function (3 of 3) ──
       6  escape                           crates/views/src/figure.rs:20
            ← crates/views/src/canvas.rs:423
            ← crates/views/src/diagram_svg.rs:201
            ← crates/views/src/diagram_svg.rs:317
  … trimmed
```

The percentages are structural centrality, measured not to predict execution: they say
where the system goes, not what matters most.

Aim it at one symbol — `mcview --orient crates/views/src/orient.rs::cohesion` — and the
brief starts with that symbol (since 0.7.0): its file and line, its liveness state and who
uses it, firm uses first and ambiguous ones apart. The sections after that still describe
the symbol's file, and say so.

## Install

Two commands to a first answer:

```bash
curl -fsSL https://raw.githubusercontent.com/mcalza96/mcview/main/scripts/install.sh | sh  # macOS/Linux
cd your-project && mcview setup  # writes mcview.toml, installs the skill and the agents' hooks, registers the MCP server, adds its block to AGENTS.md (and CLAUDE.md for Claude Code) and updates your PATH
```

Linux on ARM64 and musl systems such as Alpine have their own binaries (since 0.6.0);
the installer and `mcview update` pick the right one.

On Windows (PowerShell): `irm https://raw.githubusercontent.com/mcalza96/mcview/main/scripts/install.ps1 | iex`, then the same `mcview setup`.
If your terminal does not find `mcview` yet, run the full path that the installer prints at the end.
`mcview setup` by default also installs the agents' hooks and adds a short block for mcview to your project's `AGENTS.md` (and the same block to `CLAUDE.md` when Claude Code is detected, unless that file already links to or imports `AGENTS.md`), so an agent that never opens the skill still learns to orient with mcview before anything else; `mcview setup --no-hooks` and `mcview setup --no-agents-md` leave those out. (The `--agents-md` option has added the block since 0.7.0.)
Options, manual download, building from source and first-run setup in full:
[docs/install.md](docs/install.md).

Or paste this to your agent:

```text
Install mcview from https://github.com/mcalza96/mcview (see docs/install.md), run
`mcview setup --yes` in this project, show me the entry points it declared, then run `mcview`
and tell me whether the DEAD_CANDIDATE count is plausible here.
```

<details>
<summary>Register mcview with your agent (MCP)</summary>

The server is the same binary over stdio (`mcview --mcp`); one global server, then pass
`projectPath` per call when it serves more than one repository.

Claude Code, for every project:

```bash
claude mcp add -s user mcview -- mcview --mcp
```

Claude Code, one project (`.mcp.json`):

```json
{"mcpServers": {"mcview": {"command": "mcview", "args": ["--mcp"]}}}
```

opencode (`opencode.json`):

```json
{"mcp": {"servers": {"mcview": {"type": "local", "command": ["mcview", "--mcp"], "codemode": false}}}}
```

Codex (`~/.codex/config.toml`):

```toml
[mcp_servers.mcview]
command = "mcview"
args = ["--mcp"]
```

</details>

## What it answers

| question | command |
|---|---|
| I have to touch an area I do not know | `mcview --orient <target> --flow` |
| What is affected if I change this function | `mcview --orient <file>::<symbol> --impact` (since 0.7.0) |
| Something like this may already exist | `mcview --exists <file>` |
| What happens, in what order | `mcview --sequence <target> --all` |
| How do my repositories join | `mcview --seams` |
| What is unused here | `mcview --status DEAD_CANDIDATE` |
| Where structural debt piles up | `mcview --debt` |
| Explain it to someone who will not read the code | `mcview --blueprint` |

Every command also answers over MCP where a JSON result fits — MCP (15 tools), started
as `mcview --mcp`. The full question-to-command table, with the latency and provenance
queries, is in [docs/commands.md](docs/commands.md). How to read each output, and what
each number does not claim, is in [docs/reading-output.md](docs/reading-output.md).

For agents there are three moments that matter — session start, after a compaction, and
before a ticket (where each structural claim carries the pasted command as evidence).
Hooks can put the orientation in front of the agent automatically:
[docs/agent-hooks.md](docs/agent-hooks.md).

## How it works

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/data-flow-dark.svg">
  <img alt="Data flow: your code and mcview.toml feed per-file AST facts; facts resolve into one graph; every view reads that graph; the answer comes back as a CLI figure or MCP JSON." src="docs/data-flow-light.svg" width="830">
</picture>

Inventoried per file, scoped, then resolved across files — and **every view reads that
one graph without looking at the code again**. A walker seeded at the declared entry
points spends its time where the system actually goes; that seeding is why `mcview.toml`
entry points are the one thing you must declare. Paths run on unambiguous edges only.
The formulas are in [docs/THEORY.md](docs/THEORY.md); the reasoning in
[docs/design-notes.md](docs/design-notes.md).

## What it is for, and what it is not

- **Not a health check.** It reports mass, reachability, duplication and cohesion; it has
  no opinion about whether any of that is a problem.
- **It does not decide.** `DEAD_CANDIDATE` is a hypothesis, not a deletion order, and a
  duplicate is a shape, not debt. On a held-out set of repositories its precision is
  6 of 21 (29%) — read it, then go and look at the code it points at.
- **It does not replace reading.** Every view ends at a concrete path, so you can verify
  the claim in three functions.

## Results

**An agent reads fewer tokens to understand code, but not to edit it.** We gave the same task to an
agent (opencode with Hy4 flash), with and without mcview, and compared the median run:

| task | without mcview | with mcview | difference | correct answers (F1) | runs per side |
|---|---|---|---|---|---|
| What is affected if I change this function (TypeScript) | 5.86 M | 2.18 M | **63% fewer** | 0.998 → 1.000 | 8 |
| The same question, in a Go project | 2.22 M | 1.23 M | **44% fewer** | 1.000 → 1.000 | 8 |
| What this function calls, and which files it reaches | 3.77 M | 1.66 M | **56% fewer** | 0.942 → 0.999 | 8 |
| Who uses this function (TypeScript) | 0.63 M | 0.36 M | **43% fewer** | 1.000 → 1.000 | 8 |
| The same question, in two Go projects | 0.35 M and 1.37 M | 0.19 M and 1.01 M | **34% fewer** on average | 1.000 → 1.000 and 0.999 → 0.998 | 12 |
| The same question, in two Rust projects | 0.31 M and 0.79 M | 0.20 M and 0.61 M | **33% fewer** on average | 1.000 → 1.000 and 0.999 → 1.000 | 12 |
| The same question, in two Python projects | 0.48 M and 0.21 M | 0.39 M and 0.16 M | **29% fewer** on average | 1.000 → 1.000 in both | 12 |
| The same question, in two other Python projects | 0.66 M and 0.21 M | 0.42 M and 0.22 M | **24% fewer** on average | 1.000 → 0.998 and 1.000 → 1.000 | 12 |
| Change functions and everything that depends on them | 4.45 M | 4.97 M | no saving shown | 5 → 6 of 7 runs accepted | 7 |

Every task but the last asks about five functions per run. Tokens read include the ones served from
the provider's cache, which usually cost less. Counting only the uncached ones, "who uses this
function" in TypeScript (63%) and "what is affected" in Go (32%) keep their saving; "who uses this
function" in Go shows none, and in the others the drop could be chance. In order, the mcview versions
are 0.7.0, 0.7.4, 0.7.2, a build just before 0.7.0, 0.7.6, 0.7.10 twice, a build just before 0.7.10,
and 0.7.1.

What this does and does not say:

- It is one model, and TypeScript except where the table names another language. The first row and
  "who uses this function" in TypeScript ran on the same private application, and there the two sides
  did not run at the same time. The others ran on public projects: [grype](https://github.com/anchore/grype),
  [spqr](https://github.com/pg-sharding/spqr) and [rulego](https://github.com/rulego/rulego) (Go),
  [codex-desktop-linux](https://github.com/ilysenko/codex-desktop-linux) and
  [rodio](https://github.com/RustAudio/rodio) (Rust),
  [TIDoS-Framework](https://github.com/0xInfection/TIDoS-Framework),
  [gamdl](https://github.com/glomatico/gamdl), [streaming](https://github.com/mosaicml/streaming) and
  [Applio](https://github.com/IAHispano/Applio) (Python),
  [Dokploy](https://github.com/Dokploy/dokploy) and
  [Mantine](https://github.com/mantinedev/mantine) (the last row).
- "What is affected" in Go is close to the limit: p = 0.035 against the 0.05 we had set. One run
  without mcview hit the memory limit; leaving it out gives p = 0.055.
- "Who uses this function" in Go holds for the two projects together (p = 0.011). Alone, spqr shows it
  (46% fewer) and rulego does not (20% fewer, p = 0.30). Both finished sooner with mcview: 93 → 47
  and 214 → 112 seconds, though time was not the measure we had set beforehand. Before that, with an
  earlier build, one Go project gave 48% fewer (p = 0.057, not enough) and one Python project gave no
  saving and slightly worse answers.
- "Who uses this function" in Rust holds for the two projects together (p = 0.016); neither shows it
  alone. The runs with mcview took 40% less time.
- In Python it held in two separate rounds, both close to the limit (p = 0.045, then p = 0.032). One of
  the four projects, Applio, showed no saving (5% more). Time fell 28% and 34%.
- **These projects were kept because mcview is accurate there**, except the private application and
  Mantine. For "who uses this function", 2 of the 11 Rust projects we measured passed that filter, and
  2 of 5 and 2 of 6 in the two Python rounds. In another Go project, mcview misses about a quarter of
  the affected files.
- The question about what a function calls was also measured on another repository, with an earlier
  build: 22% fewer, which could be chance.
- Earlier runs on ordinary coding tickets showed no demonstrated advantage either.
- mcview can miss files. How many it finds changes a lot between projects: see
  [accuracy by project](docs/measurements.md#how-many-affected-files-are-right).

[How we measured each one](docs/measurements.md#tokens-to-find-what-a-change-affects).

Findings external maintainers reviewed in public: a drifted copy of a hardened git
environment unified across four places
([agentrail-co/software-factory#148](https://github.com/agentrail-co/software-factory/pull/148),
approved with green CI), and an `isRecord` helper copied with two behaviours
([JetBrains/thinkrail#1685](https://github.com/JetBrains/thinkrail/issues/1685),
confirmed by a maintainer). Copies that drifted — not vulnerabilities.

| command | this workspace | ripgrep (58.5k lines) | openship (1.38M lines) |
|---|---|---|---|
| `--orient` | 0.11 s · 0.13 s CPU | 0.35 s · 0.34 s CPU | 1.53 s · 1.79 s CPU |
| `--sequence --all` | 0.05 s · 0.04 s CPU | 0.16 s · 0.15 s CPU | 1.27 s · 1.25 s CPU |
| `--status` | 0.06 s · 0.06 s CPU | 0.05 s · 0.05 s CPU | 0.64 s · 0.72 s CPU |
| `--json` (after adding a function) | 0.76 s · 0.90 s CPU | 1.23 s · 1.25 s CPU | 15.75 s · 17.48 s CPU |
| cold analysis (first run) | 3.01 s · 5.18 s CPU | 1.86 s · 2.73 s CPU | 35.51 s · 58.19 s CPU |

Measured 2026-12-23 on an 18-core Linux machine (Intel Core Ultra 5 125H, 15.3 GB of RAM) in use
(load average 10.52 at start), 2 Rayon threads, median of 3 runs per row. CPU time is the steadier
figure.

Full figures, dates and how to regenerate them: [docs/measurements.md](docs/measurements.md).

## A complement, not a replacement

mcview is not a code retrieval engine. To find a symbol and read its source across many
languages in milliseconds, use a pre-indexed index such as
[codegraph](https://github.com/colbymchenry/codegraph) — measured against it, the two
inventories agree to within 0.3% while their graphs answer different questions: *show
me the code* against *what shape is this, and what is rotting*. Run both: ask the index
where things are; ask mcview whether the shape holds. The full comparison, and why
mcview cannot borrow the index, is in [docs/design-notes.md](docs/design-notes.md).

## Limits

- Structure, not execution: dynamic dispatch and name-loaded plugins are invisible.
- Method calls in Rust resolve by name and stay mostly ambiguous.
- Locks do not know the build graph; a broken lock across packages needs the manifest.
- Mass does not predict execution (measured AUC 0.506 against a runtime probe).

The rest, with the traps measured along the way:
[docs/design-notes.md](docs/design-notes.md#limits).

## Documentation

- [docs/install.md](docs/install.md) — every install path and first-run setup.
- [docs/commands.md](docs/commands.md) — every question and its command.
- [docs/reading-output.md](docs/reading-output.md) — the output shapes and the caveats.
- [docs/agent-hooks.md](docs/agent-hooks.md) — the pre-write gate and agent hooks.
- [docs/locks-and-seams.md](docs/locks-and-seams.md) — locking a connection; crossing repos.
- [docs/runtime-census.md](docs/runtime-census.md) — checking a census from a probe.
- [docs/measurements.md](docs/measurements.md) — held-out validation and timings.
- [docs/design-notes.md](docs/design-notes.md) — decisions, limits and internal notes.
- [docs/THEORY.md](docs/THEORY.md) — formulas and measured parameters.
- `skills/mcview/SKILL.md` — the agent skill shipped in this repository.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). To report a vulnerability, see [SECURITY.md](SECURITY.md).

## License

MIT. The vendored diagram renderer (`vendor/mermaid.min.js.gz`, mermaid 11) is MIT as well.
