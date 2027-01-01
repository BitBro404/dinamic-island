//! Actividades en curso y burbujas: lógica pura (espejo de `ui/bubbles.py`).

use crate::core::CoreState;
use crate::fmt::fmt_secs;
use crate::ui::style;
use std::collections::BTreeSet;

pub const MORE_KEY: &str = "more";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Activity {
    pub key: String,
    pub label: Option<String>,
    pub icon: Option<String>,
    pub accent: Option<String>,
    pub page: String,
    pub tip: String,
    pub progress: Option<f64>,
    pub art: bool,
    pub count: Option<u32>,
    /// Texto corto en lugar del icono (el % de un agente sobre la pestaña).
    pub badge: Option<String>,
}

impl Activity {
    pub fn new(key: &str) -> Self {
        Self {
            key: key.into(),
            ..Default::default()
        }
    }
}

/// Esquina superior izquierda de cada burbuja, alineada al final de la ventana.
pub fn bubble_rects(
    n: usize,
    w: f64,
    h: f64,
    vertical: bool,
    size: f64,
    gap: f64,
) -> Vec<(f64, f64)> {
    let ext = n as f64 * (size + gap);
    (0..n)
        .map(|i| {
            let off = ext - gap - i as f64 * (size + gap);
            if vertical {
                (w / 2.0 - size / 2.0, h - off)
            } else {
                (w - off, h / 2.0 - size / 2.0)
            }
        })
        .collect()
}

/// Actividades que no están en la píldora, como mucho `limit`, y una extra «+N» si sobran.
pub fn bubble_slots(
    acts: &[Activity],
    shown: &BTreeSet<String>,
    limit: usize,
    more: bool,
) -> Vec<Activity> {
    let rest: Vec<&Activity> = acts.iter().filter(|a| !shown.contains(&a.key)).collect();
    let mut slots: Vec<Activity> = rest.iter().take(limit).map(|a| (*a).clone()).collect();
    let hidden = rest.len() - slots.len();
    if more && hidden > 0 {
        let n = hidden as u32;
        slots.push(Activity {
            key: MORE_KEY.into(),
            label: Some("Tareas en curso".into()),
            page: "tasks".into(),
            count: Some(n),
            tip: format!("{n} más"),
            ..Default::default()
        });
    }
    slots
}

/// «Opción · estado»; Bluetooth trae su propio «dispositivo · batería» y no lleva prefijo.
pub fn bubble_tip(act: &Activity) -> String {
    match (&act.label, act.tip.is_empty()) {
        (Some(label), false) => format!("{label} · {}", act.tip),
        (Some(label), true) => label.clone(),
        (None, _) => act.tip.clone(),
    }
}

/// Largo que ocupan las burbujas en el eje de acople.
pub fn bubble_extension(n: usize) -> i32 {
    let s = style::size();
    n as i32 * (s.bub + s.gap)
}

fn act(key: &str, label: &str, icon: &str, accent: &str, page: &str, tip: String) -> Activity {
    Activity {
        key: key.into(),
        label: Some(label.into()),
        icon: Some(icon.into()),
        accent: Some(accent.into()),
        page: page.into(),
        tip,
        ..Default::default()
    }
}

