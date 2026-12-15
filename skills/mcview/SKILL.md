---
name: mcview
description: >-
  Measure a repository and orient yourself before touching it, with the
  `mcview` binary (package `mcview-cli`) and its MCP server (`mcview --mcp`):
  where the system goes, what is alive, cold or duplicated, what happens in
  what order, and whether something already exists. Reach for it when starting
  in an area you do not have fresh, before writing new code, when asking what
  is dead or duplicated, or what a change touched. It measures; it does not
  decide for you and it never authorises deletions.
---

# mcview: the binary and the MCP as they are today

You work against the `mcview` binary of the `mcview-cli` package (Rust), or
against its MCP server over stdio with `mcview --mcp`. Configuration is
discovered by walking up from where you run; `--config` pins the file and
`--project` picks the project. Every command, flag and tool named here really
exists: commands and flags come from `mcview -h` and tools from `tools/list`.
Detail lives in `references/`: `references/cli.md` (commands and flags),
`references/mcp.md` (tools), `references/instalar.md` (install the binary,
derive the config, register the MCP server, verify it answers),
`references/procesos.md` (what happens and in what order),
`references/diagramas.md` (diagrams for someone who will not read the code)
and `references/copias-que-derivaron.md` (duplicates and copies that drifted
apart).

## The three doors

1. **Orient yourself in an area** (first, almost always):
   `mcview --orient TARGET --no-twins --flow` · MCP `mcview_orient`.
   TARGET resolves in this order: declared module, path, symbol, or seam
   literal (table, RPC, route, tool name). If it does not resolve, the command
   lists the modules instead of guessing.
2. **A process, in order**:
   `mcview --sequence TARGET [--to DEST] [--all] [--runtime] [--decisions]`
   · MCP `mcview_process`. Without `--to` the narrative prunes by mass and
   says so; with `--to` nothing on the way to the destination is pruned.
   `--all` answers the other question: the full SET the entry reaches.
3. **Repo health**: `mcview --map` (mass per file),
   `mcview --status LEVEL --limit N` (liveness grades),
   `mcview --diff REF` (what a change touched),
   `mcview --exists FILE` (does this already exist?).

With no configuration: `mcview --init` proposes one from what the project
already declares (scripts, Dockerfile, registering decorators); you review it
before believing a number. `--force` rewrites it.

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

## Before writing code

1. `mcview --orient TARGET --flow`: what it crosses first (guards go FIRST,
   as early-return siblings, not on the path).
2. `mcview --exists FILE`: does it already exist under another name?
3. The twins from the full `--orient` (without `--no-twins`): does it already
   exist in another shape? That is what you deliver to avoid duplicating, not
   what you skip in a hurry.

## When reporting

Cite each number with its caveat, give the concrete `file:line` chain to
verify by reading three functions, and add what the drawing or the number
does NOT claim (which crossings are declared, which steps only the runtime
proves, which part of the repo does not appear). A number without a caveat is
the failure mode this tool exists to prevent.
