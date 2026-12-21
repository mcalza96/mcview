# FLUJO.md (generado)

> Generado por `relay generar` desde la fuente real (config y roles versionados). No editar a mano: se regenera en una PR cuando cambia la config. Sin datos privados: ni IDs de sesión, ni rutas de máquina, ni contenido de buzones.

Ticket → worktree → entrega → gate → PR → revisión → firma del PO → merge del motor.

1. **Ticket:** una tarea por sesión; el dev trabaja en su propio worktree.
2. **Worktree:** el dev entrega un commit; no hace push, PR ni merge.
3. **Gate:** la suite completa corre una vez por árbol en `relay dev_worktree mergear`; `relay dev_worktree entregar` corre la selección afectada sobre el commit del dev y `relay dev_worktree registrar-pr` no corre suite. El dev corre solo los tests de lo que tocó.
4. **PR:** el motor registra la PR del pedido; los revisores miran el head por lente y el veredicto combinado emite `Approved`.
5. **Firma:** el PO firma sobre el head exacto (`aprobar`); sin su firma no se encola el merge.
6. **Merge:** el motor encola, fusiona main en la PR (F), corre la completa sobre F y empuja ese mismo F a main.

## Qué impone el código

- `relay registrar --rol …` exige el hash vigente de esta carpeta; sin `.agent-relay/` o con hash viejo rechaza con los 3 pasos del README.
- Regeneración idempotente: misma fuente, mismo hash. Solo `relay generar` escribe, en una PR y cuando cambia la config; el barrido no toca el checkout.
- Sin datos privados en esta carpeta; la ruta de la gestión sigue en `.agent-relay/local.toml`.

