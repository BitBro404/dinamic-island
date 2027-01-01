//! Nombres legibles de quien usa cámara o micrófono (`_pretty` de `services/privacy.py`).

use serde_json::Value;

const PIPEWIRE: [&str; 3] = ["pipewire", "wireplumber", "pipewire-pulse"];

/// Alias del original; el resto solo recibe la primera letra en mayúscula.
pub fn pretty(name: &str) -> String {
    let n = name.trim();
    if n.is_empty() {
        return "Una app".into();
    }
    let alias = match n.to_lowercase().as_str() {
        "chrome" | "google-chrome" => Some("Chrome"),
        "msedge" => Some("Edge"),
        "firefox" => Some("Firefox"),
        "teams" => Some("Teams"),
        "zoom" => Some("Zoom"),
        "obs" => Some("OBS"),
        "discord" => Some("Discord"),
        "slack" => Some("Slack"),
        _ => None,
    };
    if let Some(a) = alias {
        return a.into();
    }
    let mut chars = n.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => "Una app".into(),
    }
}

/// Nadie tiene abierta una cámara, según el contador de uso de sus módulos del kernel.
/// Evita recorrer los archivos abiertos de todos los procesos; ante cualquier duda responde `false`.
pub fn cameras_idle(class: &std::path::Path) -> bool {
    match std::fs::read_dir(class) {
        Ok(devs) => devs.flatten().all(|d| {
            std::fs::read_to_string(d.path().join("device/driver/module/refcnt")).is_ok_and(|n| n.trim() == "0")
        }),
        Err(_) => false,
    }
}

/// `cameras_idle` en este equipo.
pub fn no_camera_in_use() -> bool {
    cameras_idle(std::path::Path::new("/sys/class/video4linux"))
}

/// Usuarios de `/dev/video*`, excluyendo la propia isla y los servicios PipeWire.
pub fn camera_users(proc: &std::path::Path, propio: u32) -> Vec<String> {
    let mut users = Vec::new();
    let mut hubo_dispositivo = false;
    let yo = propio.to_string();
    let Ok(entries) = std::fs::read_dir(proc) else {
        return users;
    };
    for pid in entries.flatten() {
        let nombre = pid.file_name();
        let nombre = nombre.to_string_lossy();
        if !nombre.chars().all(|c| c.is_ascii_digit()) || nombre == yo {
            continue;
        }
        let Some(fds) = std::fs::read_dir(pid.path().join("fd")).ok() else {
            continue;
        };
        let mut encontrado = false;
        for fd in fds.flatten() {
            let Ok(destino) = std::fs::read_link(fd.path()) else {
                continue;
            };
            if destino.to_string_lossy().starts_with("/dev/video") {
                encontrado = true;
                hubo_dispositivo = true;
                break;
            }
        }
        if !encontrado {
            continue;
        }
        let comm = std::fs::read_to_string(pid.path().join("comm"))
            .unwrap_or_default()
            .trim()
            .to_string();
        if !PIPEWIRE.contains(&comm.as_str()) {
            users.push(pretty(&comm));
        }
    }
    users.sort();
    users.dedup();
    if users.is_empty() && hubo_dispositivo {
        // Solo PipeWire: se muestra una etiqueta genérica sin acusar a la propia isla.
        users.push("una app (vía PipeWire)".into());
    }
    users
}

/// Extrae usuarios del micrófono de la salida JSON de `pactl -f json list source-outputs`.
pub fn mic_users_from_json(texto: &str) -> Vec<String> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(texto) else {
        return Vec::new();
    };
    let mut nombres = Vec::new();
    for item in items {
        let props = item.get("properties").and_then(Value::as_object);
        let es_corked = item.get("corked").and_then(Value::as_bool).unwrap_or(false);
        let media = item
            .get("media")
            .and_then(Value::as_object)
            .and_then(|m| m.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let prop = |k: &str| {
            props
                .and_then(|p| p.get(k))
                .and_then(Value::as_str)
                .unwrap_or("")
        };
        let capture_sink = prop("stream.capture.sink") == "true";
        let target = prop("target.object");
        if es_corked
            || media.contains("peak detect")
            || prop("media.name").to_lowercase().contains("peak detect")
            || capture_sink
            || target.ends_with(".monitor")
        {
            continue;
        }
        let nombre = prop("application.name");
        let nombre = if nombre.is_empty() {
            prop("application.process.binary")
        } else {
            nombre
        };
        nombres.push(pretty(nombre));
    }
    nombres.sort();
    nombres.dedup();
    nombres
}

/// Resumen de puntos de privacidad para la píldora.
pub fn summary(cam: &[String], mic: &[String]) -> String {
    let mut partes = Vec::new();
    if !cam.is_empty() {
        partes.push(format!("Cámara: {}", cam.join(", ")));
    }
    if !mic.is_empty() {
        partes.push(format!("Micrófono: {}", mic.join(", ")));
    }
    partes.join(" · ")
}
