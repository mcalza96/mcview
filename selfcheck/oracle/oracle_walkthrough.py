"""walkthrough.json sobre el corpus (T-RUST-03C, alcance M-124).

Movido desde `crates/views/tests/gen_oracle_walkthrough.py` (borrado) sin
cambiar el cálculo: los cortes/caveats salen del blueprint sobre el stub
canónico armado desde el `graph.json` recién generado (el mismo patrón que
`oracle_atlas`: floats y órdenes de inserción reproducibles entre semillas),
y `verify` corre contra el proyecto real del corpus (el mismo camino que
`mcview --walkthrough` recorre: solo la vacuidad de cada blanco y el texto
del error viajan al golden, nunca un orden de set). `draw` es puro sobre
(spec, cuts, caveats).

Las fixtures TOML (`walkthrough_valid.toml`, `walkthrough_bad_cut.toml`)
son ENTRADAS escritas a mano —el SPEC bajo prueba—, no salidas: se leen del
árbol versionado (`ctx.root`) y el gate las salta vía INPUTS. Sin
dependencia del árbol vivo: el oráculo nunca lee `mcview.toml`.
"""
from __future__ import annotations

import os

AQUI = os.path.dirname(os.path.abspath(__file__))

from _ctx import Ctx, dump  # noqa: E402  (lo carga oracle_dump por ruta)


class Sym:
    def __init__(self, d):
        self.id, self.name, self.kind = d["id"], d["name"], d["kind"]
        self.file, self.line, self.end = d["file"], d["line"], d["end"]

    @property
    def loc(self):
        return f"{self.file}:{self.line}"


class Stub:
    pass


def generate(ctx: Ctx) -> dict[str, bytes]:
    import blueprint as _bp
    import heatmap as _heatmap
    import walkthrough as _wt

    g = ctx.read_json("crates/facts/tests/golden/graph.json")
    p = Stub()
    p.symbols = {d["id"]: Sym(d) for d in g["symbols"]}
    p.edges = {k: list(v) for k, v in g["edges"].items()}
    p.strong_edges = {k: list(v) for k, v in g["strong_edges"].items()}
    p.weights = {(w["from"], w["to"]): w["weight"] for w in g["weights"]}
    p.roots, p.product_roots = set(g["roots"]), set(g["product_roots"])
    p.roots_by_reason = {k: set(v) for k, v in g["roots_by_reason"].items()}
    p.levels = lambda: {k: set(v) for k, v in g["levels"].items()}  # noqa: E731
    p.cfg = ctx.corpus_config()

    rank = _heatmap.pagerank(p)
    r = _bp.build(p, rank)

    golden = os.path.join(ctx.root, "crates", "views", "tests", "golden")
    spec_valid = _wt.load(os.path.join(golden, "walkthrough_valid.toml"))
    spec_bad = _wt.load(os.path.join(golden, "walkthrough_bad_cut.toml"))

    project = ctx.corpus_project()
    failures_valid = _wt.verify(project, spec_valid)
    failures_bad = _wt.verify(project, spec_bad)
    svg = _wt.draw(spec_valid, r["cuts"], r["caveats"])

    payload = {
        "cuts": r["cuts"],
        "caveats": [[k, v] for k, v in r["caveats"].items()],
        "svg": svg,
        "failures_valid": failures_valid,
        "failures_bad": failures_bad,
    }
    return {"crates/views/tests/golden/walkthrough.json": dump(payload)}
