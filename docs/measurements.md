## How fast

Release build on the 18-core Linux development machine: one row per command, one column per repository, each column
named by what mcview measures in it (source files and lines). The small side is this workspace;
the middle is ripgrep, pinned by commit in the corpus cache; the large side is the biggest
repository of the regression corpus. The table is the verbatim output of
`cargo run -p xtask -- latencia`, measured on 2026-12-23 over
`96bfd5fbce6d7d1fc7484acca582ef433d1df939` with 2 Rayon threads: it is regenerated, not trusted.
Each figure is the median of three measured runs. The machine was in use (load average 10.52 at
start, on 18 cores), so CPU time is the steadier column to compare:

| command | mcview (333 files · 128,512 lines) | ripgrep (105 files · 58,530 lines) | openship (6,821 files · 1,379,795 lines) |
|---|---|---|---|
| `--json` (summary) | 0.05 s · 0.03 s CPU · 32 MB | 0.02 s · 0.02 s CPU · 24 MB | 0.25 s · 0.24 s CPU · 203 MB |
| `--map` | 0.05 s · 0.04 s CPU · 32 MB | 0.03 s · 0.02 s CPU · 24 MB | 0.27 s · 0.26 s CPU · 205 MB |
| `--orient` | 0.11 s · 0.13 s CPU · 43 MB | 0.35 s · 0.34 s CPU · 53 MB | 1.53 s · 1.79 s CPU · 239 MB |
| `--sequence` | 0.05 s · 0.03 s CPU · 33 MB | 0.03 s · 0.02 s CPU · 25 MB | 0.40 s · 0.39 s CPU · 210 MB |
| `--sequence --all` | 0.05 s · 0.04 s CPU · 33 MB | 0.16 s · 0.15 s CPU · 27 MB | 1.27 s · 1.25 s CPU · 214 MB |
| `--status` | 0.06 s · 0.06 s CPU · 43 MB | 0.05 s · 0.05 s CPU · 30 MB | 0.64 s · 0.72 s CPU · 261 MB |
| `--duplicates` | 0.05 s · 0.04 s CPU · 32 MB | 0.03 s · 0.02 s CPU · 24 MB | 0.26 s · 0.24 s CPU · 200 MB |
| `--exists` | 0.21 s · 0.21 s CPU · 32 MB | 0.28 s · 0.27 s CPU · 28 MB | 0.56 s · 0.64 s CPU · 71 MB |
| `--diff` | 0.26 s · 0.28 s CPU · 81 MB | 0.20 s · 0.20 s CPU · 48 MB | 4.17 s · 4.96 s CPU · 814 MB |
| `--blueprint` | 0.06 s · 0.05 s CPU · 34 MB | 0.05 s · 0.04 s CPU · 26 MB | 0.43 s · 0.41 s CPU · 215 MB |
| `--atlas` | 0.17 s · 0.16 s CPU · 66 MB | 0.20 s · 0.19 s CPU · 49 MB | 4.56 s · 4.55 s CPU · 508 MB |
| `--services` | 0.03 s · 0.02 s CPU · 32 MB | 0.03 s · 0.02 s CPU · 24 MB | 0.66 s · 0.65 s CPU · 225 MB |
| `--modules` | 0.04 s · 0.02 s CPU · 33 MB | 0.04 s · 0.03 s CPU · 26 MB | 0.51 s · 0.50 s CPU · 213 MB |
| `--islands` | 0.03 s · 0.02 s CPU · 32 MB | 0.03 s · 0.02 s CPU · 24 MB | 0.31 s · 0.29 s CPU · 202 MB |
| `--hierarchy` | 0.03 s · 0.02 s CPU · 32 MB | 0.03 s · 0.02 s CPU · 24 MB | 0.36 s · 0.34 s CPU · 202 MB |
| `--k` | 0.04 s · 0.03 s CPU · 32 MB | 0.04 s · 0.03 s CPU · 23 MB | 0.37 s · 0.35 s CPU · 202 MB |
| `--json` (after adding a function) | 0.76 s · 0.90 s CPU · 97 MB | 1.23 s · 1.25 s CPU · 61 MB | 15.75 s · 17.48 s CPU · 716 MB |
| `--k` (after adding a function) | 1.72 s · 2.86 s CPU · 97 MB | 3.48 s · 5.54 s CPU · 64 MB | 40.20 s · 62.49 s CPU · 725 MB |
| `--hierarchy` (after adding a function) | 1.98 s · 3.16 s CPU · 99 MB | 9.43 s · 17.33 s CPU · 94 MB | 72.35 s · 121.14 s CPU · 786 MB |
| cold analysis (first run) | 3.01 s · 5.18 s CPU · 103 MB | 1.86 s · 2.73 s CPU · 64 MB | 35.51 s · 58.19 s CPU · 718 MB |
| `.mcview/cache/` size | 3 MB | 1 MB | 27 MB |

