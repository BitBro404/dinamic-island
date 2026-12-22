# Plan: rediseño, cuotas de agentes, memoria y migración a Rust

Estado: **pendiente de aprobación**. Rama de partida: `rescate/version-diciembre` (`65c75c2`).
Imagen de estilos: `docs/propuestas/estilos-isla.png` (maquetas, no capturas).

## Hechos comprobados (2026-12-20)

- `~/Projects/dinamic-island-usb` contiene un port a Rust: ~23 500 líneas con pruebas, GTK3 + gtk-layer-shell.
  Sus notas registran 198 pruebas en verde y 29 MB frente a 127 MB en Python. No se ha compilado aquí.
- Ese port se abandonó: la isla no se veía ni respondía al ratón, y el panel quedó a medias. Las pruebas
  eran de lógica y nadie validó la interfaz. Faltan reproductor (MPRIS), varias páginas y lo de diciembre
  (pestaña, agentes, cámara en proceso aparte).
- Agentes: ya se leen Claude, Codex y OpenCode (`services/agents.py`, `quota_live.py`), cada 30 min. No hay aviso al 80 %.
- El reconocimiento facial ya corre en un proceso Python aparte que habla JSON (`camera_worker.py`).
- No encontré soporte de desenfoque en labwc/wlroots 0.20: la transparencia será sin blur.
- `/proc/sys/vm/drop_caches` exige root. `memory.reclaim` de los cgroups del usuario se puede escribir sin root.

## Orden: primero Python, después Rust

El diseño y las funciones se validan en pantalla con la isla actual. Esa versión queda como referencia del
port. El intento anterior falló justo por portar sin validar la interfaz. Coste: el dibujo se escribe dos veces.

## Fase 1 · Diseño (puntos 1, 2 y 3)

- [x] 1.1 Forma pura `notch_path(borde, ancho, alto)`: esquinas cóncavas junto al borde y redondeadas fuera.
- [x] 1.2 Borde superior/inferior: muesca pegada al borde, con hora, fecha y clima.
- [x] 1.3 Borde lateral: repisa con texto horizontal apilado (hora, fecha, clima). Nada de texto girado.
- [x] 1.4 La base muestra siempre hora, fecha y clima; sin datos de clima, ese hueco se oculta.
- [x] 1.5 La reproducción pasa a burbuja: carátula y anillo de progreso; al pasar el ratón, título y controles.
- [x] 1.6 Estilos A, B, C y D, con **B por defecto**, también en panel y tarjetas. Selector «Apariencia» con
      muestra de cada uno; se aplica al instante y se guarda en `config.json` (valor inválido → B). Contraste de texto comprobado sobre fondo claro y oscuro.
- [x] 1.7 «Esconder en pestaña» se conserva como opción, apagada por defecto: contradice «mostrar siempre».

Toca: `ui/{paint,pill,pill_view,bubbles,style,dock,placement}.py`, `window.py`, pruebas de píldora y burbujas.
Aceptación: capturas en los 4 bordes y las 2 pantallas, con y sin música.

## Fase 2 · Agentes (punto 5)

- [x] 2.1 Detectar procesos en marcha: Claude, Codex, OpenCode, VS Code, Cursor, Gemini. Burbuja por agente activo.
- [x] 2.2 Por agente: usado, restante y reinicio de cada límite que su servicio informe.
      Claude: sesión de 5 h y semana. Codex: las ventanas que devuelva su plan. OpenCode: según proveedor.
      Límite que no exista se muestra como «sin dato», nunca estimado.
- [x] 2.3 Tokens locales por día, semana y mes.
- [x] 2.4 Aviso al 80 % de la sesión de Claude/Codex: una vez por ventana, se rearma al reiniciarse.
- [x] 2.5 Consulta cada 5 min con el agente en marcha; cada 30 min si no.

Límites: las direcciones de cuota de Claude y Codex no están documentadas y pueden cambiar.
VS Code no tiene cuota propia: solo se detecta.

## Fase 3 · Memoria al 90 % (punto 6)

El TRIM es de discos SSD; aquí se trata de liberar RAM. Vaciar la caché no ayuda: Linux ya la cuenta como
disponible y la suelta sola; borrarla obliga a releer del disco.

- [x] 3.1 Disparo: `MemAvailable` < 10 % sostenido 15 s.
- [x] 3.2 Acción: `memory.reclaim` sobre apps del usuario en segundo plano, sin root. Mueve a swap lo que no se usa.
- [x] 3.3 Frenos: máximo una vez cada 10 min; no actuar con swap > 80 %; nunca cerrar procesos.
- [x] 3.4 Aviso con lo liberado y las apps que más consumen.

