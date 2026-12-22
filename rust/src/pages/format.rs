//! Textos visibles en español. Espejo de los `f"..."` de `legacy/isla_dinamica/pages/`.
//!
//! La hora **siempre** pasa por `fmt::hm(ts, clock24)`: 12 h da `3:58 pm`, nunca `03:58 PM`.

use crate::pages::data::{
    BtDevice, DownloadRow, FxInfo, NetInfo, WeatherData, WeatherDay, WeatherInfo, WifiInfo, WifiNet,
};
use crate::services::pomodoro::Phase;
use crate::ui::bubbles::Activity;

const DIAS: [&str; 7] = [
    "lunes",
    "martes",
    "miércoles",
    "jueves",
    "viernes",
    "sábado",
    "domingo",
];
const MESES: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];

pub const REMINDER_PLACEHOLDER: &str = "¿Qué te recuerdo? «llamar a Ana en 20 min»";
pub const REMINDER_HINT: &str = "Escribe la hora en la frase o elige una abajo";
pub const QUICK_CHIPS: [&str; 6] = ["5 min", "15 min", "30 min", "1 h", "2 h", "Mañana"];
pub const POMO_AUTO_LABEL: &str = "Empezar la siguiente fase sola";
pub const WIFI_SEARCHING: &str = "Buscando redes…";
pub const WIFI_NOT_FOUND: &str = "No se encontraron redes";
pub const BT_NO_ADAPTER: &str = "No hay adaptador Bluetooth";
pub const BT_OFF: &str = "Bluetooth desactivado";
pub const BT_NONE: &str = "No hay dispositivos vinculados";
pub const USB_EMPTY: &str = "No hay medios extraíbles conectados";
pub const NOTIFS_EMPTY: &str = "No hay notificaciones";
pub const DOWNLOADS_EMPTY: &str = "La carpeta de descargas está vacía";
pub const TASKS_EMPTY: &str = "No hay tareas en curso";
pub const REMINDERS_EMPTY: &str = "No tienes recordatorios";
pub const SYSTEM_SECTION: &str = "LO QUE MÁS CONSUME";

/// `Martes 24 de noviembre` (la fecha de la cabecera de inicio).
pub fn fecha(ts: f64) -> String {
    let Some(dt) = gtk::glib::DateTime::from_unix_local(ts as i64).ok() else {
        return String::new();
    };
    let dia = DIAS[(dt.day_of_week().clamp(1, 7) - 1) as usize];
    let mut letras = dia.chars();
    let mayuscula: String = letras.next().unwrap_or('l').to_uppercase().collect();
    let resto = letras.as_str();
    let mes = MESES[(dt.month().clamp(1, 12) - 1) as usize];
    format!("{mayuscula}{resto} {} de {mes}", dt.day_of_month())
}

pub fn battery_text(pct: f64, charging: bool, limit: Option<u32>) -> String {
    let mut s = format!("{pct:.0}%");
    if charging {
        s.push_str(" · cargando");
    }
    if let Some(end) = limit {
        s.push_str(&format!(" · límite {end}%"));
    }
    s
}

pub fn wifi_tile_text(enabled: bool, active: &str, wired: bool) -> String {
    if !enabled {
        return "Apagado".into();
    }
    if !active.is_empty() {
        active.to_string()
    } else if wired {
        "Cable".into()
    } else {
        "Sin red".into()
    }
}

pub fn bt_tile_text(powered: bool, connected: Option<&str>) -> String {
    if !powered {
        return "Apagado".into();
    }
    connected
        .filter(|s| !s.is_empty())
        .unwrap_or("Encendido")
        .to_string()
}

pub fn saver_tile_text(profile: &str) -> String {
    match profile {
        "power-saver" => "Activado".into(),
        "performance" => "Rendimiento".into(),
        _ => String::new(),
    }
}

