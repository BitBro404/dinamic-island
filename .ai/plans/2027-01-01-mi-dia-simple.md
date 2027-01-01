# «Mi día» más simple

Estado: **hecho y probado por el usuario** (2027-01-01). Rama nueva `feat/mi-dia-simple`, desde `feat/reuniones`.
El usuario eligió la opción A del dibujo, más las mejoras «reanudar» y «recordar registrar».

## Objetivo

Menos piezas a la vista sin perder funciones, y que no falten horas en el total.

## Hechos

- Hoy hay dos campos, cuatro bloques y hasta tres botones por fila.
- `row()`, `List`, `Synced`, los botones y el menú de páginas ya existen: no hacen falta estilos ni dependencias.
- No hay `DESIGN.md`: la base es el CSS actual de la isla, sin valores nuevos.
- La tarea que se pausa al entrar a una reunión no se reanuda sola, y nada recuerda registrar.

## Diseño

**Página**
- **Total:** solo «5 h 20 min hoy». Al pulsarlo se ve el desglose en tareas y reuniones.
- **Un campo:** con duración al final registra una reunión; sin ella empieza una tarea. Debajo, mientras se escribe, dice
  qué hará Intro: «Registra una reunión de 45 min» o «Empieza la tarea». Así «Revisar informe 30 min» no sorprende.
- **Ahora:** la tarea actual, con pausar y terminar.
- **Después:** los eventos que faltan, con «Entrar»; las tareas pendientes, con ▶; y la línea «Elegir de ClickUp · 3».
- **Hecho:** eventos terminados con «Registrar», reuniones registradas y tareas terminadas.
- Un grupo sin nada no se muestra. Si no hay nada en ninguno: «Aún no tienes nada hoy».
- **Al pulsar una fila** aparecen sus demás acciones: − y + en reuniones, «Abrir» si tiene enlace, seguir y borrar. Solo
  hay una fila abierta a la vez, y el refresco de cada segundo no la cierra.
- **ClickUp** pasa a su propia página, con volver a «Mi día». El calendario conserva sincronizar, hora de lectura y
  errores en la cabecera de «Después».

**Al terminar una reunión**
- Tarjeta a la hora prevista de fin: «Terminó Retro · clic para registrar 30 min». Si al entrar se pausó una tarea, el
  mismo clic la reanuda: «…y seguir con Login».
- Solo para eventos con enlace y sin registrar, una vez, también con «No molestar». Sin clic no cambia nada.
- No se reanuda si entre tanto se empezó, siguió o terminó otra tarea.

Fuera: total de la semana, pestañas y saber si la reunión se alargó (se corrige con − y +).

## Riesgos

- La página se rehace casi entera: las pruebas actuales de «Mi día», ClickUp, reuniones y horas se adaptan a los textos
  nuevos, pero cada acción que comprueban debe seguir comprobada.
- Borrar y corregir quedan a un clic más.

## Tareas

- [x] 1. Aviso de fin, registrar y reanudar con un clic, con pruebas.
- [x] 2. Reparto en Ahora, Después y Hecho, con pruebas.
- [x] 3. Página nueva: campo único con ayuda, filas que se abren, total y página de ClickUp, con pruebas.
- [x] 4. Vista en claro y oscuro con letra normal y grande, y con teclado.
- [x] 5. Suite completa, prueba en KWin virtual, consumo en reposo antes y después, documentación y binario.

## Añadido después

- Papelera a la vista en cada tarea y reunión registrada, con confirmación de dos clics, a petición del usuario.
