//! Captura de pantalla: la cadena y el argv de cada herramienta, sin tocar el escritorio.

use crate::platform::chain::{Method, Tools};
use crate::platform::desktop::Desktop;
use crate::platform::shell;
use crate::platform::spec::Act;

pub fn to_maim(geom: &str) -> String {
    let (pos, size) = geom.split_once(' ').expect("geometría «x,y WxH»");
    let (x, y) = pos.split_once(',').expect("posición x,y");
    format!("{size}+{x}+{y}")
}

pub fn to_scrot(geom: &str) -> String {
    let (pos, size) = geom.split_once(' ').expect("geometría «x,y WxH»");
    let (w, h) = size.split_once('x').expect("tamaño WxH");
    format!("{pos},{w},{h}")
}

pub fn grim_argv(geom: &str, path: &str) -> Vec<String> {
    vec!["grim".into(), "-g".into(), geom.into(), path.into()]
}

pub fn spectacle_argv(path: &str) -> Vec<String> {
    vec![
        "spectacle".into(),
        "-b".into(),
        "-f".into(),
        "-o".into(),
        path.into(),
    ]
}

pub fn maim_argv(geom: Option<&str>, path: &str) -> Vec<String> {
    match geom {
        Some(g) => vec!["maim".into(), "-g".into(), to_maim(g), path.into()],
        None => vec!["maim".into(), "-s".into(), path.into()],
    }
}

pub fn scrot_argv(geom: Option<&str>, path: &str) -> Vec<String> {
    match geom {
        Some(g) => vec!["scrot".into(), "-a".into(), to_scrot(g), path.into()],
        None => vec!["scrot".into(), "-s".into(), path.into()],
    }
}

pub fn methods() -> Vec<Method> {
    vec![
        Method::with_spec(
            "grim + slurp",
            |t, d| d.wlr && t.has(&["grim", "slurp"]),
            "grim slurp",
            Act::Process(&["slurp"]),
        ),
        Method::with_spec(
            "spectacle",
            |t, _| t.has(&["spectacle"]),
            "spectacle",
            Act::None,
        ),
        Method::with_spec(shell::LABEL, |t, _| t.has_name(shell::BUS), "", Act::None),
        Method::with_spec("maim", |t, _| t.has(&["maim"]), "maim", Act::None),
        Method::with_spec("scrot", |t, _| t.has(&["scrot"]), "scrot", Act::None),
        Method::with_spec("portal", |_, _| true, "xdg-desktop-portal", Act::None),
    ]
}

pub fn names() -> Vec<&'static str> {
    methods().into_iter().map(|m| m.name).collect()
}

/// argv para copiar el PNG al portapapeles; se ejecuta con el fichero como stdin.
pub fn image_copy_argv(tools: &Tools, desktop: &Desktop) -> Vec<String> {
    if desktop.wayland && tools.has(&["wl-copy"]) {
        return vec!["wl-copy".into(), "-t".into(), "image/png".into()];
    }
    if tools.has(&["xclip"]) {
        return vec![
            "xclip".into(),
            "-selection".into(),
            "clipboard".into(),
            "-t".into(),
            "image/png".into(),
        ];
    }
    Vec::new()
}
