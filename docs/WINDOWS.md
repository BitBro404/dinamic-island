# La isla en Windows

Para Windows 11 de 64 bits. Es la versión en Rust, con GTK 3 incluido: no hay que instalar nada más.

## Instalar

1. Haz doble clic en `isla-dinamica-instalador.exe`.
2. Pulsa «Aceptar».

Para crear ese archivo, ve a [Compilar](#compilar).

Se instala solo para tu usuario, en `%LOCALAPPDATA%\Programs\isla-dinamica`, sin pedir administrador. La isla se abre,
queda en el menú Inicio como «Isla dinámica» y arranca con tu sesión.

El programa no está firmado. Si Windows muestra «Windows protegió su PC», el archivo viene de Internet: ábrelo con «Más
información → Ejecutar de todas formas» solo si confías en su origen.

- **Actualizar:** repite los dos pasos con el instalador nuevo. Tus ajustes se conservan.
- **Que no arranque con la sesión:** Administrador de tareas → Aplicaciones de arranque.
- **Desinstalar:** Configuración → Aplicaciones → Aplicaciones instaladas → Isla dinámica. Pregunta si quieres borrar
  también tus ajustes y tu rostro registrado.

- **Instalar sin ventanas:** `isla-dinamica-instalador.exe /Q`.
- **Sin el instalador:** descomprime `isla-dinamica-windows.zip` y abre `Instalar.cmd`. Hace lo mismo.

Los ajustes están en `%LOCALAPPDATA%\isla-dinamica`.

## Lo que necesita cada función

| Función | Qué necesita |
|---|---|
| Avisos, Teams y correo | Permiso en Configuración → Privacidad y seguridad → Notificaciones |
| Redes Wi-Fi | El permiso de ubicación: Windows lo exige para ver las redes |
| Proyectos (git) | [Git](https://git-scm.com) en `C:\Program Files`. Añade tus carpetas en la página Proyectos |
| GitHub, CI y despliegues | [GitHub CLI](https://cli.github.com) en `C:\Program Files` y `gh auth login` |
| Contenedores | Docker Desktop |
| Comando largo | PowerShell 7. Al activarlo añade una línea a tu perfil; al apagarlo la quita |
| Presencia (cámara) | [Python](https://www.python.org) y OpenCV. En la página Presencia, «Copiar orden» da la orden que lo instala |

La presencia vigila de 08:00 a 18:00, de lunes a viernes; los días y las horas se cambian en su página. La primera vez que
registras tu rostro descarga 38 MB. Tras instalar OpenCV, la isla puede tardar 5 minutos en verlo.

## Diferencias con Linux

- No molestar y Luz nocturna se cambian en Windows: su casilla abre Configuración.
- «Avión» apaga Wi-Fi y Bluetooth y luego enciende los que estaban encendidos. No es el modo avión de Windows.
- «Ahorro» cambia el modo de energía. Solo funciona con el plan «Equilibrado», el normal.
- «Servicios caídos» avisa de los servicios automáticos de Windows que se pararon con un error; no los reinicia.
- La temperatura es la que publica el fabricante: no siempre es la del procesador, y algunos equipos no la dan.
- Los avisos salen dos veces, en Windows y en la isla. Los carteles de Windows se quitan app por app en Configuración.
- Pulsar el aviso de una web abre el navegador, no el mensaje.
- Cerrar un servidor o un puerto lo corta sin dejarle guardar.

## Compilar

Hacen falta [Rust](https://rustup.rs), Visual Studio 2022 Build Tools con C++ y el SDK de Windows 11, y GTK 3 para MSVC en
`C:\gtk`, por ejemplo el de [gvsbuild](https://github.com/wingtk/gvsbuild/releases).

Crear el instalador y el `.zip`, que quedan en `rust\target\paquete`:

```powershell
powershell -ExecutionPolicy Bypass -File rust\tools\windows\empaquetar.ps1
```

Pasar las pruebas:

```powershell
$env:PATH = "C:\gtk\bin;$env:PATH"; $env:PKG_CONFIG_PATH = "C:\gtk\lib\pkgconfig"
cargo test --manifest-path rust\Cargo.toml
```
