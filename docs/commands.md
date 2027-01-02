## What it answers

| question | command | MCP tool |
|---|---|---|
| Set this up on a repo nobody measured yet | `--init` | — |
| What is this area and how does it work? | `--orient <target> --flow` | `mcview_orient` |
| What breaks if I change this function? | `--orient <file>::<symbol> --impact` | `mcview_orient` (`impact: true`) |
| What happens, and in what order? | `--sequence <target> --to <dest>` | `mcview_process` |
| Which edges CAN the flow traverse? | `--sequence <target> --all` | `mcview_process` (`all: true`) |
| Does this already exist? | `--exists <file>` | `mcview_exists` |
| Where does the system go? | `--map` | — |
| Is this code duplicated, and where? | `--duplicates [<target>]` | `mcview_duplicates` |
| Draw the modules, for someone who will not read the code | `--diagram` | — |
| What code is unused? | `--status DEAD_CANDIDATE` | `mcview_status` |
| What does nothing in product code call directly (even if a test does)? | `--status NO_DIRECT_USE` (since 0.7.0) | `mcview_status` (`level: "NO_DIRECT_USE"`) |
| Does this connection still hold? | `--locks` | — |
| What did this change do to the repo? | `--diff <ref>` | `mcview_diff` |
| What actually runs? | `--runtime` | — |

Every command accepts `--json` except `--reindex`, `--version`, `--walkthrough` and `--mcp`.

`--status NO_DIRECT_USE` (since 0.7.0) is a query, not a liveness level: it
lists product functions and methods with no firm direct use from product
code — the ones only a test calls are in there too, which `DEAD_CANDIDATE`
cannot see (they are reachable, so they are `ALIVE_NOT_PRODUCT`). Use it to
answer "what does the product not call?", and `DEAD_CANDIDATE` to answer
"what is not reachable from any root at all?". Rows split into `unused`
(no ambiguous uses, and the name appears nowhere else in a non-test text
file — `nobody`, or `tests only (N)`) and `check` (everything else, with
the reason: ambiguous uses, a re-export, the public API, or a mention
somewhere). Grouped by folder, `--limit` applies to the whole list and the
omitted count is reported per group. Like `DEAD_CANDIDATE` it is a
hypothesis, never a deletion order: a name built at runtime is invisible
to it.

`--orient <file>::<symbol> --impact` (since 0.7.0) answers what breaks if that one
function changes: every file that reaches it directly or indirectly, in a single short
answer — the symbol header and the chain, nothing else. It follows exactly the firm
uses `--orient` lists (module-level constants included, flagged `via`): one row per
reached file on its shortest path (from product code when any reaches it), product first and tests and other non-product files
apart with their own total, the complete list with no cap in text, `--json` and the MCP
(`mcview_orient` with `impact: true` gives the same chain). Since 0.7.0 the answer
also lists `product_files` right after the symbol header — every reached product
file, paths only, sorted — and carries one `scope` block: the measured root,
the files indexed per language, and whether `[areas]` declares which files are
tests (if not, it says tests may appear as product). The MCP form is the compact
one: one row per line with no indent inside the row, and the non-product side
summarized as its total plus the `other_files` routes; text and `--json` keep
every `other` row. A module-level use adds its
file and ends that branch; the chain does not continue through a test; ambiguous uses
are not followed. When something cannot be assured it says so in a `not assured`
section, only about files the list does not already hold: how many ambiguous uses it
found on the way and in which files, and where a branch ended at a module-level use
while other files import that file. Those two warnings name the first few files and
always give the total.
Since 0.7.0 each product row also carries `uses_line`/`uses_text` — the real line where
the arriving symbol uses the next one and its text cut to 120 characters — and the answer
an `evidence` block: firm steps followed by class (direct, `via` constants, module-level)
and the ambiguous uses of every symbol on the chain, zero stated as zero and split into
listed files vs the `not assured` remainder. The MCP warning says only what no block can
count: names built at runtime and plugins loaded by name.
It follows executing code: a file that only uses a derived type does not appear,
because no firm use carries it there. A file or module target is rejected: the chain
is per symbol, so ask with a symbol.

