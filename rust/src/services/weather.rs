//! Clima de Open-Meteo: mapas WMO y formatos de la página, sin GTK ni red.

/// Código WMO → (descripción, icono), tal como `WMO` en `services/weather.py`.
fn wmo(code: i32) -> (&'static str, &'static str) {
    match code {
        0 => ("Despejado", "clear"),
        1 => ("Mayormente despejado", "clear"),
        2 => ("Parcialmente nublado", "few-clouds"),
        3 => ("Nublado", "overcast"),
        45 | 48 => ("Niebla", "fog"),
        51 => ("Llovizna ligera", "showers-scattered"),
        53 => ("Llovizna", "showers-scattered"),
        55 => ("Llovizna intensa", "showers"),
        56 | 57 => ("Llovizna helada", "showers"),
        61 => ("Lluvia ligera", "showers-scattered"),
        63 => ("Lluvia", "showers"),
        65 => ("Lluvia fuerte", "showers"),
        66 | 67 => ("Lluvia helada", "showers"),
        71 => ("Nieve ligera", "snow"),
        73 => ("Nieve", "snow"),
        75 => ("Nieve intensa", "snow"),
        77 => ("Granizo", "snow"),
        80 => ("Chubascos", "showers-scattered"),
        81 => ("Chubascos", "showers"),
        82 => ("Chubascos fuertes", "showers"),
        85 | 86 => ("Chubascos de nieve", "snow"),
        95 => ("Tormenta", "storm"),
        96 | 99 => ("Tormenta con granizo", "storm"),
        _ => ("", "overcast"),
    }
}

fn wmo_kind(code: i32) -> &'static str {
    match code {
        0 | 1 => "clear",
        2 => "partly",
        3 => "cloudy",
        45 | 48 => "fog",
        51 | 53 | 55 | 56 | 57 => "drizzle",
        61 | 63 | 66 | 80 | 81 => "rain",
        65 | 67 | 82 => "heavy-rain",
        71 | 73 | 75 | 77 | 85 | 86 => "snow",
        95 | 96 | 99 => "storm",
        _ => "cloudy",
    }
}

pub fn is_rainy(kind: &str) -> bool {
    matches!(kind, "drizzle" | "rain" | "heavy-rain" | "storm")
}

pub fn weather_kind(code: i32, day: bool) -> String {
    let k = wmo_kind(code);
    if !day && matches!(k, "clear" | "partly") {
        format!("{k}-night")
    } else {
        k.to_string()
    }
}

pub fn weather_icon(code: i32, day: bool) -> String {
    let mut kind = wmo(code).1;
    if !day && matches!(kind, "clear" | "few-clouds") {
        kind = match kind {
            "clear" => "clear-night",
            _ => "few-clouds-night",
        };
    }
    format!("weather-{kind}-symbolic")
}

pub fn weather_desc(code: i32) -> &'static str {
    let d = wmo(code).0;
    if d.is_empty() {
        "Nublado"
    } else {
        d
    }
}

pub fn uv_text(uv: f64) -> &'static str {
    if uv < 3.0 {
        "Bajo"
    } else if uv < 6.0 {
        "Moderado"
    } else if uv < 8.0 {
        "Alto"
    } else if uv < 11.0 {
        "Muy alto"
    } else {
        "Extremo"
    }
}

pub fn wind_text(dir: f64) -> String {
    const DIRS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SO", "O", "NO"];
    let d = DIRS[((dir / 45.0).round() as usize) % 8];
    format!("{dir:.0} km/h {d}")
}

pub fn rain_text(rain: Option<i32>, mm: Option<f64>) -> String {
    let mut s = rain.map(|r| format!("{r}%")).unwrap_or_else(|| "—".into());
    if let Some(mm) = mm {
        if mm > 0.0 {
            s.push_str(&format!(" · {mm:.1} mm"));
        }
    }
    s
}

/// `Actualizando…` gana sobre cualquier error, como en `pages/weather.py`.
pub fn status_text(loading: bool, error: Option<&str>) -> String {
    if loading {
        "Actualizando…".into()
    } else {
        error.unwrap_or("").into()
    }
}

pub fn hour_label(hour: &str) -> String {
    let parte = hour.split_once('T').map(|(_, b)| b).unwrap_or(hour);
    format!("{} h", parte.get(..2).unwrap_or(parte))
}

pub fn pop_text(pop: i32) -> String {
    if pop >= 20 {
        format!("{pop}%")
    } else {
        " ".into()
    }
}

