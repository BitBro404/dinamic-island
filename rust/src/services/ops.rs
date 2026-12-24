//! Sistemas: servicios systemd caídos, discos casi llenos y hosts vigilados.
//!
//! Lectura pura (`parse_*`, reglas de aviso) separada de la E/S para probarla sin systemd ni red.

use std::collections::HashSet;
use std::time::{Duration, Instant};

/// Unidad caída: nombre y si es de usuario (`systemctl --user`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Failed {
    pub unit: String,
    pub user: bool,
    pub desc: String,
}

/// Nombre de unidad seguro para pasar a systemctl/journalctl (sin opciones ni espacios).
pub fn valid_unit(u: &str) -> bool {
    !u.is_empty()
        && u.len() <= 256
        && !u.starts_with('-')
        && u.bytes().all(|b| b.is_ascii_alphanumeric() || b"@._:-\\".contains(&b))
}

/// `systemctl --failed --no-legend --plain`: «unidad loaded failed failed Descripción».
pub fn parse_failed(text: &str, user: bool) -> Vec<Failed> {
    text.lines()
        .filter_map(|l| {
            let mut cols = l.trim_start_matches(['●', ' ']).split_whitespace();
            let unit = cols.next()?.to_string();
            let desc = cols.skip(3).collect::<Vec<_>>().join(" ");
            valid_unit(&unit).then_some(Failed { unit, user, desc })
        })
        .collect()
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Disk {
    pub mount: String,
    pub used_pct: f64,
    pub avail: u64,
    pub size: u64,
}

/// `LANG=C df -P -k`: una fila por sistema de archivos real.
pub fn parse_df(text: &str) -> Vec<Disk> {
    text.lines()
        .skip(1)
        .filter_map(|l| {
            let c: Vec<&str> = l.split_whitespace().collect();
            // los /dev/loop (snaps) están siempre llenos: no son discos tuyos
            if c.len() < 6 || !c[0].starts_with('/') || c[0].starts_with("/dev/loop") {
                return None;
            }
            let kb = |s: &str| s.parse::<u64>().ok().map(|v| v * 1024);
            let (size, used, avail) = (kb(c[1])?, kb(c[2])?, kb(c[3])?);
            (size > 0).then(|| Disk {
                mount: c[5..].join(" "),
                used_pct: 100.0 * used as f64 / (used + avail).max(1) as f64,
                avail,
                size,
            })
        })
        .collect()
}

pub const DISK_WARN: f64 = 90.0;
const DISK_REARM: f64 = 85.0;

/// Discos que acaban de pasar del 90 %. Un aviso por disco; se rearma al bajar del 85 %.
pub fn disk_alerts(disks: &[Disk], warned: &mut HashSet<String>) -> Vec<Disk> {
    let mut out = Vec::new();
    for d in disks {
        if d.used_pct >= DISK_WARN {
            if warned.insert(d.mount.clone()) {
                out.push(d.clone());
            }
        } else if d.used_pct < DISK_REARM {
            warned.remove(&d.mount);
        }
    }
    out
}

/// Carpetas que suelen crecer sin que te enteres; se miden con `du` solo cuando hace falta.
pub const HEAVY: [&str; 10] = [
    ".cache",
    ".local/share/Trash",
    "Descargas",
    "Downloads",
    ".cargo",
    ".rustup",
    ".npm",
    ".var/app",
    "snap",
    ".local/share/containers",
];

/// `du -sxb a b c`: (bytes, ruta), de mayor a menor.
pub fn parse_du(text: &str) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = text
        .lines()
        .filter_map(|l| {
            let (n, p) = l.split_once('\t')?;
            Some((p.to_string(), n.trim().parse().ok()?))
        })
        .collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v
}

/// Qué se vigila: una web (HTTP), un puerto (TCP) o un equipo (ping).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Http(String),
    Tcp(String, u16),
    Ping(String),
}

fn valid_host(h: &str) -> bool {
    !h.is_empty() && h.len() <= 253 && !h.starts_with('-') && h.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_:[]".contains(&b))
}

