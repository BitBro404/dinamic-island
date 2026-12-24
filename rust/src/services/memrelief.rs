//! Alivio de memoria: con la RAM al 90 % pasa a swap lo que las apps en segundo plano no están usando
//! (espejo de `services/memrelief.py`).
//!
//! Usa `memory.reclaim` de los cgroups del usuario (cgroup v2, sin root): el núcleo elige las páginas más frías.
//! Nunca cierra procesos ni vacía la caché de disco, que Linux ya cuenta como disponible y suelta sola.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const LOW: f64 = 10.0; // % disponible: por debajo, la RAM está al 90 %
const GOAL: f64 = 20.0; // % disponible que se intenta recuperar
const HOLD: f64 = 15.0; // segundos seguidos por debajo antes de actuar
const QUIET: f64 = 600.0; // como mucho una vez cada 10 min
const SWAP_MAX: f64 = 80.0; // con la swap más llena que esto no se toca nada
const BUSY: f64 = 0.05; // una app que usó más de este tanto de un núcleo está en uso: no se toca
const MIN_APP: u64 = 200 << 20; // apps más pequeñas no compensan
const SHARE: f64 = 0.6; // parte de una app que se pide como máximo
pub const EVERY_MS: u32 = 3_000;

/// Grupo → (memoria propia en bytes, µs de CPU).
pub type Apps = HashMap<String, (u64, u64)>;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Mem {
    pub total: u64,
    pub avail: u64,
    pub swap_total: u64,
    pub swap_free: u64,
}

pub fn parse_meminfo(text: &str) -> Option<Mem> {
    let kb = |key: &str| -> Option<u64> {
        let line = text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))?;
        Some(line.split_whitespace().next()?.parse::<u64>().ok()? * 1024)
    };
    Some(Mem {
        total: kb("MemTotal")?,
        avail: kb("MemAvailable")?,
        swap_total: kb("SwapTotal").unwrap_or(0),
        swap_free: kb("SwapFree").unwrap_or(0),
    })
}

pub fn meminfo() -> Option<Mem> {
    #[cfg(windows)]
    return crate::platform::win::memory::mem();
    #[cfg(not(windows))]
    parse_meminfo(&fs::read_to_string("/proc/meminfo").ok()?)
}

pub fn apps_dir() -> PathBuf {
    let uid = crate::platform::owner("/proc/self".as_ref()).unwrap_or(1000);
    PathBuf::from(format!("/sys/fs/cgroup/user.slice/user-{uid}.slice/user@{uid}.service/app.slice"))
}

/// «app-com.google.Chrome-93411.scope» → «Chrome».
pub fn app_name(group: &str) -> String {
    let mut name = String::new();
    let mut rest = group;
    while let Some(i) = rest.find("\\x") {
        name.push_str(&rest[..i]);
        match rest.get(i + 2..i + 4).and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(b) => {
                name.push(b as char);
                rest = &rest[i + 4..];
            }
            None => {
                name.push_str("\\x");
                rest = &rest[i + 2..];
            }
        }
    }
    name.push_str(rest);
    let mut n = name.strip_prefix("app-").unwrap_or(&name);
    if let Some(s) = n.strip_suffix(".scope") {
        n = match s.rsplit_once('-') {
            Some((head, tail)) if !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()) => head,
            _ => s,
        };
    } else if let Some(s) = n.strip_suffix(".service") {
        n = s.split_once('@').map_or(s, |(head, _)| head);
    }
    n.rsplit('.').next().unwrap_or(n).to_string()
}

/// Memoria y CPU de las apps gráficas del usuario.
pub fn read_apps(root: &Path) -> Apps {
    let mut out = Apps::new();
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(name.starts_with("app-") && (name.ends_with(".scope") || name.ends_with(".service"))) {
            continue;
        }
        let stat = |file: &str, key: &str| -> Option<u64> {
            let text = fs::read_to_string(entry.path().join(file)).ok()?;
            text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(' ')?.trim().parse().ok())
        };
        // la app pudo cerrarse entretanto
        if let (Some(anon), Some(cpu)) = (stat("memory.stat", "anon"), stat("cpu.stat", "usage_usec")) {
            out.insert(name, (anon, cpu));
        }
    }
    out
}