`--orient`, `--sequence`, `--sequence --all` and `--exists` run on the largest file of mcview: `crates/extract/src/rust_extract.rs`.
`--orient`, `--sequence`, `--sequence --all` and `--exists` run on the largest file of ripgrep: `crates/core/flags/defs.rs`.
`--orient`, `--sequence`, `--sequence --all` and `--exists` run on the largest file of openship: `packages/adapters/src/runtime/docker.ts`.

The first run in a new repository is the cold analysis: there is no cache yet, so it pays
extraction and global resolution once. The rows without a note in parentheses run warm, after one
prior run over an unchanged tree. `--k` and `--hierarchy` store their result, so their warm rows
are the cost of reading it back.

The three "after adding a function" rows are the cost of the first query after an edit: before
each run, the script adds a new function to the largest file. A new symbol makes mcview derive the
whole graph again, and it discards the stored results of `--k` and `--hierarchy`, which are
computed from scratch on top of that. On the 1.4M-line repository those runs varied widely (55 to
74 s for `--hierarchy`): read them as an order of magnitude. The `.mcview/cache/` row is the
on-disk cache after all the measured runs (index facts plus view memos).

Cost scales with what each command touches. Cold analysis grows with supported lines and symbols
across the whole tree. Warm queries re-read cached facts, so they track the index size, and
`--orient` / `--sequence` on a target also track that file's own fan-in and fan-out. `--diff`
compares two snapshots, so it costs both trees. `--exists` is mostly walking files and scanning
signatures, so it tracks file count more than lines. `--views` is the calibration mode (weights,
the k sweep, the structural + lexical + evolutionary pass) and is not in the table.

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

### How many affected files are right

`--orient <file>::<symbol> --impact`, 0.7.2 against 0.7.3. In each project, up to 60
functions and methods with 3 or more affected files, drawn with a fixed seed, compared with what the
language's own tool says (`go/types`, `tsc`, pyright, rust-analyzer). Tests are left out. Each cell is
**precision / coverage**: of the files listed, how many are right; of the right ones, how many are
listed. Only the confirmed list counts.

| Language | Project | 0.7.2 | 0.7.3 |
|---|---|---|---|
| Go | apache/answer | .466 / .421 | .597 / .729 |
| Go | TwiN/gatus | .809 / .820 | .910 / .935 |
| Go | fish2018/pansou | 1.000 / .782 | 1.000 / .992 |
| Go | Jguer/yay | .948 / .802 | .974 / .998 |
| Go | gogf/gf | .582 / .513 | .949 / .964 |
| Go | jpillora/chisel | .930 / .887 | .990 / .995 |
| TypeScript | jackyzha0/quartz | 1.000 / .673 | 1.000 / .734 |
| TypeScript | C4illin/ConvertX | 1.000 / .876 | 1.000 / .876 |
| TypeScript | GLips/Figma-Context-MCP | .921 / .932 | .926 / 1.000 |
| TypeScript | Vendicated/Vencord (*) | .998 / .688 | .998 / .847 |
| TypeScript | graphql/graphiql | .837 / .845 | .869 / .884 |
| TypeScript | darkroomengineering/lenis | 1.000 / .191 | 1.000 / .896 |
| Python | cactus-compute/cactus (*) | .904 / .696 | .947 / .981 |
| Python | Gallopsled/pwntools (*) | .813 / .373 | .833 / .601 |
| Python | vibrantlabsai/ragas (*) | .800 / .222 | .880 / .553 |
| Python | aio-libs/aiohttp | .969 / .166 | .991 / .580 |
| Python | FareedKhan-dev/train-llm-from-scratch | .988 / .797 | .987 / .774 |
| Python | laramies/theHarvester | .895 / .150 | .979 / .313 |
| Rust | universal-android-debloater-next-generation | .936 / .569 | .977 / .749 |
| Rust | run-llama/liteparse | .927 / .491 | .942 / .557 |
| Rust | cloudflare/quiche | .429 / .233 | .643 / .360 |
| Rust | huggingface/tokenizers | .576 / .540 | .863 / .724 |
| Rust | Automattic/harper | .036 / .401 | .877 / .173 |
| Rust | serde-rs/serde | .795 / .916 | .958 / .521 |

