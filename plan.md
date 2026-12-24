# Plan: isla en Rust para Windows

Estado: **APROBADO; F0 a F7 hechas** (2026-12-23). Falta F5.2b en Linux. Rama `Windows`, creada desde `origin/rust` (`7c21079`).
Sustituye al port de Python, guardado sin publicar en la rama local `windows-python`.

## Objetivo
Que `rust/` compile y funcione en Windows 11 x64 con el mismo código que en Linux, sin cambiar lo que hace en Linux.

## Alcance
- Incluye: `rust/` (código, pruebas y `Cargo.toml`) y la documentación de Windows.
- Excluye: el paquete Python (salvo `camera_worker.py` en F4), otras interfaces, Windows 10, ARM y publicar versiones.

## Hechos comprobados
- 105 archivos en `src/`, unas 31.000 líneas; 269 pruebas declaradas con `#[test]`, más `panel_gtk`.
- Antes de F1 no compilaba en Windows: `std::os::unix` se usaba en
  10 archivos de `src/` y 5 de `tests/`, y `gtk-layer-shell` no existe para Windows.
- Permisos `0600/0700` escritos a mano en `config`, `servers`, `private`, `reminders` y `runtime`.
- `exec.rs` fija un `PATH` de Linux separado por `:`. Con él, en Windows no se encontraría ni `git`.
- 18 lugares lanzan procesos con `Command::new`. En Windows cada uno puede abrir una consola visible.
- `main.rs` busca la configuración en `HOME`, que Windows no define: caería en la carpeta actual.
- `Cargo.toml` usa `panic = "abort"`: un solo pánico cierra la isla.
- `C:\gtk` trae las bibliotecas para enlazar (`.lib`) y `pkgconf`, que resuelve bien sus rutas.
- `windows-sys` 0.52 ya está en `Cargo.lock`, como dependencia indirecta.

## Lo aprendido en el port de Python (aplicar, no repetir)
- `UTILITY` como tipo de ventana la saca de Alt+Tab. Los estilos puestos a mano se pierden al cambiar de tamaño.
- `set_focus_on_map(false)` y `set_accept_focus(false)`; solo se toma el teclado al pulsar un campo de texto.
- DPI por monitor antes de iniciar GTK. `timeBeginPeriod(1)` solo mientras se anima: 60 cuadros/s en vez de 35.
- Una sola copia con un mutex. Zona horaria IANA con `ucal_getDefaultTimeZone`. Fuente de respaldo «Segoe UI».

## Diseño
- D1. `platform/win.rs`, solo en Windows: DPI, copia única, reloj, teclado y zona horaria, con llamadas directas a la API.
- D2. Un módulo para archivos privados: `0600/0700` en Linux; en Windows, los permisos heredados de `%LOCALAPPDATA%`.
  Reemplaza las copias repetidas.
- D3. `exec.rs` como único lugar que prepara procesos: `PATH` de cada sistema y sin consola en Windows. Mantiene la regla
  de no buscar programas en carpetas que cualquiera pueda escribir.
- D4. `gtk-layer-shell` pasa a dependencia solo de Linux. Se añade `"windows"` a `Placement` y `choose_backend`.
- D5. Una lista de funciones sin portar las apaga y las oculta. Se vacía fase a fase.
- D6. `cfg(windows)` solo en `platform/`, `exec`, archivos privados, `main` y donde un servicio lea `/proc` o `/sys`.

## Dependencias (cada una pide aprobación)
| Fase | Qué | Motivo | Alternativa |
|---|---|---|---|
| F0 | Rust estable con `rustup` 1.29.3 (Apache-2.0/MIT) | Compilar | Ninguna |
| F0 | Visual Studio 2022 Build Tools 17.14: C++ x64 y SDK de Windows 11. Varios GB, pide administrador, licencia propietaria de Microsoft | Enlazar con `C:\gtk` y compilar `ring` | MSYS2: libre, pero con otro GTK; se perdería lo ya probado |
| F1 | `gtk-layer-shell` solo para Linux en `Cargo.toml` | No existe en Windows | Ninguna |
| F2 | `windows` 0.101 (Microsoft, MIT/Apache-2.0), aprobada | Música, volumen, Wi-Fi, avisos | Escribir COM y WinRT a mano |

