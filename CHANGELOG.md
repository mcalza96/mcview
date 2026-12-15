# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
