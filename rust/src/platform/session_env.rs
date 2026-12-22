//! Volver a Wayland si la isla heredó un entorno X11 (antes de abrir GTK).

use std::collections::HashMap;

/// Entorno corregido si la isla heredó X11 pero hay un socket Wayland vivo; `None` si no hay nada que cambiar.
pub fn wayland_env(
    env: &[(String, String)],
    runtime_files: &[String],
) -> Option<Vec<(String, String)>> {
    fn get<'a>(env: &'a [(String, String)], key: &str) -> Option<&'a str> {
        env.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
    if get(env, "ISLA_RELAUNCHED").is_some()
        || get(env, "ISLA_FORCE_X11") == Some("1")
        || get(env, "WAYLAND_DISPLAY").is_some()
    {
        return None;
    }
    if get(env, "GDK_BACKEND") != Some("x11") {
        return None;
    }
    let mut sockets: Vec<&String> = runtime_files
        .iter()
        .filter(|f| f.starts_with("wayland-") && !f.ends_with(".lock"))
        .collect();
    sockets.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
    let socket = (*sockets.first()?).clone();

    let map: HashMap<&str, &str> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut fixed: Vec<(String, String)> = env
        .iter()
        .filter(|(k, _)| k != "GDK_BACKEND")
        .cloned()
        .collect();
    if !map.contains_key("WAYLAND_DISPLAY") {
        fixed.push(("WAYLAND_DISPLAY".into(), socket.clone()));
    }
    if map.get("XDG_SESSION_TYPE") != Some(&"wayland") {
        fixed.retain(|(k, _)| k != "XDG_SESSION_TYPE");
        fixed.push(("XDG_SESSION_TYPE".into(), "wayland".into()));
    }
    Some(fixed)
}
