//! Servidores de desarrollo: detección por `ss`, Docker, comandos recordados y señales seguras.

use std::collections::{BTreeMap, BTreeSet};
#[cfg(not(windows))]
use std::fs;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

pub const RECENT_MAX: usize = 8;

const DEV_RUNTIMES: [&str; 21] = [
    "node",
    "bun",
    "deno",
    "python",
    "python3",
    "java",
    "php",
    "ruby",
    "dotnet",
    "go",
    "air",
    "uvicorn",
    "gunicorn",
    "puma",
    "rails",
    "beam.smp",
    "npm",
    "pnpm",
    "yarn",
    "esbuild",
    "python3.12",
];
const DEV_PORTS: [(u16, u16); 5] = [
    (3000, 3999),
    (4000, 4999),
    (5000, 5999),
    (8000, 8999),
    (9000, 9999),
];
const FRAMEWORKS: [(&str, &str); 15] = [
    ("vite", "Vite"),
    ("next", "Next.js"),
    ("nest", "NestJS"),
    ("react-scripts", "React"),
    ("nodemon", "Nodemon"),
    ("ts-node", "ts-node"),
    ("uvicorn", "Uvicorn"),
    ("gunicorn", "Gunicorn"),
    ("runserver", "Django"),
    ("flask", "Flask"),
    ("spring", "Spring"),
    ("artisan", "Laravel"),
    ("rails", "Rails"),
    ("express", "Express"),
    ("http.server", "Servidor estático"),
];
const LAUNCHERS: [&str; 22] = [
    "npm", "pnpm", "yarn", "npx", "bun", "bunx", "deno", "nodemon", "turbo", "nx", "ng", "mvn",
    "gradle", "gradlew", "cargo", "make", "poetry", "pipenv", "uv", "npm-cli", "yarn.cjs",
    "esbuild",
];
const SHELLS: [&str; 4] = ["sh", "dash", "bash", "zsh"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcInfo {
    pub ppid: u32,
    pub cwd: String,
    pub argv: Vec<String>,
    pub path: String,
}

/// Acceso a /proc inyectado para poder probar sin procesos reales.
pub trait ProcInspector {
    fn exe(&self, pid: u32) -> String;
    fn proc_info(&self, pid: u32) -> Option<ProcInfo>;
    fn launch_spec(&self, pid: u32) -> Option<LaunchSpec>;
    fn started(&self, pid: u32) -> Option<f64>;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LaunchSpec {
    pub top: u32,
    pub pid: u32,
    pub argv: Vec<String>,
    pub cwd: String,
    pub path: String,
    pub top_started: Option<f64>,
    pub pid_started: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerItem {
    pub port: u16,
    pub pid: Option<u32>,
    pub comm: String,
    pub cwd: String,
    pub cmd: String,
    pub spec: Option<LaunchSpec>,
    pub launch: Option<Vec<String>>,
    pub name: String,
    pub kind: String,
    pub mine: bool,
    pub url: String,
    pub started: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recent {
    pub name: String,
    pub port: Option<u16>,
    pub kind: String,
    pub cwd: Option<String>,
    pub argv: Vec<String>,
    pub path: Option<String>,
    pub docker: Vec<String>,
    pub when: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub state: String,
    pub ports: Vec<u16>,
    pub project: String,
    pub service: String,
    pub image: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DockerGroup {
    pub key: String,
    pub name: String,
    pub kind: String,
    pub containers: Vec<String>,
    pub services: Vec<String>,
    pub ports: Vec<u16>,
    pub images: Vec<String>,
    pub docker: bool,
    pub mine: bool,
    pub pid: Option<u32>,
    pub started: Option<f64>,
    pub port: Option<u16>,
    pub url: Option<String>,
}

/// Entorno de un proceso que escucha, o None si no es de desarrollo.
pub fn runtime(comm: &str, exe: &str) -> Option<String> {
    for candidate in [
        comm,
        Path::new(exe)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(""),
    ] {
        let candidate = candidate.strip_suffix(".exe").unwrap_or(candidate);
        let name = if candidate.starts_with("python")
            && candidate["python".len()..]
                .bytes()
                .all(|c| c.is_ascii_digit() || c == b'.')
        {
            "python"
        } else {
            candidate
        };
        if DEV_RUNTIMES.contains(&name) {
            return Some(name.to_string());
        }
    }
    None
}

fn dev_port(p: u16) -> bool {
    DEV_PORTS.iter().any(|(a, b)| *a <= p && p <= *b)
}

fn capitalize(s: &str) -> String {
    let mut it = s.chars();
    it.next().map_or_else(String::new, |c| {
        c.to_uppercase().collect::<String>() + &it.as_str().to_lowercase()
    })
}

/// Servidores (uno por puerto) a partir de `ss -ltnpH`.
pub fn parse_ss<I: ProcInspector>(text: &str, proc: &I) -> BTreeMap<u16, ServerItem> {
    let mut found = BTreeMap::new();
    for line in text.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 4 {
            continue;
        }
        let addr = cols[3];
        let Some((host, port_s)) = addr.rsplit_once(':') else {
            continue;
        };
        let Ok(port) = port_s.parse::<u16>() else {
            continue;
        };
        if let Some((_, iface)) = host.split_once('%') {
            if !iface.contains("lo") {
                continue;
            }
        }
        let (comm, pid) = owner(line);
        let mut comm = comm.map(|c| runtime(&c, &pid.map_or_else(String::new, |p| proc.exe(p))));
        if comm.as_ref().is_some_and(|c| c.is_none()) {
            continue;
        }
        let comm = comm.take().flatten();
        if comm.is_none() && !dev_port(port) {
            continue;
        }
        if found.contains_key(&port) {
            continue;
        }
        let info = pid.and_then(|p| proc.proc_info(p));
        let cwd = info.as_ref().map_or("", |i| &i.cwd).to_string();
        let cmd = info.as_ref().map_or_else(String::new, |i| i.argv.join(" "));
        let low = cmd.to_ascii_lowercase();
        let fw = FRAMEWORKS
            .iter()
            .find(|(key, _)| low.contains(key))
            .map(|(_, name)| *name);
        let home = super::gitwatch::home();
        let project = if cwd.is_empty() || cwd == home || cwd == format!("{home}/") {
            String::new()
        } else {
            Path::new(&cwd)
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        };
        let spec = pid.and_then(|p| proc.launch_spec(p));
        let launch = spec.as_ref().map(|s| s.argv.clone());
        let found_comm = comm.unwrap_or_default();
        found.insert(
            port,
            ServerItem {
                port,
                pid,
                comm: found_comm.clone(),
                cwd,
                cmd,
                spec,
                launch,
                name: if !project.is_empty() {
                    project
                } else {
                    fw.map_or_else(
                        || {
                            if found_comm.is_empty() {
                                "Docker / sistema".into()
                            } else {
                                found_comm.clone()
                            }
                        },
                        str::to_string,
                    )
                },
                kind: fw.map_or_else(
                    || {
                        if found_comm.is_empty() {
                            "Otro usuario o Docker".into()
                        } else {
                            capitalize(&found_comm)
                        }
                    },
                    str::to_string,
                ),
                mine: pid.is_some(),
                url: format!("http://localhost:{port}"),
                started: pid.and_then(|p| proc.started(p)),
            },
        );
    }
    found
}

/// Puertos publicados por un contenedor (`0.0.0.0:8080->80/tcp` → `[8080]`).
pub fn host_ports(text: &str) -> Vec<u16> {
    let b = text.as_bytes();
    let mut out = BTreeSet::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b':' {
            i += 1;
            continue;
        }
        let start = i + 1;
        let mut j = start;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j == start {
            i += 1;
            continue;
        }
        let first = text[start..j].parse::<u16>().ok();
        let mut last = first;
        if j < b.len() && b[j] == b'-' {
            let s2 = j + 1;
            let mut k = s2;
            while k < b.len() && b[k].is_ascii_digit() {
                k += 1;
            }
            if k > s2 {
                last = text[s2..k].parse::<u16>().ok();
                j = k;
            }
        }
        if b.get(j) == Some(&b'-') && b.get(j + 1) == Some(&b'>') {
            if let (Some(a), Some(z)) = (first, last) {
                for p in a..=z.min(a.saturating_add(50)) {
                    out.insert(p);
                }
            }
        }
        i = j.max(start);
    }
    out.into_iter().collect()
}

/// Contenedores en marcha desde el formato tabulado de `docker ps`.
pub fn parse_docker_ps(text: &str) -> Vec<Container> {
    text.lines()
        .filter_map(|line| {
            let c: Vec<&str> = line.split('\t').collect();
            if c.len() < 7 {
                return None;
            }
            Some(Container {
                id: c[0].into(),
                name: c[1].into(),
                state: c[2].into(),
                ports: host_ports(c[3]),
                project: c[4].into(),
                service: c[5].into(),
                image: c[6].into(),
            })
        })
        .collect()
}

/// Agrupa contenedores por proyecto de compose (o por contenedor suelto).
pub fn docker_groups(containers: &[Container]) -> BTreeMap<String, DockerGroup> {
    let mut groups: BTreeMap<String, DockerGroup> = BTreeMap::new();
    for c in containers.iter().filter(|c| c.state == "running") {
        let name = if c.project.is_empty() {
            &c.name
        } else {
            &c.project
        };
        let key = format!("docker:{name}");
        let g = groups.entry(key.clone()).or_insert_with(|| DockerGroup {
            key: key.clone(),
            name: name.clone(),
            kind: if c.project.is_empty() {
                "Docker"
            } else {
                "Docker Compose"
            }
            .into(),
            containers: Vec::new(),
            services: Vec::new(),
            ports: Vec::new(),
            images: Vec::new(),
            docker: true,
            mine: true,
            pid: None,
            started: None,
            port: None,
            url: None,
        });
        g.containers.push(c.name.clone());
        g.services.push(if c.service.is_empty() {
            c.name.clone()
        } else {
            c.service.clone()
        });
        let mut ports: Vec<u16> = g
            .ports
            .iter()
            .copied()
            .chain(c.ports.iter().copied())
            .collect();
        ports.sort_unstable();
        ports.dedup();
        g.ports = ports;
        g.images.push(c.image.clone());
    }
    for g in groups.values_mut() {
        let mut order: Vec<usize> = (0..g.containers.len()).collect();
        order.sort_by_key(|&i| &g.containers[i]);
        g.containers = order.iter().map(|&i| g.containers[i].clone()).collect();
        g.services = order.iter().map(|&i| g.services[i].clone()).collect();
        g.images = order.iter().map(|&i| g.images[i].clone()).collect();
        g.port = g.ports.first().copied();
        g.url = g.port.map(|p| format!("http://localhost:{p}"));
    }
    groups
}

/// Programa y pid de una línea de `ss -p` (solo salen si el proceso es tuyo).
fn owner(line: &str) -> (Option<String>, Option<u32>) {
    let Some(i) = line.find("users:((\"") else { return (None, None) };
    let rest = &line[i + "users:((\"".len()..];
    let Some(end) = rest.find('"') else { return (None, None) };
    let pid = rest[end..].find("pid=").and_then(|j| {
        let n: String = rest[end + j + 4..].chars().take_while(char::is_ascii_digit).collect();
        n.parse().ok()
    });
    (Some(rest[..end].to_string()), pid)
}

/// Un puerto TCP a la escucha cualquiera.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Port {
    pub port: u16,
    pub comm: Option<String>,
    pub pid: Option<u32>,
    /// Escucha en una dirección que no es de este equipo (red local, VPN o todas).
    pub public: bool,
}

/// Todos los puertos de `ss -ltnpH`, uno por número.
pub fn parse_ports(text: &str) -> Vec<Port> {
    let mut by: BTreeMap<u16, Port> = BTreeMap::new();
    for line in text.lines() {
        let Some(addr) = line.split_whitespace().nth(3) else { continue };
        let Some((host, p)) = addr.rsplit_once(':') else { continue };
        let Ok(port) = p.parse::<u16>() else { continue };
        let host = host.split('%').next().unwrap_or(host).trim_matches(|c| c == '[' || c == ']');
        let (comm, pid) = owner(line);
        let e = by.entry(port).or_insert(Port { port, ..Default::default() });
        e.public |= !(host.starts_with("127.") || host == "::1");
        // en Windows se sabe el nombre también de los que no son tuyos
        if e.pid.is_none() && (pid.is_some() || e.comm.is_none()) {
            (e.comm, e.pid) = (comm, pid);
        }
    }
    by.into_values().collect()
}

/// Contenedores en bucle de reinicio.
pub fn restarting(containers: &[Container]) -> Vec<String> {
    containers.iter().filter(|c| c.state == "restarting").map(|c| c.name.clone()).collect()
}

/// argv para seguir los logs de un grupo: el proyecto de compose entero o el contenedor suelto.
pub fn logs_argv(g: &DockerGroup) -> Option<Vec<String>> {
    let tail = ["logs", "-f", "--tail", "200"].map(String::from);
    if g.kind == "Docker Compose" {
        valid_container_name(&g.name).then(|| {
            ["docker", "compose", "-p", &g.name].iter().map(|s| s.to_string()).chain(tail).collect()
        })
    } else {
        let c = g.containers.first().filter(|c| valid_container_name(c))?;
        Some(std::iter::once("docker".to_string()).chain(tail).chain(["--".into(), c.clone()]).collect())
    }
}

/// Quita de `ss` los puertos que ya salen como proyecto Docker.
pub fn without_docker(
    items: &BTreeMap<u16, ServerItem>,
    groups: &BTreeMap<String, DockerGroup>,
) -> BTreeMap<u16, ServerItem> {
    let taken: BTreeSet<u16> = groups
        .values()
        .flat_map(|g| g.ports.iter().copied())
        .collect();
    items
        .iter()
        .filter(|(p, s)| !taken.contains(p) || s.mine)
        .map(|(p, s)| (*p, s.clone()))
        .collect()
}

fn process_key(cwd: &str, argv: &[String]) -> String {
    format!("p:{cwd}|a:{}", argv.join("\u{1f}"))
}

fn recent_key(r: &Recent) -> String {
    if r.docker.is_empty() {
        process_key(r.cwd.as_deref().unwrap_or(""), &r.argv)
    } else {
        format!("d:{}", r.name)
    }
}

/// Lista de comandos recordados, sin repetir y con un máximo de `RECENT_MAX`.
pub fn remember(mut recent: Vec<Recent>, mut entry: Recent, now: f64) -> Vec<Recent> {
    entry.when = now;
    let key = recent_key(&entry);
    if !entry.docker.is_empty() {
        if let Some(old) = recent.iter().find(|r| recent_key(r) == key) {
            let all: BTreeSet<String> = old
                .docker
                .iter()
                .cloned()
                .chain(entry.docker.iter().cloned())
                .collect();
            entry.docker = all.into_iter().collect();
            entry.port = entry.port.or(old.port);
        }
    }
    recent.retain(|r| recent_key(r) != key);
    recent.insert(0, entry);
    recent.truncate(RECENT_MAX);
    recent
}

/// Índices de los recordados que ya no están corriendo.
pub fn stopped(
    recent: &[Recent],
    running: &BTreeMap<u16, ServerItem>,
    docker: &BTreeMap<String, DockerGroup>,
) -> Vec<usize> {
    let live: BTreeSet<String> = running
        .values()
        .map(|s| process_key(&s.cwd, s.launch.as_deref().unwrap_or(&[])))
        .collect();
    let up: BTreeSet<&str> = docker
        .values()
        .flat_map(|g| g.containers.iter().map(String::as_str))
        .collect();
    recent
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            if r.docker.is_empty() {
                !live.contains(&recent_key(r))
            } else {
                !r.docker.iter().all(|c| up.contains(c.as_str()))
            }
        })
        .map(|(i, _)| i)
        .collect()
}

