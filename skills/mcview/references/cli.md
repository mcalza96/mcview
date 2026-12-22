# `mcview -h`: binary commands and flags

Source: the output of `mcview -h` (package `mcview-cli`). Every flag listed
here exists; if you need one that is not here, do not invent it: run
`mcview -h` and check.

## Output and project selection

| Flag | What for |
|---|---|
| `--json` | JSON answer in every view that accepts it. |
| `--config PATH` | Pins the configuration file (otherwise discovered walking up). |
| `--project NAME` | Picks the project (`mcview.<name>.toml`) in a workspace. |
| `--mcp` | Serves the MCP over stdio (JSON-RPC: `initialize`, `tools/list`, `tools/call`). |
| `--init [--force]` | Proposes an `mcview.toml` from what the project already declares; `--force` rewrites an existing one. |

## Census and health

| Flag | What for |
|---|---|
| `--map` | Mass per file: where the system goes. |
| `--status STATUS [--limit N] [--procedencia]` | Symbols in one liveness grade (`ALIVE_PRODUCT`, `ALIVE_PRODUCT_WEAK`, `ALIVE_NOT_PRODUCT`, `ALIVE_BY_NESTING`, `DEAD_CANDIDATE`). `--procedencia` adds git history (opt-in, with cost). |
| `--risk` | Death candidates, from safest to riskiest. |
| `--no-duplicates` | Skips the duplicate analysis of the base view. |
| `--duplicates [TARGET] [--all]` | Every duplicate in the project, or only the ones touching TARGET. `--all` is accepted and narrows nothing further. |

## Orientation

| Flag | What for |
|---|---|
| `--orient TARGET` | Card of an area: mass, cohesion, temperature, who uses it, what it depends on, how to enter. |
| `--no-twins` | Fast census card, without the structural-twins section (does it already exist?). |
| `--flow [--cross]` | Adds the route: how to enter, what it crosses first, what it reaches. `--cross` adds the other projects. |
| `--procedencia` | With `--orient`: git history of the card (opt-in, with cost). |
| `--html` | Self-contained page instead of text. |
| `--mermaid [sequence\|map]` | The sequence of the route, or the neighbourhood of working lines. |

## Sequence (what happens and in what order)

| Flag | What for |
|---|---|
| `--sequence TARGET` | The turn narrative, step by step, pruned by mass (it says so). |
| `--depth N` | How deep it descends (default `4`). |
| `--to TARGET` | No pruning: everything leading to the destination and nothing else. |
| `--all` | The full SET the entry reaches, with its weight per working line (incompatible with `--to`). It prints the firm count and how many more symbols arrive only through shared names. |
| `--weak` | With `--all`: includes the symbols reached only through a shared name. An upper bound, not reach you can stand on. |
| `--full` | With `--all`: lists every symbol, not only the ones above the visit threshold. |
| `--runtime` | Marks what was seen running (`✓`) against what was not observed (`·`). |
| `--decisions` | Tested forks (calls in different branches of the same conditional) apart from the reference-share ranking. |
| `--no-collapse` | With `--to` and `--decisions`: does not collapse the output. |

## Contracts and communities

| Flag | What for |
|---|---|
| `--locks` | Contracts declared in the `.toml`. Exits 1 if one is BROKEN or badly written (`src`, `dst` or the guarantee is not text). |
| `--propose FROM TO` | Proposes where a lock is worth placing and emits the TOML block. |
| `--views [--weights W]` | Every community view with its weights. |
| `--k` | Natural k (Newman modularity). |
| `--islands` | Which file to split and where. |
| `--hierarchy` | Split (cohesion) / merge (delta Q). |
| `--modules [--inflation F]` | Declared working lines against discovered ones (MCL). |

## Workspace, processes and skeleton

| Flag | What for |
|---|---|
| `--blueprint` | Nodes, edges with both counts, doors and cuts: the skeleton of a conceptual diagram. |
| `--seams` | The literals joining this project to others. |
| `--bridges` | How the workspace projects join. |
| `--route NAME` | What a message crosses between two workspace points (declared route). |
| `--services [--no-consumer]` | What runs in each process (what to restart). |
| `--primitives` | Functions reimplementing a declared primitive. |
| `--reach` | Forward reach. |
| `--atlas [--workshop\|--from SURFACE]` | Interactive map; `--from` narrows it to one door, `--workshop` to the whole workshop. |

## Change, check and the rest

| Flag | What for |
|---|---|
| `--diff REF [--fan-in N]` | What a change did to the repo, against a git ref. `perdieron_produccion` asks whether a symbol is still reachable from a product root (its liveness grade); `lost_last_product_use` asks whether product code still calls it directly, so it also names a symbol that was already unreachable in the base and lost its last caller. `invocaciones_perdidas` lists the subcommands of this project that had a production invocation in the base and none in HEAD, with the `file:line` of each lost invocation in the base; only AST calls in Python and Rust are read, so shell scripts, commands built as text and other languages are not seen. A subcommand the CLI declares without a literal (a clap derive variant, a decorated function) leaves no literal in HEAD, and `from subprocess import run` is not followed, so neither is seen. `--fan-in N` lists a new edge only when its destination already had N firm callers in the base (default `5`). |
| `--exists FILE [--lang ID]` | Does this already exist, by name and by shape? The anti-duplication question, the cheapest one. Python, TypeScript, Rust and Go; `--lang` when the extension does not say which. |
| `--reindex` | Rebuilds the cache. |
| `--check-dead --root DIR [--symbols LIST\|--json-stdin] [--git]` | Checks death candidates in one pass, classifying each match (`code`, `str`, `doc`, `hom`). `--git` dates each symbol. |
| `--walkthrough SPEC [--png FILE]` | Declared walkthrough; `--png` dumps it to an image. |
| `--latency RUTA [--depth N]` | Which awaits block a Next navigation and from where. |

## Agent hooks

| Command | What for |
|---|---|
| `mcview hook` | Reads a harness event as JSON on stdin and answers with the orientation for it: a guide at session start, a reminder after a compaction, who uses a file on its first read or edit. Fail-open: it never blocks a tool. |
| `mcview hook --setup claude\|grok\|opencode` | Prints the hook configuration for that harness, to merge by hand. |
