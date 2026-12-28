# Plan: la isla en KDE Plasma (Wayland)

Estado: **implementado y probado en Plasma; sin commit** (aprobado el 2026-12-25). Rama `rust`, desde `c0d1b17`.

Herramientas: graphify ✗ · rtk ✗ · caveman ✗ · ponytail ✗ → sustitutos (`rg`, salida filtrada, respuestas breves, cambio mínimo) · mwg no aplica.

## Objetivo

Que en Plasma funcionen las casillas Oscuro y Luz nocturna y el apagado de pantalla, y que `--doctor` y
`install.sh --deps` digan la verdad. Sin cambios de comportamiento en los demás escritorios, salvo los
nombres de paquetes de apt.

## Hechos comprobados (Kubuntu 26.10, Plasma 6.7.5, 2026-12-24)

- `grim`, `wf-recorder` y `wlopm` fallan en KWin: no ofrece esos protocolos de wlroots.
- `services/shots.rs` ya usa Spectacle en KDE. Solo miente `--doctor`: `capture::methods()` y
  `record::methods()` no tienen más uso en `src` que el diagnóstico.
- `screen::methods()` sí se ejecuta: `presence_rt.rs` llama a `screen::apply`. En KDE elige `wlopm` y falla.
- El método `kscreen-doctor` usa `output.*.disable`, que desactiva los monitores en vez de apagarlos.
  Esta versión tiene `kscreen-doctor --dpms on|off`, solo para Wayland.
- `quick.rs` lee y cambia Oscuro y Luz nocturna solo con gsettings de GNOME.
- Con el tema oscuro de Plasma, `org.gnome.desktop.interface color-scheme` ya vale `prefer-dark`.
- KWin publica `enabled` en `org.kde.KWin.NightLight` (`/org/kde/KWin/NightLight`), de solo lectura.
  La preferencia es `Active`, grupo `NightColor`, en `kwinrc`.
- En apt no existen `pactl`, `xset` ni `plasma-workspace-wayland`; `apt install` falla entero por ellos.
  Los correctos son `pulseaudio-utils`, `x11-xserver-utils` (ya está en la lista) y `plasma-workspace`.
- Punto de partida: `doctor`, `install`, `platform_pure`, `platform_s2` y `shots` pasan (31 pruebas).

## Supuestos (los dos confirmados en la tarea 6)

- `kwriteconfig6 --notify` hace que KWin aplique `Active` sin reiniciar la sesión.
- Al cambiar el esquema de color, Plasma actualiza también `color-scheme` de gsettings, así que la lectura
  de la casilla y el estilo «Papel» (`window.rs`) no necesitan cambios. Si no lo hace, se para y se consulta.

## Diseño

| Función | En KDE |
|---|---|
| Oscuro | `plasma-apply-colorscheme BreezeDark` / `BreezeLight`; la lectura sigue igual |
| Luz nocturna | leer `enabled` por D-Bus; cambiar con `kwriteconfig6 --notify --file kwinrc --group NightColor --key Active` |
| Apagar pantalla | `kscreen-doctor --dpms off` / `on`, solo en Wayland; en X11 sigue `xset` |
| Captura y grabación en `--doctor` | `spectacle`; `grim` y `wf-recorder` solo con `d.wlr`, igual que `shots.rs` |

Oscuro cambia solo los colores: no toca el tema global, los iconos ni el panel. Quien use otro esquema
(Oxygen, uno propio) pasará a Breeze al pulsar la casilla.

## Alcance

- `rust/src/platform/`: `capture.rs`, `record.rs`, `screen.rs`, `appearance.rs`
- `rust/src/services/quick.rs`, `rust/src/install.rs`
- `rust/tests/`: `doctor.rs`, `platform_s2.rs`, `install.rs` y, si hace falta, `platform_chains.rs`
- `docs/ESCRITORIOS.md`, sección KDE Plasma

Excluido: versión Python; No molestar en Plasma (`--doctor` lo anuncia, pero la isla no tiene casilla);
paquetes de Python que la versión Rust quizá no necesite; nombres de paquetes de otros escritorios
(`xfce4-settings-manager` tampoco existe en apt); y la ruta fija `~/.cargo/bin/cargo` de `install.sh`,
que falla con el `cargo` de apt si no se define `CARGO`.

## Tareas

- [x] 1. RED: pruebas de `--doctor` en KDE Wayland con todas las herramientas instaladas: `spectacle` en
  captura y grabación, `kscreen-doctor` en pantalla, `KDE ColorScheme` y `KDE Night Light`. Prueba del
  argv `--dpms`. En labwc deben seguir `grim + slurp`, `wf-recorder` y `wlopm`.
- [x] 2. GREEN: ajustar las cadenas de `capture`, `record`, `screen` y `appearance`. (Depende de 1)
- [x] 3. RED y GREEN: funciones puras con los argv de Oscuro y Luz nocturna, y su uso en `quick.rs` cuando
  `Desktop.family` es `kde`. (Depende de 2)
- [x] 4. RED y GREEN: paquetes de apt en `install.rs`. (Independiente)
- [x] 5. Actualizar `docs/ESCRITORIOS.md`. (Depende de 2 y 3)
- [x] 6. Verificar, instalar y probar en la sesión real. (Depende de todas)

## Criterios de aceptación

- `--doctor` en este equipo no nombra `grim`, `wf-recorder`, `wlopm` ni métodos de GNOME para esas funciones.
- Oscuro cambia Plasma en los dos sentidos y la casilla refleja el estado.
- Luz nocturna cambia `enabled` en KWin en los dos sentidos.
- La pantalla se apaga y vuelve sin perder la disposición de los dos monitores.
- `apt-get -s install` acepta la lista de paquetes para KDE.
- Las pruebas de labwc, GNOME y Budgie no cambian, salvo los nombres de paquetes.

## Verificación

- `cargo test --offline` con las pruebas afectadas y después la suite completa.
- `cargo clippy`: comprobar si está instalado; si no, queda sin ejecutar.
- `CARGO=/usr/bin/cargo ./install.sh` e `isla-dinamica --doctor`.
- Prueba real: guardar esquema de color y `Active`, alternar dos veces y restaurarlos. Pantalla: apagar 3 s
  y encender con un temporizador ya lanzado, avisando antes al usuario.

## Riesgos

- Pantalla que no vuelve: el encendido se programa antes de apagar; mover el ratón también debería despertarla.
- Luz nocturna puede no verse de día aunque esté activa: se valida con `enabled`, no a ojo.
- `gsettings` y Plasma pueden tardar en sincronizar: la casilla se corrige en la lectura siguiente.

## Aprobaciones aparte

- Sin dependencias nuevas en `Cargo.toml`.
- Commit y push: se piden al terminar.

## Resultado (2026-12-25)

- `cargo test --offline`: 297 pasan, 0 fallan. `cargo clippy` no está instalado: sin ejecutar.
- Sesión real, con `quick::toggle` y `screen::apply`: Oscuro, Luz nocturna y pantalla cambian en los dos
  sentidos, la lectura coincide y los dos monitores conservan su disposición.
- `apt-get -s install` acepta la lista de `--deps-command` para KDE.
- Matiz: `wlopm` solo se descarta en KDE, no se exige `d.wlr`, para no quitarlo en niri o COSMIC.
- Sin probar: clic en las casillas desde el panel, Plasma en X11 y el ciclo completo de Presencia.

## Siguiente paso

Commit y push, si el usuario los aprueba.
