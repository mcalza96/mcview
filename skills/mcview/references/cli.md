# `mcview -h`: binary commands and flags

Source: the output of `mcview -h` (package `mcview-cli`). Every flag listed
here exists; if you need one that is not here, do not invent it: run
`mcview -h` and check.

A modifier the chosen command does not read is a usage error (exit 2) that
says where it is read. A target that does not resolve also exits 2, with the
message on stderr; with `--json` the error object goes to stdout. Two commands
exit 0 there, so read `error`: `--duplicates TARGET --json` and
`--sequence 'project▸target' --json`.

## Output and project selection

| Flag | What for |
|---|---|
| `--json` | JSON answer in every command except `--mcp`, `--version`, `--reindex` and `--walkthrough`. |
| `--config PATH` | Pins the configuration file (otherwise discovered walking up). `--diff` and `--views` read the git repository that file sits in. Not with `--mcp`: there each call takes `projectPath` and `project`. |
| `--project NAME` | Picks the project (`mcview.<name>.toml`) in a workspace. |
| `--mcp` | Serves the MCP over stdio (JSON-RPC: `initialize`, `tools/list`, `tools/call`). |
| `--init [--force]` | Proposes an `mcview.toml` from what the project already declares; `--force` rewrites an existing one. |

## Census and health

