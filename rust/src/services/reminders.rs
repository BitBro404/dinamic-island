//! Recordatorios en español: el parser de `services/reminders.py`, sin GTK ni disco.

use crate::fmt::hm;
use gtk::glib::DateTime;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const REMINDERS_FILE: &str = "reminders.json";

fn ahora_epoch() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reminder {
    pub id: String,
    pub text: String,
    pub at: f64,
}

/// Persistencia compatible con `reminders.json`, con permisos estrictos (0600/0700).
pub struct Store {
    pub items: Vec<Reminder>,
    path: PathBuf,
}

impl Store {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join(REMINDERS_FILE);
        let mut items: Vec<Reminder> = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<Reminder>>(&s).ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|r| !r.text.is_empty() && r.at != 0.0)
            .collect();
        items.sort_by(|a, b| a.at.total_cmp(&b.at));
        Self { items, path }
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
        let tmp = self.path.with_extension("json.tmp");
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        f.set_permissions(fs::Permissions::from_mode(0o600))?;
        serde_json::to_writer(&mut f, &self.items)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        fs::rename(tmp, &self.path)
    }

    pub fn add(&mut self, texto: &str, at: Option<f64>) -> Option<Reminder> {
        let now = ahora_epoch();
        let (limpio, parsed) = parse(texto, now as i64);
        let at = at.unwrap_or_else(|| parsed.map(|s| s as f64).unwrap_or(now + 30.0 * 60.0));
        let texto = if limpio.is_empty() {
            texto.trim()
        } else {
            &limpio
        };
        if texto.is_empty() {
            return None;
        }
        let r = Reminder {
            id: format!("{now:.6}"),
            text: texto.chars().take(200).collect(),
            at,
        };
        self.items.push(r.clone());
        self.items.sort_by(|a, b| a.at.total_cmp(&b.at));
        let _ = self.save();
        Some(r)
    }

    pub fn remove(&mut self, id: &str) {
        self.items.retain(|r| r.id != id);
        let _ = self.save();
    }

    pub fn snooze(&mut self, id: &str, minutos: f64) {
        if let Some(r) = self.items.iter().find(|r| r.id == id).cloned() {
            let texto = r.text.clone();
            self.add(&texto, Some(ahora_epoch() + minutos * 60.0));
        }
    }

    /// Devuelve los vencidos y los quita de la lista (el aviso marca `late` si pasaron 90 s).
    pub fn tick(&mut self, now: f64) -> Vec<(Reminder, bool)> {
        let due: Vec<_> = self
            .items
            .iter()
            .filter(|r| r.at <= now)
            .map(|r| (r.clone(), now - r.at > 90.0))
            .collect();
        if !due.is_empty() {
            self.items.retain(|r| r.at > now);
            let _ = self.save();
        }
        due
    }
}

const UNITS: &[(&str, i64)] = &[
    ("segundos", 1),
    ("segundo", 1),
    ("mins", 60),
    ("minutos", 60),
    ("minuto", 60),
    ("horas", 3600),
    ("hora", 3600),
    ("hrs", 3600),
    ("hr", 3600),
    ("min", 60),
    ("seg", 1),
    ("h", 3600),
    ("m", 60),
    ("s", 1),
];
const DIAS: [&str; 7] = [
    "lunes",
    "martes",
    "miércoles",
    "jueves",
    "viernes",
    "sábado",
    "domingo",
];

fn es_palabra(c: Option<char>) -> bool {
    c.is_some_and(|ch| ch.is_alphanumeric() || ch == '_')
}

/// Rangos en bytes donde empieza `palabra`, sin distinguir mayúsculas ASCII.
fn buscar_todas<'a>(
    texto: &'a str,
    palabra: &'a str,
) -> impl Iterator<Item = (usize, usize)> + 'a {
    texto
        .char_indices()
        .map(move |(a, _)| (a, a + palabra.len()))
        .filter(move |&(a, b)| {
            texto
                .get(a..b)
                .is_some_and(|t| t.eq_ignore_ascii_case(palabra))
                && !es_palabra(texto[..a].chars().next_back())
        })
}

fn buscar(texto: &str, palabra: &str) -> Option<(usize, usize)> {
    buscar_todas(texto, palabra).next()
}

/// Sustituye un rango por un espacio, como hacía `t[:m.start()] + t[m.end():]`.
fn partir(texto: &str, span: (usize, usize)) -> String {
    format!("{} {}", &texto[..span.0], &texto[span.1..])
}

