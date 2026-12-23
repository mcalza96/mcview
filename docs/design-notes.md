# Design notes

Three steps produce a graph — inventory, scope, references — and **every view reads that graph
without looking at the code again**. A defect in one step therefore shows up in every view at
once, which is why fixes go to the step and never to the view.

The implementation is a Rust workspace of six crates, in dependency order:

- **`crates/facts`** — the per-file facts contract and the `mcview.toml` reader/discovery.
  Nothing else lives here, and nothing in it knows about extraction or graphs.
- **`crates/extract`** — source text to facts, one file at a time: Python, TypeScript,
  Rust and Go extractors behind one facts contract.
- **`crates/graph`** — cross-file resolution over those facts: lexical scope, reference
  resolution with grades of evidence, the graph itself, and the PageRank/Markov machinery
  the views share.
- **`crates/views`** — every view over that graph (heat map, orient, sequence, atlas,
  locks, seams, figures…). A view never looks at the code again.
- **`crates/index`** — the live index that ties them together: collect files, hold the
  per-file facts cache, build/resolve the graph, answer queries.
- **`crates/cli`** — the thin `mcview` binary over `crates/index`: flag parsing,
  presentation, mode dispatch — and the MCP server behind `mcview --mcp`.

That layering is the "three steps" above with names: inventory is `extract`, scope and
references are `graph`, and everything a person or an agent reads comes out of `views`
through `cli`/`index`.

A random walker starts at the **declared entry points** and follows references. Where it spends
its time is the usage mass (personalized PageRank); where it gets trapped are the modules (Markov
clustering); how often a route crosses a node is an absorbing chain. Same matrix, three
questions.

The personalization is what makes it correct. Classic PageRank teleports to any node — it models
someone who can start browsing on any page. A program cannot: it always starts at an entry point.
Seeding the jump at the roots is what turns generic centrality into "how much this is used when
the system runs".

That also explains the one thing you have to configure. Without declared roots there is nowhere
to seed, and reachability declares the whole project dead.

[docs/THEORY.md](THEORY.md) has the formulas and the parameters that were measured rather
than chosen.

### Two decisions that shape everything downstream

**Paths run on unambiguous edges only.** A path is a stronger claim than a reference and needs
stronger evidence. On the reference project the complete graph has 124,531 edges against 8,058
unambiguous ones, and with the former everything reaches everything: a first attempt reported 351
of 402 roots "reaching" one subsystem, listing `client` and `get` from test files as what the flow
crosses. That is not a flow — it is noise shaped like one, which is worse than showing nothing.

**The AST, not a code index.** An index can have *silent holes*: calls that appear neither as
resolved nor as unresolved. A silent hole is worse than an unresolved reference — the unresolved
one is visible and can be rescued, the missing one is indistinguishable from "unused". Measured
against a real index over the same code: 112,476 edges against 9,770.

### Why every number carries a caveat

Because the measurements kept contradicting the readings. Mass looked like importance until it
was checked against a runtime probe and came out at AUC 0.506 — chance. A guard-detector looked
correct until it produced 64 false bypasses on routes that were in fact protected. A subsystem
measured 0.05% of mass and 50% of it had just run.

