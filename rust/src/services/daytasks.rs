//! «Mi día»: la tarea en la que trabajas, su tiempo por día y el resumen para copiar.
//!
//! El reloj se inyecta: el tiempo sale de los tics, así que suspender el equipo no cuenta.

use crate::dev::github::Pr;
use crate::dev::gitwatch::DayCommit;
use crate::identity::private::{private_dir, write_private};
use gtk::glib::DateTime;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const TASKS_FILE: &str = "tasks.json";
/// Un salto mayor entre tics es una suspensión o un cambio de hora, no trabajo.
const MAX_GAP: f64 = 5.0;
const SAVE_EVERY: f64 = 60.0;
/// Origen de las reuniones registradas.
const MEETING: &str = "meeting:";
const KEEP_DONE: f64 = 30.0 * 86_400.0;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub branch: String,
    /// De dónde viene: «clickup:<id>». Sin él, la escribiste tú.
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub done_at: Option<f64>,
    /// Fecha local «AAAA-MM-DD» → segundos.
    #[serde(default)]
    pub days: BTreeMap<String, f64>,
}

impl Task {
    pub fn secs_on(&self, day: &str) -> f64 {
        self.days.get(day).copied().unwrap_or(0.0)
    }

    pub fn is_meeting(&self) -> bool {
        self.source.as_deref().is_some_and(|s| s.starts_with(MEETING))
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    current: Option<String>,
    tasks: Vec<Task>,
}

pub struct DayTasks {
    pub items: Vec<Task>,
    current: Option<String>,
    running: bool,
    locked: bool,
    /// La tarea que se pausó al entrar a una reunión.
    held: Option<String>,
    last: Option<f64>,
    saved: f64,
    path: PathBuf,
}

/// Fecha local de una hora epoch.
pub fn day(now: f64) -> String {
    DateTime::from_unix_local(now as i64)
        .and_then(|d| d.format("%Y-%m-%d"))
        .map(|s| s.to_string())
        .unwrap_or_default()
}

/// Medianoche local del día de `now`.
pub fn midnight(now: f64) -> i64 {
    DateTime::from_unix_local(now as i64)
        .and_then(|d| DateTime::from_local(d.year(), d.month(), d.day_of_month(), 0, 0, 0.0))
        .map_or(now as i64, |d| d.to_unix())
}

impl DayTasks {
    /// La tarea actual vuelve en pausa: con la isla cerrada no se sabe si seguías en ella.
    pub fn load(dir: &Path) -> Self {
        let path = dir.join(TASKS_FILE);
        let saved = match std::fs::read(&path) {
            Ok(body) => serde_json::from_slice(&body).unwrap_or_else(|e| {
                eprintln!("mi día: {TASKS_FILE} dañado, se aparta: {e}");
                let _ = std::fs::rename(&path, path.with_extension("json.bad"));
                Saved::default()
            }),
            Err(_) => Saved::default(),
        };
        Self { items: saved.tasks, current: saved.current, running: false, locked: false, held: None, last: None, saved: 0.0, path }
    }

    fn save(&mut self, now: f64) {
        self.saved = now;
        self.items.retain(|t| t.done_at.is_none_or(|at| now - at < KEEP_DONE));
        let data = Saved { current: self.current.clone(), tasks: self.items.clone() };
        let r = self.path.parent().map_or(Ok(()), private_dir).and_then(|()| {
            let body = serde_json::to_vec(&data).map_err(std::io::Error::other)?;
            write_private(&self.path, &body)
        });
        if let Err(e) = r {
            eprintln!("mi día: no se pudo guardar: {e}");
        }
    }

    pub fn running(&self) -> bool {
        self.running
    }

    pub fn current(&self) -> Option<&Task> {
        let id = self.current.as_ref()?;
        self.items.iter().find(|t| &t.id == id)
    }

    /// `context` = (proyecto, rama). Lo que estuviera en marcha queda en pausa.
    pub fn start(&mut self, text: &str, context: Option<(String, String)>, now: f64) -> bool {
        let text: String = text.trim().chars().take(200).collect();
        if text.is_empty() {
            return false;
        }
        let (project, branch) = context.unwrap_or_default();
        let id = format!("{now:.6}");
        self.items.push(Task { id: id.clone(), text, project, branch, ..Default::default() });
        self.resume(&id, now);
        true
    }

    /// Empieza una tarea de otro servicio o sigue con la que ya se enlazó, sin duplicarla.
    pub fn start_from(&mut self, source: &str, url: Option<String>, text: &str, context: Option<(String, String)>, now: f64) -> bool {
        if let Some(id) = self.items.iter().find(|t| t.source.as_deref() == Some(source)).map(|t| t.id.clone()) {
            self.resume(&id, now);
            return true;
        }
        if !self.start(text, context, now) {
            return false;
        }
        if let Some(t) = self.items.last_mut() {
            (t.source, t.url) = (Some(source.into()), url);
        }
        self.save(now);
        true
    }

