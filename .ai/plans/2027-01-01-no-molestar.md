# «No molestar» en KDE y avisos sin servidor

Estado: **hecho; falta instalar y la prueba a mano del usuario** (2027-01-01). Rama `feat/no-molestar`, desde `feat/musica`.

## Hechos

- La casilla no sale en Plasma porque `quick.rs` no tiene ese caso (`dnd_backend` devuelve `None`).
- En este equipo Plasma no atiende avisos: el panel no tiene bandeja del sistema ni el complemento «Notificaciones».
  `org.freedesktop.Notifications` no tiene dueño; 38 activaciones fallidas desde el arranque.
- Comprobado en un bus aislado: sin servidor, `Notify` no responde (más de 8 s). En el registro, cada espera dura 60 s.
  La app que avisa se queda sin respuesta.
- La isla no es servidor: escucha el bus con `BecomeMonitor`.

## Diseño

1. **Servidor de reserva.** Si nadie tiene `org.freedesktop.Notifications`, la isla toma el nombre y contesta
   (`Notify`, `CloseNotification`, `GetCapabilities`, `GetServerInformation`). Las tarjetas siguen saliendo por el
   camino de ahora. No quita el nombre a otro servidor y lo cede si otro lo pide.
2. **Casilla en KDE.**
   - Si atiende la isla: el estado es suyo, se guarda y sobrevive al reinicio.
   - Si atiende Plasma: lee `Inhibited` y cambia el mismo ajuste que su botón (`plasmanotifyrc`, `DoNotDisturb/Until`).
3. **Automático**, apagado de fábrica, en «Más»: calla las tarjetas durante el enfoque del Pomodoro y las llamadas.
   No cambia la casilla: al terminar todo vuelve a como estaba. Las urgentes salen siempre.

## Fuera

Botones de acción dentro de las tarjetas, sonidos, horario y lista de apps permitidas.

## Riesgos

- Si la isla se cierra, vuelve a no haber servidor, como ahora.
- Comprobado en una sesión aislada con el complemento de Plasma 6.7.5: escribir `plasmanotifyrc` cambia su «No molestar».

## Tareas

- [x] 1. Servidor de reserva, con pruebas en un bus aislado: sin servidor, con otro servidor y cediendo el nombre.
- [x] 2. Casilla en KDE para los dos casos, con pruebas.
- [x] 3. Automático con Pomodoro y llamadas, con pruebas.
- [x] 4. Suite completa, prueba en KWin virtual, consumo y documentación.

## Hallado al hacerlo

- Plasma no quita el nombre a otro servidor ni lo recupera después. Por eso la isla espera 30 s al arrancar,
  salvo que Plasma lleve abierto más de un minuto. Si se
  añade «Notificaciones» al panel con la isla abierta, hay que cerrar la sesión y volver a entrar.
- Solo se atiende si el nombre no lo activaría otro programa (mako, dunst). En KDE siempre es activable, pero por
  `plasma_waitforname`, que solo espera.
