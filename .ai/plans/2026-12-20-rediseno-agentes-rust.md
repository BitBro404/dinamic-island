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

- [ ] 4.1 Instalar `rustc`, `cargo`, `libgtk-3-dev`, `libgtk-layer-shell-dev` (**requiere aprobación y sudo**).
- [ ] 4.2 Traer `src/`, `Cargo.*` y pruebas a una rama `rust`; compilar y ver qué pasa hoy. Puerta: si la base
      no sirve, se decide de nuevo antes de seguir.
- [ ] 4.3 Quitar la dependencia `opencv`; el binario llama al `camera_worker.py` existente por JSON.
- [ ] 4.4 Ventana, formas, burbujas y ratón. Puerta: validación del usuario en pantalla.
- [ ] 4.5 Panel y páginas por bloques: Inicio y medios; red y sistema; desarrollo y agentes; presencia.
- [ ] 4.6 Convivencia: la isla Python sigue instalada hasta que la Rust cubra todo. Cambio final con respaldo.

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

**Hechas 1, 2 y 3 (2026-12-20)**; 4–7 sin empezar.

Recomendadas: 1, 2 y 3. Servidores locales, Docker, Git y PR ya existen en parte; 4–6 los amplían.

## Verificación

Pruebas unitarias por función pura, capturas por fase y `--doctor`. Las 6 pruebas desactualizadas se corrigen en la fase 1.
Sin commit ni push sin permiso.