pub fn charge_tile_text(limit: Option<u32>) -> String {
    match limit {
        Some(end) => format!("Hasta {end}%"),
        None => "Hasta 100%".into(),
    }
}

pub fn volume_text(value: f64, muted: bool) -> String {
    if muted {
        "—".into()
    } else {
        format!("{}%", (value * 100.0).round() as i64)
    }
}

pub fn weather_link_text(data: Option<&WeatherData>, loading: bool) -> String {
    match data {
        Some(d) => format!("{:.0}° · {}", d.temp, d.desc),
        None if loading => "Cargando clima…".into(),
        None => "Clima".into(),
    }
}

/// `ago()` del oráculo: el caso antiguo cae en `hm()` y respeta la preferencia de 12 h.
pub fn ago(ts: f64, now: f64, h24: bool) -> String {
    let d = now - ts;
    if d < 60.0 {
        "ahora".into()
    } else if d < 3600.0 {
        format!("hace {} min", (d / 60.0) as i64)
    } else {
        crate::fmt::hm(ts, h24)
    }
}

/// `ago_long()` del oráculo, sin reloj del sistema.
pub fn ago_long(ts: f64, now: f64) -> String {
    let d = now - ts;
    if d < 60.0 {
        return "ahora".into();
    }
    if d < 3600.0 {
        return format!("hace {} min", (d / 60.0) as i64);
    }
    if d < 86400.0 {
        return format!("hace {} h", (d / 3600.0) as i64);
    }
    let days = (d / 86400.0) as i64;
    if days == 1 {
        return "ayer".into();
    }
    if days < 7 {
        return format!("hace {days} días");
    }
    let cortos = [
        "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
    ];
    let Some(dt) = gtk::glib::DateTime::from_unix_local(ts as i64).ok() else {
        return String::new();
    };
    let mes = cortos[(dt.month().clamp(1, 12) - 1) as usize];
    format!("{} {mes}", dt.day_of_month())
}

pub fn notif_sub(app: &str, time: f64, body: &str, now: f64, h24: bool) -> String {
    let mut s = format!("{app} · {}", ago(time, now, h24));
    if !body.is_empty() {
        s.push_str(&format!(" — {body}"));
    }
    s
}

/// Cuatro filas de la página «Red», en el orden del oráculo.
pub fn net_rows(n: &NetInfo) -> Vec<(&'static str, String)> {
    let internet = match n.online {
        Some(true) => "Conectado",
        Some(false) => "Sin Internet",
        None => "…",
    };
    let wifi = if n.wifi_active.is_empty() {
        String::new()
    } else {
        format!("Wi-Fi {} · ", n.wifi_active)
    };
    let iface = if n.iface.is_empty() {
        "ninguna"
    } else {
        &n.iface
    };
    let vpn = if n.vpns.is_empty() {
        "Sin VPN".into()
    } else {
        n.vpns.join(", ")
    };
    vec![
        ("Internet", internet.into()),
        ("Conexión", format!("{wifi}{iface}")),
        (
            "IP local",
            if n.ip.is_empty() {
                "—".into()
            } else {
                n.ip.clone()
            },
        ),
        ("VPN", vpn),
    ]
}

pub fn rate_or_dash(series: &[f64], current: f64) -> String {
    if series.is_empty() {
        "—".into()
    } else {
        crate::services::netmon::fmt_rate(current)
    }
}

pub fn wifi_status(w: &WifiInfo) -> String {
    if !w.error.is_empty() {
        return w.error.clone();
    }
    if !w.busy.is_empty() {
        return format!("Conectando a {}…", w.busy);
    }
    if !w.active.is_empty() {
        return format!("Conectado a {}", w.active);
    }
    if w.wired {
        return "Conectado por cable".into();
    }
    if w.enabled {
        "Sin conexión".into()
    } else {
        "Wi-Fi desactivado".into()
    }
}