/// «https://api.x.com/health», «db.local:5432» o «192.168.1.10».
pub fn parse_target(s: &str) -> Option<Target> {
    let s = s.trim();
    if s.len() > 300 || s.chars().any(char::is_whitespace) {
        return None;
    }
    if let Some(rest) = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://")) {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host = host.rsplit_once('@').map_or(host, |(_, h)| h); // sin usuario:clave en la URL
        return (valid_host(host) && !rest.contains('@')).then(|| Target::Http(s.to_string()));
    }
    if let Some((h, p)) = s.rsplit_once(':').filter(|(h, _)| !h.contains(':') || h.starts_with('[')) {
        let port = p.parse::<u16>().ok().filter(|p| *p > 0)?;
        let h = h.trim_matches(|c| c == '[' || c == ']');
        return valid_host(h).then(|| Target::Tcp(h.to_string(), port));
    }
    valid_host(s).then(|| Target::Ping(s.to_string()))
}

/// Estado de un host: se da por caído tras 2 fallos seguidos (un paquete perdido no es una caída).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Host {
    pub name: String,
    pub ms: Option<f64>,
    pub error: Option<String>,
    pub fails: u32,
    pub down: bool,
    pub checked: bool,
}

/// Aplica un resultado; devuelve «down» o «up» si cambió el estado (nunca en la primera comprobación).
pub fn host_step(h: &mut Host, r: Result<f64, String>) -> Option<&'static str> {
    let first = !h.checked;
    h.checked = true;
    match r {
        Ok(ms) => {
            h.ms = Some(ms);
            h.error = None;
            h.fails = 0;
            if h.down {
                h.down = false;
                return (!first).then_some("up");
            }
        }
        Err(e) => {
            h.ms = None;
            h.error = Some(e);
            h.fails += 1;
            if h.fails >= 2 && !h.down {
                h.down = true;
                return (!first).then_some("down");
            }
        }
    }
    None
}

/// Comprueba un destino (bloquea hasta 5 s): latencia en ms o el motivo del fallo.
pub fn check(t: &Target) -> Result<f64, String> {
    let start = Instant::now();
    let ms = || start.elapsed().as_secs_f64() * 1000.0;
    match t {
        Target::Http(url) => {
            let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(5)).redirects(3).build();
            match agent.head(url).call() {
                Ok(_) => Ok(ms()),
                // 4xx: el servidor responde; 5xx es caída
                Err(ureq::Error::Status(code, _)) if code < 500 => Ok(ms()),
                Err(ureq::Error::Status(code, _)) => Err(format!("HTTP {code}")),
                Err(e) => Err(e.kind().to_string()),
            }
        }
        Target::Tcp(host, port) => {
            use std::net::ToSocketAddrs;
            let addr = (host.as_str(), *port).to_socket_addrs().map_err(|_| "no resuelve".to_string())?.next().ok_or("no resuelve")?;
            std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map(|_| ms()).map_err(|e| e.kind().to_string())
        }
        Target::Ping(host) => {
            #[cfg(windows)]
            return super::exec::output("ping", &["-n", "1", "-w", "3000", host], &[])
                .ok()
                .and_then(|o| ping_ms(&String::from_utf8_lossy(&o.stdout)))
                .ok_or_else(|| "sin respuesta".into());
            #[cfg(not(windows))]
            {
            let o = super::exec::output("ping", &["-c", "1", "-W", "3", "--", host], &[("LANG", "C")]).map_err(|e| e.to_string())?;
            let out = String::from_utf8_lossy(&o.stdout);
            let t = out.split("time=").nth(1).and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok());
            match (o.status.success(), t) {
                (true, Some(t)) => Ok(t),
                (true, None) => Ok(ms()),
                _ => Err("sin respuesta".into()),
            }
            }
        }
    }
}

/// Milisegundos de la respuesta de `ping` de Windows, en cualquier idioma: «tiempo=12ms», «time<1ms», «temps=12 ms».
/// Sin esa cifra no hubo respuesta: «Host de destino inaccesible» también termina sin error.
pub fn ping_ms(out: &str) -> Option<f64> {
    out.replace(" ms", "ms").split_whitespace().find_map(|w| {
        let (_, v) = w.split_once(['=', '<'])?;
        v.strip_suffix("ms").or_else(|| v.strip_suffix('m'))?.parse().ok()
    })
}