    /// Anota una reunión de hoy ya terminada. `event` es el del calendario, que solo se registra una vez.
    pub fn log_meeting(&mut self, event: Option<&str>, text: &str, secs: f64, now: f64) -> bool {
        if event.is_some_and(|e| self.logged(e)) || secs <= 0.0 {
            return false;
        }
        // el número evita repetir el id si se registran dos en el mismo instante
        let id = format!("m{now:.6}-{}", self.items.len());
        let source = Some(format!("{MEETING}{}", event.unwrap_or_default()));
        let days = BTreeMap::from([(day(now), secs)]);
        let text = text.chars().take(200).collect();
        self.items.push(Task { id, text, source, done_at: Some(now), days, ..Default::default() });
        self.save(now);
        true
    }

    pub fn logged(&self, event: &str) -> bool {
        self.items.iter().any(|t| t.source.as_deref().and_then(|s| s.strip_prefix(MEETING)) == Some(event))
    }

    /// Corrige lo que duró hoy una reunión registrada: entre un minuto y un día.
    pub fn adjust(&mut self, id: &str, secs: f64, now: f64) {
        if let Some(t) = self.items.iter_mut().find(|t| t.id == id && t.is_meeting()) {
            let d = t.days.entry(day(now)).or_default();
            *d = (*d + secs).clamp(60.0, 86_400.0);
            self.save(now);
        }
    }

    /// Segundos de hoy: (tareas, reuniones).
    pub fn totals(&self, now: f64) -> (f64, f64) {
        totals(&self.items, &day(now))
    }

    pub fn locked(&self) -> bool {
        self.locked
    }

    pub fn resume(&mut self, id: &str, now: f64) {
        if let Some(t) = self.items.iter_mut().find(|t| t.id == id) {
            t.done_at = None;
            self.current = Some(id.into());
            self.running = true;
            self.held = None;
            self.save(now);
        }
    }

    /// Pausa por entrar a una reunión: recuerda con qué tarea se estaba.
    pub fn hold(&mut self, now: f64) {
        if self.running {
            self.pause(now);
            self.held = self.current.clone();
        }
    }

    /// La tarea a la que volver tras la reunión; ninguna si entre tanto se tocó otra.
    pub fn held(&self) -> Option<&Task> {
        self.current().filter(|t| !self.running && Some(&t.id) == self.held.as_ref())
    }

    pub fn pause(&mut self, now: f64) {
        if self.running {
            self.running = false;
            self.save(now);
        }
    }

    pub fn finish(&mut self, now: f64) {
        self.running = false;
        if let Some(id) = self.current.take() {
            if let Some(t) = self.items.iter_mut().find(|t| t.id == id) {
                t.done_at = Some(now);
            }
            self.save(now);
        }
    }

    pub fn remove(&mut self, id: &str, now: f64) {
        self.items.retain(|t| t.id != id);
        if self.current.as_deref() == Some(id) {
            self.current = None;
            self.running = false;
        }
        self.save(now);
    }

    pub fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    pub fn tick(&mut self, now: f64) {
        let gap = self.last.replace(now).map_or(0.0, |t| now - t);
        if !self.running || self.locked || gap <= 0.0 || gap > MAX_GAP {
            return;
        }
        let current = self.current.clone();
        if let Some(t) = self.items.iter_mut().find(|t| Some(&t.id) == current.as_ref()) {
            *t.days.entry(day(now)).or_default() += gap;
        }
        if now - self.saved >= SAVE_EVERY {
            self.save(now);
        }
    }

    /// Lo pendiente y lo terminado hoy: la actual primero y luego de la más nueva a la más vieja.
    pub fn today(&self, now: f64) -> Vec<&Task> {
        let start = midnight(now) as f64;
        let mut out: Vec<&Task> = self.items.iter().rev().filter(|t| t.done_at.is_none_or(|at| at >= start)).collect();
        out.sort_by_key(|t| Some(&t.id) != self.current.as_ref());
        out
    }
}

fn totals(tasks: &[Task], day: &str) -> (f64, f64) {
    let sum = |meetings: bool| tasks.iter().filter(|t| t.is_meeting() == meetings).fold(0.0, |s, t| s + t.secs_on(day));
    (sum(false), sum(true))
}

/// «4 h 15 min», y de qué se compone: [«tareas 4 h», «reuniones 15 min»].
pub fn total_text((tasks, meetings): (f64, f64)) -> Option<(String, Vec<String>)> {
    let parts = [("tareas", tasks), ("reuniones", meetings)];
    let parts: Vec<_> = parts.iter().filter(|(_, s)| *s > 0.0).map(|(n, s)| format!("{n} {}", fmt_dur(*s))).collect();
    (!parts.is_empty()).then(|| (fmt_dur(tasks + meetings), parts))
}

/// «Diseño 45 min», «Daily 1 h 30», «Cliente 1,5 h» → (nombre, segundos). La duración va al final.
pub fn parse_meeting(text: &str) -> Option<(String, f64)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let unit = |w: &str| {
        let w = w.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, ',' | '.')).to_lowercase();
        is_hour(&w) || is_min(&w)
    };
    // de la más larga, «1 hora y 30 minutos», a la más corta, «45m»
    (1..=5.min(words.len().saturating_sub(1))).rev().find_map(|n| {
        let (name, dur) = words.split_at(words.len() - n);
        let secs = parse_dur(&dur.join(" ").to_lowercase())?;
        if name.last().is_some_and(|w| unit(w)) {
            return None; // «1 h 75 min»: la duración está mal, no es parte del nombre
        }
        let end = name.iter().rposition(|w| !matches!(*w, "de" | "por" | "durante" | "-" | "–" | "·" | ":" | ","))?;
        let name = name[..=end].join(" ");
        Some((name.trim_end_matches([':', ',']).to_string(), secs))
    })
}

