## Reading the output

### Two shapes, both of them text

Everything below is mcview measuring **itself**, over this very workspace.

`--map` gives the usage mass, which answers *where does the system actually go*:

```
  HEAT MAP — mcview-rust
  expected usage mass, derived from structure (without executing anything)

  2 files concentrate 50% of usage · 9 hold 80%   (of 78)

  44.19% ██████████████████████████████████████████ crates/cli/src/main.rs
   7.99% ███████                                    crates/views/src/sequence.rs
   6.01% █████                                      crates/views/src/seams.rs
   5.00% ████                                       crates/graph/src/weave.rs
   4.34% ████                                       crates/views/src/views.rs
   4.16% ███                                        crates/extract/src/main.rs
   3.89% ███                                        crates/index/src/collect.rs
   3.03% ██                                         crates/cli/src/init.rs
   2.68% ██                                         crates/extract/src/cache.rs
   2.48% ██                                         crates/extract/src/rust_extract.rs
   2.11% ██                                         crates/facts/src/config.rs
   1.87% █                                          crates/views/src/exists.rs
   1.51% █                                          crates/views/src/flow.rs
   1.45% █                                          crates/cli/src/mcp.rs
   1.14% █                                          crates/graph/src/lib.rs
   0.80% █                                          crates/views/src/communities.rs
   0.74% █                                          crates/facts/src/facts.rs
   0.67% █                                          crates/extract/src/lib.rs
   0.66% █                                          crates/index/src/lib.rs
   0.58% █                                          crates/extract/src/py_ast.rs
   0.50% █                                          crates/extract/examples/rust_workspace.rs
   0.47% █                                          crates/views/src/page.rs
   0.44% █                                          crates/views/src/services.rs
   0.44% █                                          crates/views/src/consumption.rs
   0.38% █                                          crates/views/src/orient.rs
   0.38% █                                          crates/views/src/journey.rs
   0.37% █                                          crates/views/src/graph.rs
   0.35% █                                          crates/graph/src/contracts.rs
   0.28% █                                          crates/views/src/heatmap.rs
   0.23% █                                          crates/index/src/derived.rs

  37 product files with mass < 0.01% — cold periphery.
  They are not DEAD_CANDIDATE: they are referenced, but the system
  barely goes through them. It is where entropy piles up unsignalled.
```

Read it against the caveat, not around it: this is structural centrality, and it is *measured*
not to predict execution (AUC 0.506). `crates/cli/src/main.rs` holding 44% of the mass says
every command and MCP call goes through one dispatch in the CLI crate, not that it is the most
important file.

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

`ALIVE_PRODUCT_WEAK` and `ALIVE_NOT_PRODUCT` are where entropy accumulates: code nobody deletes because
the graph says it is used, when what holds it up is a homonym or its own test.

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

`--sequence` answers *what happens and in what order*. To stay readable it descends the heaviest
call at each level, so it is a **narrative with a cut**. `--all` answers the other question —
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