`cargo` descargará además los paquetes de `Cargo.lock`, sin cambiar versiones.

## Tareas
### F0 · Compilar
- [x] F0.1 Instalar Rust y Build Tools (requiere aprobación).
- [x] F0.2 `cargo check` sin cambios, con `CARGO_TARGET_DIR` en una ruta corta. Anotar los errores reales.

### F1 · La isla se ve (puerta de decisión)
- [x] F1.1 Archivos privados (D2) y sus pruebas.
- [x] F1.2 `exec.rs` (D3), con prueba de `PATH` y de que un programa de la carpeta actual no se ejecuta.
- [x] F1.3 `gtk-layer-shell` solo en Linux; `Desktop` y `choose_backend` reconocen Windows.
- [x] F1.4 Carpetas de configuración, caché y temporales correctas en Windows.
- [x] F1.5 Funciones sin portar apagadas y ocultas (D5). Ningún sondeo lanza programas de Linux.
- [x] F1.6 `platform/win.rs` y ventana: foco, Alt+Tab, DPI, animación y copia única.
- [x] F1.7 Pruebas: pasan en Windows; las exclusivas de Linux se marcan con su motivo, sin borrarlas.
- [x] F1.8 **Puerta:** el usuario la prueba en sus dos pantallas y decide si se sigue.

### F2 · Sistema (depende de F1)
- [x] F2.1 Procesador, memoria, disco y red. F2.2 Batería, energía y bloqueo de sesión.
- [x] F2.3 Música y volumen. F2.4 Portapapeles, solo después de F2.2: debe vaciarse al bloquear.
- [x] F2.5 Wi-Fi, Bluetooth, USB y capturas.

### F3 · Desarrollo (depende de F1)
- [x] F3.1 git, GitHub, CI y despliegues. F3.2 Servidores, puertos y Docker.
- [x] F3.3 Agentes. F3.4 Comando largo en PowerShell.

### F4 · Avisos y presencia (depende de F2.2)
- [x] F4.1 Leer avisos de Windows. Exige un permiso del usuario y quizá empaquetar la app: comprobar antes de prometerlo.
- [x] F4.2 Presencia con `camera_worker.py`.

### F5 · Entrega
- [x] F5.1 `.exe` con las DLL de GTK, inicio con la sesión y desinstalación.
- [x] F5.2a Guía de Windows: `docs/WINDOWS.md`.
- [ ] F5.2b `make check` y `make check-x11` en Linux. Este equipo no tiene Linux ni WSL.

### F6 · Funciones que faltan en Windows (aprobada el 2026-12-23)
Sin crates nuevos. Solo se activan dos partes más de `windows` 0.101: `Win32_System_Services` y `Win32_System_Performance`.
- [x] F6.0 Probar git (ramas, stash, merge, fetch, pull, push) en repos temporales y GitHub solo en lectura. Arreglar lo que falle.
- [x] F6.1 Temperatura en Sistema, con el contador «Thermal Zone» de Windows. Aquí responde (55 °C) sin administrador. Es la
  zona que publica el fabricante, no siempre el procesador; si no hay, sigue «Sin sensor».
- [x] F6.2 «Servicios caídos» (`units`): servicios automáticos parados con código de error. Se descartan los que nunca
  arrancaron y los que se inician por evento; `MapsBroker` (código 50) sirve de caso de prueba. Solo avisa.
- [x] F6.3 Casillas rápidas. Avión: apaga Wi-Fi y Bluetooth y recuerda cuáles estaban encendidos. Ahorro: modo de energía
  «Mejor eficiencia», con una función de Windows sin documentar. No molestar y Luz nocturna: abren su página de Configuración.
- [x] F6.4 «Liberar memoria» (`mem_relief`): con la RAM al 90 % durante 15 s, `EmptyWorkingSet` en tus apps en reposo, con los
  mismos límites que en Linux. No cierra nada. Coste: esas apps tardan algo más al volver a ellas.
- [x] F6.5 Discos USB que Windows trata como fijos: se reconocen por el tipo de bus.
- [x] F6.6 Tokens de OpenCode con `winsqlite3.dll`, que ya trae Windows. OpenCode no está instalado aquí: solo se probaría
  con una base creada para la prueba.
