# MCP (`mcview --mcp`): las herramientas reales

Fuente: `tools/list` del servidor (stdio JSON-RPC con `initialize`,
`tools/list` y `tools/call`). Toda herramienta nombrada aquí aparece en esa
lista; si necesitas una que no está, no la inventes: pregunta `tools/list`.

Pasa `projectPath` con la ruta absoluta del repo cuando el servidor atiende
más de un proyecto; si no, trabaja sobre el directorio donde partió.

## Portadas (responden con cómputo real)

| Herramienta | Argumentos | Responde |
|---|---|---|
| `mcview_orient` | `target` (requerido), `flow`, `twins`, `project`, `projectPath` | Ficha del área: masa, cohesión, vida, quién usa, dependencias, entradas, guardias, alcance y un camino concreto. Es la PRIMERA que llamas. `twins` cuesta un orden de magnitud: actívalo al escribir. |
| `mcview_process` | `target` (requerido; `proyecto▸punto` cruza repos), `to`, `all`, `runtime`, `depth`, `project`, `projectPath` | Qué pasa y en qué orden. `to` no poda; `all` da el SET (incompatible con `to`); `runtime` marca lo visto; `depth` por defecto `4`. |
| `mcview_route` | `name`, `projectPath` | El DAG que contiene todo camino entre dos puntos del workspace, chokepoints exactos y cruces entre repos. Sin `name` lista las declaradas. |
| `mcview_blueprint` | `project`, `projectPath` | Nodos, aristas con sus dos conteos, puertas y cortes, con `responsibility` vacío: ese campo es tu trabajo. Contrato: no agregues nodo ni arista que no esté aquí. |
| `mcview_map` | `limit`, `project`, `projectPath` | Masa por archivo. Léela con su caveat: centralidad, no importancia. |
| `mcview_status` | `level`, `limit`, `project`, `projectPath` | Símbolos en un grado de vida (`ALIVE_PRODUCT`, `ALIVE_PRODUCT_WEAK`, `ALIVE_NOT_PRODUCT`, `ALIVE_BY_NESTING`, `DEAD_CANDIDATE`). Sin `level`, el censo resumido. |
| `mcview_locks` | `from`, `to`, `project`, `projectPath` | Contratos declarados; con `from` y `to` propone dónde poner uno y emite el TOML. |
| `mcview_primitives` | `project`, `projectPath` | Funciones que reimplementan una primitiva declarada fuera de su implementación canónica. |
| `mcview_seams` | `workspace`, `limit`, `project`, `projectPath` | Literales que unen proyectos; con `workspace` agrega estado compartido (misma tabla tocada sin llamarse). |
| `mcview_duplicates` | `target`, `all`, `project`, `projectPath` | TODOS los duplicados (grupos Type-1/2 y pares Type-3), o solo los que tocan `target`. |
| `mcview_latency` | `target` (requerido), `depth`, `project`, `projectPath` | Qué awaits bloquean una navegación Next: seriales paralelizables, seams alcanzados más de una vez y awaits antes de la primera frontera. Estructura, no tiempos. |

## En la lista pero no portadas: usa el CLI

`mcview_exists`, `mcview_diff` y `mcview_init` aparecen en `tools/list`,
pero el servidor Rust responde que no están portadas. Para esos casos usa el
binario: `--exists FILE` (¿ya existe?), `--diff REF` (qué tocó un cambio) y
`--init [--force]` (proponer configuración).

## Forma de una llamada

```json
{"jsonrpc": "2.0", "id": 2, "method": "tools/call",
 "params": {"name": "mcview_orient",
            "arguments": {"target": "CLI", "twins": false}}}
```

Una herramienta desconocida responde `unknown tool: ...`; un `arguments` con
el tipo wrong responde como el Python (`'...' object has no attribute
'get'`). Lee esos errores como lo que son: la llamada estaba mal, no el repo.