/// Día de la semana de «AAAA-MM-DD» (0 = lunes), sin depender de la zona horaria.
fn weekday(date: &str) -> Option<usize> {
    let mut p = date.split('-').map(|x| x.parse::<i64>().ok());
    let (y, m, d) = (p.next()??, p.next()??, p.next()??);
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    let dom = (y + y / 4 - y / 100 + y / 400 + t[(m as usize).checked_sub(1)?.min(11)] + d) % 7; // 0 = domingo
    Some(((dom + 6) % 7) as usize)
}

/// Respuesta de Open-Meteo → datos de la página, como `_done` en `services/weather.py`.
pub fn parse(v: &serde_json::Value, updated: f64) -> Option<crate::pages::data::WeatherData> {
    use crate::pages::data::{WeatherData, WeatherDay, WeatherHour};
    let (cur, daily, hourly) = (v.get("current")?, v.get("daily")?, v.get("hourly")?);
    let f = |o: &serde_json::Value, k: &str| o.get(k).and_then(|x| x.as_f64());
    let at = |o: &serde_json::Value, k: &str, i: usize| o.get(k)?.get(i).cloned();
    let num = |o: &serde_json::Value, k: &str, i: usize| at(o, k, i).and_then(|x| x.as_f64());
    let text = |o: &serde_json::Value, k: &str, i: usize| at(o, k, i).and_then(|x| x.as_str().map(String::from));
    let now_h: String = cur.get("time")?.as_str()?.chars().take(13).collect();
    let times = hourly.get("time")?.as_array()?;
    let idx = times
        .iter()
        .position(|t| t.as_str().is_some_and(|t| t.get(..13).unwrap_or(t) > now_h.as_str()))
        .unwrap_or(0);
    let hours = (idx..times.len().min(idx + 24))
        .map(|i| {
            let code = num(hourly, "weather_code", i).unwrap_or(0.0) as i32;
            WeatherHour {
                hour: text(hourly, "time", i).and_then(|t| t.get(11..16).map(String::from)).unwrap_or_default(),
                temp: num(hourly, "temperature_2m", i).unwrap_or(0.0),
                pop: num(hourly, "precipitation_probability", i).unwrap_or(0.0) as i32,
                kind: weather_kind(code, num(hourly, "is_day", i) != Some(0.0)),
            }
        })
        .collect();
    const NAMES: [&str; 7] = ["Lun", "Mar", "Mié", "Jue", "Vie", "Sáb", "Dom"];
    let days = daily
        .get("time")?
        .as_array()?
        .iter()
        .enumerate()
        .map(|(i, d)| WeatherDay {
            name: match i {
                0 => "Hoy".into(),
                1 => "Mañana".into(),
                _ => d.as_str().and_then(weekday).map(|w| NAMES[w].into()).unwrap_or_default(),
            },
            min: num(daily, "temperature_2m_min", i).unwrap_or(0.0),
            max: num(daily, "temperature_2m_max", i).unwrap_or(0.0),
            pop: num(daily, "precipitation_probability_max", i).unwrap_or(0.0) as i32,
            kind: weather_kind(num(daily, "weather_code", i).unwrap_or(0.0) as i32, true),
        })
        .collect();
    let code = f(cur, "weather_code")? as i32;
    let hm = |k: &str| text(daily, k, 0).and_then(|t| t.get(11..16).map(String::from)).unwrap_or_else(|| "—".into());
    Some(WeatherData {
        temp: f(cur, "temperature_2m")?,
        desc: weather_desc(code).into(),
        kind: weather_kind(code, f(cur, "is_day") != Some(0.0)),
        max: num(daily, "temperature_2m_max", 0).unwrap_or(0.0),
        min: num(daily, "temperature_2m_min", 0).unwrap_or(0.0),
        feels: f(cur, "apparent_temperature").unwrap_or(0.0),
        humidity: f(cur, "relative_humidity_2m").unwrap_or(0.0) as i32,
        wind: f(cur, "wind_speed_10m").unwrap_or(0.0),
        wind_dir: f(cur, "wind_direction_10m"),
        gusts: f(cur, "wind_gusts_10m"),
        clouds: f(cur, "cloud_cover").map(|x| x as i32),
        rain: num(daily, "precipitation_probability_max", 0).map(|x| x as i32),
        rain_mm: num(daily, "precipitation_sum", 0),
        uv_max: num(daily, "uv_index_max", 0),
        sunrise: hm("sunrise"),
        sunset: hm("sunset"),
        hours,
        days,
        updated,
    })
}
