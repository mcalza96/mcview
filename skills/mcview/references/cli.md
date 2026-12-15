# `mcview -h`: comandos y flags del binario `mcview`

Fuente: la salida de `mcview -h` (paquete `mcview-cli`). Todo flag que
aparece aquí existe; si necesitas uno que no está, no lo inventes: corre
`mcview -h` y revisa.

## Salida y selección de proyecto

| Flag | Para qué |
|---|---|
| `--json` | Respuesta en JSON en todas las vistas que lo aceptan. |
| `--config PATH` | Fija el archivo de configuración (si no, se descubre caminando hacia arriba). |
| `--project NAME` | Elige el proyecto (`mcview.<name>.toml`) en un workspace. |
| `--mcp` | Sirve el MCP por stdio (JSON-RPC: `initialize`, `tools/list`, `tools/call`). |
| `--init [--force]` | Propone un `mcview.toml` desde lo que el proyecto ya declara; `--force` reescribe uno existente. |

## Censo y salud

| Flag | Para qué |
|---|---|
| `--map` | Masa por archivo: dónde va el sistema. |
| `--status STATUS [--limit N] [--procedencia]` | Símbolos en un grado de vida (`ALIVE_PRODUCT`, `ALIVE_PRODUCT_WEAK`, `ALIVE_NOT_PRODUCT`, `ALIVE_BY_NESTING`, `DEAD_CANDIDATE`). `--procedencia` suma historial git (opt-in, con costo). |
| `--risk` | Candidatos a muerte, del más seguro al más riesgoso. |
| `--no-duplicates` | Salta el análisis de duplicados de la vista base. |
| `--duplicates [TARGET] [--all]` | Todos los duplicados del proyecto, o solo los que tocan TARGET. `--all` se acepta y no acota más. |

## Orientación

| Flag | Para qué |
|---|---|
| `--orient TARGET` | Ficha de un área: masa, cohesión, temperatura, quién la usa, de qué depende, cómo se entra. |
| `--no-twins` | Ficha censal rápida, sin la sección de gemelos estructurales (¿ya existe?). |
| `--flow [--cross]` | Agrega la ruta: cómo se entra, qué cruza primero, a dónde alcanza. `--cross` suma los otros proyectos. |
| `--procedencia` | Con `--orient`: historial git de la ficha (opt-in, con costo). |
| `--html` | Página autocontenida en vez de texto. |
| `--mermaid [sequence\|map]` | La secuencia de la ruta, o el vecindario de líneas de trabajo. |

## Secuencia (qué pasa y en qué orden)

| Flag | Para qué |
|---|---|
| `--sequence TARGET` | La narrativa del turno, paso a paso, podada por masa (lo dice). |
| `--depth N` | Qué tan hondo desciende (por defecto `4`). |
| `--to TARGET` | Sin poda: todo lo que lleva al destino y nada más. |
| `--all` | El SET completo que el punto alcanza, con su peso por línea de trabajo (incompatible con `--to`). |
| `--runtime` | Marca lo visto ejecutando (`✓`) contra lo no observado (`·`). |
| `--decisions` | Bifurcaciones probadas (llamados en ramas distintas del mismo condicional) separadas del ranking por reparto de referencias. |
| `--no-collapse` | Con `--to` y `--decisions`: no colapsa la salida. |

## Contratos y comunidades

| Flag | Para qué |
|---|---|
| `--locks` | Contratos declarados en el `.toml`. |
| `--propose FROM TO` | Propone dónde vale poner un candado y emite el bloque TOML. |
| `--views [--weights W]` | Todas las vistas de comunidad con sus pesos. |
| `--k` | k natural (modularidad de Newman). |
| `--islands` | Qué archivo partir y por dónde. |
| `--hierarchy` | Partir (cohesión) / fusionar (delta Q). |
| `--modules [--inflation F]` | Líneas de trabajo declaradas contra descubiertas (MCL). |

## Workspace, procesos y esqueleto

| Flag | Para qué |
|---|---|
| `--blueprint` | Nodos, aristas con sus dos conteos, puertas y cortes: el esqueleto de un diagrama conceptual. |
| `--seams` | Los literales que unen este proyecto con otros. |
| `--bridges` | Cómo se unen los proyectos del workspace. |
| `--route NAME` | Lo que un mensaje atraviesa entre dos puntos del workspace (ruta declarada). |
| `--services [--no-consumer]` | Qué corre en cada proceso (qué reiniciar). |
| `--primitives` | Funciones que reimplementan una primitiva declarada. |
| `--reach` | Alcance hacia adelante. |
| `--atlas [--workshop\|--from SURFACE]` | Mapa interactivo; `--from` lo acota a una puerta, `--workshop` a todo el taller. |

## Cambio, verificación y resto

| Flag | Para qué |
|---|---|
| `--diff REF` | Qué le hizo un cambio al repo, contra un ref git. |
| `--exists FILE` | ¿Esto ya existe, por nombre y por forma? La pregunta anti-duplicación, la más barata. |
| `--reindex` | Reconstruye la caché. |
| `--check-dead --root DIR [--symbols LIST\|--json-stdin] [--git]` | Verifica candidatos a muerte en una pasada, clasificando cada match (`code`, `str`, `doc`, `hom`). `--git` fecha cada símbolo. |
| `--walkthrough SPEC [--png FILE]` | Recorrido declarado; `--png` lo vuelca a imagen. |
| `--latency RUTA [--depth N]` | Qué awaits bloquean una navegación Next y desde dónde. |
