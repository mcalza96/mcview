"""numeric/numeric.json + numeric/git_log.txt sobre el corpus (T-RUST-03C).

Reconstrucción del generador de T-RUST-05G (era un script temporal, no un
archivo del repo) a partir del header de `numeric_parity.rs` y el orden de
llamadas que documenta, con tres cambios declarados:

1. Todo lo que venía del árbol vivo hoy viene del corpus: el stub se
   arma desde el `graph.json` recién generado, las fuentes desde
   `corpus/`, y el log de git es el extracto congelado
   `corpus/git_log.txt` (vía el parámetro `log_text` de
   `views.evolution_view`, sin invocar git). La historia queda fijada: un
   commit nuevo no mueve el golden; solo un refresh declarado del corpus.
2. Sin procedencia volátil (`commit`/`python`): el congelamiento lo dice
   git, no el JSON. Se versionan el comando registrado, la semántica del
   `root_rel` y las formas de entrada.
3. Orden canónico donde Python sumaba sobre sets (el gate regenera con dos
   semillas; las tolerancias del test cubren los desvíos ~1ulp):
   grupos ordenados antes de `nmi`/`modularity`/`describe`.

El `cfg.root` del stub se apunta al repo vivo (solo) para que
`evolution_view` compute el mismo `root_rel` registrado (prefijo que
nunca coincide); el fixture de Rust usa el centinela `<repo>` con la
misma semántica y ninguna ruta absoluta se versiona.
"""
from __future__ import annotations

import os

AQUI = os.path.dirname(os.path.abspath(__file__))

from _ctx import Ctx, dump  # noqa: E402  (lo carga oracle_dump por ruta)

INFLATIONS = (1.15, 1.2, 1.25, 1.3, 1.4, 1.6, 1.8, 2.0, 2.5)


class Sym:
    def __init__(self, d):
        self.id, self.name, self.kind = d["id"], d["name"], d["kind"]
        self.file, self.line, self.end = d["file"], d["line"], d["end"]

    @property
    def loc(self):
        return f"{self.file}:{self.line}"


class Stub:
    pass


def file_of(project, extremo):
    s = project.symbols.get(extremo)
    return s.file if s else extremo


def _matrix_json(m) -> dict:
    m = m.tocsr()
    indptr, indices, data = m.indptr, m.indices, m.data
    entries = []
    for r in range(m.shape[0]):
        for k in range(indptr[r], indptr[r + 1]):
            entries.append([r, int(indices[k]), float(data[k])])
    return {"n": m.shape[0], "ncols": m.shape[1],
            "dtype": str(m.dtype), "nnz": int(m.nnz), "entries": entries}


def _docs_tokens(views_mod, symbols, sources, nodes) -> list[list[str]]:
    """Las listas finales de subtokens que `lexical_view` construye
    (ventana `lines[line-1:min(end, line+60)]`, primeras 200 palabras
    `_PALABRA`, expansión `_subtokens`): el mismo bucle, sin floats."""
    docs = []
    for sid in nodes:
        s = symbols[sid]
        toks = (views_mod._subtokens(s.name)
                + views_mod._subtokens(s.file.rsplit("/", 1)[-1][:-3]))
        src = sources.get(s.file, "")
        if src:
            lines = src.split("\n")[s.line - 1:min(s.end, s.line + 60)]
            for w in views_mod._PALABRA.findall("\n".join(lines))[:200]:
                toks += views_mod._subtokens(w)
        docs.append(toks)
    return docs


