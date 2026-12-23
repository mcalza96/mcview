## How fast

Release build, two Rayon threads, on a 10-core machine with 16 GB of RAM: one row per command,
one column per repository, each column named by what mcview measures in it (source files and
lines). The small side is this workspace; the large side is the biggest repository of the
regression corpus. The table is the verbatim output of `cargo run -p xtask -- latencia`, so it is
regenerated, not trusted:

| command | mcview (269 files · 102,678 lines) | openship (6,821 files · 1,379,795 lines) |
|---|---|---|
| `--json` (summary) | 0.10 s · 0.05 s CPU · 24 MB | 1.20 s · 0.73 s CPU · 226 MB |
| `--map` | 0.09 s · 0.04 s CPU · 23 MB | 0.90 s · 0.73 s CPU · 228 MB |
| `--orient` | 0.31 s · 0.15 s CPU · 35 MB | 2.66 s · 1.46 s CPU · 280 MB |
| `--sequence` | 0.15 s · 0.04 s CPU · 23 MB | 1.50 s · 0.79 s CPU · 234 MB |
| `--sequence --all` | 0.11 s · 0.04 s CPU · 23 MB | 4.93 s · 2.43 s CPU · 238 MB |
| `--status` | 0.20 s · 0.19 s CPU · 75 MB | 4.26 s · 2.93 s CPU · 852 MB |
| `--duplicates` | 0.05 s · 0.04 s CPU · 22 MB | 1.70 s · 0.64 s CPU · 223 MB |
| `--exists` | 1.06 s · 0.73 s CPU · 27 MB | 4.35 s · 4.21 s CPU · 88 MB |
| `--diff` | 0.24 s · 0.25 s CPU · 74 MB | 3.85 s · 2.55 s CPU · 781 MB |
| `--blueprint` | 0.13 s · 0.12 s CPU · 24 MB | 10.21 s · 6.78 s CPU · 237 MB |
| `--atlas` | 0.85 s · 0.39 s CPU · 55 MB | 44.12 s · 20.03 s CPU · 421 MB |
| `--services` | 0.09 s · 0.04 s CPU · 22 MB | 12.91 s · 5.17 s CPU · 248 MB |
| `--modules` | 0.06 s · 0.04 s CPU · 25 MB | 1.66 s · 0.91 s CPU · 237 MB |
| `--islands` | 0.05 s · 0.04 s CPU · 23 MB | 1.88 s · 0.89 s CPU · 229 MB |
| `--hierarchy` | 0.14 s · 0.04 s CPU · 22 MB | 2.46 s · 0.89 s CPU · 227 MB |
| cold analysis (first run) | 7.93 s · 6.17 s CPU · 94 MB | 325.54 s · 231.73 s CPU · 736 MB |

`--orient`, `--sequence`, `--sequence --all` and `--exists` run on the largest file of mcview: `crates/graph/src/lib.rs`.
`--orient`, `--sequence`, `--sequence --all` and `--exists` run on the largest file of openship: `packages/adapters/src/runtime/docker.ts`.

These times were taken while other processes were running on the machine: wall-clock time can be
lower on an idle one, and CPU time is the steadier figure to compare.

The first run in a new repository is the cold analysis (last row): there is no cache yet, so it
pays extraction and global resolution once — about five minutes on the 1.4M-line repository,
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
