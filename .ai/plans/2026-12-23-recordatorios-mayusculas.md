# Plan: recordatorios que ignoran la hora escrita

Estado: **implementado; falta validarlo en la isla** (aprobado el 2026-12-23). Rama `rust`, desde `55b621d`.

## Objetivo

Que el parser de Rust entienda las mismas frases que el original de Python. Hoy, si no reconoce la hora,
el recordatorio se crea a los 30 minutos y sin avisar de ello.

## Hechos comprobados (19 frases, Rust contra Python, 2026-12-23)

| Frase | Rust | Python |
|---|---|---|
| «En 20 min llamar a Ana» | sin hora | en 20 min |
| «Dentro de 2 horas salir» | sin hora | en 2 h |
| «En media hora pausa» | sin hora | en 30 min |
| «A las 9:30 daily» y «daily A LAS 9:30» | sin hora | 9:30 |
| «cita en casa en 20 min» | sin hora | en 20 min |
| «reunión a las 5 p. m.» | hora bien, texto «reunión p. m» | «reunión» |

- `buscar` distingue mayúsculas; las expresiones de Python usan `re.I`.
- `tras_prefijo` solo mira la primera aparición de «en»; Python sigue buscando.
- `hora_cerca` reconoce «p.m.» pero no «p. m.» con espacio.
- `parse` tiene un solo llamador en la app: `Store::add`. `snooze` también pasa por ahí, con la hora ya fijada.

## Supuestos

- Confirmado en RED: «ir a la tienda a la 1 pm» falla por la misma causa que «cita en casa en 20 min».

## Alcance

- `rust/src/services/reminders.rs`: `buscar`, `tras_prefijo`, sus tres usos y los sufijos am/pm.
- `rust/tests/services_a.rs`.
- Excluido: parser de Python, interfaz, «@9:30» (Rust ya lo acepta y Python no) y «a las 3 y media» (no lo entiende ninguno).

## Tareas

- [x] 1. RED: pruebas con las frases de la tabla y la del supuesto. Deben fallar por no reconocer la hora, o por el texto en «p. m.».
- [x] 2. GREEN: comparar prefijos sin distinguir mayúsculas ASCII y probar todas las apariciones, no solo la primera. (Depende de 1)
- [x] 3. GREEN: aceptar «p. m.» y «a. m.». (Depende de 1)
- [x] 4. REFACTOR: no hizo falta; la búsqueda común ya quedó en `tras_en`. (Depende de 2 y 3)
- [x] 5. Verificar. (Depende de 4)

## Criterios de aceptación

- Las frases de la tabla dan lo mismo que Python.
- Las que ya funcionaban no cambian, incluidas «pasado mañana» y «reunión en Teams a las 9:30».

## Verificación

- `cargo test --offline --test services_a` y después `cargo test --offline`.
- `cargo clippy` no está instalado en este equipo: queda sin ejecutar.

## Riesgos

- Reconocer una hora donde antes no: se cubre con las frases que hoy funcionan.
- Los rangos son de bytes: la comparación no debe cambiar la longitud del texto ni cortar letras con tilde.

## Aprobaciones aparte

- Sin cambios de dependencias, esquema ni entornos compartidos.
- Commit y push: se piden al terminar. La rama `rust` tiene el PR 1 abierto; un push se añadiría a él.

## Resultado (2026-12-23)

- RED: fallaron las 8 frases rotas; pasaron las 3 de control.
- `cargo test --offline`: 289 pruebas en verde. `clippy` sin ejecutar.
- 35 frases contra Python: 32 iguales. Las 3 distintas son mejoras de Rust: «@9:30», «pasado mañana» y
  «a las 25 a las 5» (salta la hora imposible y usa la válida).

## Siguiente paso

El usuario ejecuta `rust/install.sh` y prueba «En 20 min…» en la isla.
