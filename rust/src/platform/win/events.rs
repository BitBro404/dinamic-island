//! Avisos del sistema: bloqueo de sesión, portapapeles y unidades. Una ventana oculta los recibe en su hilo.

use super::system::text;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;
use windows::core::{w, Result};
use windows::Win32::Foundation::{HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Event {
    Locked(bool),
    /// Texto copiado, salvo el que su programa pide no guardar.
    Clip(String),
    Drives,
}

type Sink = Box<dyn Fn(Event) + Send + Sync>;
static SINK: OnceLock<Sink> = OnceLock::new();
static LOCKED: AtomicBool = AtomicBool::new(false);

fn send(event: Event) {
    if let Some(sink) = SINK.get() {
        sink(event);
    }
}

/// Empieza a avisar. `sink` se llama desde otro hilo.
pub fn listen(sink: impl Fn(Event) + Send + Sync + 'static) {
    if SINK.set(Box::new(sink)).is_ok() {
        std::thread::spawn(|| {
            if let Err(e) = run() {
                eprintln!("avisos del sistema: {e}");
            }
        });
    }
}

fn run() -> Result<()> {
    unsafe {
        let class = w!("IslaDinamicaAvisos");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_message), lpszClassName: class, ..Default::default() });
        // ventana normal sin mostrar: las de solo mensajes no reciben los cambios de unidades
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class, class, WS_POPUP, 0, 0, 0, 0, None, None, None, None)?;
        // al iniciar sesión, este servicio puede tardar en estar listo
        let mut left = 30;
        while let Err(e) = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) {
            left -= 1;
            if left == 0 {
                return Err(e); // sin aviso de bloqueo no se guarda el portapapeles: no se podría vaciar
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        AddClipboardFormatListener(hwnd)?;
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

unsafe extern "system" fn on_message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    const ARRIVED: usize = 0x8000;
    const REMOVED: usize = 0x8004;
    match msg {
        WM_WTSSESSION_CHANGE if matches!(wp.0 as u32, WTS_SESSION_LOCK | WTS_SESSION_UNLOCK) => {
            let locked = wp.0 as u32 == WTS_SESSION_LOCK;
            LOCKED.store(locked, Ordering::Relaxed);
            send(Event::Locked(locked));
        }
        WM_CLIPBOARDUPDATE if !LOCKED.load(Ordering::Relaxed) => {
            if let Some(t) = unsafe { copied(hwnd) } {
                send(Event::Clip(t));
            }
        }
        WM_DEVICECHANGE if matches!(wp.0, ARRIVED | REMOVED) => send(Event::Drives),
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

unsafe fn copied(hwnd: HWND) -> Option<String> {
    unsafe {
        // otro programa puede tenerlo abierto un momento
        (0..10).find(|_| OpenClipboard(Some(hwnd)).is_ok() || { std::thread::sleep(Duration::from_millis(10)); false })?;
        let t = read();
        let _ = CloseClipboard();
        t
    }
}

unsafe fn read() -> Option<String> {
    const UNICODE_TEXT: u32 = 13;
    unsafe {
        // así marcan las contraseñas los gestores de claves
        for name in [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("Clipboard Viewer Ignore")] {
            if IsClipboardFormatAvailable(RegisterClipboardFormatW(name)).is_ok() {
                return None;
            }
        }
        let keep = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
        if data::<u32>(keep).is_some_and(|v| v.first() == Some(&0)) {
            return None;
        }
        data::<u16>(UNICODE_TEXT).map(|t| text(&t))
    }
}

/// Copia un formato del portapapeles, ya abierto.
unsafe fn data<T: Copy>(format: u32) -> Option<Vec<T>> {
    unsafe {
        let mem = HGLOBAL(GetClipboardData(format).ok()?.0);
        let ptr = GlobalLock(mem);
        if ptr.is_null() {
            return None;
        }
        let out = std::slice::from_raw_parts(ptr.cast::<T>(), GlobalSize(mem) / size_of::<T>()).to_vec();
        let _ = GlobalUnlock(mem);
        Some(out)
    }
}
