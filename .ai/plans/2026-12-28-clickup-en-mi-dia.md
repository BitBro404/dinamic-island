# Plan: tareas de ClickUp en «Mi día», traídas por Claude

Estado: **hecho y probado a mano por el usuario** (2026-12-28). Rama `feat/clickup`, aparte del PR de la 1.0. Continúa `2026-12-28-tarea-actual-resumen.md`.

## Objetivo

- Ver en «Mi día» las tareas abiertas que tienes asignadas en ClickUp, junto a las manuales, que siguen igual.
- Claude las consulta cada 5 min con tu conector y un botón fuerza la sincronización.
- Solo lectura: la isla no cambia nada en ClickUp.

## Hechos comprobados

- El conector responde a «mis tareas abiertas» con id, nombre, estado, prioridad, vencimiento, lista y enlace, en
  una sola llamada de solo lectura (`clickup_filter_tasks`).
- No hay `claude` en el PATH. La app de escritorio trae uno en `~/.config/Claude/claude-code/<versión>/<hash>/claude`
  (2.1.358). La ruta cambia con cada versión.
- Lanzado como lo haría la isla, ese `claude` **no tiene sesión** (`auth status`: `loggedIn: false`) y no ve ningún
  conector. La sesión de la app no se comparte. Hace falta `claude auth login` una vez, y lo hace el usuario.
- Ese `claude` admite `-p`, `--tools ""`, `--allowedTools`, `--setting-sources`, `--no-session-persistence` y
  salida `stream-json`.

## Supuestos (los resuelve la tarea 1; si fallan, se para y se consulta)

- Con la sesión iniciada, `claude -p` ve los conectores de claude.ai y puede llamar al de ClickUp sin preguntar.
- El consumo por consulta es aceptable. No está medido: sin sesión no se puede.

## Diseño

- **Consulta:** `claude -p` con el modelo Haiku, sin herramientas propias, sin tus hooks ni ajustes, sin guardar la
  sesión y con permiso solo para `clickup_filter_tasks`. Tope de 90 s y una sola consulta a la vez.
- **Datos:** se lee la respuesta literal de la herramienta en `stream-json`, no lo que Claude redacte: así no puede
  inventar ni alterar tareas. Se valida cada campo y solo se aceptan enlaces `https://app.clickup.com/`.
- **Cuándo:** al arrancar, cada 5 min y con el botón. No consulta con la sesión bloqueada ni con la función apagada.
  Tras un fallo espera 5, 10, 20 y hasta 60 min; el botón siempre intenta.
- **Página:** «Mi día» gana la sección **CLICKUP** con nombre, estado, lista y vencimiento (naranja si vence hoy, rojo
  si ya venció), botón ▶ para empezar y clic para abrirla en el navegador. Cabecera con ↻, «hace 3 min» y el error.
- **Empezar una tarea de ClickUp** crea la tarea local enlazada (`source`), con tiempo y resumen como las manuales.
  Retomarla usa la misma, no crea otra. Terminarla en la isla **no** la cierra en ClickUp.
- **Origen genérico:** `source` guarda «clickup:<id>». Otro servicio podrá añadirse después; ahora solo ClickUp.
- **Si falla o no hay sesión:** se conserva la última lista con su hora y se muestra el motivo.
- **Lista guardada** en `~/.config/isla-dinamica/clickup.json` (0600). `tasks.json` gana dos campos opcionales,
  `source` y `url`; los archivos actuales se siguen leyendo.
- **Interruptor** propio, `clickup`, **apagado de fábrica** porque gasta tu cuota de Claude.
- La isla no debe contar su propia consulta como «agente en marcha» ni avisar de que «Claude terminó».

## Medición (tarea 1, 2026-12-28, Haiku 5.5, 3 tareas)