/// Solo PATH absoluto: en la carpeta del proyecto no debe ejecutarse un `node` plantado allí.
pub fn clean_path(path: &str) -> String {
    let sep = if cfg!(windows) { ";" } else { ":" };
    let mut out: Vec<&str> = Vec::new();
    for d in path.split(sep) {
        if Path::new(d).is_absolute() && !out.contains(&d) {
            out.push(d);
        }
    }
    out.join(sep)
}

/// Crea el directorio de logs con permisos 0700.
pub fn ensure_private_dir(path: &Path) -> io::Result<()> {
    crate::identity::private::private_dir(path)
}

/// Nombre de log seguro para un servidor recordado.
pub fn log_file(name: &str, port: u16, logs: &Path) -> PathBuf {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let clean = clean.trim_matches('-');
    let clean = if clean.is_empty() { "servidor" } else { clean };
    logs.join(format!("{clean}-{port}.log"))
}

/// Abre un log en modo añadir con 0600 (puede contener secretos del servidor).
pub fn private_log(path: &Path) -> io::Result<File> {
    crate::identity::private::open_private(OpenOptions::new().create(true).append(true), path)
}

/// Nombre de contenedor de Docker: nunca una opción de la línea de órdenes.
pub fn valid_container_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty()
        && b.len() <= 128
        && b[0].is_ascii_alphanumeric()
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-'))
}

