# MCP (`mcview --mcp`): the real tools

Source: the server `tools/list` (stdio JSON-RPC with `initialize`,
`tools/list` and `tools/call`). Every tool named here shows up in that
list; if you need one that is not here, do not invent it: ask `tools/list`.

Pass `projectPath` with the absolute repo path when the server attends more
than one project; otherwise it works on the directory where it started.

## Covered (answer with real computation)

| Tool | Arguments | Answers |
|---|---|---|
| `mcview_orient` | `target` (required), `flow`, `twins`, `impact`, `full`, `project`, `projectPath` | A long answer is abbreviated and says what was left out; `full: true` returns it whole. Card of the area: mass, cohesion, life, who uses it, dependencies, entries, guards, reach and one concrete path. It is the FIRST one you call. `flow: true` adds the route (how you get in, what it crosses, where it reaches). `twins` costs an order of magnitude: turn it on when writing. `impact: true` on a symbol target (since 0.7.0) answers only what breaks if that function changes: the complete firm chain that reaches it. Since 0.7.0 it comes compact — one product row per line, `product_files` (paths only, sorted) right after the header, the non-product side summarized as its total plus `other_files` routes, and one `scope` block (measured root, files per language, whether tests are declared in `[areas]`). Since 0.7.0 each product row also carries `uses_line`/`uses_text` (the real use line and its text, cut to 120 chars) and the answer an `evidence` block (steps followed by class; ambiguous uses of the whole chain, zero as zero, split by listed files). |
| `mcview_process` | `target` (required; `project▸point` crosses repos), `to`, `all`, `runtime`, `depth`, `project`, `projectPath` | What happens and in what order. `to` does not prune; `all` gives the SET (incompatible with `to`); `runtime` marks what was seen; `depth` defaults to `4`. |
| `mcview_route` | `name`, `projectPath` | The DAG holding every path between two workspace points, exact chokepoints and crossings between repos. Without `name` it lists the declared ones. |
| `mcview_blueprint` | `project`, `projectPath` | Nodes, edges with both counts, doors and cuts, with `responsibility` empty: that field is your work. Contract: do not add a node or an edge that is not here. |
| `mcview_map` | `limit`, `project`, `projectPath` | Mass per file. Read it with its caveat: centrality, not importance. |
| `mcview_status` | `level`, `limit`, `project`, `projectPath` | Symbols in one liveness grade (`ALIVE_PRODUCT`, `ALIVE_PRODUCT_WEAK`, `ALIVE_NOT_PRODUCT`, `ALIVE_BY_NESTING`, `DEAD_CANDIDATE`), with the rows and order of `--status`. `aviso_config` appears when `mcview.toml` declares fewer roots than `--init` would detect today. Without `level`, the summary census. |
| `mcview_locks` | `from`, `to`, `project`, `projectPath` | Declared contracts; with `from` and `to` it proposes where to place one and emits the TOML. A row with `mistyped` is badly written: it names the fields that are not text. When it checks, `exit_code` is the code `--locks` exits with: 1 if a lock is BROKEN or badly written; `broken` counts only the BROKEN ones. |
| `mcview_primitives` | `project`, `projectPath` | Functions reimplementing a primitive declared outside its canonical implementation. |
| `mcview_seams` | `workspace`, `project`, `projectPath` | Literals joining projects; with `workspace` it adds `bridges`, the same as `--bridges --json`, with the shared state (same table touched without calling each other). |
| `mcview_duplicates` | `target`, `all`, `project`, `projectPath` | EVERY duplicate (Type-1/2 groups and Type-3 pairs), or only the ones touching `target`. |
| `mcview_latency` | `target` (required), `depth`, `project`, `projectPath` | Which awaits block a Next navigation: parallelisable serials, seams reached more than once, and awaits before the first boundary. Structure, not timings. |
| `mcview_exists` | `name` or `content`, `path`, `lang`, `project`, `projectPath` | Does this already exist? Pass a `name` to list its exact definitions, or pass the draft text as `content` and its future path as `path` (or `lang`) to compare it by name and by shape. Python, TypeScript, Rust and Go. The cheapest anti-duplication question: call it before writing a new function or file. |
| `mcview_diff` | `ref` (required), `fan_in`, `from`, `limit`, `project`, `projectPath` | What a change did to the structure against a git ref; the same object as `--diff REF --json`. Call it before delivering. |

## Listed but not served: use the CLI

`mcview_init` shows up in `tools/list` only to say how to start: the server
does not write configs. Use the binary: `mcview --init [--force]` proposes the
configuration, and you review it before believing a number.

## Shape of a call

```json
{"jsonrpc": "2.0", "id": 2, "method": "tools/call",
 "params": {"name": "mcview_orient",
            "arguments": {"target": "CLI", "twins": false}}}
```

An unknown tool answers `unknown tool: ...`; an `arguments` object of the
wrong type answers as the Python one did (`'...' object has no attribute
'get'`). Read those errors for what they are: the call was wrong, not the
repo.
