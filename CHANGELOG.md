# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.3.0] - 2026-12-21

Performance release: the round of 2026-12-17 made the daily commands faster
(some by two orders of magnitude) and a few visible changes ride along, which
is why this is a minor and not a patch. The full timing table, regenerated
with `xtask latencia`, is in the README's «How fast».

### Added

- `mcview hook`: orientation before the first read or edit of a file, for
  Claude Code, Grok and opencode (`hook --setup <editor>`), also from a
  worktree and for the files a shell command names.
- MCP: `mcview_exists` and `mcview_diff` now answer (they were declared but
  stubbed), and the server instructions say when to use each tool.
- `--sequence --all --full` (every reached symbol) and `--sequence --all --weak`
  (follow the weak edges too), `--exists --lang ID` (the candidate's language)
  and `--diff --fan-in N` (new edges into symbols that already had N callers).
- Go extraction, and `google/shlex` joins the regression corpus.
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
- `--init` derives the config from what the project declares and skips build
  output marked with `CACHEDIR.TAG`; `mcview.toml` declares `[surfaces]`.

### Fixed

- The derived cache is invalidated when the code that derives it changes, and
  indexing no longer enters worktrees or nested repositories.
- The extractor cache is packed per file, compressed and versioned (MCF1); the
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
and `--exists` from the ticket. `--exists` after runs on the largest file of
the repository, so its ratio is a lower bound for a bigger input. The other
commands of the round are in the README table.