pub fn wifi_quality(signal: i32) -> &'static str {
    if signal > 75 {
        "excellent"
    } else if signal > 50 {
        "good"
    } else if signal > 25 {
        "ok"
    } else {
        "weak"
    }
}

pub fn wifi_net_sub(n: &WifiNet) -> String {
    if n.inuse {
        "Conectada".into()
    } else if n.known {
        "Guardada".into()
    } else if n.secure {
        "Protegida".into()
    } else {
        "Abierta".into()
    }
}

pub fn wifi_placeholder(ssid: &str) -> String {
    format!("Contraseña de «{ssid}»")
}

pub fn bt_device_sub(d: &BtDevice, busy: bool) -> String {
    if busy {
        return "Conectando…".into();
    }
    if !d.connected {
        return "Desconectado · clic para conectar".into();
    }
    match d.battery {
        Some(pct) => format!("Conectado · {pct}%"),
        None => "Conectado".into(),
    }
}

pub fn usb_row_text(mounted: bool) -> String {
    if mounted {
        "Montado · clic para abrir".into()
    } else {
        "Clic para montar y abrir".into()
    }
}

pub fn system_cpu(m: &crate::pages::data::SysInfo) -> (String, String) {
    let pct = m.cpu_series.last().copied().unwrap_or(0.0);
    (format!("{pct:.0}%"), format!("{} núcleos", m.ncpu))
}

pub fn system_ram(m: &crate::pages::data::SysInfo) -> (String, String) {
    if m.mem_total == 0 {
        return ("—".into(), String::new());
    }
    let pct = 100.0 * m.mem_used as f64 / m.mem_total as f64;
    (
        format!("{pct:.0}%"),
        format!(
            "{} de {}",
            crate::services::sysmon::gb(m.mem_used),
            crate::services::sysmon::gb(m.mem_total)
        ),
    )
}

pub fn system_temp(m: &crate::pages::data::SysInfo) -> (String, String) {
    match m.temp_series.last() {
        Some(t) => (format!("{t:.0}°"), "CPU".into()),
        None => ("—".into(), "Sin sensor".into()),
    }
}

pub fn system_top_row(row: &(String, f64, u64)) -> (String, String, String) {
    (
        row.0.clone(),
        crate::services::sysmon::gb(row.2),
        format!("{:.0}%", row.1),
    )
}

pub fn download_header(n: usize) -> String {
    format!("EN CURSO · {n}")
}

pub fn download_active_sub(d: &DownloadRow) -> String {
    let size = crate::fmt::fmt_size(d.size);
    if d.speed > 0.0 {
        format!("{size} · {}/s", crate::fmt::fmt_size(d.speed as u64))
    } else {
        size
    }
}

pub fn download_stalled_sub(d: &DownloadRow, now: f64) -> String {
    format!(
        "{} · sin avanzar desde {}",
        crate::fmt::fmt_size(d.size),
        ago_long(d.mtime, now)
    )
}

pub fn download_recent_sub(d: &DownloadRow, now: f64) -> String {
    format!(
        "{} · {}",
        crate::fmt::fmt_size(d.size),
        ago_long(d.mtime, now)
    )
}

/// Parte de la seguridad S6: ejecutables y desconocidos solo se muestran en su carpeta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenAction {
    OpenFile(String),
    ShowFolder(String),
}

pub fn download_action(path: &str) -> OpenAction {
    let nombre = path.rsplit('/').next().unwrap_or(path);
    if crate::fmt::safe_to_open(nombre) {
        OpenAction::OpenFile(path.to_string())
    } else {
        OpenAction::ShowFolder(path.to_string())
    }
}

pub const TIMER_CHIPS: [&str; 10] = [
    "1 min", "3 min", "5 min", "10 min", "15 min", "25 min", "30 min", "45 min", "60 min", "90 min",
];

pub fn timer_text(left: Option<f64>) -> String {
    match left {
        Some(s) => crate::fmt::fmt_secs(s),
        None => "—".into(),
    }
}

