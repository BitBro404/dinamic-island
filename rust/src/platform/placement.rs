//! Elección pura del backend de ventana y su nombre visible en `--doctor`.

use crate::platform::desktop::Desktop;

/// ¿El compositor admite layer-shell? Solo existe en Linux.
pub fn layer_shell_supported() -> bool {
    #[cfg(target_os = "linux")]
    return gtk_layer_shell::is_supported();
    #[cfg(not(target_os = "linux"))]
    false
}

pub fn choose_backend<E>(
    desktop: &Desktop,
    env: E,
    layer_shell_ok: bool,
    gnome_ext: bool,
) -> &'static str
where
    E: Fn(&str) -> Option<String>,
{
    let get = |k: &str| env(k).filter(|v| !v.is_empty());
    if desktop.session == "windows" {
        return "windows";
    }
    if desktop.x11 || (get("GDK_BACKEND").as_deref() == Some("x11") && get("DISPLAY").is_some()) {
        return "x11";
    }
    if desktop.wayland && layer_shell_ok {
        return "layer-shell";
    }
    if desktop.wayland && gnome_ext && desktop.family == "gnome" {
        return "gnome-shell";
    }
    if desktop.wayland && get("DISPLAY").is_some() && get("ISLA_RELAUNCHED").is_none() {
        return "relaunch-x11";
    }
    "toplevel"
}

/// Las variables para relanzar en XWayland una sola vez, como hace `main.window_backend`.
pub fn relaunch_env<E>(backend: &str, env: E) -> Option<Vec<(String, String)>>
where
    E: Fn(&str) -> Option<String>,
{
    if backend != "relaunch-x11"
        || env("ISLA_RELAUNCHED").is_some()
        || env("DISPLAY").filter(|d| !d.is_empty()).is_none()
    {
        return None;
    }
    Some(vec![
        ("GDK_BACKEND".into(), "x11".into()),
        ("ISLA_RELAUNCHED".into(), "1".into()),
    ])
}

pub fn backend_label(backend: &str) -> &'static str {
    match backend {
        "windows" => "Windows",
        "x11" | "relaunch-x11" => "X11",
        "gnome-shell" => "GNOME Shell (extensión)",
        "toplevel" => "ventana normal (sin layer-shell)",
        _ => "layer-shell",
    }
}
