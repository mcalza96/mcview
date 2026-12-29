## Reading the output

### Two shapes, both of them text

Everything below is mcview measuring **itself**, over this very workspace.

`--map` gives the usage mass, which answers *where does the system actually go*:

```
  HEAT MAP — mcview-rust
  expected usage mass, derived from structure (without executing anything)

  7 files concentrate 50% of usage · 14 hold 80%   (of 153)

  12.38% ██████████████████████████████████████████ crates/facts/src/display.rs
  12.32% █████████████████████████████████████████  crates/cli/src/cmd_hook.rs
   8.16% ███████████████████████████                crates/cli/src/mcp.rs
   5.96% ████████████████████                       crates/cli/src/main.rs
   5.49% ██████████████████                         crates/cli/src/init/mod.rs
   5.47% ██████████████████                         crates/cli/src/cmd_status.rs
   5.39% ██████████████████                         crates/cli/src/cmd_orient.rs
   5.06% █████████████████                          crates/cli/src/cmd_sequence.rs
   5.04% █████████████████                          crates/cli/src/cmd_diff.rs
   4.44% ███████████████                            crates/facts/src/config.rs
   4.40% ██████████████                             crates/cli/src/cmd_common.rs
   3.24% ██████████                                 crates/index/src/lib.rs
   1.78% ██████                                     crates/views/src/sequence.rs
   1.60% █████                                      crates/views/src/flow.rs
   1.47% ████                                       crates/views/src/diff.rs
   1.40% ████                                       crates/views/src/seams.rs
   1.30% ████                                       crates/graph/src/intern.rs
   1.14% ███                                        crates/cli/src/init/common.rs
   0.92% ███                                        crates/cli/src/init/render.rs
   0.87% ██                                         crates/views/src/page.rs
   0.87% ██                                         crates/views/src/graph.rs
   0.81% ██                                         crates/extract/src/cache.rs
   0.77% ██                                         crates/views/src/config.rs
   0.76% ██                                         crates/index/src/timings.rs
   0.61% ██                                         crates/views/src/signals.rs
   0.53% █                                          crates/views/src/orient.rs
   0.52% █                                          crates/cli/src/procedencia.rs
   0.50% █                                          crates/cli/src/modo.rs
   0.48% █                                          crates/views/src/decisions.rs
   0.43% █                                          crates/views/src/homonyms.rs

  70 product files with mass < 0.01% — cold periphery.
  They are not DEAD_CANDIDATE: they are referenced, but the system
  barely goes through them. It is where entropy piles up unsignalled.
```

Read it against the caveat, not around it: this is structural centrality, and it is *measured*
not to predict execution (AUC 0.506). `crates/facts/src/display.rs` holding 12% of the mass says
that almost every command prints through it, not that it is the most important file. Each row
is a file, with or without declared `[modules]`; without them the text says the rows are files
(`--modules` is the command that falls back to grouping by directory in that case).

`--orient <target> --flow --mermaid map` gives the neighbourhood — who reaches a target, what
it reaches, and what every path crosses first:

```mermaid
flowchart TB
  subgraph USA["who uses it"]
    U0["Grafo<br/><i>28 refs</i>"]
    U1["CLI<br/><i>12 refs</i>"]
    U2["Hechos<br/><i>5 refs</i>"]
  end
  subgraph OBJ["crates/facts/src/config.rs"]
    P0["crates/facts/src/<br/><i>1 arch</i>"]
  end
  U0 --> OBJ
  U1 --> OBJ
  U2 --> OBJ
  GUARD["crosses first:<br/>Args 67% · run 33% · print_reach_rows 33%"]
  OBJ -.-> GUARD
  style GUARD stroke-dasharray:4 4
  style OBJ stroke-width:3px
```

**That diagram is the reason it is worth drawing.** It shows the `mcview.toml` reader
(`crates/facts/src/config.rs`, module `Hechos`) reached from `Grafo` and `CLI` — plumbing
every mode depends on, not product logic. Read it as a claim to go and verify, not a picture
to believe: when a box or an edge cannot be true, that impossibility names a concrete path to
read three functions in. A diagram is worth having when it makes a wrong answer look wrong.

Point `--orient` at one symbol (`<file>::<symbol>`) and the brief starts with the symbol
itself (since 0.7.0): where it lives, its liveness state, and who uses it — firm uses
first, same-file ones apart, ambiguous ones counted apart, with the full lists under
`symbol_targets` in `--json` (the MCP `mcview_orient` tool carries the same section).
Everything after that block still describes the file, and the brief says so; a name
shared by several symbols gets one such block per symbol, never mixed.

