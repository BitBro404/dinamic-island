//! CPU, RAM y temperatura: lecturas y formatos puros de `services/sysmon.py`.
#![cfg_attr(windows, allow(unused_imports))] // los usa la parte de Linux

use crate::fmt::fmt_size;
use std::collections::HashMap;
use std::fs::{read_dir, read_to_string};
use std::path::Path;
use std::time::Instant;

/// Bytes → `2.0 GB` (mismo formato que `fmt_size`).
pub fn gb(bytes: u64) -> String {
    fmt_size(bytes)
}

/// Primera línea de `/proc/stat` → `(todos, idle)`.
pub fn parse_cpu_line(line: &str) -> Option<(u64, u64)> {
    let v: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .map(|s| s.parse().ok())
        .collect::<Option<Vec<_>>>()?;
    if v.is_empty() {
        return None;
    }
    let idle = v[3] + v.get(4).copied().unwrap_or(0);
    Some((v.iter().sum(), idle))
}

/// `(total, idle)` anterior y actual → porcentaje de CPU en [0,100].
pub fn cpu_percent(antes: (u64, u64), ahora: (u64, u64)) -> f64 {
    let total = ahora.0.saturating_sub(antes.0);
    let idle = ahora.1.saturating_sub(antes.1);
    if total == 0 {
        0.0
    } else {
        (100.0 * (1.0 - idle as f64 / total as f64)).clamp(0.0, 100.0)
    }
}

/// Umbral del original para avisar de temperatura alta.
pub fn temp_hot(celsius: f64) -> bool {
    celsius >= 90.0
}

/// Muestras que guarda cada gráfica (una cada 3 s: dos minutos).
pub const HISTORY: usize = 40;

/// Lectura completa de `/proc` en un instante.
#[derive(Debug, Clone)]
pub struct Raw {
    pub at: Instant,
    pub cpu: (u64, u64),
    /// pid → (nombre, ticks de CPU, RAM en bytes).
    pub procs: HashMap<u32, (String, u64, u64)>,
    pub mem_total: u64,
    pub mem_free: u64,
    pub temp: Option<f64>,
}

/// `pid (nombre con (paréntesis) y espacios) S …` → (nombre, ticks, RAM).
pub fn parse_stat(raw: &str) -> Option<(String, u64, u64)> {
    let (open, close) = (raw.find('(')?, raw.rfind(')')?);
    let rest: Vec<&str> = raw.get(close + 2..)?.split_whitespace().collect();
    let num = |i: usize| rest.get(i)?.parse::<u64>().ok();
    // shortcut: páginas de 4 KB, leer el tamaño real si se usa en ARM con páginas de 16 o 64 KB
    Some((raw.get(open + 1..close)?.into(), num(11)? + num(12)?, num(21)? * 4096))
}

#[cfg(windows)]
pub fn sample(_temp: Option<&Path>) -> Option<Raw> {
    crate::platform::win::system::sample()
}

/// Lee `/proc`. Son cientos de archivos: llamar desde un hilo.
#[cfg(not(windows))]
pub fn sample(temp: Option<&Path>) -> Option<Raw> {
    let cpu = parse_cpu_line(read_to_string("/proc/stat").ok()?.lines().next()?)?;
    let mem = read_to_string("/proc/meminfo").ok()?;
    let kb = |key: &str| {
        let line = mem.lines().find_map(|l| l.strip_prefix(key))?;
        line.split_whitespace().next()?.parse::<u64>().ok()
    };
    let procs = read_dir("/proc").ok()?.flatten().filter_map(|d| {
        let pid = d.file_name().to_str()?.parse().ok()?;
        Some((pid, parse_stat(&read_to_string(d.path().join("stat")).ok()?)?))
    });
    Some(Raw {
        at: Instant::now(),
        cpu,
        procs: procs.collect(),
        mem_total: kb("MemTotal:")? * 1024,
        mem_free: kb("MemAvailable:")? * 1024,
        temp: temp
            .and_then(|p| read_to_string(p).ok()?.trim().parse::<f64>().ok())
            .map(|t| t / 1000.0),
    })
}

/// Lo que más CPU usó entre dos lecturas, sumado por nombre de programa.
pub fn top(before: &Raw, now: &Raw) -> Vec<(String, f64, u64)> {
    let dt = (now.at - before.at).as_secs_f64().max(0.1);
    let mut by_name: HashMap<&str, (f64, u64)> = HashMap::new();
    for (pid, (name, ticks, rss)) in &now.procs {
        if let Some((_, old, _)) = before.procs.get(pid) {
            let e = by_name.entry(name).or_default();
            e.0 += ticks.saturating_sub(*old) as f64 / dt; // 100 ticks por segundo: ya es un porcentaje
            e.1 += rss;
        }
    }
    let mut top: Vec<_> = by_name.into_iter().map(|(n, v)| (n.to_string(), v.0, v.1)).collect();
    top.sort_by(|a, b| b.1.total_cmp(&a.1));
    top.truncate(6);
    top
}

/// Decide cuándo avisar: CPU acaparada 45 s, menos del 10 % de RAM libre o mucho calor.
#[derive(Debug, Default)]
pub struct Alerts {
    hog_since: HashMap<String, f64>,
    said: HashMap<String, f64>,
}

impl Alerts {
    /// Avisos nuevos: (clase, programa, valor). El mismo no se repite en 10 minutos.
    pub fn check(
        &mut self,
        now: f64,
        top: &[(String, f64, u64)],
        free_pct: f64,
        temp: Option<f64>,
    ) -> Vec<(&'static str, String, f64)> {
        let hot: Vec<_> = top.iter().filter(|p| p.1 >= 90.0).collect();
        self.hog_since.retain(|n, _| hot.iter().any(|p| p.0 == *n));
        let mut out = Vec::new();
        for (name, pct, _) in hot {
            if now - *self.hog_since.entry(name.clone()).or_insert(now) >= 45.0 {
                out.push(("cpu", name.clone(), *pct));
            }
        }
        if free_pct < 10.0 {
            let name = top.first().map(|p| p.0.clone()).unwrap_or_default();
            out.push(("ram", name, free_pct));
        }
        if let Some(t) = temp.filter(|t| temp_hot(*t)) {
            out.push(("temp", String::new(), t));
        }
        out.retain(|(kind, name, _)| {
            let key = if *kind == "cpu" { format!("cpu {name}") } else { kind.to_string() };
            let quiet = self.said.get(&key).is_some_and(|t| now - t <= 600.0);
            if !quiet {
                self.said.insert(key, now);
            }
            !quiet
        });
        out
    }
}