/// argv de docker para una acción sobre contenedores validados.
pub fn docker_argv(verb: &str, names: &[String]) -> Option<Vec<String>> {
    if !matches!(verb, "start" | "stop" | "restart")
        || names.is_empty()
        || !names.iter().all(|n| valid_container_name(n))
    {
        return None;
    }
    let mut argv = vec!["docker".to_string(), verb.to_string(), "--".into()];
    argv.extend(names.iter().cloned());
    Some(argv)
}

/// Puerto que tomaría un servidor que pide `want`: el mismo si está libre, si no el siguiente libre
/// (lo que hacen Vite, Next o webpack-dev-server; Django o Flask fallarían).
pub fn next_free(want: u16, busy: &BTreeSet<u16>) -> u16 {
    (want..=u16::MAX).find(|p| !busy.contains(p)).unwrap_or(want)
}

/// `systemctl show -p LoadState -p ActiveState docker.service`: None si Docker no está instalado.
pub fn dockerd_state(text: &str) -> Option<bool> {
    let get = |k: &str| text.lines().find_map(|l| l.trim().strip_prefix(k));
    (get("LoadState=")? == "loaded").then(|| get("ActiveState=") == Some("active"))
}

/// Suspender o reanudar Docker. Con el socket: si no, la primera orden `docker` lo despierta.
/// Como usuario normal, systemctl pide la contraseña con la ventana de polkit del escritorio.
#[cfg(windows)]
pub fn dockerd_argv(on: bool) -> [&'static str; 3] {
    ["docker", "desktop", if on { "start" } else { "stop" }]
}

