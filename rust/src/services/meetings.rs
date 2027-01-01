//! Tus eventos de hoy y mañana en Google Calendar, leídas con Claude (`claude_read`). Solo lectura.
//!
//! No se guardan invitados ni descripciones: de ahí solo se saca si vas y el enlace para entrar.

use super::agents::iso_ts;
use super::claude_read::{self as reader, text, Source};
use super::daytasks::{day, midnight};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// La única herramienta permitida.
pub const TOOL: &str = "mcp__claude_ai_Google_Calendar__list_events";

/// La burbuja sale desde estos segundos antes de empezar…
pub const BEFORE: f64 = 900.0;
/// …hasta estos después.
const AFTER: f64 = 300.0;
/// La tarjeta sale con esta antelación.
const NOTICE: f64 = 120.0;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meeting {
    pub id: String,
    pub title: String,
    /// Segundos epoch.
    pub start: i64,
    pub end: i64,
    #[serde(default)]
    pub all_day: bool,
    /// Para entrar; solo Meet, Teams o Zoom.
    pub url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meetings {
    /// Los de todo el día primero; después, por hora de inicio.
    pub items: Vec<Meeting>,
}

pub type Feed = reader::Feed<Meetings>;

impl Source for Meetings {
    const TOOL: &'static str = TOOL;
    const NAME: &'static str = "Google Calendar";
    const FILE: &'static str = "meetings.json";
    const EVERY: f64 = 1800.0;

    fn prompt() -> String {
        let today = midnight(super::runtime::epoch()) as f64;
        // mediodía de pasado mañana: un cambio de hora no salta de día
        let (from, to) = (day(today), day(today + 2.5 * 86_400.0));
        format!(
            "Call the Google Calendar list events tool exactly once with startTime \"{from}T00:00:00\", \
endTime \"{to}T00:00:00\", orderBy \"startTime\", pageSize 50, eventType [\"DEFAULT\", \"FROM_GMAIL\", \"FOCUS_TIME\", \
\"OUT_OF_OFFICE\", \"WORKING_LOCATION\", \"BIRTHDAY\"]. Then reply only: ok"
        )
    }

    fn read(data: &Value) -> Option<Self> {
        // sin eventos, Google omite la lista: el resto de la respuesta dice que es válida
        let events = match data.get("events") {
            Some(e) => e.as_array()?.as_slice(),
            None if data["timeZone"].is_string() => &[],
            None => return None,
        };
        let mut items: Vec<_> = events.iter().filter_map(meeting).collect();
        items.sort_by_key(|m| (!m.all_day, m.start));
        Some(Self { items })
    }
}

/// Medianoche local de una fecha AAAA-MM-DD.
fn date(v: &Value) -> Option<f64> {
    let local = gtk::glib::TimeZone::local();
    let d = gtk::glib::DateTime::from_iso8601(&format!("{}T00:00:00", v.as_str()?), Some(&local)).ok()?;
    Some(d.to_unix() as f64)
}

fn meeting(v: &Value) -> Option<Meeting> {
    // los de todo el día traen `date` en lugar de `dateTime`
    let all_day = v["start"]["date"].is_string();
    let at = |v: &Value| if all_day { date(&v["date"]) } else { iso_ts(&v["dateTime"]) };
    let (start, end) = (at(&v["start"])?, at(&v["end"])?);
    let declined = v["attendees"].as_array().into_iter().flatten().any(|a| a["self"] == true && a["responseStatus"] == "declined");
    if v["status"] == "cancelled" || declined {
        return None;
    }
    let places = [&v["conferenceData"]["videoEntryPoint"]["uri"], &v["conferenceUrl"], &v["location"], &v["description"]];
    let title = Some(text(v, "summary")).filter(|t| !t.is_empty());
    Some(Meeting {
        id: text(v, "id"),
        title: title.unwrap_or_else(|| "Evento".into()),
        start: start as i64,
        end: end as i64,
        all_day,
        url: places.into_iter().filter_map(Value::as_str).find_map(join_url),
    })
}

/// El primer enlace de videollamada conocido que haya en un texto.
fn join_url(text: &str) -> Option<String> {
    let text = text.replace("&amp;", "&");
    let ends = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | ')' | '\\');
    let found = text.split(ends).filter(|u| u.len() <= 2000).find(|u| {
        let Some((host, path)) = u.strip_prefix("https://").and_then(|r| r.split_once('/')) else { return false };
        let starts = |p: &[&str]| p.iter().any(|p| path.starts_with(p));
        match host {
            "meet.google.com" => !path.is_empty(),
            "teams.microsoft.com" | "teams.live.com" => starts(&["l/meetup-join/", "meet/"]),
            _ => (host == "zoom.us" || host.ends_with(".zoom.us")) && starts(&["j/", "my/", "w/", "s/"]),
        }
    });
    found.map(String::from)
}

fn in_window(m: &Meeting, now: f64, before: f64) -> bool {
    let left = m.start as f64 - now;
    !m.all_day && left <= before && left > -AFTER
}

impl Meeting {
    pub fn kind(&self) -> &'static str {
        if self.url.is_some() { "Reunión" } else { "Evento" }
    }

    /// Lo que dura dentro del día de hoy.
    pub fn secs_today(&self, now: f64) -> f64 {
        (self.end - self.start.max(midnight(now))) as f64
    }
}

impl Meetings {
    /// Lo de hoy, aunque empezara antes o ya terminara.
    pub fn today(&self, now: f64) -> impl Iterator<Item = &Meeting> {
        let today = day(now); // AAAA-MM-DD se compara como texto
        self.items.iter().filter(move |m| m.end > midnight(now) && day(m.start as f64) <= today)
    }

    /// La que está por empezar o acaba de hacerlo.
    pub fn near(&self, now: f64) -> Option<&Meeting> {
        self.items.iter().find(|m| in_window(m, now, BEFORE))
    }

    /// Las que toca anunciar ahora. `told` recuerda las ya dichas; si una cambia de hora, se dice otra vez.
    pub fn due(&self, now: f64, told: &mut Vec<(String, i64)>) -> Vec<Meeting> {
        told.retain(|(_, start)| now - (*start as f64) < 86_400.0);
        let mut out = Vec::new();
        for m in self.items.iter().filter(|m| in_window(m, now, NOTICE)) {
            let key = (m.id.clone(), m.start);
            if !told.contains(&key) {
                told.push(key);
                out.push(m.clone());
            }
        }
        out
    }
}

/// Las videollamadas que acaban de terminar y aún no se han dicho.
pub fn ended(items: &[Meeting], now: f64, told: &mut Vec<(String, i64)>) -> Vec<Meeting> {
    told.retain(|(_, end)| now - (*end as f64) < 86_400.0);
    let over = |m: &&Meeting| m.url.is_some() && !m.all_day && (0.0..AFTER).contains(&(now - m.end as f64));
    let mut out = Vec::new();
    for m in items.iter().filter(over) {
        let key = (m.id.clone(), m.end);
        if !told.contains(&key) {
            told.push(key);
            out.push(m.clone());
        }
    }
    out
}

/// «en 12 min», «empieza ahora», «empezó hace 2 min».
pub fn when(start: i64, now: f64) -> String {
    let left = start as f64 - now;
    if left > 0.0 {
        format!("en {} min", (left / 60.0).ceil())
    } else if left > -60.0 {
        "empieza ahora".into()
    } else {
        format!("empezó hace {} min", (-left / 60.0).floor())
    }
}
