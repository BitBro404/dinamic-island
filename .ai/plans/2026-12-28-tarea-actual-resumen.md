# Plan: «Tarea actual» y «Resumen del día»

Estado: **implementado e instalado; falta la prueba a mano; sin commit** (aprobado el 2026-12-28). Rama `rust`, solo la versión Rust.

Herramientas: ponytail ✓ · caveman ✓ · rtk ✓ · graphify no hace falta · mwg no aplica (GTK, no web).

## Objetivo

- Escribir en qué trabajas, ver el tiempo dedicado y pausar, retomar, cambiar o terminar la tarea.
- Copiar con un botón un resumen de hoy (tareas, tiempos, commits y PR) para el daily o ClickUp.

Todo local. Sin cuentas, sin red nueva y sin dependencias nuevas.

## Hechos comprobados

- La píldora en reposo muestra la base; «lo que está en curso nunca la tapa: va en burbujas» (`ui/pill.rs`).
- Las burbujas salen de `activities()` en `ui/bubbles.rs`: caben 3 y el resto va a «+N», cuya página ya usa
  la clave `tasks` («Tareas en curso»).
- `Runtime::tick_1s` corre cada segundo y publica `ToolsInfo`; recordatorios es el patrón a seguir
  (`Store`, `Cmd::Reminder*`, `RemindersView`).
- `git.active` ya es el repo con actividad más reciente y `dev::context` da su nombre y rama. Depende de la
  función «context» y puede ser `None`.
- `identity::private::write_private` escribe de forma atómica con permisos 0600.
- `Cmd::Copy` ya existe, pero usa solo `wl-copy`: en X11 no copia y no avisa. `wl-copy` está en este equipo.
- En este repo `git config user.email` está vacío: no se puede filtrar por autor de forma fiable.
  `git log -g HEAD` (reflog) da lo hecho en esta copia, sin depender del correo.
- `gh.merged` trae tus PR fusionadas (máximo 10) y `gh.mine` las abiertas. No hay fecha de creación de la PR.
- La ventana ya recibe bloqueo y desbloqueo en `set_locked`.

## Diseño

**Tarea actual**
- Burbuja propia con el texto y el tiempo al pasar el ratón; verde en marcha, naranja en pausa. Va detrás de
  llamada, agente esperando, música y Pomodoro. No se escribe el texto en la píldora: rompería la regla de arriba.
- Página nueva, clave `day`, título «Mi día»: campo «¿En qué trabajas?», tarea actual con pausar/terminar, lista
  de hoy con retomar/borrar y botón «Copiar resumen».
- Una sola tarea en marcha: empezar o retomar otra pausa la anterior.
- Al empezar guarda el proyecto y la rama activos; si no hay, queda sin proyecto.
- El tiempo suma en cada tic la diferencia con el anterior y descarta saltos de más de 5 s, así que suspender no
  cuenta. Con la sesión bloqueada tampoco suma. Al desbloquear sigue sola.
- Al reiniciar la isla, la tarea vuelve **en pausa**, para no contar tiempo que no se trabajó.

**Datos:** `~/.config/isla-dinamica/tasks.json` (0600), nuevo; no toca archivos existentes.
Por tarea: `id`, `text` (máx. 200), `project`, `branch`, `done_at` y `days` (fecha local → segundos). Separar por
día hace correcto el resumen de una tarea de varios días. Se guarda en cada acción y cada 60 s en marcha. Se borran
las terminadas hace más de 30 días. Si el archivo está dañado, se aparta como `tasks.json.bad` en vez de pisarlo.

**Resumen del día**, texto plano y sin secciones vacías:

    Resumen · 28 dic 2026
    Tareas
    - [hecha] Arreglar login · 1 h 20 min (opengym · fix/login)
    - [en curso] Tarea actual en la isla · 45 min (dinamic-island · rust)
    Commits
    - dinamic-island: Rust: tarea actual (a1b2c3d)
    PR
    - fusionada: o/isla #12 Título
    - abierta: o/isla #13 Título

- Commits: entradas `commit` del reflog de `HEAD` de los repos vigilados, desde la medianoche local. Con `amend`
  queda solo la última versión. Se leen al pulsar el botón, en un hilo, sin bloquear la interfaz.
- PR: fusionadas hoy y abiertas ahora, de lo que la isla ya tiene cargado. Sin consultas nuevas.
- Si no hay nada, avisa «Hoy no hay nada que resumir» y no toca el portapapeles.

