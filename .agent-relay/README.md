# .agent-relay

Este proyecto usa **agent-relay** (skill `agent-relay`, versión mínima `0.10.0`).

Antes de tocar nada:

1. Carga la skill (versión mínima `0.10.0`).
2. Regístrate: `relay registrar --rol <rol>`.
3. Lee `ORG.md` y `FLUJO.md`.

`local.toml` (no versionado) solo puede fijar estas claves, que mandan sobre `proyecto.toml` en esa máquina: `roles.*.harness`, `roles.*.modelo`, `roles.*.superficie`, `modelo_claude`, `entorno_dev.CARGO_BUILD_JOBS`, `resources.cache.dir`, `resources.cache.env`, `resources.seed_build_dirs`, `estado.piloto`, `estado.en_sitio`, `gate_entorno.CARGO_BUILD_JOBS`, `gate_entorno.NEXTEST_TEST_THREADS`.

Los comandos se invocan como `relay …` desde el PATH (`relay trinquete`, `relay init <gestion>` en una máquina limpia), nunca con una ruta absoluta.

Generado por `relay generar` desde la fuente real (config y roles versionados). No editar a mano: se regenera en una PR cuando cambia la config. Sin datos privados: ni IDs de sesión, ni rutas de máquina, ni contenido de buzones.

