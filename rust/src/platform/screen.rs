//! Apagar/encender pantalla: la misma cadena que explica `--doctor` ejecuta la acción.

use crate::platform::chain::{Method, Tools};
use crate::platform::desktop::Desktop;
use crate::platform::shell;
use crate::platform::spec::{Act, BusKind, DbusCall};
use crate::services::exec::output;
use gtk::gio::{self, DBusCallFlags};
use gtk::glib::ToVariant;

fn dbus_toggle() -> DbusCall {
    DbusCall {
        bus: BusKind::Session,
        dest: shell::BUS,
        path: shell::PATH,
        iface: shell::BUS,
        member: "SetPowerSave",
        input: "(b)",
        output: None,
        timeout_ms: 2000,
    }
}

pub fn methods() -> Vec<Method> {
    vec![
        Method::with_spec(
            "wlopm",
            // KWin no ofrece el protocolo de energía de wlroots
            |t, d| d.family != "kde" && t.has(&["wlopm"]),
            "wlopm",
            Act::CmdPair(&["wlopm", "--off", "*"], &["wlopm", "--on", "*"]),
        ),
        Method::with_spec(
            "swaymsg",
            |t, _| t.has(&["swaymsg"]),
            "",
            Act::CmdPair(
                &["swaymsg", "output", "*", "dpms", "off"],
                &["swaymsg", "output", "*", "dpms", "on"],
            ),
        ),
        Method::with_spec(
            "hyprctl",
            |t, _| t.has(&["hyprctl"]),
            "",
            Act::CmdPair(
                &["hyprctl", "dispatch", "dpms", "off"],
                &["hyprctl", "dispatch", "dpms", "on"],
            ),
        ),
        Method::with_spec(
            "kscreen-doctor",
            |t, d| d.wayland && t.has(&["kscreen-doctor"]),
            "kscreen-doctor",
            Act::CmdPair(
                &["kscreen-doctor", "--dpms", "off"],
                &["kscreen-doctor", "--dpms", "on"],
            ),
        ),
        Method::with_spec(
            shell::LABEL,
            |t, _| t.has_name(shell::BUS),
            "",
            Act::DbusToggle(dbus_toggle()),
        ),
        Method::with_spec(
            "xset",
            |t, _| t.has(&["xset"]),
            "x11-xserver-utils",
            Act::CmdPair(
                &["xset", "dpms", "force", "off"],
                &["xset", "dpms", "force", "on"],
            ),
        ),
    ]
}

pub fn names() -> Vec<&'static str> {
    methods().into_iter().map(|m| m.name).collect()
}

/// Aplica el índice 0 (apagar) o 1 (encender). Es fire-and-forget, como el original.
pub fn apply(
    bus: Option<&gio::DBusConnection>,
    tools: &Tools,
    desktop: &Desktop,
    on: bool,
) -> bool {
    let cadena = methods();
    let Some(m) = crate::platform::chain::pick(&cadena, tools, desktop) else {
        return false;
    };
    let argv = match m.act {
        Act::CmdPair(off, on_argv) => Some(if on { on_argv } else { off }),
        _ => None,
    };
    if let Some(argv) = argv {
        return output(argv[0], &argv[1..], &[])
            .map(|r| r.status.success())
            .unwrap_or(false);
    }
    if matches!(m.act, Act::DbusToggle(_)) {
        let Some(bus) = bus else { return false };
        let value = (on,).to_variant();
        return bus
            .call_sync(
                Some(shell::BUS),
                shell::PATH,
                shell::BUS,
                "SetPowerSave",
                Some(&value),
                None,
                DBusCallFlags::NONE,
                2000,
                None::<&gio::Cancellable>,
            )
            .is_ok();
    }
    false
}
