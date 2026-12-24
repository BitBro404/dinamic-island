//! Portapapeles: cadena de métodos y argv literal del watcher (sin shell con datos del usuario).

use crate::platform::chain::Method;
use crate::platform::spec::Act;

pub const WATCH_ARGV: &[&str] = &[
    "wl-paste",
    "-n",
    "-t",
    "text",
    "--watch",
    "sh",
    "-c",
    "wl-paste -l 2>/dev/null | grep -q x-kde-passwordManagerHint && exit 0; cat; printf '\\036'",
];

pub fn methods() -> Vec<Method> {
    vec![
        Method::with_spec(
            "wl-paste --watch",
            |t, d| t.has(&["wl-paste"]) && (d.wlr || d.family == "kde"),
            "wl-clipboard",
            Act::Process(WATCH_ARGV),
        ),
        Method::with_spec("Gtk.Clipboard", |_, _| true, "", Act::None),
    ]
}

pub fn names() -> Vec<&'static str> {
    methods().into_iter().map(|m| m.name).collect()
}

/// Marca con la que los gestores de contraseñas piden que una copia no se guarde.
pub const SECRET_HINT: &str = "x-kde-passwordManagerHint";

/// ¿Se puede guardar una copia con estos formatos? Sin formatos conocidos, no.
pub fn storable(targets: &[String]) -> bool {
    !targets.is_empty() && !targets.iter().any(|t| t == SECRET_HINT)
}
