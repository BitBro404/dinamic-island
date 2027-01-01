# Próxima reunión

Estado: **hecho, sin commit; falta probarlo con una reunión real** (2027-01-01). Rama `feat/reuniones`, desde `feat/no-molestar`.

## Objetivo

Ver en la isla la próxima reunión con cuenta atrás y entrar a ella con un clic.

## Hechos

- El usuario eligió leer el calendario con Claude, como ClickUp.
- Google Calendar quedó autorizado. Sin autorizar, `claude -p` lo anuncia como `needs-auth` aunque `claude mcp list`
  diga «Connected». No hay conector de Microsoft 365: lo que solo esté en Outlook o Teams no saldrá.
- `services/clickup.rs` ya resuelve lo difícil: una sola herramienta permitida, quitar las demás, usar la respuesta
  literal y nunca lo que redacte Claude, reintentos, espera creciente y copia privada en disco.
- Herramienta: `mcp__claude_ai_Google_Calendar__list_events`. Sin eventos, la respuesta omite `events`.
- El usuario no tenía eventos el 1 y 2 de enero: el formato de un evento sale de la
  [referencia de Google](https://developers.google.com/workspace/calendar/api/v3/reference/mcp/tools_list/list_events),
  no de uno real. Es lo primero que hay que mirar si falta una reunión o su enlace.
- Coste que informa Claude por lectura: unos 0,0012 $ y de 2 a 5 s.

## Diseño

- **Lectura:** eventos de hoy y mañana del calendario principal, cada 30 min, y con un botón. La cuenta atrás se calcula
  en la isla, así que no gasta cuota. Solo lectura: no crea, cambia ni responde eventos.
- **Qué cuenta:** eventos con hora, no cancelados ni rechazados. Los de todo el día no salen.
- **Burbuja:** desde 15 min antes hasta 5 min después de empezar.
- **Aviso:** una tarjeta 2 min antes, con clic para entrar. Sale aunque esté «No molestar», porque la pidió el usuario.
- **Mi día:** sección REUNIONES con las de hoy y un botón «Entrar».
- **Enlaces:** solo `https` de Google Meet, Teams y Zoom. Si no hay, el clic abre Mi día.
- **Función** `meetings` en «Más», apagada de fábrica por el gasto de cuota.
- El lector común de Claude se saca de `clickup.rs` y lo usan los dos; ClickUp debe seguir igual.

## Privacidad

Los títulos pasan por Claude, como las tareas de ClickUp. La copia queda solo en `~/.config/isla-dinamica/meetings.json`,
con permisos privados. No se guardan invitados ni descripciones.

## Tareas

- [x] 1. Una consulta real para conocer la herramienta y la respuesta. Las pruebas usarán datos inventados.
- [x] 2. Sacar el lector común; las pruebas de ClickUp pasan sin cambios.
- [x] 3. `meetings.rs`: leer, filtrar, enlaces, zonas horarias y cuándo avisar, con pruebas.
- [x] 4. Burbuja, aviso y sección en Mi día, con pruebas.
- [x] 5. Suite completa, prueba en KWin virtual, gasto real por lectura y documentación.
