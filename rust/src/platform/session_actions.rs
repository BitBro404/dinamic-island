//! Cerrar sesión y mantener despierto: cadenas compartidas con `--doctor`.
#![cfg_attr(windows, allow(unused_imports))] // los usa la parte de Linux

use crate::platform::chain::{pick, Method, Tools};
use crate::platform::desktop::Desktop;
use crate::platform::lock::session_bus;
use crate::platform::spec::{Act, BusKind, DbusCall};
use crate::services::exec::output;
use gtk::gio::{self, DBusCallFlags};
use gtk::glib::ToVariant;

fn dbus(dest: &'static str, path: &'static str, member: &'static str) -> Act {
    Act::Dbus(DbusCall {
        bus: BusKind::Session,
        dest,
        path,
        iface: dest,
        member,
        input: "",
        output: None,
        timeout_ms: 5000,
    })
}

pub fn logout_methods() -> Vec<Method> {
    vec![
        Method::with_spec(
            "GNOME SessionManager",
            |t, _| t.has_name("org.gnome.SessionManager"),
            "",
            dbus(
                "org.gnome.SessionManager",
                "/org/gnome/SessionManager",
                "Logout",
            ),
        ),
        Method::with_spec(
            "KDE ksmserver",
            |t, _| t.has_name("org.kde.ksmserver"),
            "",
            dbus("org.kde.ksmserver", "/KSMServer", "logout"),
        ),
        Method::with_spec(
            "XFCE Session",
            |t, _| t.has(&["xfce4-session-logout"]),
            "",
            Act::Cmd(&["xfce4-session-logout", "--logout"]),
        ),
        Method::with_spec(
            "MATE Session",
            |t, _| t.has_name("org.mate.SessionManager"),
            "",
            dbus(
                "org.mate.SessionManager",
                "/org/mate/SessionManager",
                "Logout",
            ),
        ),
        Method::with_spec(
            "loginctl",
            |_, _| true,
            "",
            Act::Cmd(&["loginctl", "terminate-session"]),
        ),
    ]
}

pub fn inhibit_methods() -> Vec<Method> {
    vec![
        Method::with_spec(
            "GNOME SessionManager",
            |t, _| t.has_name("org.gnome.SessionManager"),
            "",
            dbus(
                "org.gnome.SessionManager",
                "/org/gnome/SessionManager",
                "Inhibit",
            ),
        ),
        Method::with_spec(
            "MATE Session",
            |t, _| t.has_name("org.mate.SessionManager"),
            "",
            dbus(
                "org.mate.SessionManager",
                "/org/mate/SessionManager",
                "Inhibit",
            ),
        ),
        Method::with_spec(
            "systemd-inhibit",
            |t, _| t.has(&["systemd-inhibit"]),
            "",
            Act::Process(inhibit_argv()),
        ),
    ]
}

pub fn logout_names() -> Vec<&'static str> {
    logout_methods().into_iter().map(|m| m.name).collect()
}

pub fn inhibit_names() -> Vec<&'static str> {
    inhibit_methods().into_iter().map(|m| m.name).collect()
}

pub fn inhibit_argv() -> &'static [&'static str] {
    &[
        "systemd-inhibit",
        "--what=idle",
        "--why=Isla dinámica",
        "sleep",
        "infinity",
    ]
}

/// Cierra la sesión con el método de este escritorio. Bloquea: llamar desde un hilo.
pub fn logout() -> bool {
    #[cfg(windows)]
    return crate::platform::win::power("Logout");
    #[cfg(not(windows))]
    logout_desktop()
}

#[cfg(not(windows))]
fn logout_desktop() -> bool {
    let methods = logout_methods();
    let Some(m) = pick(&methods, &Tools::real(), &Desktop::real()) else {
        return false;
    };
    let Act::Dbus(d) = m.act else {
        return matches!(m.act, Act::Cmd(a) if output(a[0], &a[1..], &[]).is_ok_and(|o| o.status.success()));
    };
    // KDE tiene su propia interfaz; GNOME y MATE piden el modo (0: con su confirmación)
    let (iface, args) = if m.name.starts_with("KDE") {
        ("org.kde.KSMServerInterface", (0i32, 0i32, 1i32).to_variant())
    } else {
        (d.iface, (0u32,).to_variant())
    };
    let none = None::<&gio::Cancellable>;
    let wait = d.timeout_ms as i32;
    session_bus().is_some_and(|bus| {
        bus.call_sync(Some(d.dest), d.path, iface, d.member, Some(&args), None, DBusCallFlags::NONE, wait, none)
            .is_ok()
    })
}

/// Suspende, reinicia o apaga con logind (`Suspend`, `Reboot`, `PowerOff`). Bloquea.
pub fn login1(method: &str) -> bool {
    #[cfg(windows)]
    return crate::platform::win::power(method);
    #[cfg(not(windows))]
    logind(method)
}

#[cfg(not(windows))]
fn logind(method: &str) -> bool {
    let none = None::<&gio::Cancellable>;
    let path = "/org/freedesktop/login1";
    let iface = "org.freedesktop.login1.Manager";
    // `true`: si hace falta permiso, que el escritorio pida la contraseña
    let args = (true,).to_variant();
    gio::bus_get_sync(gio::BusType::System, none).is_ok_and(|bus| {
        let dest = Some("org.freedesktop.login1");
        bus.call_sync(dest, path, iface, method, Some(&args), None, DBusCallFlags::NONE, 60_000, none)
            .is_ok()
    })
}
