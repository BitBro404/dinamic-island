//! Volumen y sonidos: parseos y argv literales, sin servidor de audio.

use crate::platform::chain::Method;
use crate::platform::spec::Act;

pub fn volume_methods() -> Vec<Method> {
    vec![
        Method::with_spec("wpctl", |t, _| t.has(&["wpctl"]), "", Act::None),
        Method::with_spec("pactl", |t, _| t.has(&["pactl"]), "", Act::None),
    ]
}

pub fn sound_methods() -> Vec<Method> {
    vec![
        Method::with_spec("pw-play", |t, _| t.has(&["pw-play"]), "", Act::None),
        Method::with_spec("paplay", |t, _| t.has(&["paplay"]), "", Act::None),
        Method::with_spec(
            "canberra-gtk-play",
            |t, _| t.has(&["canberra-gtk-play"]),
            "",
            Act::None,
        ),
    ]
}

pub fn volume_names() -> Vec<&'static str> {
    volume_methods().into_iter().map(|m| m.name).collect()
}

pub fn sound_names() -> Vec<&'static str> {
    sound_methods().into_iter().map(|m| m.name).collect()
}

/// `Volume: 0.45 [MUTED]` o `Volume: 45% … Mute: yes` → `(0.45, true)`.
pub fn parse_volume(out: &str) -> (f64, bool) {
    let b = out.as_bytes();
    let mut value = None;

    // Equivale a `re.search(r"(\d+(?:\.\d+)?)\s*%", text)`.
    'buscar: for i in 0..b.len() {
        if b[i] != b'%' {
            continue;
        }
        let mut fin = i;
        while fin > 0 && b[fin - 1].is_ascii_whitespace() {
            fin -= 1;
        }
        let mut ini = fin;
        while ini > 0 && b[ini - 1].is_ascii_digit() {
            ini -= 1;
        }
        if ini == fin {
            continue;
        }
        if ini > 0 && b[ini - 1] == b'.' {
            ini -= 1;
            if ini == 0 || !b[ini - 1].is_ascii_digit() {
                continue 'buscar;
            }
            while ini > 0 && b[ini - 1].is_ascii_digit() {
                ini -= 1;
            }
        }
        if let Ok(n) = out[ini..fin].parse::<f64>() {
            value = Some(n / 100.0);
            break;
        }
    }

    // Si no hay porcentaje: `re.search(r"Volume:\s*(\d+(?:\.\d+)?)", text)`.
    if value.is_none() {
        if let Some(pos) = out.find("Volume:") {
            let s = out[pos + 7..].trim_start();
            let digits: String = s
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if let Ok(n) = digits.parse::<f64>() {
                value = Some(n);
            }
        }
    }
    let muted =
        out.to_uppercase().contains("MUTED") || out.to_ascii_lowercase().contains("mute: yes");
    (value.unwrap_or(0.0).clamp(0.0, 1.0), muted)
}

pub fn read_command(backend: &str) -> Option<Vec<String>> {
    match backend {
        "wpctl" => Some(vec![
            "wpctl".into(),
            "get-volume".into(),
            "@DEFAULT_AUDIO_SINK@".into(),
        ]),
        "pactl" => Some(vec![
            "pactl".into(),
            "get-sink-volume".into(),
            "@DEFAULT_SINK@".into(),
        ]),
        _ => None,
    }
}

pub fn step_argv(backend: &str, delta: i32) -> Vec<String> {
    if backend == "wpctl" {
        vec![
            "wpctl".into(),
            "set-volume".into(),
            "-l".into(),
            "1.0".into(),
            "@DEFAULT_AUDIO_SINK@".into(),
            if delta >= 0 { "5%+" } else { "5%-" }.into(),
        ]
    } else {
        vec![
            "pactl".into(),
            "set-sink-volume".into(),
            "@DEFAULT_SINK@".into(),
            format!("{delta:+}%"),
        ]
    }
}

pub fn set_argv(backend: &str, value: f64) -> Vec<String> {
    if backend == "wpctl" {
        vec![
            "wpctl".into(),
            "set-volume".into(),
            "-l".into(),
            "1.0".into(),
            "@DEFAULT_AUDIO_SINK@".into(),
            format!("{value:.2}"),
        ]
    } else {
        vec![
            "pactl".into(),
            "set-sink-volume".into(),
            "@DEFAULT_SINK@".into(),
            format!("{}%", (value * 100.0) as i32),
        ]
    }
}

pub fn mute_argv(backend: &str) -> Vec<String> {
    if backend == "wpctl" {
        vec![
            "wpctl".into(),
            "set-mute".into(),
            "@DEFAULT_AUDIO_SINK@".into(),
            "toggle".into(),
        ]
    } else {
        vec![
            "pactl".into(),
            "set-sink-mute".into(),
            "@DEFAULT_SINK@".into(),
            "toggle".into(),
        ]
    }
}

pub fn play_argv(backend: &str, pattern: &str, path: &str) -> Vec<String> {
    let mut argv = vec![backend.to_string()];
    for part in pattern.split_whitespace() {
        argv.push(if part == "{}" {
            path.to_string()
        } else {
            part.to_string()
        });
    }
    argv
}
