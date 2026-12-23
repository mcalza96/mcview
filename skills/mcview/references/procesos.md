# Processes: what happens and in what order

A graph tells you who calls whom; this tells you what happens first. Three
CLI views (and their MCP twins) cover it; `references/cli.md` and
`references/mcp.md` hold the full flag tables.

## The narrative: `mcview --sequence`

```bash
mcview --sequence TARGET [--depth N] [--runtime]
mcview --sequence TARGET --to DEST [--decisions [--no-collapse]]
mcview --sequence TARGET --all
```

MCP `mcview_process`. Without `--to` the narrative prunes by mass and says
so; that is the small story, not the whole truth. With `--to` there is no
pruning on the way to the destination: everything that leads there and
nothing else. `--all` answers the other question: the full SET the entry
reaches, with its weight per working line (incompatible with `--to`).
`--depth N` sets how deep it descends (default `4`). With `--to`, `--decisions` pulls the
tested forks apart from the reference-share ranking: calls in different
branches of the same conditional. `--no-collapse` keeps the `--to` plus
`--decisions` output unfolded. `--decisions` takes both ends as
`project▸target`, even in a repository with a single project.

Read it with its caveats: the sequence is the written order, not the
executed one. A call inside an `if` shows up even when it never runs; a call
dispatched by name never shows up even when it always runs. Only unambiguous
edges descend: where the target is picked by name (dispatch, seam), no edge
crosses, and a narrative bridging it invents a call.

## Across repos: `mcview --route`

```bash
mcview --route NAME
mcview --seams
mcview --bridges
```

MCP `mcview_route` (without `name` it lists the declared routes),
`mcview_seams`. Repositories join through strings, not calls: shared tables,
route names, tool names. That is exactly where call-graph analysis stops, so
these views read the declared seams: the DAG holding every path between two
workspace points, the literals joining projects, how the workspace projects
join.

What `[seams]` declares, per project:

| Key | Matches | Python | TypeScript |
|---|---|---|---|
| `exports_tool` | decorators: `@tool(name="x")`; a method is declared whole, `"mcp.tool"` | yes | no |
| `exports_route` | router variables: `@router.get("/x")`, with the prefix of every mount | yes | no |
| `exports_route_files`, `exports_route_base` | file names whose path is the route (`route.ts` under `app`) | no | yes |
| `touches_table`, `touches_rpc` | methods whose first argument is the name: `db.table("x")` | yes | yes |
| `consumes_route` | prefixes of the paths asked for: `"/api/v1/"` | yes | yes |
| `consumes_tool` | patterns, anchored at the start | yes | yes |
| `inert`, `selectors` | for `--reach`: who mentions a tool without offering it, or who does offer it | yes | no |

Only a literal the code gives whole counts: `f"{BASE}/api/x"` does,
`f"/api/x/{id}"` does not. A route whose prefix cannot be read (nobody mounts
the router, a computed prefix, a Flask blueprint) is left out. Tests export and
touch nothing. Rust and Go have no detection.

## What blocks: `mcview --latency`

```bash
mcview --latency ROUTE [--depth N]
```

MCP `mcview_latency`. It follows one navigation (the proxy or middleware
matcher covering the route, then the layouts down to the leaf page or route
handler) and reports three sections: waits in series (consecutive awaits in
a function the chain reaches that could run in parallel, each with the link
bringing it in), repeated seams (the same seam reached more than once), and
before the first boundary (waits no loading placeholder covers). Client
modules run apart: they paint after. Structure, not timings: a conditional
wait shows up even when it never runs.

## What runs: `mcview --services` and `--runtime`

```bash
mcview --services
```

What runs in each process: the operational answer (what to restart if you
touch this). And `--runtime` on the sequence marks what was seen executing
(`✓`) against what was not observed (`·`): it confirms, never discards. Not
observed may sit behind an `if`, outside the probe window, or in a process
with no probe. Before believing an empty census, check it measured anything.