So every number ships with what it does *not* claim — printed on the CLI, and as a `caveat` field
on every MCP result. It is the most important content in this file, and the table is collected
in [docs/reading-output.md](reading-output.md#what-each-number-does-not-claim).

---

## A complement, not a replacement

mcview is **not a code retrieval engine, and it should not be your only one.** If you need to
find a symbol, read its source, or follow a call chain across 30 languages in milliseconds,
use an indexer built for that — [codegraph](https://github.com/colbymchenry/codegraph) is the
one this was measured against, and any similar pre-indexed graph serves the same role. They
persist to SQLite, watch the file system, and answer retrieval questions faster than anything
here will.

The two answer different questions, and the split is clean:

| | a code index | mcview |
|---|---|---|
| question | *show me the code, and who calls it* | *what shape is this, and what is rotting* |
| unit | the symbol | the judgment over the whole |
| gives you | verbatim source, call paths, blast radius | liveness with grades of evidence, structural duplication, usage mass, modularity, seams between repos, a pre-write gate |
| freshness | persistent index + watcher | recomputed from today's AST |

Run both. Ask the index *where things are*; ask mcview *whether the shape holds*.

### Why the pairing, and what would end it

**This is a scope decision, not a dependency.** mcview has none, runs alone, and the one
self-check that reads an index skips loudly when there is not one. Nothing here degrades if you
never install another tool.

What it does not do is retrieval, and that is on purpose. Answering *"show me this symbol's
source"* well means a persistent index, a file watcher and a parser per language — three things
whose cost is paid once by whoever specialises in them, and paid forever by anyone who bolts
them onto something else. Today that half is better bought than built, so the honest advice is
to run an index alongside and ask each for what it measures.

The half that is genuinely mine is the judgment: liveness with grades of evidence, structural
duplication, usage mass, the seams between repositories, the pre-write gate. That is where the
work goes.

**What would change the calculus.** If the extraction layer has to grow — more languages, or a
persistent graph so a large repository does not pay the parse on every call — that is a core of
its own and it will be written. It is not written yet because the measurement does not ask for
it. Measured on this workspace with the release binary built from this tree
(`mcview --orient crates/cli --no-twins`; census: 2,224 symbols in 208 files): **~0.9 s cold**
(empty `.mcview` cache; two runs 0.90 s and 1.03 s) and **~0.1 s warm** (two runs 0.10 s and
0.12 s; per-file facts packed on disk into the single file `.mcview/cache/pack.frm`, keyed
by content hash + extractor code hash, so a changed file simply misses and re-extracts). The floor of a warm query is not re-parsing — it is the
work that is global by definition: resolving names against the whole project and refilling the
dictionaries. That is also why the cache holds *per-file facts*, never the resolved graph: add
a homonym in another file and the cached file's facts stay valid, yet its strong edge must
degrade, which only happens if resolution truly re-runs globally. And the blocker for more
languages is not the parser: it is that each framework declares its entry points differently,
and a parser without those conventions produces a config that runs, reports numbers, and
measures nothing.

So: paired today, on evidence. Not paired on principle, and not paired forever.

**Measured on the same 6.2k-symbol repository, and this is why they are not interchangeable.**
Their inventories agree to within 0.3% — 6,168 symbols vs 6,186 — which is strong mutual
validation of both extractors. Their reference graphs do not: 62% of symbols have no incoming
edge in the index, against 1% that mcview reports as dead candidates. Feeding one tool's edges
to the other would turn 70 deletion hypotheses into 3,810. Neither number is wrong for its own
purpose — an index that drops an ambiguous reference is being conservative about *retrieval*,
where a wrong edge sends you to the wrong file; mcview cannot drop it, because a missing edge
is exactly how live code gets reported dead.

**And the two do not even count the same THINGS**, which is the cleanest way to see why one
cannot be built on the other. The same 115-line file, both tools:

```
mcview      7 entities   the 7 functions
codegraph  18 entities   the same 7 functions + 6 module variables + 4 imports + the file
```

The seven functions match exactly, same names, same lines — that is the mutual validation. The
rest is not disagreement, it is a different unit: codegraph indexes what you might want to
*find*, mcview indexes what can be reachable, duplicated or dead. Reading `logger` as a symbol
with no callers would report it as a deletion candidate.

The deeper reason mcview cannot borrow the index: **its views need what an index does not
store.** A `nodes` row holds name, line, docstring, signature, decorators — metadata *about* a
symbol, never its body. Without the body there is no lexical scope (the fix that removed 502
fabricated strong edges), no anonymised skeleton (no duplicate detection at all) and no branch
marks (no proven forks). So the cold construction (~0.9 s for `--orient` on this workspace,
measured above) is not a tax an index could refund: it is the price of holding the tree those
three things come out of.

So: use both, and do not cross the wires.

---

## Design notes

| decision | why |
|---|---|
| **One Rust binary, no interpreter on the main path** | `scripts/install.sh` / `cargo install --path crates/cli` build `mcview` from the workspace; a measured Python or TypeScript project needs no package installed for the tool to read it. Locked by `cargo test --workspace` against the frozen goldens, not by reading imports. |
| **Config lives outside the tool** | While `mcview.toml` sat inside the tool directory, extracting it carried the previous project's roots along. It now lives at the measured project's root (this repo's maps its Rust crates) and is discovered by walking up from the current directory. |
| **Crates are the layers, one dependency direction** | `facts` is the leaf contract; `extract` and `graph` build on it, `views` on `graph`, `index` on all of them, `cli` on top. No layer reaches back up, so a defect is fixed in the step that owns it (facts, extraction or resolution), never patched into the view that showed it. |
| **The skill travels inside** | `skills/mcview/` (one skill, in English, with its references). Shipping the engine without the manual is what lets somebody read a ranking as a conclusion. |
| **Expensive views are not MCP tools** | `--views` and the community views can cost seconds or more on a larger graph (measured `--views` on this workspace: ~11 s warm, see Limits). A call that blocks is one nobody makes twice mid-task. |

The gate that ships with the workspace is the Rust `xtask` binary — tooling, not product:

```bash
cargo run --quiet -p xtask -- .
```

That is the command `.agent-relay/proyecto.toml` declares (T-RUST-14B). It runs the checks from
the tree root and writes `.gate/junit.xml`. One run is `cargo test --workspace`, the remaining
four are the Rust selfchecks in `xtask/` (`check_golden_provenance`, `check_invisibles`,
`check_portability`, `check_python_ratchet` — the last now demands zero versioned `.py` files, D-18; the JUnit
labels of the last two keep the historic `selfcheck/check_*.py` names so relay reads the same
payload). It exits nonzero if any of them does.

To contribute, also run the regression corpus — real repositories pinned by
commit, with hand-fixed truth:

```bash
cargo run -p xtask -- regresion --mcview-bin <bin>
```

It derives each repo's config with `mcview --init`, then checks homonym
divergence, alive and dead symbols against `xtask/regresion.toml`, plus
cold/warm/`NO_CACHE` determinism per repo. It exits 1 on any mismatch and is
a measurement apart, not part of the gate — everything must come back green.

The compiler oracle measures how many Rust calls mcview resolves, against
`rustc`'s MIR as independent truth, over the crates pinned in
`xtask/oraculo-rust.toml`:

```bash
cargo run -p xtask -- oraculo-rust --json target/oraculo-rust.json
```

It needs a Rust toolchain and network (the external crate is fetched to a
temporary directory and deleted at the end) and is a measurement apart, not
part of the gate: it only measures, it never changes call resolution.

Most of the lock now lives in the Rust tests against frozen goldens (`crates/*/tests/golden/`):
since the Python retirement (D-17, T-RUST-12C) those goldens are the specification the oracle
produced, exercised by `cargo test` — every view, figures included, is parity-locked against
its golden. A versioned `.py` generator is rejected by `check_python_ratchet`, because a second
source of truth is how a frozen spec quietly becomes a live one.

Four lessons from the locks that shaped this suite still govern the Rust ones:

- **Measured nothing is not passed.** A check that compared zero cases and exited green is
  indistinguishable, from the exit code alone, from one that compared them all — a fresh clone
  once ran the whole suite green while four checks had compared nothing. The gate therefore
  treats any nonzero exit, including a check that could not measure at all, as failure.
- **A value computed and then dropped is this codebase's favourite defect.** Nothing crashes;
  the only signal is an effect nobody was measuring. The check that guarded that shape read only
  Python and retired with it; in Rust the plain form is a compiler warning (`unused_variables`,
  `unused_assignments`), which the gate does not turn into a failure.
- **Determinism is a measurement property.** The same command over the same code must give the
  same answer, byte for byte. In Rust that is bought structurally — ordered (`BTreeMap`) maps
  and canonical accumulation order in `crates/views`/`crates/graph` — because floating-point
  addition is not associative: the same set summed in a different order can return a different
  last bit, enough to flip a rounded percentage on a boundary. A percentage that moves with
  iteration order is not a measurement.
- **The cache must survive a homonym.** The per-file facts cache makes a warm query cheap and
  buys exactly one new class of bug: an entry surviving a change it should not survive. It is
  sound only because resolution still re-runs globally — add a homonym in another file and the
  cached file's facts stay valid, yet its strong edge must degrade. The extract cache parity
  tests lock that behaviour; a cache that held the resolved graph instead could not.

---

## Limits

- **Structure, not execution.** Dynamic dispatch and plugins loaded by name are invisible.
- **Method calls in Rust stay mostly ambiguous.** A call on `self` or on a trait resolves by name,
  and a name many `impl` blocks share is weak evidence. Measured on 2026-12-18 on a 416k-line
  Rust GUI workspace: from the key-dispatch entry, 7,461 symbols reached through unambiguous
  names and 25,185 more only through shared ones. `--sequence --all` prints both counts; when the
  second is several times the first, the set is not the reach, and the path you need may not be
  found at all (there, mcview found no path from the cursor handler to a function it
  does call, while `--orient` on that function listed its callers correctly).
- **Locks do not know the build graph.** On the same workspace, two locks came out BROKEN through
  a path from one crate into another that Cargo does not let it depend on. A broken lock across
  packages is checked against the manifest before it is reported.
- **`--primitives` over-counts.** A marker broad enough to catch the copies also catches
  unrelated calls, and same-named system calls show up as reimplementations; on 2026-12-17 one
  run gave inflated totals and one false positive. Each hit is opened before the total is
  quoted.
- **Mass does not predict execution** (AUC 0.506 against a probe).
- **The optimal partition `--k` returns is not identifiable**: exponentially many have almost equal
  Q. Q as a scalar compares well; "these are the N modules" does not hold.
- **It does not see argument filtering.** It finds "reaches the sink without crossing the guard",
  not "crossed the guard but forgot the tenant filter".
- **Nested blocks follow each extractor's skeleton.** Where an extractor emits no block
  skeleton, the report says `0 blocks` — not "no duplication inside functions", but "not looked
  for there".
- **No external validation** against bugs or maintainability.
- **Cost:** measured on this workspace (2,224 symbols, release binary): `--orient` ~0.9 s cold
  and ~0.1 s warm over the single-file pack; `--views` ~11 s warm. Cold cost grows with the
  graph — extraction plus global resolution — which is why the warm path is the one an agent's
  edit-ask loop lives on.

Dated measurements in this file are quoted because they happened and do not change. Anything
describing the current state of a repository is not quoted from memory — it is recomputed.

---

## Why tickets carry pasted mcview output

Why the block and not a promise: on 2026-12-17, in a multi-agent repository, one ticket was
scoped from "14 enqueue decisions" counted from importers of a module; the query on the symbol
gave one decision called from three places, and a developer agent had been launched on the
wrong scope. The same day, a session reported "I followed it with mcview" on a fix where the
tool had in fact failed to resolve the target. Pasted output makes both visible.
