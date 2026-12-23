## How fast

Release build on the 18-core Linux development machine: one row per command, one column per repository, each column
named by what mcview measures in it (source files and lines). The small side is this workspace;
the middle is ripgrep, pinned by commit in the corpus cache; the large side is the biggest
repository of the regression corpus. The table is the verbatim
output of `cargo run -p xtask -- latencia`, re-measured once on 2026-12-23 over
`0f72a297fb42a0fc9c8a86a9fe803185a3ed4514` (the previous table came from an older tree on a
different machine: the two are not comparable), so it is regenerated,
not trusted. Each row publishes the median of three measured runs. The machine was heavily
loaded during this run (load average 108.80 at start, on 18 cores), so wall-clock figures run
high and CPU time is the steadier column to compare:

| command | mcview (325 files · 126,090 lines) | ripgrep (105 files · 58,530 lines) | openship (6,821 files · 1,379,795 lines) |
|---|---|---|---|
| `--json` (summary) | 0.04 s · 0.03 s CPU · 31 MB | 0.02 s · 0.01 s CPU · 24 MB | 0.29 s · 0.27 s CPU · 203 MB |
| `--map` | 0.04 s · 0.03 s CPU · 32 MB | 0.02 s · 0.01 s CPU · 24 MB | 0.28 s · 0.27 s CPU · 205 MB |
| `--orient` | 0.09 s · 0.11 s CPU · 43 MB | 0.21 s · 0.19 s CPU · 53 MB | 0.72 s · 0.92 s CPU · 239 MB |
| `--sequence` | 0.04 s · 0.03 s CPU · 33 MB | 0.04 s · 0.03 s CPU · 25 MB | 0.36 s · 0.34 s CPU · 210 MB |
| `--sequence --all` | 0.05 s · 0.04 s CPU · 32 MB | 0.12 s · 0.11 s CPU · 27 MB | 1.03 s · 1.02 s CPU · 213 MB |
| `--status` | 0.06 s · 0.05 s CPU · 42 MB | 0.03 s · 0.03 s CPU · 30 MB | 0.45 s · 0.54 s CPU · 261 MB |
| `--duplicates` | 0.04 s · 0.03 s CPU · 31 MB | 0.02 s · 0.01 s CPU · 24 MB | 0.21 s · 0.20 s CPU · 199 MB |
| `--exists` | 0.21 s · 0.20 s CPU · 31 MB | 0.23 s · 0.22 s CPU · 28 MB | 0.73 s · 0.85 s CPU · 72 MB |
| `--diff` | 0.34 s · 0.39 s CPU · 79 MB | 0.17 s · 0.17 s CPU · 49 MB | 4.12 s · 5.08 s CPU · 815 MB |
| `--blueprint` | 0.07 s · 0.06 s CPU · 33 MB | 0.04 s · 0.03 s CPU · 26 MB | 0.51 s · 0.50 s CPU · 214 MB |
| `--atlas` | 0.18 s · 0.17 s CPU · 64 MB | 0.11 s · 0.09 s CPU · 49 MB | 2.84 s · 2.82 s CPU · 508 MB |
| `--services` | 0.04 s · 0.03 s CPU · 31 MB | 0.04 s · 0.03 s CPU · 24 MB | 0.64 s · 0.63 s CPU · 225 MB |
| `--modules` | 0.04 s · 0.03 s CPU · 32 MB | 0.04 s · 0.03 s CPU · 26 MB | 0.49 s · 0.48 s CPU · 213 MB |
| `--islands` | 0.04 s · 0.03 s CPU · 31 MB | 0.03 s · 0.02 s CPU · 24 MB | 0.41 s · 0.39 s CPU · 202 MB |
| `--hierarchy` | 0.04 s · 0.03 s CPU · 31 MB | 0.03 s · 0.02 s CPU · 23 MB | 0.28 s · 0.27 s CPU · 201 MB |
| `--k` | 0.04 s · 0.03 s CPU · 31 MB | 0.03 s · 0.02 s CPU · 23 MB | 0.21 s · 0.20 s CPU · 201 MB |
| `--json` (after editing one file) | 0.28 s · 0.40 s CPU · 77 MB | 0.26 s · 0.30 s CPU · 49 MB | 1.37 s · 3.24 s CPU · 568 MB |
| cold analysis (first run) | 2.93 s · 5.36 s CPU · 98 MB | 1.13 s · 2.15 s CPU · 75 MB | 24.08 s · 50.20 s CPU · 724 MB |
| `.mcview/cache/` size | 3 MB | 1 MB | 27 MB |

`--orient`, `--sequence`, `--sequence --all` and `--exists` run on the largest file of mcview: `crates/extract/src/rust_extract.rs`.
`--orient`, `--sequence`, `--sequence --all` and `--exists` run on the largest file of ripgrep: `crates/core/flags/defs.rs`.
`--orient`, `--sequence`, `--sequence --all` and `--exists` run on the largest file of openship: `packages/adapters/src/runtime/docker.ts`.

These times were taken while other processes were running on the machine: wall-clock time can be
lower on an idle one, and CPU time is the steadier figure to compare.

The first run in a new repository is the cold analysis (second-to-last row): there is no cache yet, so it
pays extraction and global resolution once — tens of seconds on the 1.4M-line repository,
seconds here. Every other row runs warm, after one prior run: that is the cost of a query in an
agent's edit-ask loop. The after-edit row appends one line to the largest file and re-runs the
summary: it is the incremental-reparse cost on top of the warm summary. The `.mcview/cache/` row
is the on-disk cache after all the measured runs (index facts plus view memos).

Cost scales with what each command touches. Cold analysis grows with supported lines and symbols
across the whole tree, because it pays extraction and global resolution once. Warm queries
re-read cached facts, so they track the index size, and `--orient` / `--sequence` on a target
also track that file's own fan-in and fan-out. `--diff` compares two snapshots, so it costs both
trees. `--exists` is mostly walking files and scanning signatures, so it tracks file count more
than lines. The expensive commands are the ones that recompute over the whole graph instead of
reading the cache: `--k`, whose natural-k sweep runs community detection at nine inflations, and
`--hierarchy`; both grow superlinearly with edges, and their first (uncached) computation is what
the warm-up run pays before the measured median above. `--views` is the calibration mode
(weights, the k sweep, the structural + lexical + evolutionary pass) and costs more than any row
here, so it is not in the table.

Regenerate with `cargo run -p xtask -- latencia`; it needs the corpus in the cache
(`cargo run -p xtask -- regresion --preparar`) and a ripgrep clone at the pinned commit under
`~/.cache/mcview-corpus/rust/ripgrep`.

---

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
