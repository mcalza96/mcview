---
name: mcview
description: >-
  Measure a repository and orient yourself before touching it, with the
  `mcview` binary (package `mcview-cli`) and its MCP server (`mcview --mcp`):
  where the system goes, what is alive, cold or duplicated, what happens in
  what order, and whether something already exists. Reach for it at session
  start, again after a context compaction, before opening or taking a ticket,
  before writing new code, and before delivering. Every ticket that changes
  code carries its output as evidence that duplicates were searched and the
  architecture was read. It measures; it does not decide for you and it never
  authorises deletions. Use it also when asked to install mcview, set it up
  or configure it in a repository, update it, or when mcview does not answer
  or returns an error: it walks the first-time setup step by step, skipping
  each step that is already done, and asks before installing anything or
  touching an agent's configuration.
---

# mcview: the binary and the MCP as they are today

You work against the `mcview` binary of the `mcview-cli` package (Rust), or
against its MCP server over stdio with `mcview --mcp`. Configuration is
discovered by walking up from where you run; `--config` pins the file and
`--project` picks the project. Every command, flag and tool named here really
exists: commands and flags come from `mcview -h` and tools from `tools/list`.
Detail lives in `references/`: `references/cli.md` (commands and flags),
`references/mcp.md` (tools), `references/instalar.md` (install the binary,
derive the config, register the MCP server and the hooks, verify it answers),
`references/primera-vez.md` (first time in a repository, from zero to one
reliable answer, and update), `references/procesos.md` (what happens and in
what order), `references/diagramas.md` (diagrams for someone who will not
read the code) and `references/copias-que-derivaron.md` (duplicates and
copies that drifted apart).

## When to run what

| moment | run | what you keep |
|---|---|---|
| session start | `mcview` (census) and `mcview --map` | which part of the repo carries the system, and whether the numbers are credible |
| after a compaction | `mcview --orient TARGET --no-twins` on each area you were working on | the users and dependencies the compaction erased from your context |
| before opening or taking a ticket | `mcview --orient TARGET --flow`, `mcview --duplicates TARGET`, `mcview --locks` | the ticket evidence block below |
| before writing a new function or file | `mcview --exists FILE\|NAME` (`--lang ID` for a draft when the extension does not say) and the full `--orient` (twins) | does it already exist, by name or by shape; a name lists its exact definitions |
| before extending an entry point | `mcview --sequence ENTRY --all` | everything the entry reaches, with firm and ambiguous counts |
| before delivering | `mcview --diff REF` | what the change did to the structure |
| installing or updating | `mcview skill --setup claude\|codex\|opencode\|grok`, `mcview skill --remove <agent>` and `mcview update [--check]` | the skill of this binary in the agent's folder, and the binary itself at the latest release (`references/instalar.md`) |

If `mcview hook` is wired (`mcview hook --setup claude|grok|opencode`), the
session start and the post-compaction reminder arrive on their own, and every
first read or edit of a file brings its orientation. The hook orients files;
it does not fill the ticket evidence, and it only checks new Python files for
twins. Run the rest yourself.

## First time in a repository

When the user asks to install, set up, configure or update mcview, or when
mcview does not answer, follow `references/primera-vez.md` step by step and
skip each step that is already done: installed and current, the skill in
this agent, a `mcview.toml`, credible roots, the MCP registered and
answering, the hook (optional). Each step names the command, the output
that means "done", and what to do otherwise. Before installing anything or
touching an agent's configuration, show what will change — commands and
paths — and ask for permission. Reviewing the roots asks the user about
the commented candidates and ends with a question whose answer they
already know.

## Update

`mcview update --check` only reports. `mcview update` installs the latest
release; afterwards restart any open MCP servers (they keep running the
previous binary) and start a new session so the agent reloads the
refreshed skill. A copy modified by hand is not touched by `update`: say
so, and propose `mcview skill --setup <agent> --force` only with the
user's OK. Detail: `references/primera-vez.md`.