Riesgo: tirón breve al volver a una app movida a swap. Debe medirse antes de activarlo por defecto.

## Fase 4 · Rust (punto 4)

- [x] 4.1 Instalar `rustc`, `cargo`, `libgtk-3-dev`, `libgtk-layer-shell-dev` (**requiere aprobación y sudo**).
- [x] 4.2 Traer `src/`, `Cargo.*` y pruebas a una rama `rust`; compilar y ver qué pasa hoy. Puerta: si la base
      no sirve, se decide de nuevo antes de seguir.
- [x] 4.3 Quitar la dependencia `opencv`; el binario llama al `camera_worker.py` existente por JSON (hecho con el bloque presencia).
  **Resultado de la puerta 4.2 (2026-12-20, rama `rust`, carpeta `rust/`):** compila sin OpenCV y pasan 208 pruebas,
  pero la base está incompleta: el panel solo tiene la página Inicio (reloj, fecha y batería) y en reposo se ve una
  píldora vacía. Sin conectar al programa: notificaciones, música, GitHub, git, servidores, despliegues, presencia,
  capturas. Tampoco tiene nada de las fases 1, 2, 3 y 5. Medido: Python 95 MB RSS / 54 MB PSS / 1,4 % CPU;
  Rust 33 / 9 / 0 %, casi sin funciones. 4.3: `opencv` quitado; falta llamar a `camera_worker.py`.
  El usuario decidió completar Rust (2026-12-20), por bloques y con su visto bueno en cada uno.
- [x] 4.4 Ventana, formas, burbujas y ratón. Puerta: validación del usuario en pantalla.
  **Hecho (2026-12-20):** muesca, cuatro estilos, reposo con clima real, burbujas, avisos, alarma y pestaña.
  211 pruebas pasan. El usuario la probó en pantalla y la dio por buena. Pendiente para otros bloques:
  burbuja de música (MPRIS), forma de ventana en X11 sin compositor y posponer recordatorios.