For a function or method, that block also says whether users the lists above do not
show may exist: analyzed files that write the name as an identifier —
outside comments and strings, interpolations included — and appear neither as the
symbol's file nor among its firm or listed ambiguous uses. A file is separated as
belonging to another function of the same name only when the graph explains every
occurrence written in it: the definition of another symbol of that name, an import
already resolved to another symbol, or a firm use of another symbol on that line.
An ambiguous, by-name or unresolved occurrence explains nothing, so the file stays
to be checked, and so does a use of the same method on a base class or trait of the
symbol's type, since that call may end in it; when in doubt, it is checked. In text: when no other production file
does, it says so (`no other production file writes Push…`) and the direct-user list is
complete apart from calls under another name or dynamic calls; when files remain to
be checked it counts them (`N more production files write Push, not confirmed as
users:`) and names up to eight, to be checked first, with any other-function files
after them and marked; when every remaining file is another function, it says that
instead and that none is left to check, without claiming completeness. Test files
are counted apart on the same line and never listed. In `--json` and MCP
each `symbol_targets[]` entry carries `name_mentions` (exact product and test totals,
plus up to twenty product files with their first writing line, those to be checked
first; `other_symbol_total`, when any product file is another function, counts them,
and each such entry carries `other_symbol` as `file::name`). If some files were
not checked — unreadable, unanalyzable or, for a JavaScript or TypeScript function,
`.js` files omitted for size — the brief says how many and claims no completeness.
`name_mentions.note` gives that conclusion in words, in JSON and MCP: all other
function, mixed, or none, keeping what it says about ambiguous uses and shortened
lists. When the answer
shows only part of the uses, the note says how many of how many and how to get the
rest; ambiguous uses are never presented as confirmed users.
File, module and `--impact` answers are unchanged.

Functions are often stored in a module-level constant — a registry object, a list, a
`Map` — and called from there, so the brief also lists who uses such a constant: those
rows carry a `via` field with the constant's name (since 0.7.0) and print as
`(via TABLE)` in text. This is brief information only: a `via` use is not an edge, so
states, mass and `firm_users` do not move. Whoever uses the table counts as using every
function named in its value; which entry actually runs is not worked out.

Point `--orient` at one symbol with `--impact` (since 0.7.0) and the answer is only
the chain: every file that reaches that symbol, directly or indirectly, following
exactly those firm uses — `via` rows included. One row per file, on its shortest
path (from product code when any reaches it), with the file, line and symbol it arrives through, the symbol it uses next
toward the target, `via` when there is one, and the distance. Product files come
first; tests and other non-product files go apart with their own total, and the
chain does not continue through a test. The list is complete — no cap, no trimming
— in text, in `--json` under `impact`, and through `mcview_orient` with
`impact: true`. Right after the symbol header comes `product_files` (since 0.7.0):
every reached product file, paths only, sorted — then the detail rows. In the MCP
the answer is one compact row per line, and the non-product side is summarized as
its total plus the `other_files` routes, with no row per file; text and `--json`
keep every `other` row. Every impact answer also carries one `scope` block
(since 0.7.0): the measured root, how many files were indexed per language, and
whether the project declares its tests in `[areas]` — if it does not, the block
says tests may appear as product. Each product row also carries the proof of its step
(since 0.7.0): `uses_line`, the line in that file where the arriving symbol actually uses
the next one, and `uses_text`, that line's text cut to 120 characters — the previous
`line` field is kept as it was. For a `via` step the proof is the line where the constant
is used; for a module-level step, the line where a table of that file names the symbol.
Every chain also carries an `evidence` block (since 0.7.0): how many firm steps the walk
followed by class — direct uses, `via` uses through a module-level constant, and
module-level uses, the classes the graph itself distinguishes; a class a language never
delivers is omitted rather than stated as zero — and how many ambiguous uses every symbol
on the chain had, stated as zero when it is zero, split into the ones that fall in files
already listed and the rest, which is exactly the total of the `ambiguous` block below.
The graph does not split a direct use into a call and a value passed as an argument; both
ride as direct steps, and the proof line is what shows which one it was. A module-level use adds its file and ends that branch. What the
chain cannot assure comes last, only when there is something to say, and only about
files the list does not already hold: ambiguous uses found on the way (never followed)
and files where a branch ended at a module-level use while other files import that
file. Those two warnings name the first few files and always give the total. Each doubtful file
names the line of the use to look at: the recorded use site when the graph kept one, and otherwise
the calling symbol's definition line — said in JSON and MCP with `line_is_definition: true` and in
text as "line is the definition of the caller, not the use", never dressed up as the use itself.
Each doubtful file also names `may_use`: the destination function the shown line may be a use of,
which may be an intermediate on the chain rather than the target; text prints it short on the same
line as `may use NAME`. The doubtful list shows the first 10 files by default and counts the rest
in `files_omitted`;
`--impact --full` on the CLI and `full: true` in MCP list every doubtful file. It follows executing code,
so a file that only uses a derived type does not appear: no firm use carries it
there. The warning that travels with the MCP answer now says only what the blocks above
cannot count: names built at runtime and plugins loaded by name never reach the graph,
so absence from the chain is not proof of no use. The target's own file can appear as a row, marked `(same file)`. A name
shared by several symbols gets one chain per symbol, never mixed.

And when the question is a JOURNEY rather than a map, `--walkthrough <spec.toml>` draws it: lanes
per process, stages in order, and the cuts as **bands** rather than arrows. It does not infer the
journey — it receives it, because the useful unit is a STAGE and a stage is a grouping a person
makes. What the tool does is refuse to draw a stage whose target does not resolve, so no box on
the figure was invented. SVG always; PNG only if a converter is already on the machine.

