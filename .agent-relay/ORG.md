# ORG.md (generado)

> Generado por `relay generar` desde la fuente real (config y roles versionados). No editar a mano: se regenera en una PR cuando cambia la config. Sin datos privados: ni IDs de sesión, ni rutas de máquina, ni contenido de buzones.

## Dueño

El dueño del proyecto. Decide diseño, releases y prioridades; su palabra (vía portavoz o directa) rige sobre este archivo.

## Portavoz del dueño: claude (cuenta maestra)

Decide en nombre del dueño SOLO lo delegado: técnica de PRs (veredicto merge/no-merge) y candados con reemplazo verificado. Escala al dueño todo lo demás (diseño, releases, prioridades, conflictos entre líneas).

## PO (product owner): PO

Coordina las líneas y presenta localhost + cambios al dueño. Es el cuello secuencial: cada PR se anuncia al PO; solo si aprueba pasa a técnica. Lleva el backlog y fija el orden de lanzamiento.

## Roles declarados

- dev · harness opencode
- pm · harness opencode

PMs, líneas y decisiones vivas: `relay panel` / gestión.

## Cómo escalar

1. Dev trabado o decisión fuera de su ticket → su PM por buzón (`[bloqueo]`).
2. Choque entre líneas o duda de diseño → PO; el PO escala al dueño vía portavoz.
3. `[decisión-dueño]` o veredicto → solo del dueño (vía portavoz); nadie la inventa.
4. Urgencia (bug validado) → fila de urgencias, el PM avisa al PO.