/// Logs de una unidad en la terminal, siguiéndolos.
pub fn logs_argv(f: &Failed) -> Vec<String> {
    let user = if f.user { "--user" } else { "--system" };
    ["journalctl", user, "-f", "-n", "200", "-u", &f.unit].map(String::from).to_vec()
}

/// Reinicio de una unidad del sistema en la terminal: la contraseña la pide `sudo` allí, nunca la isla.
/// La unidad va como argumento de `sh`, no dentro del guion.
pub fn restart_argv(unit: &str) -> Vec<String> {
    const SH: &str = "sudo systemctl restart -- \"$1\"; systemctl status --no-pager -- \"$1\"; printf '\\nEnter para cerrar'; read -r _";
    ["sh", "-c", SH, "sh", unit].map(String::from).to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unidades_caidas() {
        let t = "app-gammastep\\x2dindicator@autostart.service loaded failed failed Gammastep Indicator\n● nginx.service loaded failed failed A high performance web server\n";
        let v = parse_failed(t, true);
        assert_eq!(v[0].unit, "app-gammastep\\x2dindicator@autostart.service");
        assert_eq!(v[0].desc, "Gammastep Indicator");
        assert_eq!(v[1].unit, "nginx.service");
        assert!(v.iter().all(|f| f.user));
        assert!(!valid_unit("-H") && !valid_unit("a b") && !valid_unit(""));
        assert_eq!(logs_argv(&v[1]).join(" "), "journalctl --user -f -n 200 -u nginx.service");
        let r = restart_argv("nginx.service");
        assert_eq!((r.len(), r[4].as_str()), (5, "nginx.service"));
        assert!(!r[2].contains("nginx"));
    }

    #[test]
    fn discos_y_avisos() {
        let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/nvme0n1p2 1000 910 90 91% /\n/dev/sdb1 1000 100 900 10% /media/mi disco\ntmpfs 10 1 9 10% /run\n/dev/loop3 10 10 0 100% /snap/core/1\n";
        let d = parse_df(df);
        assert_eq!(d.len(), 2);
        assert_eq!((d[0].mount.as_str(), d[0].used_pct.round()), ("/", 91.0));
        assert_eq!(d[1].mount, "/media/mi disco");
        let mut w = HashSet::new();
        assert_eq!(disk_alerts(&d, &mut w).len(), 1);
        assert!(disk_alerts(&d, &mut w).is_empty()); // una sola vez
        let bajo = [Disk { used_pct: 80.0, ..d[0].clone() }];
        disk_alerts(&bajo, &mut w);
        assert_eq!(disk_alerts(&d, &mut w).len(), 1); // se rearmó al bajar del 85 %
        assert_eq!(parse_du("10\t/a\n300\t/b\nbasura\n"), [("/b".into(), 300), ("/a".into(), 10)]);
    }

    #[test]
    fn destinos() {
        assert_eq!(parse_target("https://api.x.com/health"), Some(Target::Http("https://api.x.com/health".into())));
        assert_eq!(parse_target("db.local:5432"), Some(Target::Tcp("db.local".into(), 5432)));
        assert_eq!(parse_target("[::1]:22"), Some(Target::Tcp("::1".into(), 22)));
        assert_eq!(parse_target("192.168.1.10"), Some(Target::Ping("192.168.1.10".into())));
        assert_eq!(parse_target("-c9 x"), None);
        assert_eq!(parse_target("-flood"), None);
        assert_eq!(parse_target("https://user:clave@x.com"), None);
        assert_eq!(parse_target("x.com:0"), None);
    }

    #[test]
    fn caida_tras_dos_fallos() {
        let mut h = Host::default();
        assert_eq!(host_step(&mut h, Ok(10.0)), None);
        assert_eq!(host_step(&mut h, Err("x".into())), None); // un fallo no basta
        assert_eq!(host_step(&mut h, Err("x".into())), Some("down"));
        assert_eq!(host_step(&mut h, Err("x".into())), None);
        assert_eq!(host_step(&mut h, Ok(12.0)), Some("up"));
        let mut nuevo = Host::default();
        host_step(&mut nuevo, Err("x".into()));
        assert_eq!(host_step(&mut nuevo, Err("x".into())), Some("down"));
    }
}
