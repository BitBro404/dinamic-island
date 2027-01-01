# Temas, barras de carga, tamaño compacto y menor consumo

Estado: **hecho, instalado y probado por el usuario** (2027-01-01). Rama `feat/temas-y-barras`, creada desde `fix/pr-propia`. Solo la versión Rust.

## Hechos

- `ui/skins.rs` ya tiene cuatro estilos (A a D), que se eligen en «Más › Apariencia» (`MoreView` en `panel/pages.rs`).
- Las barras son `gtk::LevelBar` en tres sitios: `ui/pill_view.rs` (nivel de un aviso), `panel/ui.rs` y `panel/pages.rs` (cuota de agentes).
- La isla mide 44 px de alto, las burbujas 34 y el panel 460 de ancho (`ui/style.rs`).
- Medido en la isla instalada, en reposo: 0,95 % de un núcleo propio, 1,55 % en procesos hijos, 82 MB de RSS (58 MB de PSS).
- `scan_servers` lanza `ss`, `docker ps` y `systemctl show` cada 4 s, también con la isla plegada.
- `swayidle` no está instalado. El bucle de `services/presence_rt.rs` intenta lanzarlo cada segundo y falla.
  Por eso la función de presencia, que está encendida, no recibe la inactividad y no bloquea el equipo.
- No hay `DESIGN.md`.

## Supuestos

- La base visual es `skins.rs` e `isla.css`, sin crear `DESIGN.md`.
- Los cuatro estilos actuales se conservan junto a los temas nuevos.

## Alcance

1. Temas Windows, iOS y Material en `skin_for`, con variante clara y oscura, color de acento, forma y radio propios.
2. Seis barras: tradicional, serpenteante, puntos, segmentos, pulso y ecualizador. Estilo y grosor configurables.
3. Tamaño elegible: actual (44 px), compacto (32 px) y mini (26 px).
4. Consumo y estabilidad, tareas 5 a 7.

Fuera: versión Python, versión Windows, colores libres por el usuario, dependencias nuevas, publicar versión.

## Tareas

- [x] 1. `skins.rs`: temas nuevos y forma flotante junto a la muesca. Prueba: contraste mínimo en `tests/skins.rs`.
- [x] 2. `ui/bars.rs`: geometría pura de cada barra y un widget Cairo. Sustituye las tres `LevelBar`.
      La animación va a 20 cuadros por segundo, solo con la barra visible, y se para si el sistema pide menos movimiento.
- [x] 3. Tamaño: las medidas fijas de `style.rs` pasan a depender de la talla elegida (depende de 1).
- [x] 4. «Más › Temas»: tema, barra, grosor y tamaño con vista previa. Se guarda en `config.json` (depende de 1 a 3).
- [x] 5. Presencia: usar el reloj de inactividad de KDE (`platform/idle.rs`) cuando falte `swayidle`, y no reintentar cada segundo.
- [x] 6. `scan_servers`: 4 s con el panel abierto y 20 s plegado; el estado de Docker, cada 60 s.
      Costo: el aviso de que un servidor se cayó puede tardar hasta 20 s.
- [x] 7. Medir de nuevo y buscar qué gasta el hilo principal en reposo; corregir solo lo que muestre la medición.
- [x] 8. Suite completa, prueba en KDE y documentación en `docs/GUIA.md`.

## Aceptación

- Cambiar tema, barra o tamaño se ve al momento y sobrevive a un reinicio. Una configuración antigua sigue funcionando.
- El texto de cada tema cumple 4.5:1. La isla funciona en los cuatro bordes y con burbujas.
- CPU en reposo (propia e hijos) por debajo de la mitad de la actual: de 2,5 % a 1,2 % o menos.
- Con una barra animada a la vista, el consumo medido se anota aquí.
- Presencia detecta la inactividad en KDE sin lanzar procesos cada segundo.

## Verificación

`cargo test` en `rust/`, medición de 40 s de `/proc/<pid>/stat` antes y después, y prueba a mano en KDE.

## Riesgos

- La tarea 5 hará que el bloqueo automático empiece a actuar de verdad. Se prueba antes de instalar.
- `/usr/bin/isla-dinamica` viene del paquete `.deb`. Reemplazarla necesita `sudo` y permiso del usuario.
- GTK3 dibuja por CPU: las barras animadas gastan más que la tradicional.

## Resultado

- Tarea 5, cambio de enfoque: `GetSessionIdleTime` de KDE no está soportado en Wayland, así que no sirve. KWin ofrece
  `ext-idle-notify-v1`, el protocolo de `swayidle`. La isla ya no lo reintenta cada segundo (espera 60 s) y la página
  de Presencia dice que falta.
- Tarea 7: el hilo de la interfaz recorría los archivos abiertos de todos los procesos cada 3 s para saber quién usa la
  cámara. Ahora mira antes el contador de uso del módulo del kernel y, si hay que recorrerlos, lo hace en otro hilo.
- El panel compacto mide 390 px y el mini 360, no los 340 y 300 de la maqueta: los botones de Energía no caben en menos.
- Los temas flotantes no llevan la sombra de la maqueta, salvo en las tarjetas.

Consumo en una sesión KWin virtual, 40 s, misma configuración (sin presencia, GitHub, ClickUp ni comandos largos):

| | Propio | Hijos | RSS |
|---|---|---|---|
| Instalada (1.1.0) | 1,07 % | 1,30 % | 70 MB |
| Nueva | 0,55 % | 0,47 % | 70 MB |

Barra de volumen a la vista, 25 s: tradicional 0,44 % propio, serpenteante 1,12 %.

Pruebas: 328 de Rust y 12 casos de GTK. La suite de Python (495) pasa con `python3-gi-cairo` instalado.

## Pendiente

- Al cerrar la isla con una señal queda vivo su `swayidle`.
- El bloqueo por ausencia necesita `swayidle`, `python3-opencv`, `opencv-data` y `python3-gi-cairo`; ya instalados en
  este equipo. Falta confirmar un bloqueo completo por ausencia real.