fn is_min(u: &str) -> bool {
    matches!(u, "m" | "min" | "mins" | "minuto" | "minutos")
}

fn is_hour(u: &str) -> bool {
    matches!(u, "h" | "hr" | "hrs" | "hora" | "horas")
}

fn parse_dur(s: &str) -> Option<f64> {
    // parte «1h30» en número, unidad y resto
    let take = |s: &str| {
        let s = s.trim_start();
        let i = s.find(|c: char| !(c.is_ascii_digit() || matches!(c, ',' | '.'))).unwrap_or(s.len());
        let n: f64 = s[..i].replace(',', ".").parse().ok()?;
        let s = s[i..].trim_start();
        let j = s.find(|c: char| !c.is_alphabetic()).unwrap_or(s.len());
        Some((n, s[..j].to_string(), s[j..].trim().to_string()))
    };
    let (n, unit, rest) = take(s)?;
    let secs = if is_min(&unit) && rest.is_empty() {
        n * 60.0
    } else if is_hour(&unit) {
        let more = match rest.strip_prefix("y ").unwrap_or(&rest) {
            "" => 0.0,
            r => take(r).filter(|(m, u, end)| *m < 60.0 && (u.is_empty() || is_min(u)) && end.is_empty())?.0,
        };
        n * 3600.0 + more * 60.0
    } else {
        return None;
    };
    (60.0..=86_400.0).contains(&secs).then_some(secs)
}

/// «<1 min», «45 min», «1 h 20 min».
pub fn fmt_dur(secs: f64) -> String {
    let m = (secs.max(0.0) / 60.0) as u64;
    match (m / 60, m % 60) {
        (0, 0) => "<1 min".into(),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// «opengym · fix/login», o vacío si la tarea no tiene proyecto.
pub fn place(t: &Task) -> String {
    [t.project.as_str(), t.branch.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// Texto plano del día, sin secciones vacías; `None` si no hay nada que contar.
pub fn summary(now: f64, tasks: &[Task], commits: &[(String, DayCommit)], merged: &[Pr], open: &[Pr]) -> Option<String> {
    let (today, start) = (day(now), midnight(now) as f64);
    let mut out = Vec::new();
    let mut section = |title: &str, lines: Vec<String>| {
        if !lines.is_empty() {
            out.push(title.to_string());
            out.extend(lines);
        }
    };
    let hours = total_text(totals(tasks, &today));
    let meetings = tasks.iter().filter(|t| t.is_meeting() && t.secs_on(&today) > 0.0);
    let meetings = meetings.map(|t| format!("- {} · {}", t.text, fmt_dur(t.secs_on(&today)))).collect();
    let tasks = tasks.iter().filter(|t| !t.is_meeting()).filter(|t| t.secs_on(&today) > 0.0 || t.done_at.is_some_and(|at| at >= start));
    section(
        "Tareas",
        tasks
            .map(|t| {
                let state = if t.done_at.is_some() { "hecha" } else { "en curso" };
                let place = Some(place(t)).filter(|p| !p.is_empty()).map(|p| format!(" ({p})")).unwrap_or_default();
                format!("- [{state}] {} · {}{place}", t.text, fmt_dur(t.secs_on(&today)))
            })
            .collect(),
    );
    section("Reuniones", meetings);
    section("Commits", commits.iter().map(|(repo, c)| format!("- {repo}: {} ({})", c.subject, c.sha)).collect());
    let pr = |state: &str, p: &Pr| format!("- {state}: {} #{} {}", p.repo, p.num, p.title);
    section("PR", merged.iter().map(|p| pr("fusionada", p)).chain(open.iter().map(|p| pr("abierta", p))).collect());
    if out.is_empty() {
        return None;
    }
    if let Some((total, parts)) = hours {
        out.insert(0, format!("Horas: {total} ({})", parts.join(", ")));
    }
    let year = today.split('-').next().unwrap_or_default();
    Some(format!("Resumen · {} {year}\n{}", crate::fmt::fecha_corta(now), out.join("\n")))
}
