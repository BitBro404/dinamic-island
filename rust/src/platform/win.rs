//! Windows: llamadas directas a la API para lo que GTK no cubre.

use gtk::glib::translate::ToGlibPtr;
use gtk::prelude::*;
use std::ffi::{c_char, c_void, CStr, CString};
use windows::core::{w, Error, Result, RuntimeType, HSTRING};
use windows::Win32::Foundation::E_ABORT;
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard};
use windows::Win32::System::Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub mod audio;
pub mod devices;
pub mod events;
pub mod media;
pub mod memory;
pub mod notify;
pub mod process;
pub mod screen;
pub mod system;

#[link(name = "user32")]
extern "system" {
    fn SetProcessDpiAwarenessContext(value: isize) -> i32;
    fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
}

#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(ms: u32) -> u32;
    fn timeEndPeriod(ms: u32) -> u32;
}

#[link(name = "kernel32")]
extern "system" {
    fn AttachConsole(pid: u32) -> i32;
    fn CreateMutexW(attributes: *const c_void, owner: i32, name: *const u16) -> *mut c_void;
}

#[link(name = "icu")]
extern "C" {
    fn ucal_getDefaultTimeZone(result: *mut u16, capacity: i32, status: *mut i32) -> i32;
}

// SQLite que trae Windows
#[link(name = "winsqlite3")]
extern "system" {
    fn sqlite3_open_v2(file: *const c_char, db: *mut *mut c_void, flags: i32, vfs: *const c_char) -> i32;
    fn sqlite3_busy_timeout(db: *mut c_void, ms: i32) -> i32;
    fn sqlite3_prepare_v2(db: *mut c_void, sql: *const c_char, len: i32, stmt: *mut *mut c_void, tail: *mut *const c_char) -> i32;
    fn sqlite3_step(stmt: *mut c_void) -> i32;
    fn sqlite3_column_text(stmt: *mut c_void, col: i32) -> *const c_char;
    fn sqlite3_finalize(stmt: *mut c_void) -> i32;
    fn sqlite3_close(db: *mut c_void) -> i32;
}

#[link(name = "gdk-3")]
extern "C" {
    fn gdk_win32_window_get_handle(window: *mut c_void) -> *mut c_void;
}

/// Antes de iniciar GTK: nitidez propia de cada pantalla y salida en la terminal que la lanzó, si la hay.
pub fn prepare() {
    const PER_MONITOR_V2: isize = -4;
    const PARENT: u32 = u32::MAX;
    unsafe {
        AttachConsole(PARENT);
        SetProcessDpiAwarenessContext(PER_MONITOR_V2);
        // los hilos de trabajo pueden usar las API de Windows sin prepararse uno a uno
        let _ = CoIncrementMTAUsage();
        // un lector de tarjetas vacío no abre un cuadro de error
        SetErrorMode(SEM_FAILCRITICALERRORS);
    }
}

/// `false` si ya hay una isla abierta en esta sesión. El sistema suelta el mutex al terminar el proceso.
pub fn first_instance() -> bool {
    const ALREADY_EXISTS: i32 = 183;
    let name: Vec<u16> = "Local\\IslaDinamica\0".encode_utf16().collect();
    let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    !mutex.is_null() && std::io::Error::last_os_error().raw_os_error() != Some(ALREADY_EXISTS)
}

/// Reloj del sistema a 1 ms mientras se anima: sin él, 16 ms se vuelven casi 30. Llamadas por parejas.
pub fn smooth_timers(on: bool) {
    unsafe {
        if on {
            timeBeginPeriod(1);
        } else {
            timeEndPeriod(1);
        }
    }
}

/// Pasa el teclado a la isla. Windows solo lo permite justo tras un clic suyo.
pub fn take_keyboard(win: &gtk::Window) {
    let Some(gdk) = win.window() else { return };
    let ptr: *mut gtk::gdk::ffi::GdkWindow = gdk.to_glib_none().0;
    unsafe {
        SetForegroundWindow(gdk_win32_window_get_handle(ptr.cast()));
    }
}

/// Zona horaria con nombre IANA («America/Bogota»).
pub fn time_zone() -> Option<String> {
    let (mut name, mut status) = ([0u16; 128], 0);
    let len = unsafe { ucal_getDefaultTimeZone(name.as_mut_ptr(), name.len() as i32, &mut status) };
    // negativo = aviso, positivo = error
    (status <= 0 && len > 0).then(|| String::from_utf16_lossy(&name[..(len as usize).min(name.len())]))
}

