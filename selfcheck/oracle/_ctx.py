"""Contexto compartido de los generadores del oráculo (T-RUST-03C).

El corpus congelado (`selfcheck/oracle/corpus/`) es el único árbol que el
oráculo analiza; el árbol vivo aporta el código que analiza (vía
`_layers`) y los fixtures que no se analizan (TS fixture, seams
synthetic). Cada módulo expone `generate(ctx) -> dict[relpath, bytes]`
con rutas relativas al repo; `oracle_dump.py` las escribe in place o bajo
`--dest` con la misma jerarquía.
"""
from __future__ import annotations

import json
import os


class Ctx:
    def __init__(self, root: str, dest: str | None = None):
        self.root = root
        self.corpus = os.path.join(root, "selfcheck", "oracle", "corpus")
        self.corpus_toml = os.path.join(self.corpus, "corpus.toml")
        self.live_toml = os.path.join(root, "mcview.toml")
        # Destino espejo: in place cuando es el repo, tempdir en el gate.
        self.dest = dest if dest is not None else root

    # -- entradas ------------------------------------------------------
    def corpus_config(self):
        import config as _config

        return _config.load(self.corpus_toml)

    def corpus_sources(self) -> dict[str, str]:
        """{rel: texto} de cada `.py` del corpus (rutas relativas intactas)."""
        out: dict[str, str] = {}
        for dirpath, dirnames, filenames in os.walk(self.corpus):
            dirnames.sort()
            for fn in sorted(filenames):
                if not fn.endswith(".py"):
                    continue
                abs_p = os.path.join(dirpath, fn)
                rel = os.path.relpath(abs_p, self.corpus)
                with open(abs_p, encoding="utf-8") as fh:
                    out[rel] = fh.read()
        return out

    def corpus_project(self):
        """El proyecto vivo (código actual) sobre los datos congelados."""
        import factory as _factory

        return _factory.make_project(self.corpus_config())

    def read_input(self, rel: str) -> bytes:
        """Un golden recién generado en este mismo `dest` (fresco, no versionado)."""
        with open(os.path.join(self.dest, rel), "rb") as fh:
            return fh.read()

    def read_json(self, rel: str):
        return json.loads(self.read_input(rel).decode("utf-8"))


def dump(payload, compact: bool = False) -> bytes:
    """El formato de todos los goldens: claves ordenadas, indent 2, utf-8."""
    if compact:
        text = json.dumps(payload, sort_keys=True, ensure_ascii=False,
                          separators=(",", ":")) + "\n"
    else:
        text = json.dumps(payload, sort_keys=True, indent=2,
                          ensure_ascii=False) + "\n"
    return text.encode("utf-8")
