//! Inactividad: swayidle, reloj del bus o libXss por FFI. Sondeo compartido con el `Poller`.

use crate::platform::chain::Method;
use crate::platform::shell;
use crate::platform::spec::{Act, BusKind, DbusCall};

pub fn methods() -> Vec<Method> {
    vec![
        Method::with_spec(
            "swayidle",
            |t, d| d.wlr && t.has(&["swayidle"]),
            "swayidle",
            Act::Process(&["swayidle"]),
        ),
        Method::with_spec(
            "GNOME IdleMonitor",
            |t, d| {
                d.family == "gnome"
                    && (t.has_name("org.gnome.Mutter.IdleMonitor") || t.has_name(shell::BUS))
            },
            "",
            Act::Dbus(DbusCall {
                bus: BusKind::Session,
                dest: "org.gnome.Mutter.IdleMonitor",
                path: "/org/gnome/Mutter/IdleMonitor/Core",
                iface: "org.gnome.Mutter.IdleMonitor",
                member: "GetIdletime",
                input: "",
                output: Some("(x)"),
                timeout_ms: 500,
            }),
        ),
        Method::with_spec(
            "KDE ScreenSaver",
            |t, d| d.family == "kde" && t.has_name("org.freedesktop.ScreenSaver"),
            "",
            Act::Dbus(DbusCall {
                bus: BusKind::Session,
                dest: "org.freedesktop.ScreenSaver",
                path: "/ScreenSaver",
                iface: "org.freedesktop.ScreenSaver",
                member: "GetSessionIdleTime",
                input: "",
                output: Some("(u)"),
                timeout_ms: 500,
            }),
        ),
        Method::with_spec(
            "XScreenSaver",
            |_, d| d.x11 || d.xwayland,
            "libxss1",
            Act::Process(&["libXss.so.1"]),
        ),
    ]
}

pub fn names() -> Vec<&'static str> {
    methods().into_iter().map(|m| m.name).collect()
}

/// argv literal de swayidle, con el umbral en segundos.
pub fn command_owned(after: u32) -> Vec<String> {
    vec![
        "swayidle".into(),
        "-w".into(),
        "timeout".into(),
        after.to_string(),
        "echo idle".into(),
        "resume".into(),
        "echo active".into(),
    ]
}

pub fn parse_line(line: &str) -> Option<&str> {
    let word = line.trim();
    if word == "idle" || word == "active" {
        Some(word)
    } else {
        None
    }
}

/// Umbral exacto en ms: `(idle_ms or 0) >= after*1000`. El estado anterior solo evita repetir eventos arriba.
pub fn poll_step(after: u32, _was_idle: bool, idle_ms: u64) -> bool {
    idle_ms >= after as u64 * 1000
}

#[cfg(unix)]
pub use x11::x11_idle_ms;

#[cfg(not(unix))]
pub fn x11_idle_ms() -> Option<u64> {
    None
}

#[cfg(unix)]
mod x11 {
    #[repr(C)]
    struct XScreenSaverInfo {
        window: u64,
        state: i32,
        kind: i32,
        idle: u64,
        event_mask: u64,
    }

    type OpenDisplay = unsafe extern "C" fn(*const std::ffi::c_char) -> *mut std::ffi::c_void;
    type DefaultRoot = unsafe extern "C" fn(*mut std::ffi::c_void) -> u64;
    type QueryInfo = unsafe extern "C" fn(*mut std::ffi::c_void, u64, *mut XScreenSaverInfo) -> i32;
    type CloseDisplay = unsafe extern "C" fn(*mut std::ffi::c_void) -> i32;

    extern "C" {
        fn dlopen(filename: *const std::ffi::c_char, flags: i32) -> *mut std::ffi::c_void;
        fn dlsym(
            handle: *mut std::ffi::c_void,
            symbol: *const std::ffi::c_char,
        ) -> *mut std::ffi::c_void;
        fn dlclose(handle: *mut std::ffi::c_void) -> i32;
    }

    unsafe fn simbolo<T: Copy>(handle: *mut std::ffi::c_void, name: &[u8]) -> Option<T> {
        let ptr = dlsym(handle, name.as_ptr() as *const std::ffi::c_char);
        if ptr.is_null() {
            None
        } else {
            Some(std::mem::transmute_copy::<*mut std::ffi::c_void, T>(&ptr))
        }
    }

    /// Milisegundos sin input según libXss, o `None` si no hay pantalla X11 o la biblioteca no está.
    /// Se carga en tiempo de ejecución: many sistemas solo instalan `libXss.so.1`, sin `.so` de desarrollo.
    pub fn x11_idle_ms() -> Option<u64> {
        unsafe {
            const RTLD_LAZY: i32 = 1;
            let lib = dlopen(c"libXss.so.1".as_ptr(), RTLD_LAZY);
            if lib.is_null() {
                return None;
            }
            let open: OpenDisplay = simbolo(lib, b"XOpenDisplay\0")?;
            let root: DefaultRoot = simbolo(lib, b"XDefaultRootWindow\0")?;
            let query: QueryInfo = simbolo(lib, b"XScreenSaverQueryInfo\0")?;
            let close: CloseDisplay = simbolo(lib, b"XCloseDisplay\0")?;

            let display = open(std::ptr::null());
            if display.is_null() {
                dlclose(lib);
                return None;
            }
            let mut info: XScreenSaverInfo = std::mem::zeroed();
            let ok = query(display, root(display), &mut info);
            close(display);
            dlclose(lib);
            if ok == 0 {
                None
            } else {
                Some(info.idle)
            }
        }
    }
}