| Consulta | Tokens de entrada | Precio de lista | Duración |
|---|---|---|---|
| Con las 157 herramientas de todos los conectores | 265.000 (dos turnos) | 0,14 USD | 2,8 s |
| Solo `clickup_filter_tasks`, sin caché | 13.000 | 0,0015 USD | 2,2 s |
| Solo `clickup_filter_tasks`, con caché (dura 1 h) | 13.000 | 0,0002 USD | 2,6 s |

- La herramienta es `mcp__claude_ai_ClickUp__clickup_filter_tasks` y no pide permiso. Los dos supuestos se cumplen.
- `--tools ""` no quita las de los conectores: hay que excluir las demás con `--disallowedTools`.
- Sin esperar la conexión, la consulta sale sin herramientas y sin error. `MCP_CONNECTION_NONBLOCKING=0` lo evitó en
  las dos pruebas. La orden va por la entrada estándar.
- **Freno de gasto:** la isla lee el evento `init`; si hay alguna herramienta de más, corta el proceso y repite una vez
  con la lista de exclusión al día. Si no aparece la de ClickUp, es un fallo y no «0 tareas».

## Alcance

`src/services/clickup.rs` (nuevo: orden, lectura y validación), `services/{mod,daytasks,runtime,agents}.rs`,
`config.rs`, `pages/{data,mod}.rs`, `panel/{mod,pages}.rs`, pruebas y documentación.

Excluido: escribir en ClickUp, avisos de asignación, estado o comentarios, otros servicios y la versión Python.

## Tareas

- [x] 0. El usuario inicia sesión con `claude auth login`.
- [x] 1. Comprobar la consulta real y medir tokens, coste y duración. **Se informa antes de seguir.** (Depende de 0)
- [x] 2. RED y GREEN: localizar `claude`, armar la orden y leer la respuesta, con muestras inventadas. (Depende de 1)
- [x] 3. RED y GREEN: tareas enlazadas en `daytasks`, sin duplicar. (Depende de 1)
- [x] 4. RED y GREEN: sondeo, botón, esperas tras fallo y exclusión en agentes. (Depende de 2 y 3)
- [x] 5. RED y GREEN: sección de la página e interruptor. (Depende de 4)
- [x] 6. Documentación, suite completa, instalar y probar en la sesión real. (Depende de 5)

## Criterios de aceptación

- La lista coincide con lo que devuelve ClickUp; al cerrar o reasignar allí, desaparece en la consulta siguiente.
- Una tarea con tiempo registrado no se pierde aunque desaparezca de ClickUp.
- Sin sesión, sin red o con la respuesta dañada, las tareas manuales funcionan igual y se ve el motivo.
- La consulta no puede usar ninguna otra herramienta ni escribir en ClickUp.
- Con el interruptor apagado no se lanza Claude.

## Riesgos

- **Cuota:** cada 5 min son hasta 12 consultas por hora y 96 en 8 h, que gastan la cuota de tu plan aunque no haya
  cambios. Si la medición sale alta, se propone un intervalo mayor antes de seguir.
- La ruta del `claude` de la app es interna y puede cambiar. Se prefiere el del PATH si existe.
- La sesión puede caducar: la isla lo dirá y habrá que iniciarla otra vez.
- El conector puede cambiar el nombre de la herramienta o el formato.

## Alternativa descartada por ahora

Token personal de ClickUp y su API: sin gastar cuota de Claude y más rápida, pero hay que crear y guardar un token.
Las tareas 3 y 5 servirían igual si se cambia de idea.

## Hallazgos al implementar

- La primera consulta en frío puede salir sin la herramienta de ClickUp aunque el conector esté bien: `fetch` repite
  una vez antes de decir que falta. Contra el servicio real, la primera falló a los 26,6 s y la segunda respondió en 8,6 s.
- La demo aislada con `bwrap` abortaba en `getaddrinfo`: AppArmor niega ahí `connect(AF_UNSPEC)`. En una sesión normal
  esa llamada funciona. La demo debe lanzarse con `--unshare-net`.

## Siguiente paso

Revisar y fusionar el PR hacia `main`. Publicar la etiqueta `v1.1.0` se pide aparte.
