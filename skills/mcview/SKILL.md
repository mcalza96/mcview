---
name: mcview
description: >-
  Para medir un repositorio y orientarte antes de tocarlo con el binario
  `mcview` (paquete `mcview-cli`) y su servidor MCP (`mcview --mcp`): dónde
  va el sistema, qué está vivo, frío o duplicado, qué pasa en qué orden y si
  algo ya existe. Úsalo al partir en un área que no tienes fresca, antes de
  escribir código nuevo, al preguntar qué está muerto o duplicado, o qué tocó
  un cambio. Mide; no decide por ti y no autoriza borrados.
---

# mcview: el binario y el MCP actuales

Trabajas contra el binario `mcview` del paquete `mcview-cli` (Rust), o contra
su servidor MCP por stdio con `mcview --mcp`. La configuración se descubre
caminando hacia arriba desde donde corres; `--config` fija el archivo y
`--project` elige el proyecto. Todo comando, flag y herramienta que nombro
aquí existe de verdad: los comandos y flags salen de `mcview -h` y las
herramientas de `tools/list`. El detalle vive en `references/`:
`references/cli.md` (comandos y flags) y `references/mcp.md` (herramientas).

## Las tres puertas

1. **Orientarte en un área** (lo primero, casi siempre):
   `mcview --orient TARGET --no-twins --flow` · MCP `mcview_orient`.
   TARGET resuelve en este orden: módulo declarado, ruta, símbolo o literal
   de seam (tabla, RPC, ruta, nombre de herramienta). Si no resuelve, el
   comando lista los módulos y no adivina.
2. **Un proceso, en orden**:
   `mcview --sequence TARGET [--to DESTINO] [--all] [--runtime] [--decisions]`
   · MCP `mcview_process`. Sin `--to` la narrativa poda por masa y lo dice;
   con `--to` no poda nada en ruta al destino. `--all` responde la otra
   pregunta: el SET completo que el punto alcanza.
3. **Salud del repo**: `mcview --map` (masa por archivo),
   `mcview --status NIVEL --limit N` (grados de vida),
   `mcview --diff REF` (qué tocó un cambio),
   `mcview --exists FILE` (¿esto ya existe?).

Si no hay configuración: `mcview --init` propone una desde lo que el proyecto
ya declara (scripts, Dockerfile, decoradores que registran); la revisas tú
antes de creer un número. `--force` la reescribe.

## Cómo lees cada número, y lo que NO afirma

- **masa**: centralidad estructural (PageRank desde las raíces), no
  importancia y no frecuencia. Está medido que no predice ejecución.
- **cohesión**: bajo `0.15` no dice "divídelo", dice que no es una unidad:
  es infraestructura transversal.
- **temperatura**: los grados de vida (`ALIVE_PRODUCT`, `ALIVE_PRODUCT_WEAK`,
  `ALIVE_NOT_PRODUCT`, `ALIVE_BY_NESTING`, `DEAD_CANDIDATE`). Lo débil y lo no
  producto es donde vive la entropía: nómbralo, no lo escondas en el total.
- **`DEAD_CANDIDATE` es una hipótesis, nunca una orden de borrar.** La cadena
  es fail-open: ante la duda, vivo.
- **`--sequence` es el orden escrito, no el ejecutado.** Un llamado dentro de
  un `if` aparece aunque nunca corra; uno despachado por nombre no aparece
  aunque siempre corra. Repetición colapsada con su contador (`×20`): ahí hay
  un ciclo.
- **`--runtime` confirma, nunca descarta.** Visto (`✓`) corrió; no visto
  (`·`) puede estar tras un `if`, fuera de la ventana o en un proceso sin
  sonda. Antes de creer un censo vacío verifica que midió.
- **Una arista `unambiguous: 0` no es una conexión**: se resolvió solo por un
  nombre que varios símbolos comparten. Dibújala punteada o déjala fuera.
- **Donde hay un cut (dispatch, seam), el destino se elige por nombre y
  ninguna arista lo cruza.** Una narrativa que lo puentea inventa un llamado.

## Antes de escribir código

1. `mcview --orient TARGET --flow`: qué cruza primero (los guardias van
   ANTES, como hermanos con retorno temprano, no sobre la ruta).
2. `mcview --exists FILE`: ¿ya existe con otro nombre?
3. Los twins del `--orient` completo (sin `--no-twins`): ¿ya existe con otra
   forma? Es lo que entregas para no duplicar, no lo que omites por apuro.

## Al reportar

Cita cada número con su caveat, da la cadena concreta `archivo:línea` para
verificar leyendo tres funciones, y agrega lo que el dibujo o el número NO
afirma (qué cruces son declarados, qué pasos solo prueba el runtime, qué parte
del repo no aparece). Un número sin caveat es el modo de falla que esta
herramienta existe para evitar.