| Flag | What for |
|---|---|
| `--map` | Mass per file: where the system goes. |
| `--status STATUS [--limit N] [--procedencia]` | Symbols in one liveness grade (`ALIVE_PRODUCT`, `ALIVE_PRODUCT_WEAK`, `ALIVE_NOT_PRODUCT`, `ALIVE_BY_NESTING`, `DEAD_CANDIDATE`). `--procedencia` adds git history (opt-in, with cost). |
| `--risk` | Death candidates, from safest to riskiest. With `--json`, `--limit N` caps the rows. |
| `--no-duplicates` | Skips the duplicate analysis of the summary (`mcview` with no command), the only one that pays for it. |
| `--duplicates [TARGET] [--all]` | Every duplicate in the project, or only the ones touching TARGET. `--all` is accepted and narrows nothing further. |
| `--debt [--since REF] [--inflation F]` | Structural-debt signal panel: identical groups (types 1/2) and redundant copies, near pairs (type 3), split declared lines, concentration (heaviest line's mass against its symbol share), `ALIVE_PRODUCT_WEAK`, `ALIVE_NOT_PRODUCT` in product dirs (test code set aside and counted) and `DEAD_CANDIDATE`, and product files over 1500 lines — each with its three heaviest examples and the command that lists the rest. There is no total score on purpose: a composite number is not refutable. `--since REF` adds each signal at REF and now, with the difference (the before panel is computed in a detached worktree of REF, removed afterwards). Caveat, printed with the panel: moving code from one file to another can improve one signal without paying down debt; read the signals together. |

## Orientation

| Flag | What for |
|---|---|
| `--orient TARGET` | Card of an area: mass, cohesion, temperature, who uses it, what it depends on, how to enter. |
| `--no-twins` | Fast census card, without the structural-twins section (does it already exist?). |
| `--flow [--cross]` | Adds the route: how to enter, what it crosses first, what it reaches. `--cross` adds the other projects. |
| `--impact` | With `--orient <file>::<symbol>`: what breaks if this function changes — every file that reaches it directly or indirectly through firm uses (`via` included), product first, no cap (since 0.7.0). The answer carries one `scope` block (measured root, files per language, whether `[areas]` declares the tests; since 0.7.0) and `product_files` (reached product files, paths only, sorted) before the detail rows. Since 0.7.0 each product row also carries `uses_line`/`uses_text` (the real use line and its text, cut to 120 chars), and the answer an `evidence` block (steps followed by class; ambiguous uses of the whole chain, zero as zero, split by listed files). |
| `--procedencia` | With `--orient`: git history of the card (opt-in, with cost). |
| `--html` | With `--flow`: self-contained page instead of text. |
| `--mermaid [sequence\|map]` | With `--flow`: the sequence of the route, or the neighbourhood of working lines. |

## Sequence (what happens and in what order)

| Flag | What for |
|---|---|
| `--sequence TARGET` | The turn narrative, step by step, pruned by mass (it says so). |
| `--depth N` | How deep it descends (default `4`). |
| `--to TARGET` | No pruning: everything leading to the destination and nothing else. |
| `--all` | The full SET the entry reaches, with its weight per working line (incompatible with `--to`). It prints the firm count and how many more symbols arrive only through shared names, and how many of the reached ones arrive only past a type or trait, not by a call (`~type`, `through_types` in JSON): much less certain, check them. |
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
| `--islands` | Which file to split and, for the first one, where. |
| `--hierarchy` | Split (cohesion) / merge (delta Q). |
| `--modules [--inflation F]` | Declared working lines against discovered ones (MCL). |

## Workspace, processes and skeleton

| Flag | What for |
|---|---|
| `--blueprint` | Nodes, edges with both counts, doors and cuts: the skeleton of a conceptual diagram. |
| `--seams` | The literals joining this project to others, from what `[seams]` declares (keys in `procesos.md`). Python and TypeScript; in another language it says it does not detect them. |
| `--bridges` | How the workspace projects join. |
| `--route NAME` | What a message crosses between two workspace points (declared route). |
| `--services` | What runs in each process (what to restart). |
| `--no-consumer` | What is computed and only watched or relayed, never read by a decision (needs `[consumption]`). |
| `--primitives` | Functions reimplementing a declared primitive. |
| `--reach [--limit N]` | Which exported names nobody writes, or only docs and tests do. |
| `--atlas [--workshop\|--from SURFACE]` | Interactive map; `--from` narrows it to one door, `--workshop` to the whole workshop. |
| `--diagram [--archify\|--svg] [--min-refs N]` | Module diagram (firm edges only, between declared modules or folders; by default at most 3 outgoing edges per node, strongest first; `--min-refs N` keeps only edges of weight at least N; a node never loses all its outgoing edges). `--archify` prints archify JSON on stdout, `--svg` prints only the SVG, otherwise a standalone HTML page. |

## Change, check and the rest

| Flag | What for |
|---|---|
| `--diff REF [--fan-in N] [--from ENTRY]... [--limit N]` | What a change did to the repo, against a git ref. `perdieron_produccion` asks whether a symbol is still reachable from a product root (its liveness grade); `lost_last_product_use` asks whether product code still calls it directly, so it also names a symbol that was already unreachable in the base and lost its last caller. `invocaciones_perdidas` lists the subcommands of this project that had a production invocation in the base and none in HEAD, with the `file:line` of each lost invocation in the base; only AST calls in Python and Rust are read, so shell scripts, commands built as text and other languages are not seen. A subcommand the CLI declares without a literal (a clap derive variant, a decorated function) leaves no literal in HEAD, and `from subprocess import run` is not followed, so neither is seen. `other_names` counts the pairs with the same shape that work on other names, which are not reported as duplicates. `--fan-in N` lists a new edge only when its destination already had N firm callers in the base (default `5`). `--from ENTRY` (repeatable) adds `alcance_perdido`: the symbols that entry reached at the ref and no longer reaches, each with its liveness in HEAD, even when another caller keeps it alive; `--limit N` caps the list (default `25`) and `perdidos_fuera` says how many it left out. |
| `--exists FILE\|NAME [--lang ID]` | Does this already exist, by name and by shape? A name (bare or qualified, e.g. `Type.method`) lists its exact definitions instead of comparing a draft. The anti-duplication question, the cheapest one. Files under `[duplicates] exclude` are not searched; the shape threshold is a fixed 0.75, which `jaccard_threshold` does not move. A function with few top-level statements only matches an identical one that uses the same names; `too_small` lists those left uncompared. A shape match also has to share at least 40 % of the names both functions use; `other_names` counts the functions left out by that. Python, TypeScript, Rust and Go; `--lang` when the extension does not say which. |
| `--reindex` | Rebuilds the cache. |
| `--check-dead --root DIR [--symbols LIST\|--json-stdin] [--git]` | Checks death candidates in one pass, classifying each match (`code`, `str`, `doc`, `hom`). The text lists up to three matches per symbol. `--git` dates each symbol with the oldest commit that names it, in the repository of `--root`; it walks the whole history once per symbol. |
| `--walkthrough SPEC [--png FILE]` | Declared walkthrough; `--png` dumps it to an image. |
| `--latency RUTA [--depth N]` | Which awaits block a Next navigation and from where. |

## Agent hooks

| Command | What for |
|---|---|
| `mcview hook` | Reads a harness event as JSON on stdin and answers with the orientation for it: a guide at session start, a reminder after a compaction, who uses a file on its first read or edit. Fail-open: it never blocks a tool. |
| `mcview hook --setup claude\|grok\|opencode` | Prints the hook configuration for that harness, to merge by hand. |

## Update and install the skill

| Command | What for |
|---|---|
| `mcview setup [--yes] [--dry-run] [--json]` | Detects the project (the nearest folder with `mcview.toml`, else the git root; your HOME is never taken as the project), the installed agents (on `PATH`; `.exe`/`.cmd` extensions on Windows) and whether `mcview` is on `PATH`, says what is already done (project config, skill copy, MCP registration) and shows the plan. Applying asks once (`Apply? [Y/n]`; `--yes` skips it): it writes `mcview.toml`, installs or updates each agent's skill (a copy modified by hand is left alone) and registers the MCP server through the agent's own CLI with this binary's full path. It ends with the declared roots and the census; a second run says there is nothing to do. Without a terminal and without `--yes` it shows the plan and exits 2; `--dry-run` exits 0 and `--json` prints the plan (or the result, with `--yes`) as one object. |
| `mcview doctor [--json]` | Read-only checks reusing the detection of `mcview setup` (project, installed agents, skill copies, `mcview` on `PATH`) and reading each agent's MCP registration from its config files, without running the agent (since 0.6.0; Grok's is reported as not checked): one line per check with the command that fixes it, exiting 1 when there are problems and 0 otherwise. An agent that is not on `PATH` is not a problem; outside a project the project check is skipped. A `mcview.toml` that does not parse is reported with its `--init --force` fix. `--json` prints the checks as one object. Nothing is written. |
| `mcview update [--check] [--json]` | Updates the binary itself to the latest release: downloads it (with the system `curl`), verifies its `sha256` and replaces `mcview` atomically. It is the only command that uses the network. `--check` only reports whether an update is available; up to date (or newer than the release) exits 0. A binary the installer did not put there (cargo, a package manager, a local build newer than the release) is not replaced: it says where it came from and how to update it. At the end it refreshes the skill copies it installed and nobody modified, renews the global opencode plugin when it is from an earlier published version (with a backup), and names what is left: open MCP servers to restart, skill copies it did not touch, and a modified or foreign plugin it left alone. When the installer put this binary there and it is already the latest release, it does the same refresh, naming only what changed; `--check` writes nothing. `--json` prints one object for `update` and for `update --check`. |
| `mcview skill --setup claude\|codex\|opencode\|grok [--project] [--force] [--json]` | Writes the skill that travels inside the binary (with its version noted) into that agent's folder: personal by default — `$CLAUDE_CONFIG_DIR/skills/mcview` for claude (else `~/.claude/skills/mcview`), `~/.agents/skills/mcview` for codex, `$XDG_CONFIG_HOME/opencode/skills/mcview` for opencode (else `~/.config/opencode/skills/mcview`), `$GROK_HOME/skills/mcview` for grok (else `~/.grok/skills/mcview`) — or the project's with `--project` (`<project>/.claude/skills/mcview`, `<project>/.codex/skills/mcview`, `<project>/.opencode/skills/mcview`, `<project>/.grok/skills/mcview`). A copy modified by hand is not overwritten without `--force`. Codex still reads a copy in the deprecated `$CODEX_HOME/skills/mcview` (default `~/.codex/skills/mcview`): new installs go to `~/.agents/skills/mcview`, and `update` still refreshes an intact copy there. |
| `mcview skill --remove claude\|codex\|opencode\|grok [--project] [--json]` | Deletes only the files intact under the copy's `.mcview-manifest.txt` (and the manifest and empty folders when nothing remains), naming every file it leaves: modified by hand, not in the manifest, or all of them when the copy has no manifest (then nothing is deleted). For personal codex it also removes an intact copy in the deprecated `$CODEX_HOME/skills/mcview`. Exits 1 when something remains or there was no copy. |