#[cfg(not(windows))]
pub fn dockerd_argv(on: bool) -> [&'static str; 4] {
    ["systemctl", if on { "start" } else { "stop" }, "docker.socket", "docker.service"]
}

/// Texto del aviso de escaneo manual.
pub fn scan_hint(found: Option<usize>) -> String {
    match found {
        None => "⚠ No se pudo escanear (falta «ss»)".into(),
        Some(0) => "Escaneo hecho · nada escuchando".into(),
        Some(n) => format!(
            "Escaneo hecho · {n} servidor{}",
            if n == 1 { "" } else { "es" }
        ),
    }
}

/// Subtítulo de una fila de servidor.
pub fn server_sub(s: &ServerItem) -> String {
    format!(":{} · {}", s.port, s.kind)
}

/// PIDs a los que se puede enviar SIGTERM: descarta PIDs reutilizados comprobando el instante de arranque.
pub fn terminate_pids<F: Fn(u32) -> Option<f64>>(spec: &LaunchSpec, started: F) -> Vec<u32> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for pid in [spec.top, spec.pid] {
        if pid == 0 || !seen.insert(pid) {
            continue;
        }
        let want = if pid == spec.top {
            spec.top_started
        } else {
            spec.pid_started
        };
        if let Some(want) = want {
            match started(pid) {
                Some(now) if (now - want).abs() <= 1.0 => {}
                _ => continue,
            }
        }
        out.push(pid);
    }
    out
}