- [x] 4.5 Panel y páginas por bloques: Inicio y medios; red y sistema; desarrollo y agentes; presencia.
  **Inicio y medios (2026-12-20):** hecho y validado por el usuario en pantalla.
  218 pruebas pasan. Con un vídeo sonando: Rust entre 2,5 y 6 % de CPU, Python 7 %. Pendiente en Inicio: accesos,
  sección de desarrollo, «Más opciones» y casilla Presencia; cada uno entra con su página.
  - Bloque 3 (red y sistema), código escrito y sin probar en pantalla: Wi-Fi, Bluetooth, Red, Sistema, USB, Energía, Descargas y Más (`src/panel/pages.rs`), con accesos desde Inicio. Falta: capturar cada página, medir CPU y RAM, y el visto bueno del usuario.
  - Bloque «herramientas» escrito (portapapeles con `wl-paste --watch`, temporizador, Pomodoro, recordatorios, clima, dólar), pruebas en verde, validado por el usuario el 2026-12-20. Falta: ajustes del Pomodoro y barra de temperatura por día. «Tareas» va con el bloque de agentes. «Más» solo enseña las funciones ya portadas (`READY` en `pages.rs`).
  - Bloque «desarrollo y agentes», parte 1 (agentes) escrita: detección por procesos, tokens de Claude y Codex (hoy, 7 y 30 días), cuota en vivo y guardada, aviso al 80 %, «agente esperando» (burbuja y tarjeta), páginas Agentes y Tareas, fila DEV en Inicio. Validada por el usuario el 2026-12-20. Falta: traer al frente la ventana del agente (necesita cliente Wayland), OpenCode (SQLite). Partes siguientes: servidores y proyectos git; GitHub (PR, CI, despliegues, cuentas); Teams/correo y comando largo.
  - Parte 2 (servidores y proyectos) escrita: servidores por `ss` y Docker con avisos de arranque/caída, detener/reiniciar con doble clic, recordados para relanzar (log 0600); proyectos git con estado, fetch cada 5 min, avisos de commits por bajar o sin subir, carpetas vigiladas y repos desconectados. Validada por el usuario el 2026-12-20. El runtime guarda `servers_recent`, `git_folders` y `git_ignored`; la ventana los toma del disco al guardar.
  - Parte 3 (GitHub) escrita: PR propias/pedidas/ajenas/fusionadas, bandeja, avisos de CI/revisión/fusión/PR nueva, despliegues (30 s/90 s), cambio de cuenta `gh auth switch`, aprobar/fusionar/cerrar con «¿Seguro?», pull/push en Proyectos. Atajos: sin detalle de PR, sin pedir cambios con texto, sin ramas/stash/merge local, sin proyectos por cuenta. Validada por el usuario el 2026-12-20.
  - Parte 4 escrita: comando largo (gancho en ~/.bashrc solo al activar «Comando largo», carpeta 0700 en $XDG_RUNTIME_DIR, aviso con programa+subcomando y duración); Teams y correo clasificados en `core.notify` con su página. Teams queda vacío hasta el bloque de notificaciones (Rust aún no captura avisos del escritorio). Validada por el usuario el 2026-12-20.
  - Bloque presencia escrito: hilo propio con `PresenceService` (services/presence_rt.rs), cámara y reconocimiento en el `camera_worker` de Python (stdin/stdout, sin disco), swayidle solo con la función encendida, bloqueo y pantalla por `platform/`, página con pausa, minutos, «¿Eras tú?» con miniatura y registro/borrado de rostro. Falta OpenCV en el Python del sistema (python3-opencv + opencv-data, ya instalados). Añadidos horario editable y botón de reconocimiento (`presence.identity`). Validado por el usuario el 2026-12-21.
  - Bloque notificaciones escrito: monitor D-Bus `BecomeMonitor` sobre `Notify` (conexión propia, filtro en hilo GDBus → canal → bucle principal), tarjeta salvo «No molestar» (urgentes siempre), categoría `notif_cat` para la isla escondida, abrir la app solo si su desktop-entry coincide, página Notificaciones (abrir, quitar, borrar, marcar leídas) y botón «Avisos» con contador en Inicio. Atajo: sin imágenes del aviso (solo icono). Validado por el usuario el 2026-12-21.
  - Bloque captura escrito (services/shots.rs + window.rs): grim+slurp solo en wlroots, Spectacle en KDE (la sesión ahora es KDE Plasma/kwin_wayland; grim no funciona ahí). Recorte/Pantalla esconden la isla, guardan en Imágenes/Capturas y copian al portapapeles; Grabar usa wf-recorder (wlroots, con página Grabación y Detener) o `spectacle -R r` (KDE, Spectacle controla parar y guardar). La unidad isla-rust se lanza ahora con XDG_CURRENT_DESKTOP=KDE y DISPLAY=:0. Validado por el usuario el 2026-12-21.
  - Últimas funciones de Python portadas (2026-12-21): «CI en vivo» (dev/ci.rs: checks de la rama actual de cada repo vigilado, una consulta GraphQL cada 25 s con algo en curso y si no cada 115 s, burbuja con progreso, aviso con el check y el paso que falló, y el aviso de CI de la PR se calla 10 min) y «Liberar memoria» (services/memrelief.rs: con la RAM al 90 % durante 15 s llama a `memory.reclaim` sobre las apps quietas, una vez cada 10 min, nada con la swap al 80 %). Con esto Rust tiene las 23 funciones de Python. Validadas por el usuario el 2026-12-21. Sin probar en vivo: un CI real en curso (ningún repo vigilado tiene checks) y una RAM al 90 %.
- [x] 4.6 Cambio final hecho el 2026-12-21: autostart → ~/.local/bin/isla-dinamica-rust. Respaldo y cómo volver en ~/.local/share/isla-dinamica-respaldo-20261221-2131/VOLVER-A-PYTHON.txt. El paquete Python sigue instalado (camera_worker del reconocimiento facial).

Aceptación: mismas páginas y avisos, ≤ 70 MB de RAM y validación visual por bloque.

## Fase 5 · Propuestas para desarrolladores (punto 7, a elegir)

Cada función aprobada lleva su interruptor en la página de funciones que ya existe (`feature(...)`).

1. **Agente esperando**: burbuja cuando Claude/Codex termina o pide permiso; clic lleva a su terminal.
2. **CI en vivo**: estado de GitHub Actions de tu rama y aviso al fallar, con el paso que falló.
3. **Comando largo**: aviso cuando termina un build o test de más de 30 s, con resultado y duración.
4. **Puertos**: qué proceso ocupa cada puerto, abrir en navegador y cerrarlo.
5. **Contenedores**: avisa si uno cae o se reinicia; ver logs y reiniciar.
6. **Cambio de contexto**: rama, cambios sin commit y PR del proyecto enfocado.
7. **Portapapeles dev**: formatear JSON, decodificar JWT/Base64, convertir timestamps, todo local.