/// Apps del usuario ahora. En Windows el grupo es el nombre del programa.
pub fn apps() -> Apps {
    #[cfg(windows)]
    return crate::platform::win::memory::apps();
    #[cfg(not(windows))]
    read_apps(&apps_dir())
}

/// Alivia las apps de `plan` y da sus nombres.
pub fn relieve(asked: &[(String, u64)]) -> Vec<String> {
    #[cfg(windows)]
    {
        asked.iter().for_each(|(name, _)| crate::platform::win::memory::trim(name));
        if !asked.is_empty() {
            // lo modificado cuenta como libre cuando Windows termina de guardarlo
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        asked.iter().map(|(name, _)| name.clone()).collect()
    }
    #[cfg(not(windows))]
    {
        let root = apps_dir();
        asked.iter().for_each(|(group, size)| reclaim(&root, group, *size));
        asked.iter().map(|(group, _)| app_name(group)).collect()
    }
}

/// [(grupo, bytes)] que se piden: apps en segundo plano, primero las más quietas, hasta sumar `need`.
pub fn plan(before: &Apps, after: &Apps, secs: f64, need: f64) -> Vec<(String, u64)> {
    let mut idle: Vec<(f64, &String, u64)> = after
        .iter()
        .filter_map(|(name, &(anon, cpu))| {
            // recién abierta: en uso
            let used = before.get(name).map_or(1.0, |&(_, old)| cpu.saturating_sub(old) as f64 / 1e6 / secs);
            (anon >= MIN_APP && used <= BUSY).then_some((used, name, anon))
        })
        .collect();
    idle.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
    let mut need = need;
    let mut out = Vec::new();
    for (_, name, anon) in idle {
        if need <= 0.0 {
            break;
        }
        let ask = need.min(anon as f64 * SHARE) as u64;
        out.push((name.clone(), ask));
        need -= ask as f64;
    }
    out
}

/// Pide al núcleo que mueva `size` bytes de la app a swap. Puede conseguir menos (EAGAIN).
pub fn reclaim(root: &Path, group: &str, size: u64) {
    // 200: memoria de la app, no caché de disco
    let _ = fs::write(root.join(group).join("memory.reclaim"), format!("{size} swappiness=200"));
}

/// [(nombre, bytes)] de los programas con más memoria propia (sin contar la compartida).
pub fn biggest(n: usize) -> Vec<(String, u64)> {
    #[cfg(windows)]
    let by = crate::platform::win::memory::by_name();
    #[cfg(not(windows))]
    let by = by_name();
    let mut v: Vec<_> = by.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.truncate(n);
    v
}

#[cfg(not(windows))]
fn by_name() -> HashMap<String, u64> {
    // shortcut: páginas de 4 KiB (x86_64); leer el tamaño real si se compila para arm64 con 16/64 KiB
    let page = 4096u64;
    let mut by: HashMap<String, u64> = HashMap::new();
    for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let p = entry.path();
        let (Ok(statm), Ok(comm)) = (fs::read_to_string(p.join("statm")), fs::read_to_string(p.join("comm"))) else {
            continue;
        };
        let f: Vec<u64> = statm.split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect();
        if f.len() == 3 {
            *by.entry(comm.trim().to_string()).or_default() += f[1].saturating_sub(f[2]) * page;
        }
    }
    by
}

/// Qué hacer en esta vuelta.
#[derive(Debug, Clone, PartialEq)]
pub enum Next {
    Nothing,
    /// Empieza la espera: tomar la foto de CPU de las apps.
    Snapshot,
    /// Actuar: pedir `need` bytes a las apps quietas en `secs` (nada si `swap_full`).
    Act { secs: f64, need: f64, swap_full: bool },
}

#[derive(Debug, Default)]
pub struct Relief {
    since: Option<f64>,
    last: Option<f64>,
    pub before: Apps,
}

impl Relief {
    pub fn reset(&mut self) {
        self.since = None;
    }