fn argv_of(p: &ProcInfo) -> Vec<String> {
    if p.argv.len() == 1 && p.argv[0].contains(' ') {
        p.argv[0].split_whitespace().map(str::to_string).collect()
    } else {
        p.argv.clone()
    }
}

fn is_launcher(argv: &[String]) -> bool {
    let first_two: Vec<String> = argv
        .iter()
        .take(2)
        .map(|a| {
            let base = Path::new(a)
                .file_name()
                .map_or("", |n| n.to_str().unwrap_or(""));
            #[cfg(windows)]
            let base = base.to_lowercase();
            base.trim_end_matches(".exe")
                .trim_end_matches(".js")
                .trim_end_matches(".cjs")
                .trim_end_matches(".mjs")
                .to_string()
        })
        .collect();
    if first_two
        .first()
        .is_some_and(|n| SHELLS.contains(&n.as_str()))
    {
        return argv.iter().skip(1).take(2).any(|a| a == "-c");
    }
    if first_two.first().is_some_and(|n| n == "cmd") {
        // npm en Windows: «cmd.exe /d /s /c vite»
        return argv.iter().skip(1).take(3).any(|a| a.eq_ignore_ascii_case("/c"));
    }
    first_two.iter().any(|n| LAUNCHERS.contains(&n.as_str()))
        || argv.first().is_some_and(|a| a.ends_with("yarn.cjs"))
}

