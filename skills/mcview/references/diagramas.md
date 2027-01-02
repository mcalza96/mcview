# Diagrams for someone who will not read the code

One of the six situations: you have to explain it to somebody who will not
read the code. Every box and every arrow below comes from a measurement, not
from what you believe happens. The contract is the same everywhere: do not
add a node or an edge the measurement did not list.

## The modules: `mcview --diagram`

```bash
mcview --diagram > modules.html
mcview --diagram --svg > modules.svg
```

Modules (declared ones, or folders) and the firm edges between them: by
default at most 3 outgoing edges per module, strongest first. `--min-refs N`
keeps only edges of weight at least N. If an edge is not in it, it does not
go in the drawing.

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