The five questions and the command that answers each, one line each:
`references/card.md`.

## The three doors

1. **Orient yourself in an area** (first, almost always):
   `mcview --orient TARGET --no-twins --flow` · MCP `mcview_orient`.
   TARGET resolves in this order: declared module, path, symbol, or seam
   literal (table, RPC, route, tool name). If it does not resolve, the command
   lists the modules instead of guessing.
2. **A process, in order**:
   `mcview --sequence TARGET [--to DEST [--decisions] | --all] [--runtime]`
   · MCP `mcview_process`. Without `--to` the narrative prunes by mass and
   says so; with `--to` nothing on the way to the destination is pruned.
   `--all` answers the other question: the full SET the entry reaches.
3. **Repo health**: `mcview --map` (mass per file),
   `mcview --status LEVEL --limit N` (liveness grades),
   `mcview --diff REF` (what a change touched),
   `mcview --exists FILE|NAME` (does this already exist?).

With no configuration: `mcview --init` proposes one from what the project
already declares (scripts, Dockerfile, registering decorators); you review it
before believing a number. `--force` rewrites it. The MCP cannot do this
step: run the CLI.

## Ticket evidence

A ticket, or a delivery report, that changes code carries this block, with
each command and its output pasted, not summarised:

```markdown
### mcview evidence
- Duplicates: `mcview --exists <draft>` → <hits, or "no hits">;
  `mcview --duplicates <target>` → <groups touching it, or "none">.
- Architecture: `mcview --orient <target> --flow` → <firm users: N,
  ambiguous: M>, entry and guards it crosses first.
- Contracts: `mcview --locks` → <locks touching the area and their state>.
- Reach (when extending an entry): `mcview --sequence <entry> --all` →
  <firm symbols, ambiguous symbols>.
- What mcview did not resolve, and how it was covered: <grep, reading
  file:line, a log>.
```

Rules for the block:

- A structural figure ("N callers", "reaches K symbols") comes from the query
  run on the exact symbol, never from a grep of importers: importers count
  modules that use any helper, not the callers of this one.
- If a command failed, did not resolve the target, or answered mostly
  ambiguous edges, write that in the block. "I followed it with mcview"
  without output is not evidence.
- A duplicate or a `DEAD_CANDIDATE` in the block is a finding to look at,
  not a plan: the ticket says what you will do about it and why.

## How to read each number, and what it does NOT claim

- **mass**: structural centrality (PageRank from the roots), not importance
  and not frequency. Measured not to predict execution.
- **cohesion**: below `0.15` it does not say "split it", it says this is not
  a unit: crosscutting infrastructure.
- **temperature**: the liveness grades (`ALIVE_PRODUCT`, `ALIVE_PRODUCT_WEAK`,
  `ALIVE_NOT_PRODUCT`, `ALIVE_BY_NESTING`, `DEAD_CANDIDATE`). The weak and the
  non-product is where entropy lives: name it, do not hide it in the total.
- **`DEAD_CANDIDATE` is a hypothesis, never a deletion order.** The chain is
  fail-open: when in doubt, alive.
- **`--status NO_DIRECT_USE` (since 0.7.0) is a query, not a level.** It
  lists product functions no product code calls directly — including the
  `tests only` ones `DEAD_CANDIDATE` cannot see. Use it for "what does the
  product not call?", `DEAD_CANDIDATE` for "what is unreachable?". Its
  `check` group carries the reason; neither group is a deletion order.
- **`--sequence` is the written order, not the executed one.** A call inside
  an `if` shows up even when it never runs; one dispatched by name never shows
  up even when it always runs. Collapsed repetition with its counter (`x20`):
  there is a loop.
- **`--runtime` confirms, never discards.** Seen (`✓`) ran; not observed
  (`·`) may sit behind an `if`, outside the window, or in a process with no
  probe. Before believing an empty census, check it measured anything.
