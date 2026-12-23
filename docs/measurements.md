## How fast

Release build, two Rayon threads, on an 18-core Linux machine with 14 GB of RAM: one row per command, one column per repository, each column
named by what mcview measures in it (source files and lines). The small side is this workspace;
the large side is the biggest repository of the regression corpus. The table is the verbatim
output of `cargo run -p xtask -- latencia`, re-measured once on 2026-12-23 over `ffcaf7e`
(the previous table came from an older tree on a different, 10-core machine: the two are not
comparable), so it is regenerated,
not trusted. The machine was loaded during this run (`uptime` load average 8.77 / 9.12 / 5.88),
so wall-clock figures run high and CPU time is the steadier column to compare:

| command | mcview (324 files · 125,696 lines) | openship (6,821 files · 1,379,795 lines) |
|---|---|---|
| `--json` (summary) | 0.06 s · 0.05 s CPU · 32 MB | 0.71 s · 0.48 s CPU · 203 MB |
| `--map` | 0.06 s · 0.05 s CPU · 31 MB | 0.51 s · 0.46 s CPU · 205 MB |
| `--orient` | 0.29 s · 0.16 s CPU · 43 MB | 0.95 s · 1.15 s CPU · 238 MB |
| `--sequence` | 0.06 s · 0.05 s CPU · 32 MB | 0.35 s · 0.34 s CPU · 209 MB |
| `--sequence --all` | 0.10 s · 0.07 s CPU · 33 MB | 1.05 s · 1.04 s CPU · 213 MB |
| `--status` | 0.36 s · 0.08 s CPU · 42 MB | 0.56 s · 0.69 s CPU · 261 MB |
| `--duplicates` | 0.08 s · 0.07 s CPU · 31 MB | 0.59 s · 0.47 s CPU · 199 MB |
| `--exists` | 0.51 s · 0.44 s CPU · 31 MB | 0.59 s · 0.70 s CPU · 72 MB |
| `--diff` | 1.13 s · 0.81 s CPU · 81 MB | 11.36 s · 10.27 s CPU · 815 MB |
| `--blueprint` | 0.32 s · 0.14 s CPU · 34 MB | 0.89 s · 0.88 s CPU · 214 MB |
| `--atlas` | 0.59 s · 0.55 s CPU · 65 MB | 4.55 s · 4.50 s CPU · 508 MB |
| `--services` | 0.19 s · 0.09 s CPU · 31 MB | 0.58 s · 0.57 s CPU · 225 MB |
| `--modules` | 0.21 s · 0.18 s CPU · 32 MB | 0.71 s · 0.38 s CPU · 212 MB |
| `--islands` | 0.32 s · 0.25 s CPU · 32 MB | 0.26 s · 0.25 s CPU · 202 MB |
| `--hierarchy` | 0.09 s · 0.05 s CPU · 31 MB | 8.11 s · 0.27 s CPU · 200 MB |
| cold analysis (first run) | 5.82 s · 9.95 s CPU · 106 MB | 34.47 s · 51.53 s CPU · 727 MB |

`--orient`, `--sequence`, `--sequence --all` and `--exists` run on the largest file of mcview: `crates/extract/src/rust_extract.rs`.
`--orient`, `--sequence`, `--sequence --all` and `--exists` run on the largest file of openship: `packages/adapters/src/runtime/docker.ts`.

These times were taken while other processes were running on the machine: wall-clock time can be
lower on an idle one, and CPU time is the steadier figure to compare.

The first run in a new repository is the cold analysis (last row): there is no cache yet, so it
pays extraction and global resolution once — tens of seconds on the 1.4M-line repository,
seconds here. Every other row runs warm, after one prior run: that is the cost of a query in an
agent's edit-ask loop. `--views` is the calibration mode (weights, the k sweep, the structural +
lexical + evolutionary pass) and costs more than any row here, so it is not in the table.

Regenerate with `cargo run -p xtask -- latencia`; it needs the corpus in the cache
(`cargo run -p xtask -- regresion --preparar`).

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