/// Cómo se arrancó el servidor: sube por los padres mientras sean lanzadores de la misma carpeta.
pub fn launch_spec<F, G>(pid: u32, info: F, started: G) -> Option<LaunchSpec>
where
    F: Fn(u32) -> Option<ProcInfo>,
    G: Fn(u32) -> Option<f64>,
{
    let p = info(pid)?;
    let mut top = pid;
    let mut cur = p.clone();
    for _ in 0..8 {
        if cur.ppid <= 1 {
            break;
        }
        let Some(parent) = info(cur.ppid) else { break };
        if parent.cwd != p.cwd || !is_launcher(&argv_of(&parent)) {
            break;
        }
        top = cur.ppid;
        cur = parent;
    }
    Some(LaunchSpec {
        top,
        pid,
        argv: argv_of(&cur),
        cwd: p.cwd,
        path: if cur.path.is_empty() {
            p.path
        } else {
            cur.path
        },
        top_started: started(top),
        pid_started: started(pid),
    })
}

/// Puertos a la escucha con el formato de `ss -ltnpH`; `None` si no se pudo leer.
pub fn listening() -> Option<String> {
    #[cfg(windows)]
    return Some(crate::platform::win::process::listeners());
    #[cfg(not(windows))]
    crate::services::exec::output("ss", &["-ltnpH"], &[])
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// `/proc` del equipo: solo procesos propios; del entorno solo se lee PATH.
pub struct SysProc;

#[cfg(windows)]
pub use crate::platform::win::process::started;

/// Hora (epoch) de arranque de un proceso.
#[cfg(not(windows))]
pub fn started(pid: u32) -> Option<f64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let ticks: f64 = stat.rsplit_once(')')?.1.split_whitespace().nth(19)?.parse().ok()?;
    let btime: f64 = fs::read_to_string("/proc/stat")
        .ok()?
        .lines()
        .find_map(|l| l.strip_prefix("btime ")?.trim().parse().ok())?;
    Some(btime + ticks / 100.0) // shortcut: CLK_TCK = 100 en Linux x86/arm; leerlo con sysconf si cambia
}

#[cfg(windows)]
impl ProcInspector for SysProc {
    fn exe(&self, pid: u32) -> String {
        crate::platform::win::system::process_name(pid).unwrap_or_default()
    }

    fn proc_info(&self, pid: u32) -> Option<ProcInfo> {
        crate::platform::win::process::info(pid)
    }

    fn launch_spec(&self, pid: u32) -> Option<LaunchSpec> {
        launch_spec(pid, |p| self.proc_info(p), started)
    }

    fn started(&self, pid: u32) -> Option<f64> {
        started(pid)
    }
}

#[cfg(not(windows))]
impl ProcInspector for SysProc {
    fn exe(&self, pid: u32) -> String {
        fs::read_link(format!("/proc/{pid}/exe")).map(|p| p.display().to_string()).unwrap_or_default()
    }

    fn proc_info(&self, pid: u32) -> Option<ProcInfo> {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let ppid = stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()?;
        let raw = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        let argv = raw
            .split(|b| *b == 0)
            .filter(|a| !a.is_empty())
            .map(|a| String::from_utf8_lossy(a).into_owned())
            .collect();
        let cwd = fs::read_link(format!("/proc/{pid}/cwd")).ok()?.display().to_string();
        let path = fs::read(format!("/proc/{pid}/environ"))
            .ok()
            .and_then(|env| {
                env.split(|b| *b == 0)
                    .find_map(|v| v.strip_prefix(b"PATH=").map(|p| String::from_utf8_lossy(p).into_owned()))
            })
            .unwrap_or_default();
        Some(ProcInfo { ppid, cwd, argv, path })
    }

    fn launch_spec(&self, pid: u32) -> Option<LaunchSpec> {
        launch_spec(pid, |p| self.proc_info(p), started)
    }

