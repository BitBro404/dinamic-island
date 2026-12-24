//! No molestar y centro de avisos: cadenas compartidas con `--doctor`.

use crate::platform::chain::{Method, Tools};
use crate::platform::notify::BUDGIE_BUS;
use crate::platform::shell;
use crate::platform::spec::{Act, BusKind, DbusCall};

fn server_has(tools: &Tools, needles: &[&str]) -> bool {
    let server = tools.notif_server();
    needles.iter().any(|n| server.contains(n))
}

fn schema(tools: &Tools, name: &str) -> bool {
    tools.has_schema(name)
}

fn dbus(dest: &'static str, path: &'static str, member: &'static str) -> Act {
    Act::Dbus(DbusCall {
        bus: BusKind::Session,
        dest,
        path,
        iface: dest,
        member,
        input: "",
        output: None,
        timeout_ms: 1000,
    })
}

pub fn methods() -> Vec<Method> {
    vec![
        Method::with_spec(
            "Budgie",
            |t, _| t.has_name(BUDGIE_BUS),
            "",
            dbus(
                BUDGIE_BUS,
                "/org/budgie_desktop/Notifications",
                "ToggleDoNotDisturb",
            ),
        ),
        Method::with_spec(
            "GNOME",
            |t, _| server_has(t, &["gnome-shell"]) && schema(t, "org.gnome.desktop.notifications"),
            "",
            Act::None,
        ),
        Method::with_spec(
            "KDE Plasma",
            |t, _| server_has(t, &["plasma", "kde"]),
            "",
            dbus(
                "org.freedesktop.Notifications",
                "/org/freedesktop/Notifications",
                "Inhibit",
            ),
        ),
        Method::with_spec(
            "Cinnamon",
            |t, _| server_has(t, &["cinnamon"]) && schema(t, "org.cinnamon.desktop.notifications"),
            "",
            Act::None,
        ),
        Method::with_spec(
            "MATE",
            |t, _| {
                server_has(t, &["notification daemon", "mate"])
                    && schema(t, "org.mate.NotificationDaemon")
            },
            "",
            Act::None,
        ),
        Method::with_spec(
            "XFCE",
            |t, _| server_has(t, &["xfce4-notifyd"]) && t.has(&["xfconf-query"]),
            "xfconf",
            Act::CmdPair(
                &[
                    "xfconf-query",
                    "-c",
                    "xfce4-notifyd",
                    "-p",
                    "/do-not-disturb",
                ],
                &[
                    "xfconf-query",
                    "-c",
                    "xfce4-notifyd",
                    "-p",
                    "/do-not-disturb",
                    "-T",
                ],
            ),
        ),
        Method::with_spec(
            "mako",
            |t, _| server_has(t, &["mako"]) && t.has(&["makoctl"]),
            "",
            Act::CmdPair(
                &["makoctl", "mode"],
                &["makoctl", "mode", "-t", "do-not-disturb"],
            ),
        ),
        Method::with_spec(
            "SwayNC",
            |t, _| server_has(t, &["swaync"]) && t.has(&["swaync-client"]),
            "",
            Act::CmdPair(
                &["swaync-client", "-D", "-sw"],
                &["swaync-client", "-d", "-sw"],
            ),
        ),
        Method::with_spec(
            "dunst",
            |t, _| server_has(t, &["dunst"]) && t.has(&["dunstctl"]),
            "",
            Act::CmdPair(
                &["dunstctl", "is-paused"],
                &["dunstctl", "set-paused", "toggle"],
            ),
        ),
    ]
}

pub fn center_methods() -> Vec<Method> {
    vec![
        Method::with_spec(
            "Budgie Raven",
            |t, _| t.has_name("org.budgie_desktop.Raven"),
            "",
            dbus(
                "org.budgie_desktop.Raven",
                "/org/budgie_desktop/Raven",
                "ToggleNotificationsView",
            ),
        ),
        Method::with_spec(
            "SwayNC",
            |t, _| server_has(t, &["swaync"]) && t.has(&["swaync-client"]),
            "",
            Act::Cmd(&["swaync-client", "-t", "-sw"]),
        ),
        Method::with_spec(
            "GNOME (extensión de la isla)",
            |t, _| t.has_name(shell::BUS),
            "",
            dbus(shell::BUS, shell::PATH, "ToggleNotificationCenter"),
        ),
    ]
}

pub fn names() -> Vec<&'static str> {
    methods().into_iter().map(|m| m.name).collect()
}

pub fn center_names() -> Vec<&'static str> {
    center_methods().into_iter().map(|m| m.name).collect()
}

pub fn parse_bool(out: &str) -> bool {
    out.trim().eq_ignore_ascii_case("true")
}

pub fn parse_mako(out: &str) -> bool {
    out.split_whitespace().any(|w| w == "do-not-disturb")
}