## Alcance

| Archivo | Cambio |
|---|---|
| `src/services/daytasks.rs` (nuevo), `services/mod.rs` | tareas, tiempo, guardado y texto del resumen; lógica pura |
| `src/dev/gitwatch.rs` | leer los commits de hoy desde la salida del reflog |
| `src/services/runtime.rs` | tic, órdenes, publicación, bloqueo y resumen |
| `src/window.rs` | pasar el bloqueo al runtime |
| `src/panel/mod.rs`, `panel/pages.rs`, `panel/ui.rs` | órdenes, página `day` y acceso desde el inicio |
| `src/pages/data.rs`, `pages/mod.rs`, `src/core.rs`, `src/ui/bubbles.rs` | datos, interruptor `day_tasks` y burbuja |
| `tests/services_a.rs`, `servers_git.rs`, `ui.rs`, `pages_a.rs`, `panel_gtk.rs` | pruebas |
| `README.md`, `docs/DOCUMENTACION.md` | documentación |

Excluido: versión Python, ClickUp, historial de días anteriores, editar tiempos a mano, unirlo al Pomodoro, tiempo
automático por proyecto, copiar en X11 y tareas pendientes sin empezar.

## Tareas

- [x] 1. RED y GREEN: `daytasks.rs` con empezar, pausar, retomar, terminar, tic, cambio de día, saltos y guardado.
- [x] 2. RED y GREEN: commits de hoy desde el reflog, con `amend`, y texto del resumen. (Depende de 1)
- [x] 3. Runtime y ventana: tic, órdenes, bloqueo, guardado y copia. (Depende de 1 y 2)
- [x] 4. RED y GREEN: interruptor y burbuja. (Depende de 3)
- [x] 5. RED y GREEN: página «Mi día» y su acceso. (Depende de 3)
- [x] 6. Documentación. (Depende de 4 y 5)
- [~] 7. Suite completa, instalar y probar en la sesión real. (Depende de todas)

## Criterios de aceptación

- Empezar B con A en marcha deja A en pausa con su tiempo intacto.
- Suspender o bloquear no suma tiempo. Reiniciar la isla pierde como mucho 60 s si se cierra a la fuerza.
- Una tarea que cruza la medianoche reparte el tiempo entre los dos días.
- El resumen solo trae commits hechos hoy en este equipo, no los que llegan con `pull`.
- Con el interruptor apagado no hay burbuja, acceso ni tiempo sumando; los datos guardados se conservan.
- `tasks.json` queda en 0600 y un archivo dañado no se pierde.

## Verificación

- `cargo test --offline` con las pruebas afectadas y luego la suite completa (última cifra anotada: 297).
- `./install.sh`, que reinicia la isla. En este equipo: `CARGO=/usr/bin/cargo ./install.sh`.
- A mano: empezar, pausar, cambiar, terminar, bloquear 1 min, reiniciar la isla y pegar el resumen.

## Riesgos y límites

- El tiempo mide la tarea en marcha con la sesión desbloqueada, no si estás trabajando de verdad.
- Los commits hechos en otro equipo, en otro worktree o en repos no vigilados no salen. Un `rebase` puede dejar
  hashes antiguos en la lista.
- Las PR dependen de la última consulta de `gh`; sin sesión, la sección no aparece.
- El árbol ya tiene cambios de KDE sin commit. No comparten archivos de código con este plan, pero conviene hacer
  antes ese commit para no mezclarlos.

## Aprobaciones aparte

- Instalar reinicia la isla en marcha: queda cubierto si se aprueba este plan.
- Commit y push: se piden al terminar.

## Resultado (2026-12-28)

- `cargo test --offline`: 305 pasan, 0 fallan, más 7 casos de `panel_gtk` (antes 297).
- Instalado con `CARGO=/usr/bin/cargo ./install.sh`; la isla reinició y sigue en marcha.
- La página y el botón de Inicio se revisaron en una imagen generada fuera de la isla, con datos de ejemplo.
- `Cmd::Copy` y el resumen comparten `copy_text`, que ahora devuelve si se copió: el resumen avisa si falla.
- Sin probar en la sesión real: clics, burbuja, bloqueo, suspensión y pegar el resumen.

## Siguiente paso

Prueba a mano del usuario. Después, commit y push si los aprueba, separados de los cambios de KDE.