pub fn timer_chips() -> [&'static str; 10] {
    TIMER_CHIPS
}

pub fn pomo_phase_text(phase: Phase, running: bool, active: bool) -> String {
    let base = phase.label();
    if active && !running {
        format!("{base} · en pausa")
    } else {
        base.to_string()
    }
}

pub fn pomo_time_text(left: f64) -> String {
    crate::fmt::fmt_secs(left)
}

pub fn pomo_config_labels() -> [&'static str; 4] {
    [
        "Enfoque (min)",
        "Descanso corto (min)",
        "Descanso largo (min)",
        "Descanso largo cada (sesiones)",
    ]
}

pub fn reminder_hint(txt: &str, at: Option<i64>, now: i64, h24: bool) -> String {
    if let Some(at) = at {
        return format!(
            "Te aviso {}",
            crate::services::reminders::when(at, now, h24)
        );
    }
    if txt.trim().is_empty() {
        REMINDER_HINT.into()
    } else {
        "Sin hora: elige una abajo o Enter para dentro de 30 min".into()
    }
}

pub fn reminder_empty_hint() -> String {
    "Primero escribe qué te recuerdo".into()
}

pub fn reminder_done_hint(text: &str, at: i64, now: i64, h24: bool) -> String {
    format!(
        "Listo: «{text}» {}",
        crate::services::reminders::when(at, now, h24)
    )
}

pub fn reminder_header(n: usize) -> String {
    format!("PENDIENTES · {n}")
}

pub fn reminder_sub(at: f64, now: f64, h24: bool) -> String {
    crate::services::reminders::when(at as i64, now as i64, h24)
}

/// `cop()` siempre trae dos decimales; el rango del gráfico no los usa.
fn cop_entero(v: f64) -> String {
    let s = crate::fmt::cop(v);
    if s.len() > 3 {
        s[..s.len() - 3].to_string()
    } else {
        s
    }
}

pub fn fx_big(trm: Option<f64>) -> String {
    trm.map(crate::fmt::cop).unwrap_or_else(|| "—".into())
}

pub fn fx_change(fx: &FxInfo) -> String {
    let (Some(trm), Some(prev)) = (fx.trm, fx.prev) else {
        return String::new();
    };
    if prev == 0.0 {
        return String::new();
    }
    let pct = (trm - prev) / prev * 100.0;
    crate::services::fx::change_text(Some(pct), Some(trm), Some(prev))
}

pub fn fx_day(day: &str) -> String {
    let partes: Vec<&str> = day.split('-').collect();
    if partes.len() != 3 {
        return format!("TRM vigente · {day}");
    }
    let Ok(mes) = partes[1].parse::<usize>() else {
        return format!("TRM vigente · {day}");
    };
    let Some(nombre) = MESES.get(mes.wrapping_sub(1)) else {
        return format!("TRM vigente · {day}");
    };
    format!("TRM vigente · {} de {}", partes[2], nombre)
}

pub fn fx_range(history: &[(String, f64)]) -> String {
    let vals: Vec<f64> = history.iter().map(|(_, v)| *v).collect();
    if vals.is_empty() {
        return "—".into();
    }
    let lo = vals.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    format!("mín {} · máx {}", cop_entero(lo), cop_entero(hi))
}

pub fn fx_source(fx: &FxInfo, now: f64) -> String {
    let mut s = format!("{} · actualizado {}", fx.source, ago_long(fx.updated, now));
    if fx.error.is_some() {
        s.push_str(" · sin conexión ahora");
    }
    s
}

pub fn fx_no_data(fx: &FxInfo) -> String {
    if fx.error.is_some() {
        "No se pudo consultar".into()
    } else {
        "Consultando…".into()
    }
}

pub fn fx_convert(texto: &str, trm: f64, desde_usd: bool) -> String {
    crate::services::fx::convert(texto, trm, desde_usd)
}

