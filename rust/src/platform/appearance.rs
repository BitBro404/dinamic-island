//! Modo oscuro y luz nocturna: cadenas compartidas con `--doctor`.

use crate::platform::chain::{Method, Tools};
use crate::platform::spec::Act;

fn schema(tools: &Tools, name: &str) -> bool {
    tools.has_schema(name)
}

pub fn dark_methods() -> Vec<Method> {
    vec![
        // antes que GNOME: su esquema suele existir también en Plasma, pero no cambia nada allí
        Method::with_spec(
            "KDE ColorScheme",
            |t, d| d.family == "kde" && t.has(&["plasma-apply-colorscheme"]),
            "",
            Act::CmdPair(
                &["plasma-apply-colorscheme", "BreezeLight"],
                &["plasma-apply-colorscheme", "BreezeDark"],
            ),
        ),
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
        Method::with_spec("portal (solo lectura)", |_, _| true, "", Act::None),
    ]
}

pub fn night_methods() -> Vec<Method> {
    vec![
        Method::with_spec(
            "KDE Night Light",
            |t, d| d.family == "kde" && t.has(&["kwriteconfig6"]),
            "",
            Act::CmdPair(
                &["kwriteconfig6", "--notify", "--file", "kwinrc", "--group", "NightColor", "--key", "Active", "--type", "bool", "false"],
                &["kwriteconfig6", "--notify", "--file", "kwinrc", "--group", "NightColor", "--key", "Active", "--type", "bool", "true"],
            ),
        ),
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