**Hechas 1, 2 y 3 (2026-12-20); 4 a 7 (2026-12-21)**.

### 5.4 Puertos y 5.5 Contenedores (en Rust, 2026-12-21)

Hecho hoy en Servidores: servidores de desarrollo propios (abrir, detener, reiniciar), grupos Docker (abrir, reiniciar,
detener) y avisos de arranque/caída. Falta y se hace aquí:

- [x] 5.4 Interruptor `ports`: sección «Otros puertos» con todo puerto TCP a la escucha que no salga ya como servidor:
      programa y pid (solo visibles si son tuyos), si escucha solo en este equipo o abierto a la red, abrir en el
      navegador y cerrar (SIGTERM con «¿Seguro?», solo procesos tuyos y comprobando que el pid sigue en ese puerto).
- [x] 5.5 Interruptor `containers`: aviso cuando un contenedor entra en bucle de reinicio (estado `restarting` de
      `docker ps`) y botón «Ver logs» que abre la terminal con `docker logs -f --tail 200` (o `docker compose -p … logs`).
- Pruebas: parseo de `ss` para puertos, detección de reinicios, argv de logs con nombres validados.
- Validadas por el usuario el 2026-12-21.
- Límite: en este equipo Docker da «permission denied» (usuario fuera del grupo `docker`): contenedores solo con pruebas.

### 5.6 Cambio de contexto y 5.7 Portapapeles dev (2026-12-21), validados por el usuario

- [x] 5.6 `context`: línea en la sección DEV de Inicio con el repo vigilado de actividad más reciente (sesión de
      Claude en su carpeta de `~/.claude/projects` o fecha de `.git/index` / `.git/logs/HEAD`), rama, cambios, ↑↓ y su
      PR (por `headRefName`). git se lee con `GIT_OPTIONAL_LOCKS=0` para no falsear esa fecha. No usa la ventana
      enfocada (Wayland no la expone sin un script de KWin).
- [x] 5.7 `devclip`: en Copias, «DEV · lo último copiado»: JSON formateado/compacto, JWT (cabecera, contenido y
      fechas; nunca la firma), Base64 a texto, epoch ⇄ fecha. Se guarda el resultado, no el texto.
- Burbujas: la pestaña muestra las mismas burbujas que el reposo; la de un agente lleva su icono y el % debajo.

### 6. Sistemas (2026-12-21), validado por el usuario

- [x] `units`: unidades systemd `failed` (sistema y usuario) en Sistema, con logs (`journalctl -f` en la terminal) y
      reinicio: las de usuario directo; las del sistema en la terminal con `sudo` (la contraseña la escribe el usuario).
      Avisa solo de las que fallan con la isla ya abierta. Cada 60 s.
- [x] `disk`: `df -P -k` cada 5 min (sin `/dev/loop` de snaps). Aviso al pasar del 90 %, una vez; se rearma bajo el 85 %.
      Mide con `du` las carpetas típicas de `~` solo cuando avisa.
- [x] `hosts`: lista `watch_hosts` en la config (máx. 20): HTTP(S) `HEAD` (5xx = caído), TCP o `ping`, cada 60 s y en
      paralelo. Caído tras 2 fallos seguidos; avisa al caer y al volver.

### 7. Servidores rehechos (2026-12-21), validado por el usuario

- [x] Desplegables: DESARROLLO (en marcha + detenidos, abierto), SISTEMA (otros puertos, cerrado), DOCKER. Recuerdan
      si los abriste o cerraste.
- [x] Cada servidor se despliega: carpeta, orden y botones grandes como los de Energía (Abrir, Reiniciar, Detener /
      Iniciar, Olvidar); los que paran piden un segundo clic.
- [x] Detenidos: si su puerto está ocupado, quién lo usa y cuál le tocaría (`next_free`, el siguiente libre, como Vite).
- [x] Docker: suspender/reanudar el demonio (`systemctl stop|start docker.socket docker.service`; la contraseña la
      pide polkit en su ventana).

### 8. Proyectos + GitHub y burbujas de la pestaña (2026-12-21), validado por el usuario

- [x] Una sola página «Proyectos»: arriba lo que te piden revisar; cada repo desplegable con git, sus PR, su CI y
      sus despliegues, y botones grandes (Bajar, Subir, Editor, Carpeta, GitHub); luego lo de GitHub sin copia local,
      fusionadas, bandeja y carpetas vigiladas. «github» abre Proyectos; el botón GitHub de Inicio y Más desaparece.