fn direccion_viento(dir: f64) -> String {
    crate::services::weather::wind_text(dir)
        .rsplit_once(' ')
        .map(|(_, d)| d.to_string())
        .unwrap_or_default()
}

fn viento(speed: f64, dir: Option<f64>) -> String {
    match dir {
        Some(d) => format!("{} km/h {}", speed.round() as i64, direccion_viento(d)),
        None => format!("{} km/h", speed.round() as i64),
    }
}

fn solar(valor: &str) -> String {
    if valor.is_empty() {
        "—".into()
    } else {
        valor.to_string()
    }
}

/// Los ocho mosaicos, en el orden de `pages/weather.py`.
pub fn weather_tiles(d: &WeatherData) -> Vec<(&'static str, String)> {
    let uv = d.uv_max.unwrap_or(0.0);
    let lluvia = crate::services::weather::rain_text(d.rain, d.rain_mm);
    let nubes = d
        .clouds
        .map(|c| format!("{c}%"))
        .unwrap_or_else(|| "—".into());
    vec![
        ("feels", format!("{:.0}°", d.feels)),
        ("humidity", format!("{}%", d.humidity)),
        ("wind", viento(d.wind, d.wind_dir)),
        ("clouds", nubes),
        ("rain", lluvia),
        (
            "uv",
            format!("{:.0} {}", uv, crate::services::weather::uv_text(uv)),
        ),
        ("sunrise", solar(&d.sunrise)),
        ("sunset", solar(&d.sunset)),
    ]
}

pub fn wind_tooltip(d: &WeatherData) -> String {
    let base = viento(d.wind, d.wind_dir);
    match d.gusts {
        Some(g) => format!("{base} · ráfagas de {:.0} km/h", g),
        None => base,
    }
}

pub fn weather_place(w: &WeatherInfo) -> String {
    w.place.clone().unwrap_or_else(|| w.city.clone())
}

pub fn weather_range(d: &WeatherData) -> String {
    format!("Máx {:.0}° · Mín {:.0}°", d.max, d.min)
}

pub fn weather_days_range(days: &[WeatherDay]) -> (f64, f64) {
    if days.is_empty() {
        return (0.0, 0.0);
    }
    let lo = days.iter().map(|d| d.min).fold(f64::INFINITY, f64::min);
    let hi = days.iter().map(|d| d.max).fold(f64::NEG_INFINITY, f64::max);
    (lo, hi)
}

pub fn weather_status(w: &WeatherInfo, h24: bool) -> String {
    if w.loading {
        return "Actualizando…".into();
    }
    if let Some(err) = &w.error {
        return err.clone();
    }
    match &w.data {
        Some(d) => format!(
            "Actualizado a las {} · Open-Meteo",
            crate::fmt::hm(d.updated, h24)
        ),
        None => String::new(),
    }
}

pub fn weather_hour_label(hour: &str) -> String {
    crate::services::weather::hour_label(hour)
}

pub fn weather_pop(pop: i32) -> String {
    crate::services::weather::pop_text(pop)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRow {
    pub key: String,
    pub icon: String,
    pub title: String,
    pub sub: String,
    pub page: String,
}

pub const FALLBACK_ICON: &str = "audio-x-generic-symbolic";

/// Filas en orden de prioridad; Bluetooth no trae `label` y toma el nombre del `tip`.
pub fn task_rows(acts: &[Activity]) -> Vec<TaskRow> {
    acts.iter()
        .map(|a| {
            let titulo = a
                .label
                .clone()
                .or_else(|| {
                    a.tip
                        .split(" · ")
                        .next()
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| a.key.clone());
            TaskRow {
                key: a.key.clone(),
                icon: a.icon.clone().unwrap_or_else(|| FALLBACK_ICON.into()),
                title: titulo,
                sub: a.tip.clone(),
                page: a.page.clone(),
            }
        })
        .collect()
}