- [x] F6.7 Bajar el reposo de 1,65 % a menos de 1 % de un núcleo, criterio de F1 aún sin cumplir. Primero medir por hilo.

Fuera: «Cuidar batería» (depende de cada fabricante) y cambiar No molestar o Luz nocturna desde la isla. Windows no da API,
y escribir a mano sus datos del registro puede estropear esos ajustes.

Aceptación: cada regla con su prueba, `cargo test` sin fallos, clippy limpio en lo nuevo, tipos de Linux correctos, nada
cambia en Linux y `UNPORTED` queda vacío. Las pruebas no apagan radios, no cambian la energía y no tocan apps del usuario.

## Criterios de aceptación de F1
- `cargo test` termina sin fallos en Windows y clippy no señala nada en las líneas nuevas.
- La isla sale centrada en ambas pantallas, transparente, encima de todo, fuera de Alt+Tab y sin robar el foco.
- Se abre con el ratón, se arrastra y deja escribir la ciudad.
- No aparece ninguna consola. En reposo, menos del 1 % de un núcleo; se mide la memoria.
- La configuración se guarda y se recupera, y ninguna función sin portar queda visible.

## Verificación
```powershell
$env:PATH = "C:\gtk\bin;$env:PATH"; $env:PKG_CONFIG_PATH = "C:\gtk\lib\pkgconfig"
$env:CARGO_TARGET_DIR = "$HOME\.cache\isla-target"
cargo test --manifest-path rust\Cargo.toml
cargo clippy --manifest-path rust\Cargo.toml --all-targets
```

## Riesgos
- R1. **Linux no se puede probar en este equipo.** Hay que pasar F5.2 en Linux antes de unir la rama a `rust`.
- R2. `rust` sigue cambiando y `runtime.rs` concentra casi 4.000 líneas: habrá conflictos. Traer cambios a menudo.
- R3. Un `unwrap` que en Linux nunca falla puede cerrar la isla en Windows. Revisar los del arranque en F1.
- R4. La ruta de esta carpeta es muy larga. Por eso la compilación va fuera y la repo usa `core.longpaths`.

## Supuestos
- S1. Confirmado: `gtk` 0.18 compila con GTK 3.24.52 y MSVC.
- S2. Confirmado en lo medido; faltan arrastrar y escribir, que prueba el usuario en F1.8.

## Preguntas abiertas
Ninguna bloquea F0 ni F1.

## Resultados de F0 y F1 (2026-12-23)
- Rust 1.100.1 y Build Tools 17.14 con el SDK 10.0.22621. Sin cambios, la compilación paraba en `gtk-layer-shell-sys`.
- Pruebas en Windows: 286 pasan, 0 fallan. Seis no se compilan allí: usan `sh`, `/proc` o permisos de Linux.
- Linux: solo comprobado que todo, pruebas incluidas, pasa el comprobador de tipos para `x86_64-unknown-linux-gnu`.
  **No se ha ejecutado** (F5.2).
- Isla real: sale en ambas pantallas, encima de todo, fuera de Alt+Tab, sin tomar el foco. El panel abre y cierra con el
  ratón. La segunda copia termina sola.
- Versión final: 2,8 MB, 0,13 % de un núcleo en reposo, 78 MB de RAM (42 privados), arranque de 1 a 3 s.
- Clippy 1.100 da avisos en código anterior a esta rama (21 en la biblioteca). No se tocaron, para no chocar con `rust`.
- `UNPORTED`, en `platform/mod.rs`, lista lo que falta. Al portar una función se quita de ahí.

## Resultados de F2 (2026-12-23)
- Código en `platform/win/`: `system`, `events`, `audio`, `media`, `devices`, `screen`. Dependencia: `windows` 0.101.
- Pruebas en Windows: 294 pasan, 0 fallan. Linux: solo comprobación de tipos y clippy, sin ejecutar.
- Comprobado con datos reales: batería, discos, red, volumen (lectura), apps que suenan, música con carátula y pausa,
  portapapeles, 13 redes Wi-Fi, captura de pantalla completa y páginas del panel.
- **Sin probar:** bloquear, suspender, apagar, expulsar un USB, conectar a otra Wi-Fi, encender o apagar radios, modo
  oscuro, cambiar el volumen, Recorte y Grabar. Cambian el equipo; los prueba el usuario.