/// Espera una operación del sistema, como mucho `ms`: una app colgada no bloquea a la isla.
pub fn wait<T: RuntimeType + 'static>(op: &windows::Foundation::IAsyncOperation<T>, ms: u64) -> Result<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    op.when(move |_| {
        let _ = tx.send(());
    })?;
    rx.recv_timeout(std::time::Duration::from_millis(ms)).map_err(|_| Error::from(E_ABORT))?;
    op.join()
}

/// Texto de la primera columna de la primera fila. Abre la base solo para leer.
pub fn sqlite_text(file: &std::path::Path, sql: &str) -> Option<String> {
    const READ_ONLY: i32 = 1;
    const ROW: i32 = 100;
    let (file, sql) = (CString::new(file.to_str()?).ok()?, CString::new(sql).ok()?);
    let (mut db, mut stmt) = (std::ptr::null_mut(), std::ptr::null_mut());
    let mut out = None;
    unsafe {
        if sqlite3_open_v2(file.as_ptr(), &mut db, READ_ONLY, std::ptr::null()) == 0 {
            sqlite3_busy_timeout(db, 1000);
            if sqlite3_prepare_v2(db, sql.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) == 0 && sqlite3_step(stmt) == ROW {
                let text = sqlite3_column_text(stmt, 0);
                out = (!text.is_null()).then(|| CStr::from_ptr(text).to_string_lossy().into_owned());
            }
            sqlite3_finalize(stmt);
        }
        sqlite3_close(db); // también si no se pudo abrir
    }
    out
}

/// Abre un archivo, una dirección o una página de Configuración con su programa.
pub fn open(target: &str) -> bool {
    open_with(target, "")
}

/// Igual, con parámetros. Un programa de consola sale en una terminal nueva.
pub fn open_with(target: &str, params: &str) -> bool {
    let done = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(target), &HSTRING::from(params), None, SW_SHOWNORMAL) };
    done.0 as isize > 32 // hasta 32 son códigos de error
}

/// Abre una app por su identificador (AppUserModelID), si está en el menú Inicio.
pub fn launch_app(id: &str) -> bool {
    let target = format!(r"shell:AppsFolder\{id}");
    // se mira antes: abrir una que no está sacaría un cuadro de error de Windows
    let known = unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(&target), None) }.is_ok();
    !id.is_empty() && known && open(&target)
}

/// Milisegundos sin teclado ni ratón.
pub fn idle_ms() -> u64 {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // el contador vuelve a cero cada 49 días: la resta lo tiene en cuenta
    if unsafe { GetLastInputInfo(&mut last) }.as_bool() { unsafe { GetTickCount() }.wrapping_sub(last.dwTime).into() } else { 0 }
}

pub fn clear_clipboard() -> Result<()> {
    unsafe {
        OpenClipboard(None)?;
        let done = EmptyClipboard();
        let _ = CloseClipboard();
        done
    }
}

/// Editor de código instalado para todos o solo para ti.
pub fn editor() -> Option<std::path::PathBuf> {
    let dirs = [std::env::var_os("ProgramFiles"), std::env::var_os("LOCALAPPDATA").map(|d| std::path::Path::new(&d).join("Programs").into())];
    [r"Microsoft VS Code\Code.exe", r"cursor\Cursor.exe", r"VSCodium\VSCodium.exe", r"Sublime Text\sublime_text.exe"]
        .iter()
        .flat_map(|exe| dirs.iter().flatten().map(move |d| std::path::Path::new(d).join(exe)))
        .find(|p| p.is_file())
}

/// Página de Configuración de cada panel.
pub fn settings_uri(panel: &str) -> &'static str {
    match panel {
        "wifi" => "ms-settings:network-wifi",
        "bluetooth" => "ms-settings:bluetooth",
        "power" => "ms-settings:powersleep",
        "display" => "ms-settings:display",
        "notifications" => "ms-settings:notifications",
        "night" => "ms-settings:nightlight",
        _ => "ms-settings:",
    }
}

pub fn lock() -> bool {
    unsafe { windows::Win32::System::Shutdown::LockWorkStation() }.is_ok()
}

/// Suspende, reinicia, apaga o cierra la sesión. Sin forzar: las apps pueden pedir guardar.
pub fn power(method: &str) -> bool {
    let args: &[&str] = match method {
        "Suspend" => return unsafe { windows::Win32::System::Power::SetSuspendState(0, 0, 0) } != 0,
        "Reboot" => &["/r", "/t", "0"],
        "PowerOff" => &["/s", "/t", "0"],
        "Logout" => &["/l"],
        _ => return false,
    };
    crate::services::exec::output("shutdown", args, &[]).is_ok_and(|o| o.status.success())
}
