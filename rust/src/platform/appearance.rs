//! Modo oscuro y luz nocturna: cadenas compartidas con `--doctor`.

use crate::platform::chain::{Method, Tools};
use crate::platform::spec::Act;

fn schema(tools: &Tools, name: &str) -> bool {
    tools.has_schema(name)
}

pub fn dark_methods() -> Vec<Method> {
    vec![
        Method::with_spec(
            "GNOME color-scheme",
            |t, _| schema(t, "org.gnome.desktop.interface"),
            "",
            Act::None,
        ),
        Method::with_spec(
            "Cinnamon theme",
            |t, _| schema(t, "org.cinnamon.desktop.interface"),
            "",
            Act::None,
        ),
        Method::with_spec(
            "KDE ColorScheme",
            |t, _| t.has(&["kwriteconfig6", "qdbus6"]),
            "kde-config-gtk-style",
            Act::Cmd(&["qdbus6", "org.kde.KGlobalSettings", "/KGlobalSettings"]),
        ),
        Method::with_spec("portal (solo lectura)", |_, _| true, "", Act::None),
    ]
}

pub fn night_methods() -> Vec<Method> {
    vec![
        Method::with_spec(
            "GNOME night light",
            |t, _| schema(t, "org.gnome.settings-daemon.plugins.color"),
            "",
            Act::None,
        ),
        Method::with_spec(
            "gammastep",
            |t, _| t.has(&["gammastep"]),
            "gammastep",
            Act::None,
        ),
        Method::with_spec(
            "redshift",
            |t, _| t.has(&["redshift"]),
            "redshift",
            Act::None,
        ),
    ]
}

pub fn dark_names() -> Vec<&'static str> {
    dark_methods().into_iter().map(|m| m.name).collect()
}

pub fn night_names() -> Vec<&'static str> {
    night_methods().into_iter().map(|m| m.name).collect()
}

/// Portal `org.freedesktop.color-scheme`: 1 oscuro, 0 claro, 2 sin preferencia.
pub fn parse_color_scheme(value: u32) -> bool {
    value == 1
}
