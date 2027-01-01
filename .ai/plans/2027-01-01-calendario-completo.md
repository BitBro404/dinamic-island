# Todo el calendario, no solo reuniones

Estado: **hecho; leído un evento real con enlace de Meet; falta probar el clic** (2027-01-01). Rama `feat/reuniones`. Amplía [reuniones](2027-01-01-reuniones.md).

## Objetivo

Que cualquier evento que el usuario ponga en Google Calendar salga en la isla.

## Hechos

- Los eventos normales con hora ya salen, tengan enlace o no. Hoy se descartan los de todo el día y los tipos tiempo de
  concentración, fuera de la oficina, lugar de trabajo y cumpleaños.
- `list_events` no documenta ningún tipo para las tareas de Google Tasks («Tarea» al crear en Calendar): no se pueden
  leer por aquí. Solo aparece el bloque de concentración ligado a una tarea.
- Hoy y mañana el calendario está vacío, también pidiendo todos los tipos.

## Diseño

- Se piden todos los tipos. Siguen fuera los cancelados y los que el usuario rechazó.
- **Con hora:** burbuja, tarjeta y fila, como ahora. La tarjeta dice «Evento» si no hay enlace y «Reunión» si lo hay.
- **Todo el día:** solo fila, arriba y con «Todo el día». Sin burbuja ni tarjeta, porque no tienen hora.
- La sección pasa a llamarse CALENDARIO y la función, «Calendario en Mi día». La clave `meetings` no cambia.
- El gasto no cambia: la misma lectura cada 30 min.

Fuera: tareas de Google Tasks y calendarios distintos del principal (cada uno sería otra lectura).

## Tareas

- [x] 1. Pruebas y lectura: todos los tipos y los de todo el día, también los de varios días.
- [x] 2. Textos de burbuja, tarjeta, sección y función, con pruebas.
- [x] 3. Suite completa, prueba en KWin virtual, documentación y binario.
