# -----------------------------------------------------------------------------
# mcview/ — portable entropy module
# -----------------------------------------------------------------------------
"""Picks the parser according to the language declared in the `.toml`.

It lives in its own file —and not inside `core`— so the core does NOT import the TypeScript
side. If it did, a Python project would load tree-sitter at startup and an optional dependency
would become mandatory; worse, any error in the new parser would break the old path. Here the
import is lazy: the Python side never executes it.
"""
from __future__ import annotations

import core as _core

# Every `language` a `.toml` may declare. Anything else is a typo (or a
# language that does not exist yet) and must fail here — the chokepoint —
# instead of measuring the tree as Python in silence.
VALID_LANGUAGES = ("python", "typescript", "rust")


def make_project(cfg, file_cache: dict | None = None):
    lang = getattr(cfg, "language", "python")
    if lang == "typescript":
        from ts import TSProject

        return TSProject(cfg)
    if lang == "rust":
        # puente desechable (D-14); se retira en el corte a Rust
        from rs import RSProject

        return RSProject(cfg)
    if lang == "python":
        return _core.Project(cfg, file_cache=file_cache)
    raise ValueError(
        f"mcview: language desconocido: {lang!r}. "
        f"Válidos: {', '.join(VALID_LANGUAGES)}."
    )