There is a third view, `--atlas`, and it is deliberately **not** shown here. It is an
interactive 2D canvas, so putting it in this file would mean a screenshot — and the position
of this project is that its output is text on purpose, because an image cannot be diffed and
goes stale without saying so. Run `mcview --atlas > atlas.html` and open that file.

### "Alive" is not a boolean

Collapsing it overestimated liveness by a factor of eight on the first project measured.

| status | means |
|---|---|
| `ALIVE_PROVEN` | ran at runtime |
| `ALIVE_PRODUCT` | reachable from a real root, unambiguous name |
| `ALIVE_PRODUCT_WEAK` | reachable **only** through an ambiguous name (homonyms) |
| `ALIVE_NOT_PRODUCT` | reachable, but never from a product root — a test, a script, or a `dirs` entry left out of `product_dirs` |
| `ALIVE_BY_NESTING` | alive only by being nested inside something alive |
| `DEAD_CANDIDATE` | no references at all |
| `NO_DIRECT_USE` (since 0.7.0) | **not a level** — a query: product functions with no firm direct use from product code, split into `unused` and `check` |

`ALIVE_PRODUCT_WEAK` and `ALIVE_NOT_PRODUCT` are where entropy accumulates: code nobody deletes because
the graph says it is used, when what holds it up is a homonym or its own test.

`NO_DIRECT_USE` cuts across those levels on purpose: a function used only by its tests is
`ALIVE_NOT_PRODUCT`, reachable and therefore invisible to `DEAD_CANDIDATE`, yet nothing in product
code calls it. The query lists it under `unused` as `tests only (N)` — or `nobody` when nothing
calls it at all — and sends everything doubtful to `check` with its reason (ambiguous uses, a
re-export, the public API, or the name appearing in some other text file). It is not counted in
the levels above and changes none of them.

### What each number does not claim

| number | what it does **not** say |
|---|---|
| **mass** | Not importance, not real frequency: structural centrality. Measured against a runtime probe it does **not** predict execution (AUC 0.506). Plumbing tops the map. |
| **`DEAD_CANDIDATE`** | Not a deletion order. A hypothesis with no *static* evidence of use. Names reached only through a string — a registry, `mock.patch`, config dispatch — are invisible to it. |
| **flow / paths** | Structure, not execution. A path here may never be walked; an absent one may exist through dynamic dispatch. The bias is toward the false negative: it never invents a path. |
| **sequence** | The *written* order. A call inside an `if` appears even if it never runs; a dynamically dispatched one does not appear even if it always runs. |
| **cohesion** | Below 0.15 does not mean "split it" — it means it is not a unit, it is crosscutting infrastructure. `--hierarchy` measures it without hubs and gives a different number. |
| **runtime** | Confirms, never rules out. "Not observed" may mean it sits behind an `if`, fell outside the window, or ran in a process with no probe. |
| **`--diff`** | Typed signals, never a single score. Only `net_symbols` is validated against history; change heat and concentration are not. |
| **duplicates** | Same shape is not the same responsibility. Ask what would happen if *one* copy diverged. |

The whole chain is fail-open: when in doubt, alive. False "dead" costs something; false "alive"
costs a review.

### The narrative, and the set it cuts out of

`--sequence` answers *what happens and in what order*. It shows every
call the entry itself makes; below that, to stay readable, it descends the 8 heaviest calls of each
step, so it is a **narrative with a cut** (it says how many it left out). Types do not run, so they
are counted, not narrated. `--all` answers the other question —
*which edges can this flow take at all* — and it is a **set**, not an order:

```
  REACHABLE FROM — crates/cli/src/main.rs   (39 entry symbol(s))
  1259 symbols · 5390 edges · 57% of the project
  393 of them through UNAMBIGUOUS names (31%) — the rest arrive only through a name
  several symbols share, which is reach you cannot stand on

  the narrative (`--sequence` without `--all`) shows 1 of them — 0.1%

  line of work   symbols   unamb  share
  ------------------------------------
  CLI              159     158   53.0%
  Vistas           483      73   28.2%
  Grafo            133       3    7.1%
  Indice            68       7    5.1%
  Extraccion       383     138    3.8%
  Hechos            29      14    2.8%
  docs               4       0    0.0%
```

Two things there are the point. **The cut is now a number**: the readable narrative shows 1 of
the 1,259 reachable symbols — 0.1% — and a cut whose size is unknown reads as if it were
everything. And the reach is reported at **two grades of evidence**, the same contract the
liveness census uses — the wide closure follows any resolved name, the narrow one only names
belonging to a single symbol. Look at `Grafo` in that table: 133 symbols reachable, **3** of
them unambiguously. That wide closure is shared names landing on namesakes, not 133 graph
functions on the CLI entry's path.

This is not a ranking problem, which is why mass does not solve it: PageRank is what *does* the
pruning, and it is measured not to predict execution. The set comes from reachability and the
share from the absorbing chain — both already in the tool. What was missing was an output.