- **The projects were drawn at random before measuring**, in three rounds of eight. The first round
  exposed a fault in pwntools and the second one in Vencord and in ragas; they were fixed, so the
  four projects marked (*) helped to write the code and are not proof. The third round found one
  more, and nothing was changed after it.
- **That fault is still there.** In train-llm-from-scratch, 4 functions lose 9 correct files each. The
  variable is declared with a type of a library, and the code checks with `isinstance`, inside a
  conditional expression, that it is one of the project's own.
- **Rust now has two lists.** Files reached only through a type go apart, as possible. That is why
  the confirmed coverage of harper and serde goes down. Both lists together never lose a correct
  file there (harper .679, serde .989), but they are much less precise (.056 and .542).
- Coverage is far from complete in several projects. Dynamic calls, macros and what a library calls
  back are not seen. A missing file is not proof that nothing depends on the function.

#### 0.7.3 against 0.7.4

Same question and same kind of sample, on 58 public projects. Average of the projects of each
language, precision / coverage of the confirmed list:

| Language | Projects | 0.7.0 | 0.7.3 | 0.7.4 |
|---|---|---|---|---|
| Go | 12 | .898 / .753 | .947 / .935 | .990 / .950 |
| TypeScript | 11 | .897 / .701 | .966 / .904 | .966 / .904 |
| Python | 15 | .873 / .466 | .911 / .715 | .919 / .880 |
| Rust | 20 | .624 / .410 | .888 / .621 | .888 / .865 |

- **Most of these projects helped to write the code**, so the averages are not what to expect in a
  project of yours. The last four measured had not been looked at before: helix (Rust) went from
  .917 / .651 to .924 / .775, ripgrep (Rust) from .925 / .473 to .982 / .676, pre-commit (Python)
  from .995 / .910 to .995 / .978, and knip (TypeScript) stayed at .935 / .934.
- **Do not compare the Rust rows with the table above.** The reference was corrected in between: it
  counted as wrong some uses that come from tests, and files that rust-analyzer had not read. All
  the versions of this table are measured with the corrected one.
- Coverage went up at the cost of precision in some projects. Since 0.7.0, monolith went from
  .921 / .492 to .799 / 1.000 and liteparse from .923 / .691 to .824 / .961.
- Projects with fewer than 20 functions to ask about are left out, and so is one that did not finish
  in the time given (gogf/gf).

### Tokens to find what a change affects

Measured on 2026-12-24 and 2026-12-25 with an opencode agent running Hy4 flash, on one private
TypeScript application. The question: for five functions, list every file under `app/` that reaches
them, directly or through other functions. The answer key came from the TypeScript compiler, not
from mcview. Each run started from scratch in its own container without internet access; no
finished run was discarded.

| median of 8 runs | without mcview | mcview before 0.7.0 | mcview 0.7.0 |
|---|---|---|---|
| tokens read, cache included | 5.86 M | 2.07 M | 2.18 M |
| tokens read, not cached | 318 k | 149 k | 233 k |
| tokens written, reasoning included | 31 k | 16 k | 17 k |
| actions | 82.5 | 38.5 | 47 |
| F1 against the key | 0.998 | 1.000 | 1.000 |

- 0.7.0 against no mcview: 63% fewer tokens read (exact permutation test, p = 0.0009). The
  uncached part alone is 27% lower, which could be chance (p = 0.14).
- 0.7.0 against the build before it: no demonstrated difference (p = 0.69). The changes in between
  made more projects resolve; they did not save more tokens here.
- The runs without mcview were not repeated for 0.7.0, and the 0.7.0 runs all started at once, so
  the times are not comparable and are left out.