fn limpiar(texto: &str) -> String {
    let mut out = String::new();
    let mut espacio = false;
    for c in texto.chars() {
        if c.is_whitespace() {
            espacio = true;
        } else {
            if espacio && !out.is_empty() {
                out.push(' ');
            }
            espacio = false;
            out.push(c);
        }
    }
    out.trim_matches(|c: char| matches!(c, ' ' | ',' | '.' | '-' | '·'))
        .to_string()
}

/// Tras `en|a las|…` el original admite varios espacios; devuelve el inicio del siguiente token.
fn tras_prefijo<'a>(
    texto: &'a str,
    prefijo: &'a str,
) -> impl Iterator<Item = (usize, usize)> + 'a {
    buscar_todas(texto, prefijo).filter_map(move |(a, b)| {
        let resto = &texto[b..];
        let token = resto.trim_start();
        (token.len() < resto.len()).then(|| (a, b + resto.len() - token.len()))
    })
}

/// Todas las apariciones de `en|dentro de`: «cita en casa en 20 min» tiene dos.
fn tras_en(texto: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    tras_prefijo(texto, "dentro de").chain(tras_prefijo(texto, "en"))
}

/// `en|dentro de media hora`: se intenta antes que cualquier otro formato.
fn media_hora(texto: &str) -> Option<(usize, usize)> {
    for (a, inicio) in tras_en(texto) {
        let Some(resto) = texto.get(inicio..) else {
            continue;
        };
        let Some(after) = resto.strip_prefix("media") else {
            continue;
        };
        let despues = after.trim_start();
        let inicio2 = inicio + 5 + (after.len() - despues.len());
        let Some(final_word) = despues.strip_prefix("hora") else {
            continue;
        };
        if es_palabra(final_word.chars().next()) {
            continue;
        }
        return Some((a, inicio2 + 4));
    }
    None
}

/// `en|dentro de <n|un|una|media> <unidad>` → `(rango, segundos)`.
fn cantidad(texto: &str) -> Option<((usize, usize), i64)> {
    for (a, inicio) in tras_en(texto) {
        let Some(recortado) = texto.get(inicio..) else {
            continue;
        };
        let lower = recortado.to_lowercase();
        let (consumido, n) = if let Some(fin) = lower
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
            .map(char::len_utf8)
            .sum::<usize>()
            .checked_nonzero()
        {
            let Ok(n) = lower[..fin].replace(',', ".").parse::<f64>() else {
                continue;
            };
            (fin, n)
        } else if lower.starts_with("media") && !es_palabra(lower[5..].chars().next()) {
            (5, 0.5)
        } else if lower.starts_with("una") && !es_palabra(lower[3..].chars().next()) {
            (3, 1.0)
        } else if lower.starts_with("un") && !es_palabra(lower[2..].chars().next()) {
            (2, 1.0)
        } else {
            continue;
        };
        let despues = recortado[consumido..].trim_start();
        let inicio2 = inicio + consumido + (recortado[consumido..].len() - despues.len());
        let low = despues.to_lowercase();
        let Some((unit, mult)) = UNITS
            .iter()
            .find(|(u, _)| low.starts_with(*u) && !es_palabra(low[u.len()..].chars().next()))
        else {
            continue;
        };
        return Some(((a, inicio2 + unit.len()), (n * *mult as f64).round() as i64));
    }
    None
}

trait NonZeroLen {
    fn checked_nonzero(self) -> Option<usize>;
}

impl NonZeroLen for usize {
    fn checked_nonzero(self) -> Option<usize> {
        (self > 0).then_some(self)
    }
}

fn partes_locales(ts: i64) -> (i32, i32, i32, i32, i32) {
    DateTime::from_unix_local(ts)
        .map(|d| (d.year(), d.month(), d.day_of_month(), d.hour(), d.minute()))
        .unwrap_or((1970, 1, 1, 0, 0))
}

fn medianoche(ts: i64) -> i64 {
    let (_, _, _, h, m) = partes_locales(ts);
    DateTime::from_unix_local(ts)
        .map(|d| d.to_unix() - (h as i64 * 3600 + m as i64 * 60 + d.second() as i64))
        .unwrap_or(ts)
}

fn mas_dias(ts: i64, dias: i32) -> i64 {
    DateTime::from_unix_local(ts)
        .and_then(|d| d.add_days(dias))
        .map(|d| d.to_unix())
        .unwrap_or(ts + dias as i64 * 86400)
}

/// `(a las|a la|@) H[:.h]MM (am|pm)` con la misma lógica de «a las 3» que el original.
fn hora_cerca(texto: &str, now: i64, dias: i32) -> Option<((usize, usize), i64)> {
    tras_prefijo(texto, "a las")
        .chain(tras_prefijo(texto, "a la"))
        .chain(buscar_todas(texto, "@"))
        .find_map(|span| hora_en(texto, span, now, dias))
}

