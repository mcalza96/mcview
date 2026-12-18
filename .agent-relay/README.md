# .agent-relay

Este proyecto usa **agent-relay** (skill `scrum-kanban-agents`, versión mínima `0.10.0`).

Antes de tocar nada:

1. Carga la skill (versión mínima `0.10.0`).
2. Regístrate: `relay registrar --rol <rol>`.
3. Lee `ORG.md` y `FLUJO.md`.

En `local.toml` (no versionado), `[roles.<rol>]` solo puede fijar `harness` y `modelo`: mandan sobre `proyecto.toml` en esa máquina.

Los comandos se invocan como `relay …` desde el PATH (`relay trinquete`, `relay init <gestion>` en una máquina limpia), nunca con una ruta absoluta.

Generado por `relay generar` desde la fuente real (config y roles versionados). No editar a mano: se regenera en una PR cuando cambia la config. Sin datos privados: ni IDs de sesión, ni rutas de máquina, ni contenido de buzones.