- In 7 of the 8 runs with 0.7.0 the agent still wrote its own analysis to check an answer that was
  already right. Most of the remaining tokens go there.
- Earlier runs on ordinary coding tickets showed no demonstrated advantage.

How complete `--impact` is on other repositories is in the
[0.7.0 notes](../CHANGELOG.md#070---2026-12-25).

#### The same question in a Go project

Measured on 2026-12-26 with an opencode agent running Hy4 flash, on
[grype](https://github.com/anchore/grype) at `be23f5f`, with mcview 0.7.4. For five functions drawn at
random, list every product `.go` file that reaches them. The answer key came from Go's own type
checker, not from mcview. Each run had its own container without internet access, 6 GB of memory and a
45-minute limit; the two sides ran at the same time. The rule to call it a saving was written before
the runs: median at least 20% lower, p below 0.05, and a score no more than 0.05 worse.

| median of 8 runs | without mcview | mcview 0.7.4 |
|---|---|---|
| tokens read, cache included | 2.22 M | 1.23 M |
| tokens read, not cached | 80 k | 55 k |
| tokens written, reasoning included | 19.8 k | 10.5 k |
| actions | 53.5 | 40.5 |
| F1 against the key | 1.000 | 1.000 |

- 44% fewer tokens read (exact permutation test, p = 0.035; 95% interval from 14% to 53% fewer).
  The uncached part alone is 32% lower (p = 0.037).
- **The result is close to the limit.** In one run without mcview the memory limit killed an analyzer
  the agent had written. It counts, because the rule set beforehand says so. Without it the drop is
  45% with p = 0.055, which would not pass.
- A first pair of runs was discarded and is not in the table. The limits were then 4 GB and 25
  minutes, and they held back only the side without mcview (8.69 M tokens against 1.42 M). Both limits
  were raised for both sides and the pair was run again.
- Grype was drawn at random, after skipping two repositories below our size limit, and then kept because mcview passed 0.95 in precision and coverage on 60
  of its functions (0.995 and 0.991). The reserve project, golangci-lint, did not pass: 1.000 and
  0.735. The result holds for projects where mcview is accurate.
- In these five functions the product files mcview lists are exactly the key.
- The machine was doing other work during the runs, so the times are left out.

### Tokens to follow what a function calls

Measured on 2026-12-25 with an opencode agent running Hy4 flash, on
[Dokploy](https://github.com/Dokploy/dokploy) at `e4e60cf`. The question: for five functions drawn
at random, list the functions each one calls directly and every file with code that can run when it
is called. The answer key came from the TypeScript compiler, not from mcview. Each run had its own
container without internet access and a 25-minute limit. The rule to call it a saving was written
before the runs: median at least 20% lower, p below 0.05, and a score no more than 0.05 worse.

| median of 8 runs | without mcview | mcview 0.7.2 |
|---|---|---|
| tokens read, cache included | 3.77 M | 1.66 M |
| tokens read, not cached | 272 k | 163 k |
| tokens written, reasoning included | 32.5 k | 17.4 k |
| actions | 79.5 | 58.5 |
| F1 against the key (average) | 0.942 | 0.999 |

- 56% fewer tokens read (exact permutation test, p = 0.005; 95% interval from 25% to 76% fewer).
  The uncached part alone is 40% lower, which could be chance (p = 0.10).
- Three of the 8 runs without mcview listed 35 to 435 files that do not belong. The lowest score
  with mcview was 0.995.
- In these five functions the answer mcview gives is exactly the key. Dokploy was the second choice: the
  first repository was set aside before any run because mcview was not accurate enough there.
- One function defined inside another, which the key did not list and several runs did, counts neither
  way on both sides. Without that adjustment the scores are 0.939 and 0.995.
- The machine ran short of memory during the first batch, so the rest ran fewer at a time. No run was
  lost or repeated, but the times are not comparable and are left out. A 3-run pilot with mcview
  only is not counted.
- The runs used the code released as 0.7.2, before its version number changed.
- **An earlier measurement did not show a saving.** The same question on another public TypeScript
  repository, with a build from before most of the 0.7.2 changes, read 22% fewer tokens (10.7 M
  against 8.4 M, 8 runs per side, p = 0.70) with the same score. We do not know how much of the
  difference comes from the changes and how much from the repository.

### Tokens to find who uses a function

Measured on 2026-12-24 with an opencode agent running Hy4 flash, on the same private TypeScript
application as the first task. The question: for five functions, list the files that use each one.

| median of 8 runs | without mcview | mcview, a build just before 0.7.0 |
|---|---|---|
| tokens read, cache included | 632 k | 362 k |
| tokens read, not cached | 117 k | 44 k |
| tokens written, reasoning included | 5.9 k | 4.3 k |
| minutes | 2.0 | 1.1 |
| actions | 26 | 24 |
| F1 against the key | 1.000 | 1.000 |

- 43% fewer tokens read (exact permutation test, p = 0.017; 95% interval from 11% to 60% fewer).
- The two sides did not run at the same time.
- The mcview build before that one saved nothing: median 1.15 M, which is more than without mcview,
  though the difference could be chance (p = 0.12). Its answer missed uses and rejected some ways of
  writing a target. The build in the table has both fixed.

#### Who uses a function, in two Go projects

Measured on 2026-12-28 with an opencode agent running Hy4 flash, on
[spqr](https://github.com/pg-sharding/spqr) at `ffead89` and
[rulego](https://github.com/rulego/rulego) at `b9327a6`, with the code released as 0.7.6. For five
functions per project, drawn at random, list the product `.go` files that use each one directly. The
answer key came from Go's own type checker; the doubtful files were read by hand before the runs. Each
run had its own container without internet access, 6 GB of memory and a 45-minute limit; the two sides
ran at the same time. The rule was written before the runs: both projects together, with equal weight,
at least 20% lower, p below 0.05, and a score no more than 0.05 worse in either one.

| median of 6 runs, without → with mcview | spqr | rulego |
|---|---|---|
| tokens read, cache included | 0.345 M → 0.188 M | 1.368 M → 1.009 M |
| tokens read, not cached | 32 k → 25 k | 60 k → 69 k |
| tokens written, reasoning included | 6.8 k → 3.4 k | 14.5 k → 7.5 k |
| seconds | 93 → 47 | 214 → 112 |
| F1 against the key (average) | 1.000 → 1.000 | 0.999 → 0.998 |

- Together, 34% fewer tokens read (geometric mean; exact permutation test within each project,
  p = 0.011). No run was discarded or repeated.
- **One of the two does not show it alone.** spqr: 46% fewer, p = 0.017. rulego: 20% fewer, p = 0.30;
  two of its six runs with mcview read more than most runs without it.
- **The uncached part shows no saving**: 8% more, which could be chance (p = 0.61). Tokens written are
  49% fewer.
- **Time fell in both projects**: 45% less together (p < 0.001), 51% in spqr (p = 0.002) and 39% in
  rulego (p = 0.024). It is a secondary measure: the rule was about tokens.
- The projects were drawn at random, and a project was kept only if mcview passed 0.95 in precision and
  coverage on a sample of its functions. The result holds for projects where mcview is accurate.
- Agents without mcview were already right: here it saves reading, it does not improve the answers.
- **Two earlier measurements did not show a saving**, on 2026-12-27 with an earlier build and 8 runs
  per side. In a Go project, [karpenter](https://github.com/kubernetes-sigs/karpenter): 48% fewer,
  p = 0.057. In a Python project, [FastGen](https://github.com/NVlabs/FastGen): 11% more, p = 0.98,
  and a lower score (0.994 → 0.965), because mcview resolved multiple inheritance wrongly and the
  agents copied it. 0.7.6 fixes that error; Python was measured again [below](#who-uses-a-function-in-rust-and-python).

#### Who uses a function, in Rust and Python

Same method, model and rule as in the two Go projects: five functions per project, drawn at random, and
the product files that use each one directly. Each language is judged on its own. The answer keys came
from rust-analyzer and pyright, and were checked by hand against the code before the runs. No run was
discarded or repeated.

**Rust**, on 2026-12-30 with mcview 0.7.10, on
[codex-desktop-linux](https://github.com/ilysenko/codex-desktop-linux) at `807bc88` and
[rodio](https://github.com/RustAudio/rodio) at `685e057`:

| median of 6 runs, without → with mcview | codex-desktop-linux | rodio |
|---|---|---|
| tokens read, cache included | 0.315 M → 0.201 M | 0.786 M → 0.609 M |
| tokens read, not cached | 27 k → 30 k | 82 k → 54 k |
| tokens written, reasoning included | 6.4 k → 2.8 k | 9.9 k → 6.2 k |
| seconds | 79 → 46 | 142 → 92 |
| F1 against the key (average) | 1.000 → 1.000 | 0.999 → 1.000 |

- Together, 33% fewer tokens read (geometric mean, p = 0.016). Neither project shows it alone: 36% fewer
  (p = 0.091) and 29% fewer (p = 0.11).
- The uncached part is 17% lower, which could be chance (p = 0.17).
- Time fell 40% (p < 0.001) and tokens written 45% (p < 0.001). Both are secondary measures.
- Leaving out any single run keeps the result: 28% to 37% fewer, p at most 0.032.

**Python**, on 2026-12-30 with mcview 0.7.10, on
[TIDoS-Framework](https://github.com/0xInfection/TIDoS-Framework) at `ccef7b6` and
[gamdl](https://github.com/glomatico/gamdl) at `cf456c1`; and the round before it, on 2026-12-29 with a
build just before 0.7.10, on [streaming](https://github.com/mosaicml/streaming) at `1381ca1` and
[Applio](https://github.com/IAHispano/Applio) at `9f3da2c`:

| median of 6 runs, without → with mcview | TIDoS-Framework | gamdl | streaming | Applio |
|---|---|---|---|---|
| tokens read, cache included | 0.479 M → 0.386 M | 0.207 M → 0.155 M | 0.655 M → 0.417 M | 0.207 M → 0.222 M |
| tokens read, not cached | 69 k → 50 k | 22 k → 22 k | 48 k → 36 k | 24 k → 22 k |
| tokens written, reasoning included | 6.6 k → 4.0 k | 3.9 k → 2.4 k | 9.1 k → 6.5 k | 3.4 k → 2.8 k |
| seconds | 93 → 62 | 52 → 37 | 126 → 76 | 48 → 40 |
| F1 against the key (average) | 1.000 → 1.000 | 1.000 → 1.000 | 1.000 → 0.998 | 1.000 → 1.000 |

- First round (streaming and Applio): 24% fewer tokens read, p = 0.045. Streaming alone: 45% fewer,
  p = 0.004. **Applio: 5% more**, p = 0.69; its five functions have unique names, which a text search
  finds just as well.
- Second round (TIDoS-Framework and gamdl): 29% fewer, p = 0.032. Neither shows it alone: 26% fewer
  (p = 0.25) and 32% fewer (p = 0.078).
- **Both rounds are close to the limit.** Leaving out one run, p stays below 0.05 in 11 of 24 cases in
  the first round (at most 0.091) and in 17 of 24 in the second (at most 0.068).
- The uncached part is 8% lower (p = 0.56) and 19% lower (p = 0.17): either could be chance.
- Time fell 28% and 34% (p < 0.001 in both).

In both languages:

- **The projects were kept because mcview is accurate there.** They were taken from a random draw, in
  order, and kept only if mcview passed 0.95 in precision and coverage, and in the score of its own
  answers to the five questions. In Rust 2 of the 11 projects measured passed; in Python, 2 of 5 and
  2 of 6. In the Rust projects left out, mcview mostly misses uses or shows them as doubtful. We do not
  know whether it saves anything in projects like those.
- Projects under 150 source files were skipped. For Rust we lowered that to 80 before measuring any
  accuracy, because Rust files tend to be larger. Both Rust projects kept have fewer than 150.
- Agents without mcview were already right: it saves reading, it does not improve the answers.

### Tokens to change a function and what depends on it

Measured on 2026-12-25 with the same agent and model, on Mantine, 7 runs per side: 4.45 M tokens read
without mcview and 4.97 M with 0.7.1. **No saving.** The automatic grader accepted 5 of 7 runs without
mcview and 6 of 7 with it, too few to say that quality improved. The full table is in the
[0.7.1 notes](../CHANGELOG.md#071---2026-12-25).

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
  helper copied across many files, with two different behaviours. A contributor confirmed the
  difference, noting it is an in-memory edge case (not reachable over the network), and agreed
  on a scoped fix with regression tests.

These are cited with a link and without exaggeration: they are findings of copies that
drifted, not vulnerabilities.
