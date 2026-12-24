//! Fuentes de avisos: Budgie (señal) o monitor D-Bus de `Notify`.

use crate::platform::chain::{Method, Tools};
use crate::platform::desktop::Desktop;
use crate::platform::spec::{Act, BusKind, DbusCall};
use gtk::gio::BusType;

pub const BUDGIE_BUS: &str = "org.budgie_desktop.Notifications";
pub const BUDGIE_PATH: &str = "/org/budgie_desktop/Notifications";
pub const BUDGIE_IFACE: &str = "org.buddiesofbudgie.budgie.Dispatcher";
pub const MONITOR_RULE: &str =
    "type='method_call',interface='org.freedesktop.Notifications',member='Notify'";

pub fn monitor_rule() -> &'static str {
    MONITOR_RULE
}

/// `BecomeMonitor`: regla exacta, firma `(asu)`, timeout 2000 ms y conexión propia.
pub fn become_monitor_call() -> DbusCall {
    DbusCall {
        bus: BusKind::Session,
        dest: "org.freedesktop.DBus",
        path: "/org/freedesktop/DBus",
        iface: "org.freedesktop.DBus.Monitoring",
        member: "BecomeMonitor",
        input: "(asu)",
        output: None,
        timeout_ms: 2000,
    }
}

pub fn methods() -> Vec<Method> {
    vec![
        Method::with_spec(
            "Budgie (Dispatcher)",
            |t, _| t.has_name(BUDGIE_BUS),
            "",
            Act::None,
        ),
        Method::with_spec("D-Bus (cualquier servidor)", |_, _| true, "", Act::None),
    ]
}

pub fn names() -> Vec<&'static str> {
    methods().into_iter().map(|m| m.name).collect()
}

/// Monitor de señales del bus de sesión: `gio` expone `add_filter`; la conexión se crea aparte.
pub fn monitor_connection() -> Result<gtk::gio::DBusConnection, gtk::glib::Error> {
    let address =
        gtk::gio::dbus_address_get_for_bus_sync(BusType::Session, None::<&gtk::gio::Cancellable>)?;
    gtk::gio::DBusConnection::for_address_sync(
        &address,
        gtk::gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
            | gtk::gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
        None::<&gtk::gio::DBusAuthObserver>,
        None::<&gtk::gio::Cancellable>,
    )
}

/// Elige fuente; si el bus no permite monitorizar, el servicio debe degradar a Budgie o a fuente genérica.
pub fn choose(tools: &Tools, desktop: &Desktop) -> Option<&'static str> {
    crate::platform::chain::pick(&methods(), tools, desktop).map(|m| m.name)
}
