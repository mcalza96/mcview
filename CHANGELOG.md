# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.3.0] - 2026-12-21

Performance release: the round of 2026-12-17 made the daily commands faster
and a few visible changes ride along, which is why this is a minor and not a
patch. The full timing table, regenerated with `xtask latencia`, is in the
README's «How fast».

### Added

- `mcview hook`: orientation before the first read or edit of a file, for
  Claude Code, Grok and opencode (`hook --setup <editor>`), also from a
  worktree and for the files a shell command names.
- MCP: `mcview_exists` and `mcview_diff` now answer (they were declared but
  stubbed), and the server instructions say when to use each tool.
- `--sequence --all --full` (every reached symbol) and `--sequence --all --weak`
  (follow the weak edges too), `--exists --lang ID` (the candidate's language)
  and `--diff --fan-in N` (new edges into symbols that already had N callers).
- `google/shlex` joins the regression corpus.
- Windows: the binaries build and ship as `.exe` in the release `.zip`, and
  the install script checks the real MCP configuration instead of assuming it.

### Changed

- A repository that has not been measured before pays the cold analysis once:
  the tree stamp and the packed facts make every later run warm.
  `--exists` reads the facts cache instead of opening the index, `--diff`
  reuses its base snapshot, `--orient` decodes only the homonym files of its
  target, and communities are cached for `--hierarchy`, `--islands`, `--k` and
  the `--modules` groups.
- `--diff` lists `changed_symbols`, the new edges into already-shared symbols,
  and what a removal leaves alive only through tests or an ambiguous name.
- `--orient` of a module or file lists firm callers per public function and
  prints `end_line`; `--sequence` starts at the symbol you ask for (or at a
  declared surface) and `--all` follows firm edges.
- `--locks` exits 1 when a contract is BROKEN, and the MCP reports it.
- Rust resolution: cross-crate calls written with the package name resolve
  firm, a project glob no longer makes receiver calls firm, trait-to-method
  edges are scoped when traits share a name, and a native receiver without
  evidence no longer spreads edges.
- Homonyms: a project's own `use super` is not delegation, and delegation is
  no longer read as an identical body.
- `--init` skips build output marked with `CACHEDIR.TAG`.

### Fixed

- The derived cache is invalidated when the code that derives it changes, and
  indexing no longer enters worktrees or nested repositories.
- The per-file facts in the pack are now compressed and versioned (MCF1); the
  derived cache is a compact blob with interned strings.

### Performance

Before: the 0.2.0 code measured during the performance round (T-RUST-19CS and
T-RUST-19CT reports, and the ticket for `--exists`/`--hierarchy`). After: this
release, `xtask latencia`, on the same 1.4M-line corpus repository (openship).
Each row names its own arguments; the machine differs between rounds, so read
the ratio, not the decimals.

| command | before | after |
|---|---|---|
| `--json` (summary) | 2.86 s | 1.20 s |
| `--map` | 4.43 s | 0.90 s |
| `--hierarchy` | 13.8 s | 2.46 s |
| `--exists <file>` | 161 s | 4.35 s |

`--json` and `--map` before come from the T-RUST-19CS report; `--hierarchy`
and `--exists` from the ticket. The ticket does not say which file `--exists`
was measured on, and the "after" uses the largest file of the repository: the
inputs may differ, so that ratio is not exact. The other commands of the round
are in the README table.

## [0.2.0] - 2026-12-15

First public release: mcview measures a repository you have not read and tells
you what shape it has, from today's AST, in seconds.

### Added

- Two Rust binaries with no runtime interpreter: `mcview` (all views, CLI and
  MCP server) and `mcview-extract` (per-file fact extraction for Python,
  TypeScript, Go and Rust, compiled in).
- Views over the measured graph: census, `--map` (usage mass), `--orient`
  (what an area is and how it works), `--sequence` (what happens, in what
  order), `--blueprint`, `--seams`/`--bridges` (how repositories join),
  `--locks`/`--propose` (whether a connection still holds), `--diff` (what a
  change did), `--services`, `--latency`, `--walkthrough`, `--status`
  (`DEAD_CANDIDATE` hypotheses, never deletion orders), duplicates, modules
  and communities. Every number ships with what it does not claim.
- MCP server (`mcview --mcp`, 14 tools) over the same index as the CLI, plus
  the `skills/mcview/` agent skill.
- `mcview --init`: derives `mcview.toml` (entry points, surfaces) from what
  the project already declares instead of from memory.
- `mcview --version` prints the workspace version.
- Warm queries in ~0.1 s via the packed per-file facts cache
  (`.mcview/cache/pack.frm`); the cache holds facts, never the resolved graph.
- CI on every PR and push to `main` (Linux + macOS) and downloadable release
  binaries with `sha256` checksums (see `## Install` in the README).

### Changed

- The Rust binary pair replaces the old Python script: installing and running
  mcview no longer needs an interpreter or package-manager modules — only the
  build needs a Rust toolchain.
- The pre-write gate, the strict gate (`cargo run -p xtask -- .`) and the
  19-check real-repo regression run on the Rust workspace.
