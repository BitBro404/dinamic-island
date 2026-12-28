# Segundos en «Mi día» y página de Agentes más clara

Estado: **hecho; falta la prueba a mano del usuario** (2026-12-28). Rama `rust`. Entra en la versión 1.0.0.

## Hechos

- `runtime.rs` (`day_info`) redondea el tiempo al minuto y la lista se rehace entera cuando cambia un dato.
- `window.rs` (`tick`) solo refresca cada segundo si hay un temporizador; una tarea en marcha no cuenta.
- La página de tareas en curso ya actualiza subtítulos en su sitio, sin rehacer la lista. Se reutiliza ese patrón.
- Agentes: el consumo de Claude se lee, pero la página lo oculta. No explica qué es entrada, salida, caché o cuota.
- La barra de cuota representa lo que queda, mientras el título empieza por lo usado.

## Alcance

1. **Mi día:** la tarea en marcha muestra `1:23:45` y avanza cada segundo. También en la burbuja. Las demás tareas
   muestran su total con segundos, quieto. «Copiar resumen» sigue en minutos.
2. **Agentes:** un bloque por agente (Claude Code, Codex, OpenCode) con:
   - si está en marcha;
   - límites: `Sesión de 5 h · usado 42 %`, barra que se llena con lo usado y `Se reinicia a las 15:00, en 2 h 10 min`;
   - tokens: hoy, 7 días y 30 días, incluidos los de Claude;
   - reparto de hoy: `Enviado`, `Respuesta` y `Releído de caché`.
3. **¿Cómo funciona?**, plegado al final de la página: qué es un token, qué es cada parte del reparto, por qué los
   tokens y el porcentaje del límite no son lo mismo, de dónde salen los datos y cada cuánto se actualizan.

## Exclusiones

Costo estimado en dinero para Claude y Codex, gráficas, historial por proyecto y cambios en la lectura de los datos.

## Archivos

`rust/src/services/{runtime,agents}.rs`, `rust/src/panel/pages.rs`, `rust/src/ui/bubbles.rs`, `rust/src/window.rs`,
`rust/tests/{agents,panel_gtk,services_a}.rs`, `docs/{GUIA,DOCUMENTACION}.md`.

## Tareas

- [x] 1. RED y GREEN: segundos en «Mi día» y en la burbuja, sin rehacer las filas en cada tic.
- [x] 2. RED y GREEN: textos nuevos de límites y tokens.
- [x] 3. Página de Agentes y explicación plegable. (Depende de 2)
- [x] 4. Capturas en la sesión virtual con datos ficticios; pruebas completas; documentación.
- [x] 5. Rehacer el GIF y el `.deb`; commit local. (Depende de 4)

## Criterios de aceptación

- El contador avanza cada segundo en marcha y se detiene en pausa.
- El botón bajo el ratón y el texto a medio escribir no se pierden con el avance.
- Con el panel cerrado y sin tarea en marcha no hay refrescos nuevos.
- La barra y el porcentaje de cada límite dicen lo mismo: lo usado.

## Verificación

`cargo test --offline`, capturas del antes y el después en la sesión virtual y consumo de CPU con una tarea en marcha.

## Riesgos

- Refrescar cada segundo gasta algo más de CPU mientras haya una tarea en marcha. Se medirá.

## Resultado

- 309 pruebas de Rust pasan. Comprobado con capturas en la sesión virtual y datos ficticios.
- CPU de la isla con la página abierta, en 15 s: 0,18 s con la tarea en marcha y 0,24 s en pausa (sin aumento medible).
- Además: un agente sin uso en 30 días, sin límites y cerrado ya no aparece; la barra pasa a naranja desde el 80 %.

## Siguiente paso

Prueba a mano del usuario con el `.deb` nuevo. Después, la tarea 9 de `2026-12-28-version-1.0.md`.
