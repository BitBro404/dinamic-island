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
        Self { items: saved.tasks, current: saved.current, running: false, locked: false, last: None, saved: 0.0, path }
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

    pub fn locked(&self) -> bool {
        self.locked
    }

    pub fn resume(&mut self, id: &str, now: f64) {
        if let Some(t) = self.items.iter_mut().find(|t| t.id == id) {
            t.done_at = None;
            self.current = Some(id.into());
            self.running = true;
            self.save(now);
        }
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
    let tasks = tasks.iter().filter(|t| t.secs_on(&today) > 0.0 || t.done_at.is_some_and(|at| at >= start));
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
    section("Commits", commits.iter().map(|(repo, c)| format!("- {repo}: {} ({})", c.subject, c.sha)).collect());
    let pr = |state: &str, p: &Pr| format!("- {state}: {} #{} {}", p.repo, p.num, p.title);
    section("PR", merged.iter().map(|p| pr("fusionada", p)).chain(open.iter().map(|p| pr("abierta", p))).collect());
    if out.is_empty() {
        return None;
    }
    let year = today.split('-').next().unwrap_or_default();
    Some(format!("Resumen · {} {year}\n{}", crate::fmt::fecha_corta(now), out.join("\n")))
}