- Reposo: 1,05 % de un núcleo sin sonido (objetivo: menos de 1 %). Con sonido, unos 3 a 5 % por la animación.
- Sin API pública, sus casillas no salen: no molestar, luz nocturna, avión y ahorro. Bluetooth: conectar abre Configuración;
  no se lee la batería de cada dispositivo. Temperatura: pide administrador.
- Sin aviso de bloqueo no se guarda el portapapeles, porque no se podría vaciar. Se respetan las marcas de los gestores de claves.
- Grabar usa `ms-screenclip:?type=recording`, que Microsoft da por obsoleto. Si falla, pasar a `ms-screenclip://capture/video`.
- Cámara y micrófono («privacy») y el disco también quedaron portados.

## Resultados de F3 (2026-12-23)
- `platform/win/process.rs` hace de `/proc` y `ss`: orden, carpeta, PATH, puertos, cierre y ventana de un proceso.
  Los puertos salen con el formato de `ss`, así que se leen con el mismo código que en Linux.
- Portados: git, GitHub, CI, despliegues, servidores, puertos, contenedores, agentes, esperas, contexto, portapapeles dev,
  hosts y comando largo. Quedan en `UNPORTED`: `mem_relief` y `units` (sin equivalente), y `ms`, `presence` y `notifs` (F4).
- Pruebas en Windows: 280 pasan, 0 fallan. Son menos que en F2 porque `dev_a` ya no repite las internas de `src/dev`.
  Linux: tipos y clippy, sin ejecutar.
- Comprobado de verdad: `npm run dev` detectado, cerrado con sus hijos y relanzado; stage y commit en un repo temporal;
  puertos; Claude en marcha con tokens, cuota y su ventana localizada; ping; aviso de comando largo leído por la isla.
- **Sin probar:** GitHub, CI y despliegues (falta `gh`), Docker (no está instalado), traer una ventana al frente,
  push y pull, y activar «Comando largo» en el perfil real. El gancho se probó con un historial simulado.
- Cerrar un servidor lo corta sin aviso: Windows no tiene SIGTERM para programas de consola.
- Comando largo usa el perfil de PowerShell 7. El de Windows PowerShell 5.1 solo si ya permite scripts.
- Tokens de OpenCode: piden `sqlite3`, que Windows no trae.
- Programas de git, `gh` y Docker: solo los instalados para todo el equipo (regla D3).
- Reposo con todo activo menos el sonido: 1,72 % de un núcleo (objetivo: menos de 1 %, no cumplido) y 98 MB de RAM.

## Resultados de F4 (2026-12-23)
- **Avisos:** Windows deja leerlos sin empaquetar la app. El evento de aviso nuevo sí exige empaquetar (`0x80070490`).
  Por eso `platform/win/notify.rs` mira cada segundo la fecha de `wpndatabase.db-wal` y lee la lista solo si cambió.
  Ese archivo no está documentado: si deja de servir, los avisos llegan con hasta 10 s de retraso.
- **Presencia:** la isla usa un Python propio en `~/.isla-dinamica/python`, con `opencv-python-headless<5`. OpenCV 5 ya no
  trae el detector usado. La orden de instalación se copia desde la página Presencia; la isla no instala nada.
- `FaceDetector` pasó a `services/face_detector.py`, sin GTK. La isla en Rust carga el proceso de la cámara sin el inicio
  del paquete, también en Linux. El SHA-256 de los modelos lo calcula GLib, en los dos sistemas.
- Tras bloquear, la isla no apaga la pantalla: lo hace Windows, y forzarlo suspendería los portátiles modernos.
- `UNPORTED` queda en `mem_relief` y `units`, sin equivalente en Windows.
- Pruebas en Windows: 284 pasan, 0 fallan. Linux: tipos y clippy, sin ejecutar. En Python, 8 módulos de presencia en
  Windows con sustitutos: fallan las mismas 4 pruebas que antes del cambio (permisos y NumPy), y pasa la nueva.
- Comprobado de verdad: dos avisos propios, leídos en 1 s, una vez cada uno.
- Comprobado con OpenCV simulado: sin cámara avisa y no bloquea; con cámara te ve.
- Con cámara y OpenCV reales: el usuario registró su rostro y el proceso de la cámara lo reconoce (2026-12-23).
- **Sin probar:** el bloqueo por ausencia, Teams y Outlook, y
  abrir una app al pulsar su aviso.