fn hora_en(
    texto: &str,
    (a, b): (usize, usize),
    now: i64,
    dias: i32,
) -> Option<((usize, usize), i64)> {
    let resto = texto.get(b..)?;
    let bytes = resto.as_bytes();
    let mut i = 0;
    while i < 2 && i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    let mut hh: i32 = resto[..i].parse().ok()?;
    let mut mm = 0;
    let mut fin = i;
    if let Some(&sep) = bytes.get(i) {
        if matches!(sep, b':' | b'.' | b'h')
            && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
            && bytes.get(i + 2).is_some_and(u8::is_ascii_digit)
        {
            mm = resto[i + 1..i + 3].parse().ok()?;
            fin = i + 3;
        }
    }
    let tail = resto[fin..].trim_start();
    let inicio_tail = fin + (resto[fin..].len() - tail.len());
    let low = tail.to_lowercase();
    let mut ampm = "";
    for token in ["p.m.", "p. m.", "a.m.", "a. m.", "pm", "am"] {
        if low.starts_with(token) {
            ampm = if token.starts_with('p') { "pm" } else { "am" };
            fin = inicio_tail + token.len();
            break;
        }
    }
    if ampm == "pm" && hh < 12 {
        hh += 12;
    } else if ampm == "am" && hh == 12 {
        hh = 0;
    }
    if hh >= 24 || mm >= 60 {
        return None;
    }
    let base = medianoche(now) + hh as i64 * 3600 + mm as i64 * 60;
    let at = if dias > 0 {
        mas_dias(base, dias)
    } else if base <= now {
        if ampm.is_empty() && (1..=6).contains(&hh) && base + 12 * 3600 > now {
            base + 12 * 3600
        } else {
            mas_dias(base, 1)
        }
    } else {
        base
    };
    Some(((a, b + fin), at))
}

/// `(texto limpio, epoch o None)`; `now` se inyecta para pruebas deterministas.
pub fn parse(texto: &str, now: i64) -> (String, Option<i64>) {
    let mut t = texto.trim().to_string();
    let mut at = None;
    if let Some(span) = media_hora(&t) {
        at = Some(now + 1800);
        t = partir(&t, span);
    }
    if at.is_none() {
        if let Some((span, secs)) = cantidad(&t) {
            at = Some(now + secs);
            t = partir(&t, span);
        }
    }
    let low = t.to_lowercase();
    let (palabra, dias) = if buscar(&low, "pasado mañana").is_some() {
        ("pasado mañana", 2)
    } else if buscar(&low, "mañana").is_some() {
        ("mañana", 1)
    } else {
        ("", 0)
    };
    let mut span_hora = None;
    if at.is_none() {
        if let Some((span, ts)) = hora_cerca(&t, now, dias) {
            at = Some(ts);
            span_hora = Some(span);
        }
    }
    if dias > 0 && at.is_none() {
        at = Some(mas_dias(medianoche(now), dias) + 9 * 3600);
    }
    if let Some(span) = span_hora {
        t = partir(&t, span);
    }
    if dias > 0 {
        let low = t.to_lowercase();
        if let Some(span) = buscar(&low, palabra) {
            t = partir(&t, span);
        }
    }
    (limpiar(&t), at)
}

/// Texto del recordatorio: `now` y `h24` inyectados, como exige T7.
pub fn when(ts: i64, now: i64, h24: bool) -> String {
    let d = ts - now;
    let hora = hm(ts as f64, h24);
    if d < 60 {
        return format!("ahora · {hora}");
    }
    if d < 3600 {
        let min = d / 60 + if d % 60 != 0 { 1 } else { 0 };
        return format!("en {min} min · {hora}");
    }
    let dias = (medianoche(ts) - medianoche(now)) as f64 / 86400.0;
    if dias.round() == 0.0 {
        let h = d / 3600;
        let m = d % 3600 / 60;
        return if m == 0 {
            format!("en {h} h · {hora}")
        } else {
            format!("en {h} h {m:02} min · {hora}")
        };
    }
    if dias.round() == 1.0 {
        return format!("mañana · {hora}");
    }
    let dt = DateTime::from_unix_local(ts);
    let (dia, wd) = dt
        .as_ref()
        .map(|d| (d.day_of_month(), d.day_of_week().clamp(1, 7) as usize - 1))
        .unwrap_or((1, 0));
    format!("{} {dia} · {hora}", DIAS[wd].get(..3).unwrap_or(DIAS[wd]))
}
