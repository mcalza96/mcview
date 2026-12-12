# Corpus congelado del oráculo (T-RUST-03C, decisión M-85 del PO)

Los goldens de `crates/*/tests/golden/` NO se calculan sobre el árbol vivo:
se calculan sobre este snapshot. Un cambio en un `.py` fuera de este
directorio no mueve ningún golden.

## Contenido

- `corpus.toml`: la config que el oráculo lee (en vez del `mcview.toml`
  vivo). Es la config viva al momento del snapshot, SIN la clave
  `[project].root` (así `config.load` usa este directorio como raíz) y sin
  exclusiones propias.
  - Nota: `check_portability` prohíbe versionar un `.toml` con
    `[project].root` dentro del árbol; por eso este archivo se llama
    `corpus.toml` y no declara `root`.
- `git_log.txt`: el extracto de historial que `views.evolution_view`
  consume, registrado con el mismo comando que documenta
  `crates/views/tests/numeric_parity.rs`:
  `git -C <repo> log -400 --name-only --pretty=format:%H -- <repo-abspath>`
  (con `cfg.root == repo`, el prefijo nunca coincide: la semántica
  registrada queda intacta y ninguna ruta absoluta se versiona en el
  golden; el fixture de Rust usa el centinela `<repo>`).
- El espejo de los `.py` analizados, con sus rutas relativas intactas
  (p. ej. `extraction/core.py`): así los goldens nombran los mismos
  archivos que el árbol vivo.

## Refrescar (solo a propósito, en el mismo commit que los goldens)

Desde la raíz del repo, con el árbol limpio en el commit a congelar:

```
$ rm -rf selfcheck/oracle/corpus && mkdir -p selfcheck/oracle/corpus
$ git ls-files '*.py' | grep -v '^crates/' | grep -v '^selfcheck/oracle/' \
    | while IFS= read -r f; do
    mkdir -p "selfcheck/oracle/corpus/$(dirname "$f")"
    git show "HEAD:$f" > "selfcheck/oracle/corpus/$f"
  done
$ grep -v '^root = "\."$' mcview.toml \
    | grep -v '^patterns = \["^selfcheck/oracle/"\]$' \
    | grep -v '^# El oráculo no se analiza a sí mismo' \
    | grep -v '^# generadores (' \
    | grep -v '^# y el snapshot congelado (' \
    | grep -v '^# fuera del árbol vivo' \
    > selfcheck/oracle/corpus/corpus.toml
$ REPO="$(pwd)"
$ git -C "$REPO" log -400 --name-only --pretty=format:%H -- "$REPO" \
    > selfcheck/oracle/corpus/git_log.txt
$ python3 selfcheck/oracle_dump.py   # regenera todos los goldens in place
```

Después: `cargo test --workspace`, gate completo, y los conteos que
muevan literales duros de los tests se actualizan medidos, no adivinados.

Notas: `selfcheck/oracle/` se excluye para que los generadores no se
analicen a sí mismos. Si el congelamiento incluye fixes de producto aún
no commiteados, copia del worktree en vez de `git show HEAD:$f`: el
snapshot debe quedar byte-idéntico a los `.py` del commit que lo
congela (salvo `crates/` y `selfcheck/oracle/`).