- [x] Burbujas de la isla escondida colgando de la pestaña hacia dentro (abajo en el borde superior, hacia el
      centro en vertical), pintadas con Cairo: A muescas, B gotas, C cuentas, D carpeta (por defecto), E puntos.
      Se eligen en Más → «Burbujas con la isla escondida» (`tab_bubbles` en la config).
- [x] Sin botón de Teams y correo en Inicio (no se usan); su interruptor sigue en Más.

### 9. Motor de proyectos (2026-12-22), validado por el usuario

- [x] Identificador: además de tus carpetas, busca repos en carpetas comunes que existan (`~/Projects`, `~/src`,
      `~/code`…), sin `git fetch` en esas. Cada repo dice su tipo (Vite, Rust, Python…) por sus archivos.
- [x] Pulsar un repo en Proyectos abre la página «Proyecto» (como GitHub Desktop): cambios con añadir/quitar del
      stage y descartar (con confirmación), commit con mensaje, ramas (cambiarse y crear), historial con «por subir»,
      Pull/Push/Publicar, fetch, Crear PR (abre la comparación en GitHub si la rama está publicada y subida), sus PR
      y su CI. Todo se comprueba contra lo leído del repo antes de lanzar git.
- [x] Fuera: el botón Proyectos de Inicio muestra ↑ por subir y ↓ por bajar de todos los repos, y cada fila de
      Proyectos tiene bajar/subir sin entrar.
- [x] Bloque PULL REQUEST: origen → destino (desplegable, por defecto la principal), estado en color y Crear PR.


Recomendadas: 1, 2 y 3. Servidores locales, Docker, Git y PR ya existen en parte; 4–6 los amplían.

### 10. Recordatorios y borde superior (2026-12-22), validado por el usuario

- [x] Posponer recordatorios: el aviso vencido es la tarjeta con «Clic para posponer 10 min» y el clic lo vuelve a crear.
- [x] Burbuja de música: ya existía en Rust (la nota pendiente de 4.4 estaba desactualizada).
- [x] Isla pegada al borde superior en ambos monitores aunque haya barra de KDE (`set_exclusive_zone(-1)`).

### 11. OpenCode y ventana del agente (2026-12-22), validado por el usuario

- [x] Clic en la burbuja de un agente que espera: KWin activa la ventana de su proceso o de un padre (solo KDE).
- [x] OpenCode: tokens de hoy/7/30 días con `sqlite3 -readonly` sobre `~/.local/share/opencode/opencode.db`
      (tabla `session_message`; nunca se leen las tablas de credenciales).
- [x] Claude se mide solo por la cuota del plan; Consumo queda para Codex y OpenCode.

### 12. Imágenes en avisos y ajustes del Pomodoro (2026-12-22), validado por el usuario

- [x] La tarjeta del aviso muestra su imagen (`image-data`, `image-path` o icono con ruta); los píxeles se validan
      y se guardan como PNG 0600 en `$XDG_RUNTIME_DIR/isla-avisos` (16 nombres reutilizados).
- [x] Pomodoro: enfoque, descanso, descanso largo, «largo cada» y seguir solo, guardados en la configuración.

### 13. Flecos pendientes (2026-12-22), validado por el usuario

- [x] Recordatorios que ya sonaron: posponer 5 min, 15 min, 1 h, mañana o darlos por hechos (una hora).
- [x] Clima: barra de mínima a máxima por día contra el rango de la semana.
- [x] Proyecto: stash (guardar, aplicar, borrar), fusionar ramas locales, traer ramas solo remotas, cancelar merge.
- [x] PR: página de detalle (descripción, checks, revisiones) con aprobar, fusionar, cerrar y pedir cambios con texto.
- [x] Agente en Konsole: se elige su pestaña por D-Bus antes de activar la ventana.
- [x] Lista de Avisos con la imagen de cada aviso (64 archivos reutilizados; la lista guarda 60), validado por el usuario.
- [x] Ruedita de carga en las acciones de git y GitHub (filas de PR y repos, detalle de PR, página Proyecto), validado por el usuario.
- [ ] Forma de ventana en X11 sin compositor: sin hacer (la sesión es Wayland, no se puede probar).

## Verificación

Pruebas unitarias por función pura, capturas por fase y `--doctor`. Las 6 pruebas desactualizadas se corrigen en la fase 1.
Sin commit ni push sin permiso.
