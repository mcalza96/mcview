# Duplicates and copies that drifted apart

The same code written twice is not one problem but two: the twin you have
not found yet (you are about to add the third copy), and the copies that
drifted apart (same name in several files, each evolving on its own, and
nobody knows which one is current).

## Every duplicate: `mcview --duplicates`

```bash
mcview --duplicates [TARGET] [--all]
```

MCP `mcview_duplicates`. Every duplicate in the project (Type-1/2 groups
and Type-3 pairs), or only the ones touching TARGET. `--all` is accepted
and narrows nothing further. `--no-duplicates` skips this analysis in the
base view when you need the fast census card.

A duplicate is a shape, not debt: whether it is a problem depends on what
the project is for, and the tool does not know that. Report the group, the
files, and the grade; do not propose the merge on your own.

## Before writing: the twins

The full `--orient` (without `--no-twins`) carries the structural-twins
section: does this already exist in another shape? That is the
anti-duplication question, and `--exists FILE` is its cheapest form: by name
and by shape, before the write lands. A hook can ask it in milliseconds; it
is how you avoid adding the third function doing the same thing. `twins`
costs an order of magnitude on the MCP side (`mcview_orient` with `twins`
on): pay it when writing, not when orienting.

## Copies that drifted apart: homonyms and `--procedencia`

A diverged homonym is one name in several files with different shapes
behind it: each copy evolved apart. `--orient TARGET --procedencia` and
`--status DEAD_CANDIDATE --procedencia` add the git history (opt-in, with
cost): which commit orphaned a `DEAD_CANDIDATE` (or left it unused from
birth), and per diverged group the last commit per variant plus which copy
fell behind. History is verdict, not sentence: it names the commit, it does
not authorise the deletion. On a shallow clone, or with no git at all, the
field says why it is missing instead of failing: it degrades to unavailable,
never to a nonzero exit.

## One pass over death candidates: `mcview --check-dead`

```bash
mcview --check-dead --root DIR [--symbols LIST|--json-stdin] [--git]
```

Checks death candidates in one pass, classifying each match: `code`, `str`,
`doc`, `hom`. `--git` dates each symbol. The `hom` class is the drift
signal: a name alive in one file and dead in another is often a copy that
fell behind, not two independent facts.

## The liveness around the copies

```bash
mcview --status DEAD_CANDIDATE --limit N
mcview --risk
```

Symbols in the death grade, and the candidates ordered from safest to
riskiest. Read them with the temperature caveat: the weak
(`ALIVE_PRODUCT_WEAK`) and the non-product (`ALIVE_NOT_PRODUCT`) is where
entropy lives. And the standing rule: `DEAD_CANDIDATE` is a hypothesis,
never a deletion order. The chain is fail-open: when in doubt, alive.