- **An `unambiguous: 0` edge is not a connection**: it resolved on a name
  several symbols share. Draw it dashed or leave it out.
- **Where there is a cut (dispatch, seam), the target is picked by name and
  no edge crosses it.** A narrative bridging it invents a call.

## When the answer is weak

mcview detects; it does not interpret. These are the cases where it answered
and the answer still could not be stood on. Recognise them and switch to
reading the code.

- **Ambiguous edges outnumber firm ones.** `--sequence ENTRY --all` prints
  the firm count and how many more arrive only through shared names;
  `--orient` says how many files are linked only by an ambiguous name. In
  Rust, method calls on structs and traits (`self.x()`, `impl` blocks spread
  over many files) mostly land there. When ambiguous is several times firm,
  the set is not the reach: follow the chain with grep and reading. `--weak`
  includes them only as an upper bound.
- **Direct users are not the blast radius.** `--orient X` lists who uses `X`
  directly; repeating it per user is manual work mcview now does in one answer:
  `mcview --orient <file>::<symbol> --impact` (since 0.7.0), or `mcview_orient`
  with `impact: true`, follows the firm uses transitively (`via` rows included)
  and lists every file that reaches the symbol, product first, one row per file
  on its shortest path. Files listed under `only through a type` (`type_only`,
  since 0.7.3; Rust, Go) use the type or trait, but no use of the function was
  seen there: read them before counting them. Right after the header comes `product_files` (paths
  only, sorted; since 0.7.0), and the answer carries one `scope` block: the
  measured root, files indexed per language, and whether tests are declared in
  `[areas]` — if not, tests may appear as product. In the MCP the non-product
  side is summarized as its total plus `other_files` routes (no row per file);
  text and `--json` keep every row. Each product row also carries its proof
  (since 0.7.0): `uses_line`/`uses_text`, the real use line and its text cut to
  120 chars — a function passed as an argument proofs the argument line — and
  the answer carries an `evidence` block (since 0.7.0): steps followed by class
  (direct, `via` constants, module-level) and the ambiguous uses of every
  symbol on the chain, zero stated as zero, split into listed files vs the
  `not assured` remainder. It follows executing code, so a file that only uses a
  derived type does not appear; ambiguous uses in files it does not list are
  counted under `not assured` and never followed: check those files yourself.
  Names built at runtime and plugins loaded by name never reach the graph:
  absence from the chain is not proof of no use.
- **No path found is not "no path".** If `--sequence A --to B` finds nothing,
  run `mcview --orient B` on the destination: its users with firm evidence
  are the callers, and you walk backwards from there.
- **A broken lock across packages the build forbids.** A lock reported broken
  through a dependency the package manager does not allow (a crate that
  cannot depend on another) is a false break from name resolution. Check
  `Cargo.toml` (or the equivalent) before reporting it.
- **`--primitives` over-counts.** A primitive marker that is too broad matches
  unrelated calls, and system calls with the same name show up as copies.
  Open each hit before quoting the total.
- **`--map` with one file on top** (a `main.rs` with a fifth of the mass)
  usually means the roots funnel through it: check the roots before reading
  the mass of anything else.
- **The target does not resolve.** Say so, use the module list it prints to
  pick a resolvable target, or fall back to grep. Do not report what it would
  have said.

## Before writing code

1. `mcview --orient TARGET --flow`: what it crosses first (guards go FIRST,
   as early-return siblings, not on the path).
2. `mcview --exists FILE|NAME`: does it already exist under another name? A name lists its exact definitions.
3. The twins from the full `--orient` (without `--no-twins`): does it already
   exist in another shape? That is what you deliver to avoid duplicating, not
   what you skip in a hurry.

## When reporting

Cite each number with its caveat, give the concrete `file:line` chain to
verify by reading three functions, and add what the drawing or the number
does NOT claim (which crossings are declared, which steps only the runtime
proves, which part of the repo does not appear). A number without a caveat is
the failure mode this tool exists to prevent.
