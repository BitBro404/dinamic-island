# Handoff · Isla en Rust para Windows (2026-12-23)

- **Estado:** rama `Windows`, F0 a F7 hechas; F0 a F6 están en GitHub, sin PR. Ver `plan.md`, con lo que falta probar a mano.
- **Compilar:** variables en «Verificación» de `plan.md`. Para ejecutar, `C:\gtk\bin` debe estar en el `PATH`.
- **Piezas:** `platform/win.rs` y `platform/win/`, `tests/windows.rs`, `UNPORTED` en `platform/mod.rs`, `exec::command`, `identity/private.rs`, `dbus::bus`.
- **Port de Python:** en la rama local `windows-python` (`d9654e0`), sin publicar y en pausa. Sirve de referencia:
  `isla_dinamica/platform/win.py`, `WindowsPlacement` en `ui/placement.py` y `tests/unit/test_windows.py`.
- **Instalado en el equipo:** GTK 3.24.52 en `C:\gtk`, Rust 1.100.1 y Build Tools 2022.
- **Git:** no hay nombre ni correo configurados. Los commits usan la identidad `bitbro404` de la rama, pasada con `-c`.
- **Próximo paso:** F5.2b, `make check` y `make check-x11` en Linux. Instalador y `.zip`: `rust/tools/windows/empaquetar.ps1`.
- El handoff anterior (identidad facial) está en el historial de git. El plan de esa tarea quedó archivado en
  `.ai/plans/2026-11-22-presencia-identidad.md`; su validación en Rust consta como hecha el 2026-12-21.
