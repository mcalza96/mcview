## What it answers

| question | command | MCP tool |
|---|---|---|
| Set this up on a repo nobody measured yet | `--init` | — |
| What is this area and how does it work? | `--orient <target> --flow` | `mcview_orient` |
| What breaks if I change this function? | `--orient <file>::<symbol> --impact` | `mcview_orient` (`impact: true`) |
| What happens, and in what order? | `--sequence <target> --to <dest>` | `mcview_process` |
| Which edges CAN the flow traverse? | `--sequence <target> --all` | `mcview_process` (`all: true`) |
| Draw how this works, for someone who will not read the code | `--blueprint` | `mcview_blueprint` |
| The JOURNEY as a figure, from a spec you write | `--walkthrough <spec.toml>` | — |
| What can a request traverse, across repos? | `--route "<name>"` | `mcview_route` |
| What waits in series before this route paints? | `--latency <route> [--depth N]` | `mcview_latency` |
| Where did this dead finding come from — which commit orphaned it, which copy of a diverged homonym fell behind? | `--status DEAD_CANDIDATE --procedencia` · `--orient <target> --procedencia` | — |
| Does this already exist? | `--exists <file>` | `mcview_exists` |
| Where does the system go? | `--map` | `mcview_map` |
| What code is unused? | `--status DEAD_CANDIDATE` | `mcview_status` |
| What does nothing in product code call directly (even if a test does)? | `--status NO_DIRECT_USE` (since 0.7.0) | `mcview_status` (`level: "NO_DIRECT_USE"`) |
| Where does structural debt pile up, and did this change add any? | `--debt [--since <ref>]` | — |
| Does this connection still hold? | `--locks` · `--propose <a> <b>` | `mcview_locks` |
| How do my repositories join? | `--seams` · `--bridges` | `mcview_seams` |
| What did this change do to the repo? | `--diff <ref>` | `mcview_diff` |
| What do I have to restart? | `--services` | — |
| Is this well modularized? | `--k` · `--hierarchy` · `--islands` | — |
| What actually runs? | `--runtime` | — |

Every command accepts `--json` except `--reindex`, `--version`, `--walkthrough` and `--mcp`.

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

|  | MCP | CLI (views with no MCP twin) |
|---|---|---|
| who asks | an agent, mid-task | a person, or a hook, or a script |
| what comes back | JSON, in one call | a figure, a page, a rendered report |
| the cost that matters | the warm query — facts packed in one file (current times in [docs/measurements.md](measurements.md)) | the cold build — paid per invocation unless the cache is used |

`--walkthrough`, `--atlas`, `--workshop` and `--cross` are CLI-only because an SVG or
an interactive page does not fit in a JSON-RPC result. `--k`, `--hierarchy` and `--islands`
are CLI-only because they still cost seconds. The rest —`--services`,
`--no-consumer`, `--reach`— are CLI-only for a reason that has **expired**: they were kept out
when the build cost dominated, and they now run in 0.1–20 ms. That is a scope decision waiting
to be made, not a measurement.