    pub fn check(&mut self, now: f64, m: &Mem) -> Next {
        if m.total == 0 || 100.0 * m.avail as f64 / m.total as f64 >= LOW || self.last.is_some_and(|l| now - l < QUIET) {
            self.since = None;
            return Next::Nothing;
        }
        let Some(since) = self.since else {
            self.since = Some(now);
            return Next::Snapshot;
        };
        if now - since < HOLD {
            return Next::Nothing;
        }
        self.last = Some(now);
        self.since = None;
        let room = m.swap_total as f64 * SWAP_MAX / 100.0 - m.swap_total.saturating_sub(m.swap_free) as f64;
        let need = (m.total as f64 * GOAL / 100.0 - m.avail as f64).min(room);
        Next::Act { secs: now - since, need, swap_full: room <= 0.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const GB: u64 = 1 << 30;

    fn apps(v: &[(&str, u64, u64)]) -> Apps {
        v.iter().map(|(n, a, c)| (n.to_string(), (*a, *c))).collect()
    }

    #[test]
    fn solo_apps_quietas_y_grandes() {
        let before = apps(&[("app-a.scope", 4 * GB, 0), ("app-b.scope", 2 * GB, 0), ("app-uso.scope", 4 * GB, 0), ("app-chica.scope", GB / 10, 0)]);
        let after = apps(&[
            ("app-a.scope", 4 * GB, 300_000),
            ("app-b.scope", 2 * GB, 0),
            ("app-uso.scope", 4 * GB, 3_000_000),
            ("app-chica.scope", GB / 10, 0),
            ("app-nueva.scope", 4 * GB, 0),
        ]);
        let b = (1.2 * GB as f64) as u64;
        assert_eq!(plan(&before, &after, 15.0, 2.0 * GB as f64), vec![("app-b.scope".into(), b), ("app-a.scope".into(), 2 * GB - b)]);
        assert!(plan(&before, &after, 15.0, 0.0).is_empty());
    }

    #[test]
    fn nombres() {
        assert_eq!(app_name("app-com.google.Chrome-93411.scope"), "Chrome");
        assert_eq!(app_name("app-firefox@abc.service"), "firefox");
        assert_eq!(app_name(r"app-mi\x2dapp-12.scope"), "mi-app");
    }

    #[test]
    fn lee_solo_apps_graficas() {
        let d = std::env::temp_dir().join(format!("memrelief-{}", std::process::id()));
        for name in ["app-x-1.scope", "pipewire.service", "app-rota-2.scope"] {
            fs::create_dir_all(d.join(name)).unwrap();
            if !name.contains("rota") {
                fs::write(d.join(name).join("memory.stat"), "anon 500\nfile 900\n").unwrap();
                fs::write(d.join(name).join("cpu.stat"), "usage_usec 7\n").unwrap();
            }
        }
        assert_eq!(read_apps(&d), apps(&[("app-x-1.scope", 500, 7)]));
        fs::remove_dir_all(&d).unwrap();
        assert!(read_apps(Path::new("/no/existe")).is_empty());
        let m = parse_meminfo("MemTotal:  16 kB\nMemFree: 1 kB\nMemAvailable: 2 kB\nSwapTotal: 4 kB\nSwapFree: 3 kB\n").unwrap();
        assert_eq!(m, Mem { total: 16384, avail: 2048, swap_total: 4096, swap_free: 3072 });
    }

    #[test]
    fn espera_15_s_seguidos_y_una_vez_cada_10_min() {
        let low = Mem { total: 16 * GB, avail: GB, swap_total: 4 * GB, swap_free: 4 * GB };
        let ok = Mem { avail: 4 * GB, ..low };
        let mut r = Relief::default();
        assert_eq!(r.check(0.0, &low), Next::Snapshot);
        assert_eq!(r.check(14.0, &low), Next::Nothing);
        assert_eq!(r.check(15.0, &ok), Next::Nothing); // se cortó la racha
        assert_eq!(r.check(16.0, &low), Next::Snapshot);
        assert_eq!(r.check(30.0, &low), Next::Nothing);
        let Next::Act { secs, need, swap_full } = r.check(31.0, &low) else { panic!() };
        assert_eq!((secs, swap_full), (15.0, false));
        assert!((need - (16.0 * 0.2 - 1.0) * GB as f64).abs() < 1.0);
        assert_eq!(r.check(600.0, &low), Next::Nothing);
        assert_eq!(r.check(631.0, &low), Next::Snapshot);
        // swap llena o sin swap: solo avisa
        for (t, f) in [(4 * GB, GB / 2), (0, 0)] {
            let mut r = Relief::default();
            let m = Mem { swap_total: t, swap_free: f, ..low };
            r.check(0.0, &m);
            assert!(matches!(r.check(15.0, &m), Next::Act { swap_full: true, .. }));
        }
    }
}
