# Diagrams for someone who will not read the code

One of the six situations: you have to explain it to somebody who will not
read the code. Every box and every arrow below comes from a measurement, not
from what you believe happens. The contract is the same everywhere: do not
add a node or an edge the measurement did not list.

## The skeleton: `mcview --blueprint`

```bash
mcview --blueprint
```

MCP `mcview_blueprint`. Nodes, edges with both counts, doors and cuts. The
`responsibility` field comes back empty: that field is your work, the one
thing the measurement cannot write. Everything else is fixed: if it is not
in the blueprint, it does not go in the drawing.

## The route as a figure: `--mermaid`

```bash
mcview --orient TARGET --flow --mermaid sequence
mcview --orient TARGET --flow --mermaid map
mcview --sequence TARGET --mermaid sequence
```

The sequence of the route, or the neighbourhood of working lines, rendered
as Mermaid. Same data as the text views, another shape: use it when the
reader needs the order at a glance. `--html` gives the self-contained page
instead of text.

## The whole map: `mcview --atlas`

```bash
mcview --atlas [--workshop|--from SURFACE]
```

The interactive map. `--from` narrows it to one door, `--workshop` to the
whole workshop. It does not fit in a JSON-RPC result, so it stays CLI-only:
that is a shape constraint, not a scope decision.

## A declared journey: `mcview --walkthrough`

```bash
mcview --walkthrough SPEC [--png FILE]
```

The journey as a figure, from a spec you write; `--png` dumps it to an
image. Same rule as the atlas: an image does not fit in `tools/call`, so it
stays on the CLI.

## What the drawing does NOT claim

- Only unambiguous edges descend. An `unambiguous: 0` edge resolved on a
  name several symbols share: draw it dashed or leave it out.
- Where there is a cut (dispatch, seam), the target is picked by name and
  no edge crosses it. A figure bridging it invents a call.
- The sequence is the written order, not the executed one; `--runtime`
  marks what was seen, and what was not observed may simply sit behind an
  `if`. See `references/procesos.md`.
- Cite every figure with its caveat and its `file:line` chain, so the reader
  can verify it by reading three functions. A figure without a caveat is the
  failure mode this tool exists to prevent.