def generate(ctx: Ctx) -> dict[str, bytes]:
    import communities as _com
    import heatmap as _heatmap
    import views as _views

    g = ctx.read_json("crates/facts/tests/golden/graph.json")
    h = ctx.read_json("crates/views/tests/golden/heatmap.json")
    p = Stub()
    p.symbols = {d["id"]: Sym(d) for d in g["symbols"]}
    p.weights = {(w["from"], w["to"]): w["weight"] for w in g["weights"]}
    p.by_file, p.by_name = {}, {}
    for sid, s in p.symbols.items():
        p.by_file.setdefault(s.file, []).append(sid)
        p.by_name.setdefault(s.name, []).append(sid)
    p.cfg = ctx.corpus_config()
    # Solo para que `evolution_view` compute el `root_rel` registrado (el
    # prefijo absoluto que nunca coincide con las líneas del log); no se
    # versiona ninguna ruta (el golden lleva el centinela `<repo>`).
    p.cfg.root = os.path.abspath(ctx.root)
    p.file_of = lambda extremo: file_of(p, extremo)
    p.levels = lambda: {k: set(v) for k, v in g["levels"].items()}
    p.sources = ctx.corpus_sources()
    p.edges = {k: list(v) for k, v in g["edges"].items()}
    p.strong_edges = {k: list(v) for k, v in g["strong_edges"].items()}
    p.roots, p.product_roots = set(g["roots"]), set(g["product_roots"])
    p.roots_by_reason = {k: list(v) for k, v in g["roots_by_reason"].items()}
    p.module_refs = {k: list(v) for k, v in g["module_refs"].items()}
    p.strong_module_refs = {k: list(v) for k, v in g["strong_module_refs"].items()}

    config = {
        "root_dirs": list(h["config"]["root_dirs"]),
        "product_dirs": list(h["config"]["product_dirs"]),
        "modules": {k: list(v) for k, v in sorted(h["config"]["modules"].items())},
        "areas": {k: list(v) for k, v in sorted(h["config"]["areas"].items())},
    }

    nodes = _com.nodes_of(p)
    docs_tokens = _docs_tokens(_views, p.symbols, p.sources, nodes)
    lex = _views.lexical_view(p, nodes)
    with open(os.path.join(ctx.corpus, "git_log.txt"), encoding="utf-8") as fh:
        log_text = fh.read()
    evo = _views.evolution_view(p, nodes, os.path.abspath(ctx.root),
                               log_text=log_text)
    adj = _com.adjacency(p, nodes)
    comb = _views.combine(adj, lex, evo)

    cluster = {}
    for infl in INFLATIONS:
        grupos = _com.cluster(p, inflation=infl)
        cluster[f"{infl}"] = [sorted(gr) for gr in grupos]
    sweep = _com.sweep_k(p)
    groups14 = [set(gr) for gr in cluster["1.4"]]
    ordered14 = [sorted(gr) for gr in groups14]
    _, idx_m, a_m = _com._matrix(p)
    mod_matrix = _com.modularity(ordered14, idx_m, a_m)
    idx_s = {n: i for i, n in enumerate(nodes)}
    mod_sweep = _com.modularity(ordered14, idx_s, adj)
    submodules = _com.submodules(p)
    merges = _com.merges(p)
    islands = _com.islands(p)
    contrast = _com.contrast(p, groups14)
    rank = _heatmap.pagerank(p)
    describe = [d for gr in groups14 if len(gr) >= 6
                for d in [_com.describe(p, sorted(gr), rank)]]
    purity14 = _views.purity(groups14, nodes, p)
    nmi14 = _views.nmi(ordered14, p)
    combined_groups = _com._mcl_on(comb, nodes, 1.4)
    combined_sorted = [sorted(gr) for gr in combined_groups]
    purity_c = _views.purity(combined_groups, nodes, p)
    nmi_c = _views.nmi(combined_sorted, p)

    out = {
        "provenance": {
            "graph": "crates/facts/tests/golden/graph.json "
                     "(symbols/weights en orden del golden)",
            "config": "root_dirs/product_dirs/modules/areas del cfg del "
                      "corpus (mismo contenido que heatmap.json); cfg.root "
                      "apuntado al repo al generar (no versionado)",
            "sources": "textos del corpus; solo docs_tokens (ventana + "
                       "_PALABRA + _subtokens, exactamente las líneas de "
                       "views.lexical_view) se versionan aquí",
            "git_log_command": "git -C <repo> log -400 --name-only "
                               "--pretty=format:%H -- <root_rel>",
            "git_log_root_rel": "cfg.root.replace(repo + '/', ''); con "
                                "cfg.root == <repo> el prefijo absoluto nunca "
                                "coincide con las líneas relativas del log; "
                                "el fixture de Rust pasa el centinela "
                                "'<repo>' con la misma semántica",
            "git_log": "congelado en selfcheck/oracle/corpus/git_log.txt; "
                       "copiado tal cual a crates/.../numeric/git_log.txt",
        },
        "config": config,
        "root_rel": "<repo>",
        "nodes": nodes,
        "docs_tokens": docs_tokens,
        "lexical": _matrix_json(lex),
        "evolution": _matrix_json(evo),
        "adjacency": _matrix_json(adj),
        "combine": _matrix_json(comb),
        "cluster": cluster,
        "sweep_k": sweep,
        "modularity_cluster_1p4": {"matrix": mod_matrix, "sweep": mod_sweep},
        "submodules": submodules,
        "merges": merges,
        "islands": islands,
        "contrast_1p4": contrast,
        "describe_1p4_ge6": describe,
        "purity_1p4": purity14,
        "nmi_1p4": nmi14,
        "combined_mcl_1p4": {"groups": combined_sorted,
                             "purity": purity_c, "nmi": nmi_c},
    }
    return {
        "crates/views/tests/golden/numeric/numeric.json": dump(out),
        "crates/views/tests/golden/numeric/git_log.txt":
            log_text.encode("utf-8"),
    }
