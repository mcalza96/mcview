Ver .agent-relay/README.md (agent-relay: skill, registro, ORG y FLUJO).

## Mapas

Usa estos mapas antes de escribir código; cita en tu reporte el comando y la salida de cada uno:

- **mcview (crates Rust):** `mcview --project rust --orient <crate|símbolo> --no-twins` — usa `mcview.rust.toml` (raíz) y muestra forma, masa, cohesión y quién usa el módulo; `DEAD_CANDIDATE` es una hipótesis, nunca una orden de borrar.
- **mcview (Python):** `mcview --orient <módulo|ruta|símbolo> --no-twins` — usa `mcview.toml`; antes de crear una función, `mcview --exists <archivo>` (revisa si el contenido del archivo ya existe en el repo); antes de entregar, `mcview --diff origin/main`.
- **codegraph:** `codegraph init -i` (una vez por worktree), `codegraph_context "<tarea>"` primero, `codegraph_callers` / `codegraph_impact <símbolo>` antes de cambiar una firma y `codegraph_trace` para seguir un flujo — dónde está un símbolo y quién lo llama.
- Si un mapa contradice al código, gana el código y anotas la discrepancia en la bitácora.
