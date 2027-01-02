# Processes: what happens and in what order

A graph tells you who calls whom; this tells you what happens first.
`mcview --sequence` (MCP `mcview_process`) answers it; `references/cli.md` and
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

## Across repos

Repositories join through strings, not calls: shared tables, route names,
tool names. That is exactly where call-graph analysis stops, so the seams
each project declares are read too. In a workspace, `--sequence` takes
`project▸target` on either end, and `--orient TARGET --flow --cross` adds the
other projects. A seam literal (a table, a route, a tool name) is also a
valid `--orient` target.

What `[seams]` declares, per project:

| Key | Matches | Python | TypeScript |
|---|---|---|---|
| `exports_tool` | decorators: `@tool(name="x")`; a method is declared whole, `"mcp.tool"` | yes | no |
| `exports_route` | router variables: `@router.get("/x")`, with the prefix of every mount | yes | no |
| `exports_route_files`, `exports_route_base` | file names whose path is the route (`route.ts` under `app`) | no | yes |
| `touches_table`, `touches_rpc` | methods whose first argument is the name: `db.table("x")` | yes | yes |
| `consumes_route` | prefixes of the paths asked for: `"/api/v1/"` | yes | yes |
| `consumes_tool` | patterns, anchored at the start | yes | yes |

Only a literal the code gives whole counts: `f"{BASE}/api/x"` does,
`f"/api/x/{id}"` does not. A route whose prefix cannot be read (nobody mounts
the router, a computed prefix, a Flask blueprint) is left out. Tests export and
touch nothing. Rust and Go have no detection.

## What was seen running: `--runtime`

`--runtime` on the sequence marks what was seen executing (`✓`) against what
was not observed (`·`): it confirms, never discards. Not observed may sit
behind an `if`, outside the probe window, or in a process with no probe.
Before believing an empty census, check it measured anything.
