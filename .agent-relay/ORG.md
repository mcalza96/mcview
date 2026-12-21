# ORG.md (generado)

> Generado por `relay generar` desde la fuente real (config y roles versionados). No editar a mano: se regenera en una PR cuando cambia la config. Sin datos privados: ni IDs de sesión, ni rutas de máquina, ni contenido de buzones.

## Dueño

El dueño del proyecto. Decide diseño, releases y prioridades; su palabra (vía portavoz o directa) rige sobre este archivo.

## Portavoz del dueño: PO (cuenta maestra)

Decide en nombre del dueño SOLO lo delegado: técnica de PRs (veredicto merge/no-merge) y candados con reemplazo verificado. Escala al dueño todo lo demás (diseño, releases, prioridades, conflictos entre épicas).

## PO (product owner): PO

Es el supervisor: escribe los tickets, resuelve lo escalado (`relay resolve`) y audita; presenta localhost + cambios al dueño y firma. No está en el camino normal: el motor lleva cada pedido por sus estados.

## Roles declarados


Roles, pedidos y decisiones vivas: `relay panel` / gestión.

## Cómo escalar

1. Dev trabado o decisión fuera de su ticket → `[bloqueo]` a su buzón.
2. Duda de diseño o choque entre épicas → PO; el PO escala al dueño vía portavoz.
3. `[decisión-dueño]` o veredicto → solo del dueño (vía portavoz); nadie la inventa.
4. Urgencia (bug validado) → `[al-dueño]` al asistente del dueño.

