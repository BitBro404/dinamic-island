//! Preferencias en `config.json`: mismas claves y validación que la versión anterior.

use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

/// Funciones que vienen apagadas hasta que el usuario las enciende.
pub const FEATURE_DEFAULTS: &[(&str, bool)] = &[("presence", false), ("dnd_auto", false), ("tab_hide", false), ("long_cmd", false), ("clickup", false), ("meetings", false)];

#[derive(Debug, Clone, Serialize)]
pub struct Dock {
    pub edge: String,
    pub pos: f64,
}

impl Default for Dock {
    fn default() -> Self {
        Self {
            edge: "top".into(),
            pos: 0.5,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Pomodoro {
    pub work: u32,
    pub short: u32,
    pub long: u32,
    pub every: u32,
    pub auto: bool,
}

impl Default for Pomodoro {
    fn default() -> Self {
        Self {
            work: 25,
            short: 5,
            long: 15,
            every: 4,
            auto: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Presence {
    pub minutes: u32,
    pub warn: u32,
    pub paused_until: f64,
    pub start: String,
    pub end: String,
    pub days: Vec<u8>,
    /// Reconocer mi rostro; apagado, cualquier cara cuenta (la galería se conserva).
    pub identity: bool,
}

impl Default for Presence {
    fn default() -> Self {
        Self {
            minutes: 5,
            warn: 30,
            paused_until: 0.0,
            start: "08:00".into(),
            end: "18:00".into(),
            days: vec![0, 1, 2, 3, 4],
            identity: true,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Config {
    pub city: Option<String>,
    pub dock: Dock,
    pub features: HashMap<String, bool>,
    pub collapsed: Vec<String>,
    pub git_folders: Vec<String>,
    /// Dónde se clonan los repos de GitHub; None = la primera carpeta vigilada.
    pub clone_dir: Option<String>,
    pub github_account: Option<String>,
    pub account_folders: BTreeMap<String, Vec<String>>,
    pub git_ignored: Vec<String>,
    /// Hosts vigilados: «https://…», «host:puerto» o «host».
    pub watch_hosts: Vec<String>,
    pub servers_recent: Vec<Value>,
    pub pomodoro: Pomodoro,
    pub presence: Presence,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            city: None,
            dock: Dock::default(),
            features: HashMap::new(),
            collapsed: Vec::new(),
            git_folders: vec!["~/Proyectos".into()],
            clone_dir: None,
            github_account: None,
            account_folders: BTreeMap::new(),
            git_ignored: Vec::new(),
            watch_hosts: Vec::new(),
            servers_recent: Vec::new(),
            pomodoro: Pomodoro::default(),
            presence: Presence::default(),
            extra: HashMap::new(),
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(s) => Self::from_json(&s),
            Err(_) => Self::default(),
        }
    }

    pub fn from_json(texto: &str) -> Self {
        let mut c = Self::default();
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(texto) else {
            return c;
        };

        c.city = obj
            .get("city")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(Value::Object(f)) = obj.get("features") {
            for (k, v) in f {
                if let Some(on) = v.as_bool() {
                    c.features.insert(k.clone(), on);
                }
            }
        }
        if let Some(Value::Array(v)) = obj.get("collapsed") {
            c.collapsed = v
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
        }
        c.github_account = obj
            .get("github_account")
            .and_then(Value::as_str)
            .filter(|s| valid_login(s))
            .map(str::to_string);
        if let Some(Value::Object(carpetas)) = obj.get("account_folders") {
            for (login, v) in carpetas {
                if !valid_login(login) {
                    continue;
                }
                let Some(v) = v.as_array() else { continue };
                let paths: Vec<String> = v
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                if !paths.is_empty() {
                    c.account_folders.insert(login.clone(), paths);
                }
            }
        }
        if let Some(Value::Array(v)) = obj.get("git_ignored") {
            let mut vistos = Vec::new();
            for entrada in v {
                if let Some(p) = entrada.as_str().and_then(normaliza_absoluta) {
                    let s = p.to_string_lossy().into_owned();
                    if !vistos.contains(&s) {
                        vistos.push(s);
                    }
                }
            }
            c.git_ignored = vistos;
        }
        c.clone_dir = obj
            .get("clone_dir")
            .and_then(Value::as_str)
            .filter(|s| s.starts_with("~/") || s.starts_with('/'))
            .map(str::to_string);
        if let Some(Value::Array(v)) = obj.get("git_folders") {
            c.git_folders = v
                .iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
        }
        if let Some(Value::Array(v)) = obj.get("watch_hosts") {
            c.watch_hosts = v
                .iter()
                .filter_map(Value::as_str)
                .filter(|s| crate::services::ops::parse_target(s).is_some())
                .take(20)
                .map(str::to_string)
                .collect();
        }
        if let Some(Value::Object(p)) = obj.get("pomodoro") {
            if let Some(v) = entero(p.get("work"), 1, 180) {
                c.pomodoro.work = v;
            }
            if let Some(v) = entero(p.get("short"), 1, 60) {
                c.pomodoro.short = v;
            }
            if let Some(v) = entero(p.get("long"), 1, 120) {
                c.pomodoro.long = v;
            }
            if let Some(v) = entero(p.get("every"), 1, 12) {
                c.pomodoro.every = v;
            }
            if let Some(v) = p.get("auto").and_then(Value::as_bool) {
                c.pomodoro.auto = v;
            }
        }
        if let Some(Value::Object(p)) = obj.get("presence") {
            if let Some(v) = entero(p.get("minutes"), 1, 60) {
                c.presence.minutes = v;
            }
            if let Some(v) = entero(p.get("warn"), 0, 120) {
                c.presence.warn = v;
            }
            if let Some(v) = numero(p.get("paused_until"), 0.0, f64::MAX) {
                c.presence.paused_until = v;
            }
            if let Some(v) = p.get("start").and_then(Value::as_str).filter(|s| hhmm(s)) {
                c.presence.start = v.into();
            }
            if let Some(v) = p.get("end").and_then(Value::as_str).filter(|s| hhmm(s)) {
                c.presence.end = v.into();
            }
            if let Some(v) = p.get("identity").and_then(Value::as_bool) {
                c.presence.identity = v;
            }
            if let Some(Value::Array(d)) = p.get("days") {
                let dias: Vec<u8> = d
                    .iter()
                    .filter_map(Value::as_u64)
                    .filter(|n| *n <= 6)
                    .map(|n| n as u8)
                    .collect();
                let unicos: Vec<u8> = dias
                    .iter()
                    .copied()
                    .filter(|n| dias.iter().copied().filter(|m| m == n).count() == 1)
                    .collect();
                if !unicos.is_empty() {
                    c.presence.days = unicos;
                }
            }
        }
        if let Some(Value::Array(v)) = obj.get("servers_recent") {
            c.servers_recent = servidores_recientes(v);
        }
        for (k, v) in obj {
            if !CONOCIDAS.contains(&k.as_str()) {
                c.extra.insert(k.clone(), v.clone());
            }
        }
        c
    }

    fn text(&self, key: &str, default: &'static str) -> &str {
        self.extra.get(key).and_then(Value::as_str).unwrap_or(default)
    }

    /// Tema elegido en «Temas»; lo desconocido se resuelve a «B» en `skin_for`.
    pub fn style(&self) -> &str {
        self.text("style", "M")
    }

    /// Talla de la isla (`ui::style::SIZES`).
    pub fn size(&self) -> &str {
        self.text("size", "compacto")
    }

    /// Barra de carga (`ui::bars::STYLES`) y su grosor en píxeles.
    pub fn bar(&self) -> &str {
        self.text("bar", crate::ui::bars::DEFAULT)
    }

    pub fn bar_width(&self) -> u32 {
        self.extra.get("bar_width").and_then(Value::as_u64).map_or(crate::ui::bars::WIDTH.2, |v| v.min(99) as u32)
    }

    /// Letra propia (`ui::font`): familia, tamaño en % y cuánto cambia el grosor.
    pub fn font(&self) -> (&str, u32, i32) {
        let n = |k: &str, d: i64| self.extra.get(k).and_then(Value::as_i64).unwrap_or(d).clamp(-999, 999);
        (self.text("font", ""), n("font_scale", 100).max(0) as u32, n("font_weight", 0) as i32)
    }

    /// Colores primario y secundario propios; sin ellos, o si no son `#rrggbb`, los del tema.
    pub fn colors(&self) -> crate::ui::skins::Own {
        ["primary", "secondary"].map(|k| crate::ui::skins::parse(self.text(k, "")))
    }

    pub fn feature(&self, nombre: &str) -> bool {
        self.features
            .get(nombre)
            .copied()
            .unwrap_or_else(|| feature_default(nombre))
    }

    pub fn set_feature(&mut self, nombre: &str, activada: bool) {
        self.features.insert(nombre.to_string(), activada);
    }

    pub fn save(&self, ruta: &Path) -> std::io::Result<()> {
        if let Some(carpeta) = ruta.parent() {
            fs::create_dir_all(carpeta)?;
            fs::set_permissions(carpeta, fs::Permissions::from_mode(0o700))?;
        }
        let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
        let tmp = ruta.with_file_name(format!("{nombre}.tmp"));
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(serde_json::to_string_pretty(self).unwrap().as_bytes())?;
        f.sync_all()?;
        drop(f);
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
        fs::rename(&tmp, ruta)
    }
}

/// Valor de fábrica de una función: encendida salvo que esté en `FEATURE_DEFAULTS`.
pub fn feature_default(nombre: &str) -> bool {
    FEATURE_DEFAULTS
        .iter()
        .find(|(k, _)| *k == nombre)
        .is_none_or(|(_, v)| *v)
}

const CONOCIDAS: &[&str] = &[
    "city",
    "dock",
    "features",
    "collapsed",
    "git_folders",
    "clone_dir",
    "github_account",
    "account_folders",
    "git_ignored",
    "watch_hosts",
    "servers_recent",
    "pomodoro",
    "presence",
];

fn valid_login(s: &str) -> bool {
    let b = s.as_bytes();
    let alnum = |c: &u8| c.is_ascii_alphanumeric();
    (1..=39).contains(&b.len())
        && alnum(&b[0])
        && alnum(b.last().unwrap())
        && b.iter().all(|c| alnum(c) || *c == b'-')
}

fn hhmm(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && b[0].is_ascii_digit()
        && b[1].is_ascii_digit()
        && b[3].is_ascii_digit()
        && b[4].is_ascii_digit()
        && s[..2].parse::<u8>().map(|h| h <= 23).unwrap_or(false)
        && s[3..].parse::<u8>().map(|m| m <= 59).unwrap_or(false)
}

fn numero(v: Option<&Value>, lo: f64, hi: f64) -> Option<f64> {
    let n = v?.as_f64()?;
    (n >= lo && n <= hi).then_some(n)
}

fn entero(v: Option<&Value>, lo: u32, hi: u32) -> Option<u32> {
    let n = numero(v, lo as f64, hi as f64)?;
    (n.fract() == 0.0).then_some(n as u32)
}

fn normaliza_absoluta(p: &str) -> Option<PathBuf> {
    let path = if let Some(resto) = p.strip_prefix("~/") {
        PathBuf::from(std::env::var("HOME").ok()?).join(resto)
    } else {
        PathBuf::from(p)
    };
    if !path.is_absolute() {
        return None;
    }
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::RootDir => out.push("/"),
            Component::Normal(s) => out.push(s),
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            _ => {}
        }
    }
    Some(out)
}

fn docker_valido(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=128).contains(&b.len())
        && b[0].is_ascii_alphanumeric()
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-'))
}

fn clave_servidor(v: &Value) -> String {
    if let Some(nombres) = v.get("docker").and_then(Value::as_array) {
        let nombre = v
            .get("name")
            .and_then(Value::as_str)
            .or_else(|| nombres.first().and_then(Value::as_str))
            .unwrap_or("");
        format!("docker:{nombre}")
    } else {
        let cwd = v.get("cwd").and_then(Value::as_str).unwrap_or("");
        let argv = v
            .get("argv")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\0")
            })
            .unwrap_or_default();
        format!("proc:{cwd}\0{argv}")
    }
}

fn valida_servidor(v: &Value) -> Option<Value> {
    let obj = v.as_object()?;
    let when = numero(obj.get("when"), 0.0, f64::MAX).unwrap_or(0.0);
    let puerto = obj
        .get("port")
        .and_then(Value::as_u64)
        .filter(|p| *p <= 65535);
    let mut item = Map::new();
    if let Some(Value::Array(nombres)) = obj.get("docker") {
        let lista: Vec<String> = nombres
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| docker_valido(s))
            .map(str::to_string)
            .collect();
        if lista.is_empty() {
            return None;
        }
        item.insert("docker".into(), json!(lista));
        item.insert(
            "name".into(),
            json!(obj.get("name").and_then(Value::as_str).unwrap_or(&lista[0])),
        );
        item.insert(
            "kind".into(),
            json!(obj.get("kind").and_then(Value::as_str).unwrap_or("Docker")),
        );
    } else {
        let cwd = obj.get("cwd").and_then(Value::as_str)?;
        let argv: Vec<String> = obj
            .get("argv")?
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        if cwd.is_empty() || argv.is_empty() {
            return None;
        }
        item.insert("cwd".into(), json!(cwd));
        item.insert("argv".into(), json!(argv));
        item.insert(
            "name".into(),
            json!(obj.get("name").and_then(Value::as_str).unwrap_or("")),
        );
        item.insert(
            "kind".into(),
            json!(obj.get("kind").and_then(Value::as_str).unwrap_or("")),
        );
        item.insert(
            "path".into(),
            json!(obj.get("path").and_then(Value::as_str).unwrap_or("")),
        );
    }
    item.insert(
        "port".into(),
        puerto.map(|p| json!(p)).unwrap_or(Value::Null),
    );
    item.insert("when".into(), json!(when));
    Some(Value::Object(item))
}

/// Los más nuevos primero, sin repetir y como mucho 8 (igual que `remember` en Python).
fn servidores_recientes(entradas: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for entrada in entradas.iter().rev() {
        let Some(item) = valida_servidor(entrada) else {
            continue;
        };
        let clave = clave_servidor(&item);
        if let Some(pos) = out.iter().position(|r| clave_servidor(r) == clave) {
            if let (Some(obj), Some(nuevos)) = (
                out[pos].as_object_mut(),
                item.get("docker").and_then(Value::as_array),
            ) {
                let mut nombres: Vec<String> = obj
                    .get("docker")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
                for n in nuevos.iter().filter_map(Value::as_str) {
                    if !nombres.contains(&n.to_string()) {
                        nombres.push(n.to_string());
                    }
                }
                nombres.sort();
                obj.insert("docker".into(), json!(nombres));
            }
            let when = item.get("when").cloned().unwrap_or(json!(0.0));
            let puerto = item.get("port").cloned().unwrap_or(Value::Null);
            if let Some(obj) = out[pos].as_object_mut() {
                obj.insert("when".into(), when);
                if !puerto.is_null() {
                    obj.insert("port".into(), puerto);
                }
            }
            let vieja = out.remove(pos);
            out.insert(0, vieja);
        } else {
            out.insert(0, item);
        }
        out.truncate(8);
    }
    out
}
