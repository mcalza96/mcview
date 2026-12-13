"""graph_helpers.json: paridad de `graph/paths.py`, `contracts.py` y `markov.py` (T-RUST-03D).

Sobre el corpus congelado, con el proyecto vivo (igual que `oracle_facts`):
caminos + guardas para sumideros/raíces declarados, `verify` sobre pares
fijos que cubren PASS/BROKEN/SUSPECT/EMPTY en las tres clases, y la cadena
completa (transiciones, visitas esperadas, decisiones, bifurcaciones).

Canonicidad (el gate regenera con dos semillas y compara byte a byte):
* `paths`/`guards`: el propio Python ya ordena ambos extremos — se
  exporta tal cual.
* `contracts`: pares FIJOS (ids del corpus) con camino estable entre
  semillas (verificado: BFS canónico ordenado coincide con Python en
  ambos). `callers_of` es set en Python: aquí sale ordenado.
* `transitions`: Python ordena por `-p` estable y el empate queda al orden
  de inserción (sigue el `os.walk`); aquí se desempata por destino.
* `decisions`: mismo caso en el peso; aquí se desempata por id.
* `forks`: Python sale en orden de inserción del `call_order` (orden del
  walk); aquí se ordena por `(id, condicional)`.
* `expected_visits`: la entrada ya sale ordenada desde Python; el dict se
  vuelca con claves ordenadas.

Sin procedencia versionada ni rutas absolutas: ids relativos igual que
`graph.json`. Sin TS fixture: el gate no admite deltas nuevos sin tocar
su lógica, y el par TS necesita `tree_sitter`.
"""
from __future__ import annotations

import os

AQUI = os.path.dirname(os.path.abspath(__file__))

from _ctx import Ctx, dump  # noqa: E402  (lo carga oracle_dump por ruta)

TOP_SINKS = 8
TOP_LEN = 12
GUARD_THRESHOLD = 0.30
ENTRY_DAMPING = 0.85
DECISION_THRESHOLD = 0.98
DECISION_MIN_BRANCHES = 2

SERVE = "mcp_server.py:721:serve"
NEWEST = "mcp_server.py:219:_newest"
CALL = "mcp_server.py:455:call"
WEAVE = "mcp_server.py:244:weave"
MISS = "mcp_server.py:291:_Missing"
GET = "mcp_server.py:234:get"
SIL = "gate.py:39:_silently"
MAIN = "gate.py:45:main"
PROJ = "extraction/core.py:405:Project"
MAKE = "extraction/factory.py:16:make_project"
RES = "mcp_server.py:269:_resolve_config"

# (nombre, src, dst, kind, guarantee): fijos del corpus, cubren las tres
# clases × PASS/BROKEN/SUSPECT más los tres EMPTY. Camino estable entre
# semillas 0/12345 (verificado en el reporte de T-RUST-03D).
PAIRS = [
    ("cannot_reach_roto", {SERVE}, {NEWEST}, "cannot_reach", set()),
    ("cannot_reach_cerrado", {SIL}, {GET}, "cannot_reach", set()),
    ("cannot_reach_sospechoso", {MAIN}, {GET}, "cannot_reach", set()),
    ("crosses_pasa", {GET}, {PROJ}, "crosses", {MAKE}),
    ("crosses_roto", {SERVE}, {NEWEST}, "crosses", {MISS}),
    ("crosses_sospechoso", {SERVE}, {NEWEST}, "crosses", {CALL}),
    ("requires_pasa", {SERVE}, {NEWEST}, "requires", {CALL}),
    ("requires_roto", {CALL, SERVE}, {MISS}, "requires", {RES}),
    ("vacio_sumidero", {SERVE}, set(), "crosses", {CALL}),
    ("vacio_garantia", {SERVE}, {NEWEST}, "crosses", set()),
    ("vacio_traga_sumidero", {SERVE}, {NEWEST}, "crosses", {NEWEST}),
]


def _canon_branches(branches):
    return sorted(branches, key=lambda jp: (-jp[1], jp[0]))


def generate(ctx: Ctx) -> dict[str, bytes]:
    import contracts as _contracts
    import heatmap as _heatmap
    import markov as _markov
    import paths as _paths

    project = ctx.corpus_project()
    # Igual que `oracle_facts._graph_json`: el orden de inserción sigue el
    # walk, así que se canoniza antes de sumar floats.
    project.symbols = dict(sorted(project.symbols.items()))
    project.weights = dict(sorted(project.weights.items()))
    rank = _heatmap.pagerank(project)

    sinks = {s for s, _ in sorted(rank.items(), key=lambda kv: (-kv[1], kv[0]))[:TOP_SINKS]}
    roots = set(project.product_roots)
    paths = _paths.paths_to(project, sinks, roots, top=TOP_LEN)
    guards = _paths.discovered_guards(paths, project, GUARD_THRESHOLD)

    contracts = []
    for name, src, dst, kind, guarantee in PAIRS:
        r = _contracts.verify(project, set(src), set(dst), kind, set(guarantee))
        contracts.append({
            "name": name,
            "src": sorted(src), "dst": sorted(dst),
            "kind": kind, "guarantee": sorted(guarantee),
            "verdict": r["verdict"],
            "path": list(r["path"]) if r.get("path") is not None else None,
            "evidence": r.get("evidence"),
            "why": r.get("why"),
        })

    transitions = _markov.transitions(project)
    canon_trans = {i: _canon_branches(br) for i, br in transitions.items()}
    entry = set(project.product_roots)
    visits = _markov.expected_visits(transitions, entry, ENTRY_DAMPING)
    decisions = _markov.decisions(transitions, visits, DECISION_THRESHOLD,
                                  DECISION_MIN_BRANCHES)
    canon_dec = sorted(decisions, key=lambda d: (-d["weight"], d["id"]))
    forks = _markov.forks(project)
    canon_forks = sorted(forks, key=lambda b: (b["id"], b["conditional"]))

    golden = {
        "paths": {
            "sinks": sorted(sinks), "roots": sorted(roots), "top": TOP_LEN,
            "paths": [list(c) for c in paths],
        },
        "guards": {
            "threshold": GUARD_THRESHOLD,
            "guards": [
                {"id": g["id"], "name": g["name"], "loc": g["loc"],
                 "fraccion": g["fraccion"], "en": g["en"], "from": g["from"]}
                for g in guards
            ],
        },
        "contracts": contracts,
        "markov": {
            "seams": sorted(_markov.seam_pairs(project)),
            "transitions": {
                i: [[j, p] for j, p in br] for i, br in sorted(canon_trans.items())
            },
            "visits": {
                "entry": sorted(entry), "damping": ENTRY_DAMPING,
                "visits": {sid: v for sid, v in sorted(visits.items())},
            },
            "decisions": {
                "threshold": DECISION_THRESHOLD,
                "min_branches": DECISION_MIN_BRANCHES,
                "decisions": [
                    {"id": d["id"],
                     "branches": [[j, p] for j, p in d["branches"]],
                     "largest": d["largest"], "weight": d["weight"]}
                    for d in canon_dec
                ],
            },
            "forks": [
                {"id": b["id"], "conditional": b["conditional"],
                 "options": [{"branch": o["branch"], "targets": list(o["targets"])}
                             for o in b["options"]]}
                for b in canon_forks
            ],
        },
    }
    return {"crates/facts/tests/golden/graph_helpers.json": dump(golden)}