A last section, `only through a type` (`type_only` in JSON, since 0.7.3), keeps apart the
files the chain reaches only because a type or trait is used there: mcview keeps a trait's
method alive while its type is, and that link shows no call. They may call the function
through a generic or a `dyn`, or not at all, so check them before counting them. It appears
in Rust and in Go with embedded types; TypeScript and Python answers have no such links.

**The two surfaces are not two products.** The MCP server is started as `mcview --mcp` — the
same Rust binary (`crates/cli`) over the same index (`crates/index`) the CLI answers from.
So the question is never "CLI or MCP": it is which shape the answer has to take.

|  | MCP | CLI |
|---|---|---|
| who asks | an agent, mid-task | a person, or a hook, or a script |
| what comes back | JSON, in one call | a figure, a page, a rendered report |
| the cost that matters | the warm query — facts packed in one file (current times in [docs/measurements.md](measurements.md)) | the cold build — paid per invocation unless the cache is used |

`--map`, `--locks` and `--diagram` are not in the MCP list: they are questions about a whole
project, not about the change an agent is making.

## Commands that are no longer listed

`--help`, the skill and the table above name only what is used while working on a change. These
still answer as before when typed:

| Command | What it answers |
|---|---|
| `--calls SYMBOL` | each call the symbol makes, with its line and how it was resolved |
| `--route NAME` | what a message crosses between two workspace points (declared route) |
| `--reach [--limit N]` | which exported names nobody writes, or only docs and tests do |
| `--seams`, `--bridges` | the literals that join this project to others, and how the projects join |
| `--services` | what runs in each process: what to restart |
| `--no-consumer` | what is computed and never read by a decision (needs `[consumption]`) |
| `--latency ROUTE [--depth N]` | which awaits block a Next navigation, and from where |
| `--primitives` | functions that reimplement a declared primitive |
| `--propose FROM TO` | where a lock is worth placing, with its TOML block |
| `--debt [--since REF] [--inflation F]` | structural-debt signals |
| `--risk [--limit N]` | death candidates, from safest to riskiest |
| `--check-dead --root DIR [--symbols LIST, or --json-stdin] [--git]` | checks death candidates against the text of a folder |
| `--modules [--inflation F]`, `--views [--weights W]` | declared lines against discovered ones, and every community view |
| `--k`, `--islands`, `--hierarchy` | natural number of modules, which file to split, what to split or merge |
| `--blueprint` | nodes, edges, doors and cuts: the skeleton of a diagram |
| `--atlas [--workshop, or --from SURFACE]` | interactive map |
| `--walkthrough SPEC [--png FILE]` | a declared walkthrough, as a page or an image |
| `--diagram --since REF` | the diagram against an earlier commit |
| `--procedencia` | with `--orient` or `--status`: git history of the answer |

The MCP tools `mcview_map`, `mcview_locks`, `mcview_calls`, `mcview_route`, `mcview_seams`,
`mcview_latency`, `mcview_primitives` and `mcview_blueprint` are not in the list a client
receives, and still answer a client that calls them by name.

In `[seams]`, `inert` and `selectors` are for `--reach`: who mentions a tool without offering
it, and who does offer it.

`--latency <route>` follows a single navigation — the proxy/middleware whose matcher covers
the route, then the layouts down to the leaf page or route handler — and reports three
sections over the seams declared in `[latency]`: (1) waits in series, consecutive `await`s in
a function the chain reaches that could run in parallel, each with the link that brings it
in; (2) repeated seams, the same seam reached more than once; (3) before the first boundary,
waits no `loading.tsx` or `<Suspense>` covers. Client modules (`"use client"`) are listed
apart: they run after paint. Structure, not execution: there are no timings, a conditional
wait shows up even when it never runs, and only unambiguous edges descend.

`--procedencia` is history, not verdict: it names the commit that left a
`DEAD_CANDIDATE` orphaned (or born unused) and, per diverged homonym group,
the last commit per variant plus which copy fell behind. On a shallow clone
— or with no git at all — the field says why it is missing: any git failure
degrades to `no disponible`, never to a nonzero exit.
