//! Bloqueo verificado (S2): solo se apaga la pantalla si el bloqueador aceptó la orden.

use crate::platform::chain::{pick, Method, Tools};
use crate::platform::desktop::Desktop;
use crate::platform::spec::{Act, BusKind, DbusCall};
use crate::services::exec::output;
use gtk::gio::{self, BusType, DBusCallFlags};

pub const LOCK_FAILED: &str = "No se pudo bloquear la sesión: la pantalla sigue encendida";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    ScreenOff,
}

/// Regla S2: un bloqueo fallido nunca autoriza apagar la pantalla.
pub fn after_lock(ok: bool) -> Result<PowerAction, &'static str> {
    if ok {
        Ok(PowerAction::ScreenOff)
    } else {
        Err(LOCK_FAILED)
    }
}

fn dbus(dest: &'static str, path: &'static str, iface: &'static str) -> DbusCall {
    DbusCall {
        bus: BusKind::Session,
        dest,
        path,
        iface,
        member: "Lock",
        input: "",
        output: None,
        timeout_ms: 5000,
    }
}

pub fn methods() -> Vec<Method> {
    vec![
        Method::with_spec(
            "Budgie Screenlock",
            |t, _| t.has_name("org.buddiesofbudgie.BudgieScreenlock"),
            "",
            Act::Dbus(dbus(
                "org.buddiesofbudgie.BudgieScreenlock",
                "/org/buddiesofbudgie/Screenlock",
                "org.buddiesofbudgie.BudgieScreenlock",
            )),
        ),
        Method::with_spec(
            "freedesktop ScreenSaver",
            |t, _| t.has_name("org.freedesktop.ScreenSaver"),
            "",
            Act::Dbus(dbus(
                "org.freedesktop.ScreenSaver",
                "/ScreenSaver",
                "org.freedesktop.ScreenSaver",
            )),
        ),
        Method::with_spec(
            "GNOME ScreenSaver",
            |t, _| t.has_name("org.gnome.ScreenSaver"),
            "",
            Act::Dbus(dbus(
                "org.gnome.ScreenSaver",
                "/org/gnome/ScreenSaver",
                "org.gnome.ScreenSaver",
            )),
        ),
        Method::with_spec(
            "Cinnamon ScreenSaver",
            |t, _| t.has_name("org.cinnamon.ScreenSaver"),
            "",
            Act::Dbus(dbus(
                "org.cinnamon.ScreenSaver",
                "/org/cinnamon/ScreenSaver",
                "org.cinnamon.ScreenSaver",
            )),
        ),
        Method::with_spec(
            "MATE ScreenSaver",
            |t, _| t.has_name("org.mate.ScreenSaver"),
            "",
            Act::Dbus(dbus(
                "org.mate.ScreenSaver",
                "/org/mate/ScreenSaver",
                "org.mate.ScreenSaver",
            )),
        ),
        Method::with_spec(
            "loginctl",
            |t, _| t.has(&["loginctl"]),
            "systemd-logind",
            Act::Cmd(&["loginctl", "lock-session"]),
        ),
        Method::with_spec(
            "swaylock",
            |t, _| t.has(&["swaylock"]),
            "swaylock",
            Act::Cmd(&["swaylock", "-f"]),
        ),
        Method::with_spec(
            "xdg-screensaver",
            |t, _| t.has(&["xdg-screensaver"]),
            "xdg-utils",
            Act::Cmd(&["xdg-screensaver", "lock"]),
        ),
    ]
}

pub fn names() -> Vec<&'static str> {
    methods().into_iter().map(|m| m.name).collect()
}

/// Ejecuta el primer bloqueador disponible. `false` significa «no apagar pantalla».
pub fn lock(bus: Option<&gio::DBusConnection>, tools: &Tools, desktop: &Desktop) -> bool {
    #[cfg(windows)]
    if desktop.family == "windows" {
        return crate::platform::win::lock();
    }
    let cadena = methods();
    let Some(method) = pick(&cadena, tools, desktop) else {
        return false;
    };
    match method.act {
        Act::Dbus(spec) => {
            let Some(bus) = bus else {
                return false;
            };
            bus.call_sync(
                Some(spec.dest),
                spec.path,
                spec.iface,
                spec.member,
                None,
                spec.output.and_then(|s| gtk::glib::VariantTy::new(s).ok()),
                DBusCallFlags::NONE,
                spec.timeout_ms as i32,
                None::<&gio::Cancellable>,
            )
            .is_ok()
        }
        Act::Cmd(argv) => output(argv[0], &argv[1..], &[])
            .map(|out| out.status.success())
            .unwrap_or(false),
        _ => false,
    }
}

/// Conexión al bus de sesión; si no hay bus, se intentan los comandos.
pub fn session_bus() -> Option<gio::DBusConnection> {
    crate::platform::dbus::bus(BusType::Session)
}