    fn started(&self, pid: u32) -> Option<f64> {
        started(pid)
    }
}

/// Entrada de `servers_recent` de la configuración.
pub fn recent_from(v: &serde_json::Value) -> Option<Recent> {
    let strs = |k: &str| -> Vec<String> {
        v.get(k).and_then(|x| x.as_array()).into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
    };
    let text = |k: &str| v.get(k).and_then(|x| x.as_str()).map(String::from);
    Some(Recent {
        name: text("name").unwrap_or_default(),
        port: v.get("port").and_then(|x| x.as_u64()).and_then(|p| u16::try_from(p).ok()),
        kind: text("kind").unwrap_or_default(),
        cwd: text("cwd"),
        argv: strs("argv"),
        path: text("path"),
        docker: strs("docker"),
        when: v.get("when").and_then(|x| x.as_f64()).unwrap_or(0.0),
    })
}

pub fn recent_json(r: &Recent) -> serde_json::Value {
    let mut m = serde_json::json!({"name": r.name, "port": r.port, "kind": r.kind, "when": r.when});
    if r.docker.is_empty() {
        m["cwd"] = serde_json::json!(r.cwd);
        m["argv"] = serde_json::json!(r.argv);
        m["path"] = serde_json::json!(r.path);
    } else {
        m["docker"] = serde_json::json!(r.docker);
    }
    m
}

/// Lo que se recuerda de un servidor que corre (para relanzarlo).
pub fn recent_of(s: &ServerItem) -> Option<Recent> {
    let spec = s.spec.as_ref().filter(|x| !x.argv.is_empty())?;
    Some(Recent {
        name: s.name.clone(),
        port: Some(s.port),
        kind: s.kind.clone(),
        cwd: Some(spec.cwd.clone()),
        argv: spec.argv.clone(),
        path: Some(spec.path.clone()),
        docker: Vec::new(),
        when: 0.0,
    })
}

pub fn recent_of_docker(g: &DockerGroup) -> Recent {
    Recent {
        name: g.name.clone(),
        port: g.port,
        kind: g.kind.clone(),
        docker: g.containers.clone(),
        ..Default::default()
    }
}

/// Arranca el comando en su carpeta, en su propia sesión (no muere con la isla); la salida va a un log
/// privado. → (ok, mensaje).
pub fn launch(r: &Recent, logs: &Path) -> (bool, String) {
    let cwd = r.cwd.clone().unwrap_or_default();
    if !Path::new(&cwd).is_dir() {
        return (false, format!("La carpeta ya no existe: {cwd}"));
    }
    let Some(prog) = r.argv.first() else {
        return (false, "No hay comando que relanzar".into());
    };
    let path = clean_path(r.path.as_deref().unwrap_or(&std::env::var("PATH").unwrap_or_default()));
    // «./mvnw» o una ruta: la escribió quien lo arrancó; un nombre suelto se busca solo en el PATH limpio
    let names = crate::services::exec::file_names(prog);
    let found = if Path::new(prog).components().count() > 1 {
        names.iter().map(|n| Path::new(&cwd).join(n)).find(|p| p.is_file())
    } else {
        std::env::split_paths(&path).flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file())
    };
    let ok_exe = found.as_deref().is_some_and(crate::platform::chain::ejecutable);
    let (Some(exe), true) = (found, ok_exe) else {
        return (false, format!("No se encuentra «{prog}»"));
    };
    let log = ensure_private_dir(logs).and_then(|_| private_log(&log_file(&r.name, r.port.unwrap_or(0), logs)));
    let log = match log {
        Ok(f) => f,
        Err(e) => return (false, format!("No se pudo arrancar: {e}")),
    };
    let err = match log.try_clone() {
        Ok(f) => f,
        Err(e) => return (false, format!("No se pudo arrancar: {e}")),
    };
    let mut cmd = std::process::Command::new(exe);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.arg0(prog).process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: ni él ni sus hijos abren una consola
    }
    let child = cmd
        .args(&r.argv[1..])
        .current_dir(&cwd)
        .env("PATH", &path)
        .stdin(std::process::Stdio::null())
        .stdout(log)
        .stderr(err)
        .spawn();
    match child {
        Ok(mut c) => {
            std::thread::spawn(move || c.wait()); // recoger al hijo cuando termine (sin zombis)
            (true, format!("Relanzado: {}", r.argv.join(" ")))
        }
        Err(e) => (false, format!("No se pudo arrancar: {e}")),
    }
}