/// Actividades en curso, de más a menos importante (`activities` de `ui/bubbles.py`).
/// `wall` es la hora (epoch) y `timer_left` lo que le queda al temporizador.
pub fn activities(c: &CoreState, wall: f64, timer_left: Option<f64>) -> Vec<Activity> {
    let s = &c.services;
    let mut acts = Vec::new();
    let au = &s.audio;
    let live = c.is_feature("audio");
    if let Some(app) = au.call.as_ref().filter(|_| live) {
        let secs = au.call_since.map_or(0.0, |t| t.elapsed().as_secs_f64());
        acts.push(act("call", "Llamada", "call-start-symbolic", "green", "home", format!("{app} · {}", fmt_secs(secs))));
    }
    let waiting: &[crate::services::agents::Waiting] =
        if c.is_feature("agent_wait") { &s.agents_waiting } else { &[] };
    let mut seen = Vec::new();
    for w in waiting {
        if seen.contains(&w.agent) {
            continue;
        }
        seen.push(w.agent);
        let mine: Vec<_> = waiting.iter().filter(|x| x.agent == w.agent).collect();
        let ask = mine.iter().any(|x| x.ask);
        let names: String = mine.iter().filter(|x| !x.name.is_empty()).map(|x| format!(" · {}", x.name)).collect();
        let (name, icon) = crate::services::agents::name_of(w.agent);
        let tip = format!("{}{names}", if ask { "te está esperando" } else { "terminó" });
        let mut a = act(&format!("wait-{}", w.agent), name, icon, if ask { "orange" } else { "green" }, "agents", tip);
        a.progress = Some(1.0);
        acts.push(a);
    }
    let playing = s.media.as_ref().filter(|m| m.playing);
    if let Some(m) = playing {
        let tip = [m.title.as_str(), m.artist.as_str()];
        let tip: Vec<&str> = tip.into_iter().filter(|t| !t.is_empty()).collect();
        let icon = "audio-x-generic-symbolic";
        let mut a = act("media", "Música", icon, "green", "home", tip.join(" · "));
        a.art = s.art.is_some();
        a.progress = (m.length > 0.0).then(|| (m.position / m.length).min(1.0));
        acts.push(a);
    }
    if let Some(p) = &s.pomo {
        let mut a = act(
            "pomo",
            "Pomodoro",
            "timer-symbolic",
            if p.work { "red" } else { "green" },
            "pomo",
            format!("{} · {}", p.label, fmt_secs(p.left)),
        );
        a.progress = Some(1.0 - p.left / p.length.max(1.0));
        acts.push(a);
    }
    if let Some(t) = s.tools.day.rows.iter().find(|t| t.current && c.is_feature("day_tasks")) {
        let (accent, state) = if s.tools.day.running { ("green", "") } else { ("orange", " · en pausa") };
        let tip = format!("{} · {}{state}", t.text, fmt_secs(t.secs));
        acts.push(act("day", "Tarea", "document-edit-symbolic", accent, "day", tip));
    }
    let near = s.tools.day.meetings.as_ref().and_then(|m| m.near.as_ref());
    if let Some((start, title)) = near.filter(|_| c.is_feature("day_tasks") && c.is_feature("meetings")) {
        use crate::services::meetings::{when, BEFORE};
        let tip = format!("{title} · {}", when(*start, wall));
        let mut a = act("meeting", "Reunión", "x-office-calendar-symbolic", "orange", "day", tip);
        a.progress = Some((1.0 - (*start as f64 - wall) / BEFORE).clamp(0.0, 1.0));
        acts.push(a);
    }
    for it in s.dev.ci.iter().filter(|i| i.state == "PENDING" && c.is_feature("ci")) {
        let name = it.slug.rsplit('/').next().unwrap_or(&it.slug);
        let tip = format!("{name} · {} · {} de {}", it.branch, it.done, it.total);
        let mut a = act(&format!("ci-{}", it.slug), "CI", "emblem-synchronizing-symbolic", "orange", "github", tip);
        a.progress = Some(it.done as f64 / it.total.max(1) as f64);
        acts.push(a);
    }
    let bt = s.quick.bt_devices.iter().find(|d| d.connected);
    if let Some(d) = bt.filter(|_| c.is_feature("bt_bubble")) {
        let tip = match d.battery {
            Some(pct) => format!("{} · {pct}%", d.name),
            None => d.name.clone(),
        };
        acts.push(Activity {
            label: None, // el nombre del dispositivo ya dice qué es
            progress: d.battery.map(|pct| pct as f64 / 100.0),
            ..act("bt", "", &d.icon, "blue", "bt", tip)
        });
    }
    if c.recording() {
        acts.push(act("rec", "Grabación", "media-record-symbolic", "red", "record", String::new()));
    }
    if let Some((at, text)) = s.reminder.as_ref().filter(|_| c.is_feature("reminders")) {
        if at - wall < 300.0 {
            acts.push(act("reminder", "Recordatorio", "alarm-symbolic", "blue", "reminders", text.clone()));
        }
    }
    if let Some(d) = s.downloads.active.first().filter(|_| c.is_feature("downloads")) {
        acts.push(act("download", "Descargas", "folder-download-symbolic", "blue", "downloads", d.name.clone()));
    }
    if live && playing.is_none() && au.call.is_none() && au.audible {
        let icon = "audio-speakers-symbolic";
        acts.push(act("audio", "Audio", icon, "green", "home", au.outputs.join(", ")));
    }
    if let Some(left) = timer_left {
        let mut a = act("timer", "Temporizador", "alarm-symbolic", "orange", "timer", fmt_secs(left));
        a.progress = Some(1.0 - left / c.timer_total().max(1.0));
        acts.push(a);
    }
    for key in s.agents_running.iter().filter(|k| !seen.contains(k) && c.is_feature("agents")) {
        let (name, icon) = crate::services::agents::name_of(key);
        let used = crate::services::agents::session_limit(s.agents.limits(key), wall).map(|l| l.used_percent);
        let accent = match used {
            None => None,
            Some(u) if u >= 95.0 => Some("red"),
            Some(u) if u >= crate::services::agents::WARN_AT => Some("orange"),
            Some(_) => Some("green"),
        };
        let tip = used.map_or("en marcha".into(), |u| format!("sesión al {u:.0} %"));
        let mut a = act(&format!("agent-{key}"), name, icon, accent.unwrap_or(""), "agents", tip);
        a.accent = accent.map(String::from);
        a.progress = used.map(|u| u / 100.0);
        a.badge = used.map(|u| format!("{u:.0}%"));
        acts.push(a);
    }
    acts
}
