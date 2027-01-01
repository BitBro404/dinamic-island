# Isla Dinámica

Una píldora tipo *Dynamic Island* para escritorios Linux. Vive en el borde de la pantalla, muestra lo que está
pasando y se abre en un panel con ajustes rápidos al pasar el ratón.

[![CI](https://github.com/BitBro404/dinamic-island/actions/workflows/ci.yml/badge.svg)](https://github.com/BitBro404/dinamic-island/actions/workflows/ci.yml)
[![Licencia MIT](https://img.shields.io/badge/licencia-MIT-blue.svg)](LICENSE)

![La píldora muestra la hora y la música, recibe un aviso, se abre en el panel, pone en marcha una tarea en «Mi día» y enseña el uso de los agentes](docs/imagenes/demo.gif)

Hecha en Rust con GTK 3: un solo binario de unos 3,5 MB. Funciona en Wayland (con `layer-shell`) y en X11.

## Instalar

### Ubuntu 24.04 o posterior

Descarga el `.deb` de la [última versión](https://github.com/BitBro404/dinamic-island/releases/latest) e instálalo:

```bash
sudo apt install ./isla-dinamica_*_amd64.deb
```

Ábrela desde el menú de aplicaciones o con `isla-dinamica`. Para que arranque con tu sesión:

```bash
mkdir -p ~/.config/autostart && isla-dinamica --autostart > ~/.config/autostart/isla-dinamica.desktop
```

> Si antes la instalaste con `install.sh`, borra `~/.local/bin/isla-dinamica`: esa copia tiene prioridad sobre
> la del paquete.

### Desde el código

Necesitas Rust y los paquetes de desarrollo de GTK 3 y gtk-layer-shell. En Ubuntu:

```bash
sudo apt install cargo libgtk-3-dev libgtk-layer-shell-dev
git clone https://github.com/BitBro404/dinamic-island.git
cd dinamic-island/rust
CARGO=$(command -v cargo) ./install.sh
```

## Qué hace

| | |
|---|---|
| **Escritorio** | Música, volumen, Wi‑Fi, Bluetooth, batería, avisos, portapapeles, capturas y grabación de pantalla |
| **Tu día** | Tarea actual con su tiempo, reuniones y horas trabajadas, tus tareas de ClickUp y eventos de Google Calendar (opcional), resumen para copiar, recordatorios, pomodoro, clima y dólar (TRM) |
| **Desarrollo** | Estado de tus repos, pull requests, CI y despliegues de GitHub, servidores locales y Docker |
| **Agentes de IA** | Consumo de Claude, Codex y otros, y aviso cuando uno termina o te pregunta algo |
| **Presencia** (experimental) | Bloquea la sesión si la cámara no ve a nadie. Viene apagada y nunca guarda fotos |

Cada función elige el método que tu escritorio admite; si no hay ninguno, se oculta. Para ver qué se eligió en
tu equipo:

```bash
isla-dinamica --doctor
```

Todo se activa o se apaga en **⋯ Más → Funciones**.

## Documentación

- [Guía de uso y desarrollo](docs/GUIA.md): opciones, configuración, presencia y problemas frecuentes.
- [Funciones por dependencias](docs/DOCUMENTACION.md): qué necesita cada una.
- [Escritorios](docs/ESCRITORIOS.md): qué comprobar en KDE, GNOME, labwc y otros.

## Desarrollo

```bash
cd rust && cargo test
./packaging/deb.sh   # desde la raíz, después de `cargo build --release`
```

El módulo de cámara sigue en Python y OpenCV (`isla_dinamica/`), igual que la versión anterior de la isla.

## Licencia

[MIT](LICENSE)