- Límites: un aviso del navegador abre el navegador, no el mensaje. Windows no da la urgencia ni la imagen del aviso: se
  usa el logotipo de la app. OpenCV puede fallar si la ruta del usuario tiene tildes o eñes.
- Reposo: 1,65 % de un núcleo, media de cuatro copias de 40 s sin sonido (objetivo: menos de 1 %, no cumplido).

## Resultados de F5 (2026-12-23)
- `rust/tools/windows/empaquetar.ps1` genera `isla-dinamica-windows.zip` (23 MB, 65 MB instalada): el programa, las DLL de
  GTK que usa, iconos, licencias y el proceso de la cámara. No usa herramientas nuevas.
- `Instalar.cmd` instala para el usuario, sin administrador: menú Inicio, inicio con la sesión y entrada en Aplicaciones.
- Al desinstalar, el programa se llama con `--limpiar`, que quita la línea de «Comando largo» de PowerShell.
- Comprobado: arranca sin GTK en el `PATH` y sin cargar nada de fuera del paquete; pinta los iconos; instalar, actualizar y
  desinstalar conservando ajustes. No toca una carpeta con archivos ajenos.
- Pruebas en Windows: 284 pasan, 0 fallan. Linux: tipos y clippy, sin ejecutar.
- **Sin probar:** otro equipo, el arranque al iniciar sesión, desinstalar desde Configuración y borrar también los datos.
- El programa no está firmado: Windows puede avisar al abrirlo si se descarga de Internet.

## Resultados de F6 (2026-12-23)
- **Git:** una prueba nueva (`git_de_punta_a_punta`) hace commit, push, pull, fetch, ramas, stash, merge y conflicto contra un
  remoto local. No hubo que arreglar nada.
- **GitHub, solo lectura:** cuentas, PR y bandeja leídas con `gh`. Despliegues y CI responden, pero esos repos no tienen
  ninguno que enseñar. **Sin probar:** aprobar, comentar, fusionar, cambiar de cuenta y push a GitHub.
- **Temperatura:** 58 °C leídos sin administrador.
- **Servicios caídos:** `system::failed_services`. En este equipo sale «Administrador de mapas descargados» (código 50).
- **Casillas:** Avión y Ahorro nuevas; No molestar enseña su estado real. Esa y Luz nocturna abren Configuración.
  **Sin probar:** pulsar Avión y Ahorro, porque las pruebas no cambian el equipo.
- **Liberar memoria:** probado con un proceso propio. **Sin probar:** el caso real, con la RAM al 90 %.
- **Discos USB fijos:** probado con uno real. Expulsar abre «Quitar hardware de forma segura» de Windows, sin probar.
- **OpenCode:** probado con una base creada para la prueba.
- **Reposo: 0,86 % de un núcleo** (antes 1,65 %; objetivo < 1 %) y 107 MB, con todo activo menos presencia y comando largo.
  Los procesos se leen con una sola llamada, se guardan los objetos de sonido y los datos de CPU y red ya no repintan la isla
  con el panel cerrado. Esto último (`changed_in_panel`) es código común: también cambia en Linux.
- `UNPORTED` quedó vacío en Windows.

## F7 · Instalador de un solo archivo (pedido el 2026-12-23)
- [x] F7.1 `isla-dinamica-instalador.exe` con IExpress, que viene con Windows: sin dependencias nuevas. `asistente.ps1` pregunta,
  descomprime y llama a `instalar.ps1`. `empaquetar.ps1` lo crea junto al `.zip`.
- [x] F7.2 Icono, versión y autor en «Aplicaciones instaladas». La copia nueva se prepara antes de quitar la anterior.
- [x] F7.3 Probado con una copia de otro nombre: cancelar, instalar con `/Q` (11 s), actualizar sin restos ni volver a activar
  el inicio, y desinstalar. Defender no detecta nada.
- **Sin probar:** pulsar «Aceptar» en la ventana, un fallo a mitad de la instalación y otro equipo.
- El código de la isla no cambia. El instalador no está firmado.

## Siguiente paso
F5.2b en Linux, antes de unir la rama a `rust`. Push solo cuando el usuario lo pida.