/// SIGTERM al lanzador y al servidor (al grupo si el lanzador lo encabeza), solo si el PID sigue siendo el mismo.
#[cfg(windows)]
pub fn terminate(spec: &LaunchSpec) {
    use crate::platform::win::process::kill_tree;
    for pid in terminate_pids(spec, started) {
        kill_tree(pid, if pid == spec.top { spec.top_started } else { spec.pid_started });
    }
}

#[cfg(not(windows))]
pub fn terminate(spec: &LaunchSpec) {
    for pid in terminate_pids(spec, started) {
        let pgid = fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|s| s.rsplit_once(')')?.1.split_whitespace().nth(2)?.parse::<u32>().ok());
        let target = if pid == spec.top && pgid == Some(pid) { format!("-{pid}") } else { pid.to_string() };
        let _ = std::process::Command::new("/bin/kill").args(["-TERM", "--", &target]).status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_y_puertos() {
        #[cfg(not(windows))]
        assert_eq!(clean_path(".:/usr/bin::bin:/usr/bin"), "/usr/bin");
        #[cfg(windows)]
        assert_eq!(clean_path(r".;C:\bin;;bin;\x;C:\bin;D:\y"), r"C:\bin;D:\y");
        assert_eq!(
            host_ports("0.0.0.0:5432-5433->5432-5433/tcp"),
            vec![5432, 5433]
        );
        assert!(valid_container_name("web_1"));
        assert!(!valid_container_name("-v"));
    }

    #[test]
    fn puerto_siguiente_y_docker() {
        let busy: BTreeSet<u16> = [5173, 5174, 8000].into();
        assert_eq!(next_free(5173, &busy), 5175);
        assert_eq!(next_free(3000, &busy), 3000);
        assert_eq!(dockerd_state("LoadState=loaded\nActiveState=inactive\n"), Some(false));
        assert_eq!(dockerd_state("LoadState=loaded\nActiveState=active"), Some(true));
        assert_eq!(dockerd_state("LoadState=not-found\nActiveState=inactive"), None);
        #[cfg(not(windows))]
        assert_eq!(dockerd_argv(false), ["systemctl", "stop", "docker.socket", "docker.service"]);
    }

    #[test]
    fn puertos_y_contenedores() {
        let ss = "LISTEN 0 4096 127.0.0.1:8080 0.0.0.0:*\n\
LISTEN 0 512 127.0.0.1:41605 0.0.0.0:* users:((\"claude\",pid=31507,fd=38))\n\
LISTEN 0 50 *:1716 *:* users:((\"kdeconnectd\",pid=4107,fd=16))\n\
LISTEN 0 4096 127.0.0.53%lo:53 0.0.0.0:*\n\
LISTEN 0 4096 [::1]:631 [::]:*\n\
LISTEN 0 4096 100.110.73.54%tailscale0:631 0.0.0.0:*\n";
        let p = parse_ports(ss);
        assert_eq!(p.iter().map(|p| p.port).collect::<Vec<_>>(), [53, 631, 1716, 8080, 41605]);
        assert_eq!(p[4], Port { port: 41605, comm: Some("claude".into()), pid: Some(31507), public: false });
        assert!(p[1].public && p[2].public && !p[0].public && !p[3].public);
        let c = |name: &str, state: &str, project: &str| Container { name: name.into(), state: state.into(), project: project.into(), ..Default::default() };
        assert_eq!(restarting(&[c("a", "running", ""), c("b", "restarting", "")]), ["b"]);
        let g = docker_groups(&[c("web-1", "running", "tienda")]);
        assert_eq!(logs_argv(&g["docker:tienda"]).unwrap().join(" "), "docker compose -p tienda logs -f --tail 200");
        let g = docker_groups(&[c("redis", "running", "")]);
        assert_eq!(logs_argv(&g["docker:redis"]).unwrap().join(" "), "docker logs -f --tail 200 -- redis");
        let bad = DockerGroup { kind: "Docker".into(), containers: vec!["-v".into()], ..Default::default() };
        assert!(logs_argv(&bad).is_none());
    }
}
