//! Servicios del grupo A en ejecución: un solo `Poller` por fuente y publicación al estado.
//!
//! Ningún sondeo bloquea el main context: el trabajo de red vuelve con `idle_add_local_once`.
//! El `CoreState` solo recibe instantáneas inmutables; la UI no conoce estos hilos.
#![cfg_attr(windows, allow(unused_imports))] // los usa la parte de Linux

use crate::config::Config;
use crate::core::{ArtState, AudioSnapshot, CoreState, PomoSnapshot, PrivacySnapshot, WeatherNow};
use crate::events::{EventRouter, EventSink, Notice, Soon};
use crate::fmt::fecha_actual;
use crate::identity::private::{private_dir, write_private};
use crate::pages::data::{BtDevice, FxInfo, PomoInfo, ToolsInfo, ReminderRow, WeatherData, WeatherInfo, WifiNet};
use crate::services::weather;
use crate::services::agents;
use crate::services::longcmd;
use crate::services::presence_rt;
use crate::dev::gitwatch as gw;
use crate::dev::servers as srv;
use crate::dev::github as gh;
use crate::dev::deploys as dp;
use crate::dev::ci;
use crate::services::ops;
use std::collections::HashMap;
use crate::pages::format::{download_action, OpenAction};
use crate::pages::states::PowerAction;
use crate::panel::Cmd;
use crate::platform::apps::{monitor_command, settings_command};
use crate::platform::audio::{mute_argv, set_argv, step_argv};
use crate::platform::chain::Tools;
use crate::platform::dbus::bus;
use crate::platform::desktop::Desktop;
use crate::platform::{lock, ported, session_actions};
use crate::services::audiowatch;
use crate::services::clipboard::History;
use crate::services::exec;
use crate::services::{downloads, drives, memrelief, network, sysmon};
use crate::services::intervals;
use crate::services::media::{self, MediaNow};
use crate::services::netmon::{default_iface, local_ip, online_state, parse_active, sample_rates};
use crate::services::poller::Poller;
use crate::services::pomodoro::{Conf, Phase, Pomodoro};
use crate::services::privacy::camera_users;
use crate::services::quick;
use crate::services::reminders::Store;
use crate::services::weather::{is_rainy, weather_desc, weather_kind};
use gtk::gio::{self, prelude::*};
use gtk::glib;
use serde_json::Value;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::{Rc, Weak};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const TRM_URL: &str = "https://www.datos.gov.co/resource/32sa-8pi3.json?$select=valor,vigenciadesde&$order=vigenciadesde%20DESC&$limit=45";
pub const FX_FALLBACK: &str = "https://open.er-api.com/v6/latest/USD";
pub const GEO_URL: &str =
    "https://geocoding-api.open-meteo.com/v1/search?count=1&language=es&name=";
pub const FORECAST_URL: &str = "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,is_day,wind_speed_10m,wind_direction_10m,wind_gusts_10m,cloud_cover,precipitation,uv_index&hourly=temperature_2m,weather_code,is_day,precipitation_probability&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,precipitation_sum,sunrise,sunset,uv_index_max&timezone=auto&forecast_days=7";

pub fn epoch() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

/// Codificación de consulta: igual que `urllib.parse.quote` para nombres de ciudad.
pub fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// GET con User-Agent fijo y timeout de 10 s, como `util/net.py::fetch_json`.
fn fetch_json(url: &str) -> Result<Value, String> {
    let respuesta = ureq::get(url)
        .set("User-Agent", "isla-dinamica/1.0")
        .timeout(Duration::from_secs(10))
        .call()
        .map_err(|e| e.to_string())?;
    let texto = respuesta.into_string().map_err(|e| e.to_string())?;
    serde_json::from_str(&texto).map_err(|e| e.to_string())
}

/// Puente thread → main context: el hilo solo tiene un `Sender`; el sondeo se retira solo.
fn bg_json<F>(url: &str, done: F)
where
    F: FnMut(Result<Value, String>) + 'static,
{
    let url = url.to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(fetch_json(&url));
    });
    let mut done = done;
    glib::timeout_add_local(Duration::from_millis(50), move || match rx.try_recv() {
        Ok(resultado) => {
            done(resultado);
            glib::ControlFlow::Break
        }
        Err(std::sync::mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
        Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
    });
}

/// Historial TRM: el primer valor de cada día, ordenado como el oráculo.
pub fn parse_trm(v: &Value) -> Vec<(String, f64)> {
    let Some(rows) = v.as_array() else {
        return Vec::new();
    };
    let mut hist = std::collections::BTreeMap::new();
    for r in rows {
        let (Some(dia), Some(valor)) = (
            r.get("vigenciadesde").and_then(Value::as_str),
            r.get("valor")
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<f64>().ok()),
        ) else {
            continue;
        };
        if let Some(dia) = dia.get(0..10) {
            hist.entry(dia.to_string()).or_insert(valor);
        }
    }
    hist.into_iter().collect()
}

/// Lluvia o tormenta en las próximas tres horas, con probabilidad ≥ 50 %.
pub fn forecast_soon(data: &Value) -> Option<Soon> {
    let cur = data.get("current")?;
    let now_h = cur.get("time")?.as_str()?.get(0..13)?;
    let kind_now = weather_kind(
        cur.get("weather_code")?.as_i64()? as i32,
        cur.get("is_day")?.as_i64().unwrap_or(1) != 0,
    );
    if is_rainy(&kind_now) {
        return None;
    }
    let hourly = data.get("hourly")?;
    let times = hourly.get("time")?.as_array()?;
    let codes = hourly.get("weather_code")?.as_array()?;
    let days = hourly.get("is_day")?.as_array()?;
    let pops = hourly
        .get("precipitation_probability")
        .and_then(Value::as_array);
    let idx = times
        .iter()
        .position(|t| t.as_str().is_some_and(|t| t.get(0..13) > Some(now_h)))
        .unwrap_or(0);
    for (i, time) in times.iter().enumerate().skip(idx).take(3) {
        let code = codes.get(i)?.as_i64()? as i32;
        let day = days.get(i)?.as_i64().unwrap_or(1) != 0;
        let kind = weather_kind(code, day);
        let pop = pops
            .and_then(|p| p.get(i))
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(0) as u32;
        if is_rainy(&kind) && pop >= 50 {
            let hour = time.as_str()?.get(11..16)?.to_string();
            return Some(Soon { hour, kind, pop });
        }
    }
    None
}

/// Cambio de volumen pedido por el usuario.
pub enum Volume {
    /// Hacia arriba o hacia abajo.
    Step(i32),
    Set(f64),
    Mute,
}

pub fn change_volume(op: Volume) {
    #[cfg(windows)]
    std::thread::spawn(move || {
        use crate::platform::win::audio;
        match op {
            Volume::Step(d) => audio::step(0.05 * f64::from(d.signum())),
            Volume::Set(v) => audio::set_volume(v),
            Volume::Mute => audio::toggle_mute(),
        }
    });
    #[cfg(not(windows))]
    run_bg(match op {
        Volume::Step(d) => step_argv(volume_backend(), d),
        Volume::Set(v) => set_argv(volume_backend(), v),
        Volume::Mute => mute_argv(volume_backend()),
    });
}

pub fn command_exists(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| dir.join(name).is_file())
}

pub fn volume_backend() -> &'static str {
    if command_exists("wpctl") {
        "wpctl"
    } else {
        "pactl"
    }
}

/// Lanza una orden corta sin bloquear la interfaz.
pub fn run_bg(argv: Vec<String>) {
    std::thread::spawn(move || {
        let args: Vec<&str> = argv[1..].iter().map(String::as_str).collect();
        let _ = exec::output(&argv[0], &args, &[]);
    });
}

fn temp_path() -> Option<PathBuf> {
    if let Ok(entradas) = std::fs::read_dir("/sys/class/hwmon") {
        let mut names: Vec<_> = entradas.flatten().map(|e| e.path()).collect();
        names.sort();
        for p in names {
            let name = std::fs::read_to_string(p.join("name")).unwrap_or_default();
            if matches!(
                name.trim(),
                "coretemp" | "k10temp" | "zenpower" | "cpu_thermal"
            ) && p.join("temp1_input").exists()
            {
                return Some(p.join("temp1_input"));
            }
        }
    }
    for z in 0..20 {
        let base = PathBuf::from(format!("/sys/class/thermal/thermal_zone{z}"));
        let name = std::fs::read_to_string(base.join("type")).unwrap_or_default();
        if matches!(name.trim(), "x86_pkg_temp" | "TCPU" | "acpitz") {
            return Some(base.join("temp"));
        }
    }
    None
}

fn downloads_dir() -> PathBuf {
    glib::user_special_dir(glib::UserDirectory::Downloads)
        .unwrap_or_else(|| glib::home_dir().join("Downloads"))
}

/// Interfaz de salida y sus bytes (recibidos, enviados).
#[cfg(windows)]
fn net_counters() -> (String, Option<(u64, u64)>) {
    crate::platform::win::system::net_counters().map(|(i, rx, tx)| (i, Some((rx, tx)))).unwrap_or_default()
}

#[cfg(not(windows))]
fn net_counters() -> (String, Option<(u64, u64)>) {
    let iface = std::fs::read_to_string("/proc/net/route")
        .ok()
        .and_then(|s| default_iface(&s))
        .unwrap_or_default();
    let base = Path::new("/sys/class/net").join(&iface).join("statistics");
    let bytes = |name: &str| std::fs::read_to_string(base.join(name)).ok()?.trim().parse::<u64>().ok();
    let read = bytes("rx_bytes").zip(bytes("tx_bytes"));
    (iface, read)
}

/// (VPN activas, hay Internet, IP local). Bloquea: `nmcli` e `ip` tardan.
#[cfg(windows)]
fn net_status(_dev: &str) -> (Vec<String>, Option<bool>, String) {
    crate::platform::win::system::net_status()
}

#[cfg(not(windows))]
fn net_status(dev: &str) -> (Vec<String>, Option<bool>, String) {
    let run = |program: &str, args: &[&str]| {
        exec::output(program, args, &[("LC_ALL", "C")])
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    };
    let vpns = run("nmcli", &["-t", "-f", "TYPE,NAME", "con", "show", "--active"]);
    let online = run("nmcli", &["networking", "connectivity"]);
    let ip = match dev {
        "" => String::new(),
        dev => local_ip(&run("ip", &["-4", "-o", "addr", "show", "dev", dev])),
    };
    (parse_active(&vpns), online_state(&online), ip)
}

#[cfg(windows)]
fn read_disks() -> Option<Vec<ops::Disk>> {
    Some(crate::platform::win::system::disks())
}

#[cfg(not(windows))]
fn read_disks() -> Option<Vec<ops::Disk>> {
    let o = exec::output("df", &["-P", "-k"], &[("LANG", "C")]).ok()?;
    Some(ops::parse_df(&String::from_utf8_lossy(&o.stdout)))
}

/// Añade una muestra a la serie de una gráfica y olvida las viejas.
fn push(series: &mut Vec<f64>, v: f64) {
    series.push(v);
    let extra = series.len().saturating_sub(sysmon::HISTORY);
    series.drain(..extra);
}

/// Abre un programa del escritorio y lo deja aparte de la isla.
fn launch(argv: &[String]) -> bool {
    let child = exec::command(&argv[0])
        .args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return false };
    std::thread::spawn(move || child.wait()); // sin esto quedaría un proceso zombi al cerrarlo
    true
}

fn tz_city() -> String {
    #[cfg(windows)]
    let zone = crate::platform::win::time_zone().map(|z| z.rsplit('/').next().unwrap_or_default().replace('_', " "));
    #[cfg(not(windows))]
    let zone = std::fs::read_link("/etc/localtime")
        .ok()
        .and_then(|p| p.file_name().map(|s| s.to_string_lossy().to_string()));
    zone.unwrap_or_else(|| "Bogotá".into())
}

#[derive(Default)]
struct FxState {
    trm: Option<f64>,
    prev: Option<f64>,
    day: Option<String>,
    history: Vec<(String, f64)>,
    source: String,
    error: String,
    busy: bool,
    updated: f64,
}

#[derive(Default)]
struct WeatherState {
    city: String,
    place: Option<(String, String, f64, f64)>,
    error: Option<String>,
    loading: bool,
    data: Option<Value>,
    missing: Option<String>,
    /// `data` ya leído para la página.
    parsed: Option<WeatherData>,
}

/// Servicios vivos. Vive dentro de `Rc<RefCell<_>>`: los pollers guardan solo un `Weak`.
pub struct Runtime {
    core: Rc<RefCell<CoreState>>,
    me: Weak<RefCell<Runtime>>,
    pollers: Vec<Poller>,
    dl_idx: usize,
    fx_idx: usize,
    weather_idx: usize,
    pomo: Pomodoro,
    reminders: Store,
    /// Recordatorios que ya sonaron en la última hora (texto, cuándo).
    fired: Vec<(String, f64)>,
    history: History,
    net_prev: Option<(f64, u64, u64, String)>,
    prev_status: Option<bool>,
    prev_vpns: Vec<String>,
    first_status: bool,
    sys_prev: Option<sysmon::Raw>,
    sys_busy: bool,
    relief: memrelief::Relief,
    relief_busy: bool,
    alerts: sysmon::Alerts,
    temp: Option<PathBuf>,
    fx: FxState,
    weather: WeatherState,
    downloads: PathBuf,
    dl_at: f64,
    dl_monitor: Option<gio::FileMonitor>,
    #[cfg(not(windows))]
    volumes: gio::VolumeMonitor,
    /// Señales de Bluetooth: cambios hechos fuera de la isla.
    #[cfg(not(windows))]
    bluez: Option<(gio::DBusConnection, gio::SignalSubscriptionId)>,
    #[cfg(not(windows))]
    bt_pending: bool,
    wifi_scanning: bool,
    /// Último volumen conocido; `None` hasta la primera lectura.
    volume: Option<(f64, bool)>,
    volume_next: Option<f64>,
    bus: Option<gio::DBusConnection>,
    last_player: Option<String>,
    media_busy: bool,
    art_loading: Option<String>,
    quick_at: Option<Instant>,
    quick_gen: u64,
    /// La primera lectura no es un cambio: no avisa.
    quick_ready: bool,
    config_dir: PathBuf,
    agents: std::sync::Arc<std::sync::Mutex<agents::Agents>>,
    agents_busy: bool,
    long_watch: Option<gio::FileMonitor>,
    /// Conexión propia en modo monitor (ya no sirve para otra cosa).
    #[cfg_attr(windows, allow(dead_code))]
    notify_conn: Option<gio::DBusConnection>,
    presence: PresenceLink,
    presence_conf: crate::config::Presence,
    sv: Servers,
    git: Git,
    ops: Ops,
    gh: Gh,
    ci: Ci,
    agents_warned: HashMap<&'static str, f64>,
    wait: agents::Wait,
    /// `wl-paste --watch`: vive mientras la isla.
    clip_watch: Option<gio::Subprocess>,
}

impl Runtime {
    pub fn new(core: Rc<RefCell<CoreState>>, config_dir: &Path, config: &Config) -> Self {
        let p = &config.pomodoro;
        let pomo = Pomodoro::new(Conf {
            work: p.work as i64,
            short: p.short as i64,
            long: p.long as i64,
            every: p.every.max(1) as i64,
            auto: p.auto,
        });
        let city = config.city.clone().unwrap_or_default();
        Self {
            core,
            me: Weak::new(),
            pollers: Vec::new(),
            dl_idx: 0,
            fx_idx: 0,
            weather_idx: 0,
            pomo,
            reminders: Store::load(config_dir),
            fired: Vec::new(),
            history: History::new(),
            net_prev: None,
            prev_status: None,
            prev_vpns: Vec::new(),
            first_status: true,
            sys_prev: None,
            sys_busy: false,
            relief: memrelief::Relief::default(),
            relief_busy: false,
            alerts: Default::default(),
            temp: temp_path(),
            fx: FxState {
                source: "TRM · Banco de la República".into(),
                ..Default::default()
            },
            weather: WeatherState {
                city: if city.is_empty() { tz_city() } else { city },
                ..Default::default()
            },
            downloads: downloads_dir(),
            dl_at: 0.0,
            dl_monitor: None,
            #[cfg(not(windows))]
            volumes: gio::VolumeMonitor::get(),
            #[cfg(not(windows))]
            bluez: None,
            #[cfg(not(windows))]
            bt_pending: false,
            wifi_scanning: false,
            volume: None,
            volume_next: None,
            bus: bus(gio::BusType::Session),
            last_player: None,
            media_busy: false,
            art_loading: None,
            quick_at: None,
            quick_gen: 0,
            quick_ready: false,
            config_dir: config_dir.to_path_buf(),
            clip_watch: None,
            agents: std::sync::Arc::new(std::sync::Mutex::new(agents::Agents::new(&glib::home_dir()))),
            agents_busy: false,
            gh: Gh::default(),
            ci: Ci::default(),
            long_watch: None,
            notify_conn: None,
            presence: None,
            presence_conf: config.presence.clone(),
            sv: Servers {
                recent: config.servers_recent.iter().filter_map(srv::recent_from).collect(),
                first: true,
                ..Default::default()
            },
            git: Git {
                folders: config.git_folders.clone(),
                ignored: config.git_ignored.clone(),
                last_fetch: epoch() - 270.0, // el primer fetch, lento, va a la red 30 s después
                ..Default::default()
            },
            ops: Ops {
                hosts: config.watch_hosts.iter().map(|n| (n.clone(), ops::Host { name: n.clone(), ..Default::default() })).collect(),
                ..Default::default()
            },
            agents_warned: HashMap::new(),
            wait: agents::Wait::default(),
        }
    }

    /// Arranca los sondeos. Se llama una sola vez, justo después de crear el `Rc`.
    pub fn start(me: &Rc<RefCell<Self>>) {
        me.borrow_mut().me = Rc::downgrade(me);

        let weak = Rc::downgrade(me);
        let mut p = Poller::glib(move || {
            if let Some(rt) = weak.upgrade() {
                rt.borrow_mut().tick_1s();
            }
        });
        p.every_ms(1000);
        me.borrow_mut().pollers.push(p);

        let weak = Rc::downgrade(me);
        let mut p = Poller::glib(move || {
            if let Some(rt) = weak.upgrade() {
                rt.borrow_mut().sample_net();
            }
        });
        p.every_ms(intervals::NETMON_SAMPLE);
        me.borrow_mut().pollers.push(p);

        let weak = Rc::downgrade(me);
        let mut p = Poller::glib(move || {
            if let Some(rt) = weak.upgrade() {
                rt.borrow_mut().sample_sys();
            }
        });
        p.every_ms(intervals::SYSMON);
        me.borrow_mut().pollers.push(p);

        let weak = Rc::downgrade(me);
        let mut p = Poller::glib(move || {
            if let Some(rt) = weak.upgrade() {
                rt.borrow_mut().sample_privacy();
            }
        });
        p.every_ms(intervals::PRIVACY);
        me.borrow_mut().pollers.push(p);

        let weak = Rc::downgrade(me);
        let mut p = Poller::glib(move || {
            if let Some(rt) = weak.upgrade() {
                rt.borrow_mut().prune_clipboard();
            }
        });
        p.every_ms(intervals::CLIPBOARD);
        me.borrow_mut().pollers.push(p);
        #[cfg(not(windows))]
        Self::watch_clipboard(me);

        for (ms, f) in [
            (10_000, Self::check_agents as fn(&mut Self)),
            (300_000, |rt: &mut Self| rt.refresh_agents(false)),
            (3_000, Self::step_wait),
            (4_000, |rt: &mut Self| rt.scan_servers(false)),
            (60_000, |rt: &mut Self| rt.scan_git(false)),
            (300_000, Self::refresh_github),
            (30_000, |rt: &mut Self| rt.refresh_deploys(false)),
            (30_000, |rt: &mut Self| rt.refresh_ci(false)),
            (memrelief::EVERY_MS, Self::step_relief),
            (10_000, Self::find_context),
            (60_000, Self::scan_units),
            (300_000, Self::scan_disks),
            (60_000, Self::check_hosts),
        ] {
            let weak = Rc::downgrade(me);
            let mut p = Poller::glib(move || {
                if let Some(rt) = weak.upgrade() {
                    f(&mut rt.borrow_mut());
                }
            });
            p.every_ms(ms);
            me.borrow_mut().pollers.push(p);
        }
        me.borrow_mut().scan_servers(false);
        me.borrow_mut().scan_git(false);
        me.borrow_mut().refresh_github();
        let on = me.borrow().core.borrow().is_feature("long_cmd");
        me.borrow_mut().long_active(on);
        if ported("presence") {
            me.borrow_mut().presence_start();
        }
        if ported("notifs") {
            Self::notify_start(me);
        }
        me.borrow_mut().check_agents();
        me.borrow_mut().refresh_agents(false);

        let weak = Rc::downgrade(me);
        let mut p = Poller::glib(move || {
            if let Some(rt) = weak.upgrade() {
                rt.borrow_mut().scan_downloads();
            }
        });
        p.every_ms(intervals::DOWNLOADS_SCAN);
        let idx = me.borrow().pollers.len();
        me.borrow_mut().dl_idx = idx;
        me.borrow_mut().pollers.push(p);

        Self::start_audio(me);
        Self::watch_downloads(me);
        Self::watch_drives(me);
        Self::watch_bluetooth(me);
        me.borrow_mut().sample_sys();
        me.borrow_mut().refresh_status();
        me.borrow_mut().poll_media();
        me.borrow_mut().refresh_quick();

        let weak = Rc::downgrade(me);
        let mut p = Poller::glib(move || {
            if let Some(rt) = weak.upgrade() {
                rt.borrow_mut().refresh_fx();
            }
        });
        p.soon_ms(intervals::FX_FIRST).every_ms(intervals::FX);
        let idx = me.borrow().pollers.len();
        me.borrow_mut().fx_idx = idx;
        me.borrow_mut().pollers.push(p);

        let weak = Rc::downgrade(me);
        let mut p = Poller::glib(move || {
            if let Some(rt) = weak.upgrade() {
                rt.borrow_mut().refresh_weather();
            }
        });
        p.soon_ms(1500).every_ms(intervals::WEATHER);
        let idx = me.borrow().pollers.len();
        me.borrow_mut().weather_idx = idx;
        me.borrow_mut().pollers.push(p);

        let weak = Rc::downgrade(me);
        let mut p = Poller::glib(move || {
            if let Some(rt) = weak.upgrade() {
                rt.borrow_mut().refresh_status();
            }
        });
        p.every_ms(intervals::NETMON_STATUS);
        me.borrow_mut().pollers.push(p);
    }

    pub fn stop(&mut self) {
        if let Some(p) = self.clip_watch.take() {
            p.force_exit();
        }
        for p in &mut self.pollers {
            p.stop();
        }
        self.pollers.clear();
    }

    pub fn reminders(&self) -> &Store {
        &self.reminders
    }
    pub fn history(&self) -> &History {
        &self.history
    }
    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }
    pub fn weather_data(&self) -> Option<&Value> {
        self.weather.data.as_ref()
    }
    pub fn weather_city(&self) -> &str {
        &self.weather.city
    }
    pub fn fx_history(&self) -> &[(String, f64)] {
        &self.fx.history
    }
    pub fn fx_error(&self) -> &str {
        &self.fx.error
    }
    pub fn poller_count(&self) -> usize {
        self.pollers.len()
    }

    pub fn add_clipboard(&mut self, texto: &str) -> bool {
        // se analiza también lo que no entra al historial (un JWT); solo queda el resultado
        let dev = if self.core.borrow().is_feature("devclip") { clip_inspect(texto) } else { Vec::new() };
        {
            let mut core = self.core.borrow_mut();
            if core.services.clip_dev != dev {
                core.services.clip_dev = dev;
                core.changed("clipboard");
            }
        }
        if self.history.add(texto) {
            let items = self.history.items().to_vec();
            self.core.borrow_mut().set_clipboard(items);
            true
        } else {
            false
        }
    }

    pub fn clear_clipboard(&mut self) {
        self.history.clear();
        self.core.borrow_mut().set_clipboard(Vec::new());
    }

    pub fn remove_clipboard(&mut self, texto: &str) {
        self.history.remove(texto);
        self.core
            .borrow_mut()
            .set_clipboard(self.history.items().to_vec());
    }

    pub fn start_pomo(&mut self) {
        self.pomo.start(Instant::now());
        self.publish_pomo();
    }

    pub fn toggle_pomo(&mut self) {
        self.pomo.toggle(Instant::now());
        self.publish_pomo();
    }

    pub fn skip_pomo(&mut self) {
        self.pomo.skip(Instant::now());
        self.publish_pomo();
    }

    pub fn set_weather_city(&mut self, name: &str) {
        self.weather.city = name.trim().to_string();
        self.weather.place = None;
        self.weather.missing = None;
        self.core.borrow_mut().changed("weather");
        self.refresh_weather();
    }

    fn publish_pomo(&mut self) {
        let left = self.pomo.left(Instant::now()).max(0.0) as u32;
        let foto = self.pomo.active.then(|| PomoSnapshot {
            label: self.pomo.phase.label().into(),
            work: self.pomo.phase == Phase::Work,
            left: left as f64,
            length: self.pomo.length(self.pomo.phase),
        });
        let mut core = self.core.borrow_mut();
        core.services.pomo = foto;
        core.set_pomo(left, self.pomo.running);
    }

    /// Activa la ventana del agente: primero el que espera, si no cualquiera en marcha (KDE y Windows).
    fn agent_focus(&mut self, key: &str) {
        let mut pids: Vec<u32> = self.wait.waiting.iter().filter(|w| w.agent == key).filter_map(|w| w.pid).collect();
        pids.extend(agents::pids_of(Path::new("/proc"), my_uid(), key));
        if pids.is_empty() {
            return self.aviso(3.0, "dialog-information-symbolic", "Ese agente ya no está en marcha", None);
        }
        #[cfg(windows)]
        if !pids.iter().any(|p| crate::platform::win::process::focus(&crate::platform::win::process::ancestors(*p))) {
            self.aviso(3.0, "dialog-information-symbolic", "No encontré la ventana de ese agente", None);
        }
        #[cfg(not(windows))]
        self.agent_focus_kde(pids);
    }

    #[cfg(not(windows))]
    fn agent_focus_kde(&mut self, pids: Vec<u32>) {
        if !std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().contains("KDE") {
            return self.aviso(3.0, "dialog-information-symbolic", "Traer la ventana al frente solo funciona en KDE", None);
        }
        let mut chain: Vec<u32> = Vec::new();
        for p in pids {
            for a in agents::ancestors(Path::new("/proc"), p) {
                if !chain.contains(&a) {
                    chain.push(a);
                }
            }
        }
        std::thread::spawn(move || {
            konsole_tab(&chain);
            kwin_run(&agents::kwin_focus_script(&chain));
        });
    }

    fn aviso(&mut self, secs: f64, icon: &str, texto: &str, accent: Option<&str>) {
        let mut n = Notice::pill(icon, texto, accent);
        n.cat = Some("system");
        self.core.borrow_mut().show_event(secs, n);
    }

    fn tick_1s(&mut self) {
        self.presence_poll();
        let now = Instant::now();
        if let Some(prev) = self.pomo.tick(now) {
            let texto = format!("{} terminó", prev.label());
            self.aviso(4.0, "pomodoro-symbolic", &texto, Some("blue"));
        }
        self.publish_pomo();
        self.publish_tools();
        self.publish_audio();
        self.poll_media();
        let due = self.reminders.tick(epoch());
        let snoozed = {
            let mut core = self.core.borrow_mut();
            for (r, late) in &due {
                EventRouter::new(&mut *core).reminder(&crate::events::Reminder::new(r.at, r.text.clone()), *late);
            }
            std::mem::take(&mut core.snoozed)
        };
        let now = epoch();
        let before = self.fired.len();
        self.fired.retain(|(_, t)| now - t < 3600.0);
        let mut changed = before != self.fired.len() || !due.is_empty();
        for (r, _) in &due {
            self.fired.retain(|(t, _)| *t != r.text);
            self.fired.insert(0, (r.text.clone(), now));
        }
        self.fired.truncate(5);
        for (text, mins) in snoozed {
            self.fired.retain(|(t, _)| *t != text);
            self.reminders.add(&text, Some(now + f64::from(mins) * 60.0));
            changed = true;
        }
        if changed {
            self.core.borrow_mut().changed("reminders");
        }
        let proximo = self.reminders.items.first().map(|r| (r.at, r.text.clone()));
        let mut core = self.core.borrow_mut();
        if core.services.reminder != proximo {
            core.services.reminder = proximo;
            core.changed("reminders");
        }
    }

    fn sample_net(&mut self) {
        if !self.core.borrow().is_feature("netmon") {
            return;
        }
        let now = epoch();
        let (iface, read) = net_counters();
        let (down, up) = match (&self.net_prev, read) {
            (Some((t, orx, otx, old)), Some((rx, tx))) if *old == iface => {
                sample_rates((*t, *orx, *otx), (now, rx, tx))
            }
            _ => (0.0, 0.0),
        };
        self.net_prev = read.map(|(rx, tx)| (now, rx, tx, iface.clone()));
        let mut core = self.core.borrow_mut();
        let net = &mut core.services.net;
        let moved = net.iface != iface;
        (net.down, net.up) = (down, up);
        push(&mut net.down_series, down);
        push(&mut net.up_series, up);
        if moved {
            net.iface = iface;
            net.ip.clear();
        }
        core.changed_in_panel("net");
        drop(core);
        if moved {
            self.refresh_status();
        }
    }

    /// Internet, VPN e IP, en un hilo.
    fn refresh_status(&mut self) {
        if !self.core.borrow().is_feature("netmon") {
            return;
        }
        let iface = self.core.borrow().services.net.iface.clone();
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let dev = iface.clone();
            let read = gio::spawn_blocking(move || net_status(&dev)).await;
            let (Some(rt), Ok((vpns, online, ip))) = (weak.upgrade(), read) else { return };
            rt.borrow_mut().publish_status(&iface, vpns, online, ip);
        });
    }

    fn publish_status(&mut self, iface: &str, vpns: Vec<String>, online: Option<bool>, ip: String) {
        let mut core = self.core.borrow_mut();
        let first = std::mem::take(&mut self.first_status);
        if !first {
            let mut events = EventRouter::new(&mut *core);
            for v in vpns.iter().filter(|v| !self.prev_vpns.contains(v)) {
                events.net("vpn_on", Some(v));
            }
            for v in self.prev_vpns.iter().filter(|v| !vpns.contains(v)) {
                events.net("vpn_off", Some(v));
            }
            match (self.prev_status, online) {
                (Some(true), Some(false)) => events.net("offline", None),
                (Some(false), Some(true)) => events.net("online", None),
                _ => {}
            }
        }
        self.prev_vpns = vpns.clone();
        self.prev_status = online.or(self.prev_status);
        let net = &mut core.services.net;
        (net.vpns, net.online) = (vpns, online);
        if net.iface == iface {
            net.ip = ip; // si la interfaz cambió mientras tanto, esta IP ya no es la suya
        }
        core.changed_in_panel("net");
    }

    /// CPU, memoria, temperatura y procesos. Lee cientos de archivos: en un hilo.
    fn sample_sys(&mut self) {
        if self.sys_busy || !self.core.borrow().is_feature("sysmon") {
            return;
        }
        self.sys_busy = true;
        let (temp, weak) = (self.temp.clone(), self.weak());
        glib::MainContext::default().spawn_local(async move {
            let raw = gio::spawn_blocking(move || sysmon::sample(temp.as_deref())).await;
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            rt.sys_busy = false;
            if let Ok(Some(raw)) = raw {
                rt.publish_sys(raw);
            }
        });
    }

    fn publish_sys(&mut self, raw: sysmon::Raw) {
        let Some(prev) = self.sys_prev.replace(raw.clone()) else {
            return;
        };
        let top = sysmon::top(&prev, &raw);
        let free = 100.0 * raw.mem_free as f64 / raw.mem_total.max(1) as f64;
        let alerts = self.alerts.check(epoch(), &top, free, raw.temp);
        let mut core = self.core.borrow_mut();
        let sys = &mut core.services.sys;
        sys.ncpu = std::thread::available_parallelism().map_or(1, |n| n.get());
        sys.mem_total = raw.mem_total;
        sys.mem_used = raw.mem_total.saturating_sub(raw.mem_free);
        push(&mut sys.cpu_series, sysmon::cpu_percent(prev.cpu, raw.cpu));
        push(&mut sys.ram_series, 100.0 - free);
        if let Some(t) = raw.temp {
            push(&mut sys.temp_series, t);
        }
        sys.top = top;
        for (kind, name, value) in alerts {
            EventRouter::new(&mut *core).sysmon(kind, &name, value);
        }
        core.changed_in_panel("sys");
    }

    fn sample_privacy(&mut self) {
        #[cfg(windows)]
        let cam = crate::platform::win::system::camera_users();
        #[cfg(not(windows))]
        let cam = camera_users(Path::new("/proc"), std::process::id());
        let mic = self.core.borrow().meter.live().mic.clone();
        let call = cam.iter().any(|c| mic.contains(c));
        let antes = self.core.borrow().services.privacy.clone();
        self.core
            .borrow_mut()
            .set_privacy(PrivacySnapshot { cam, mic, call });
        let ahora = self.core.borrow().services.privacy.clone();
        if antes.mic.is_empty() && !ahora.mic.is_empty() {
            let texto = format!("{} está usando el micrófono", ahora.mic.join(", "));
            self.aviso(3.5, "audio-input-microphone-symbolic", &texto, Some("orange"));
        }
        if antes.cam.is_empty() && !ahora.cam.is_empty() {
            let texto = format!("{} está usando la cámara", ahora.cam.join(", "));
            self.aviso(3.5, "camera-web-symbolic", &texto, Some("green"));
        }
    }

    fn prune_clipboard(&mut self) {
        self.history.prune();
        self.core
            .borrow_mut()
            .set_clipboard(self.history.items().to_vec());
    }

    fn scan_downloads(&mut self) {
        if !self.core.borrow().is_feature("downloads") {
            return;
        }
        let Some(files) = downloads::list(&self.downloads) else {
            return;
        };
        let now = epoch();
        let dt = now - std::mem::replace(&mut self.dl_at, now);
        let mut core = self.core.borrow_mut();
        let (mut new, events) = downloads::update(&core.services.downloads, files, now, dt);
        new.dir = self.downloads.to_string_lossy().into();
        for (kind, f) in events {
            EventRouter::new(&mut *core).download(kind, &f.name, &f.path, f.size);
        }
        let ms = if new.active.is_empty() {
            intervals::DOWNLOADS_SCAN
        } else {
            intervals::DOWNLOADS_TICK
        };
        if core.services.downloads != new {
            core.services.downloads = new;
            core.changed("downloads");
        }
        drop(core);
        self.pollers[self.dl_idx].every_ms(ms);
    }

    /// Lee la carpeta al arrancar y cada vez que cambia.
    fn watch_downloads(me: &Rc<RefCell<Self>>) {
        let mut rt = me.borrow_mut();
        rt.scan_downloads();
        let dir = gio::File::for_path(&rt.downloads);
        let none = None::<&gio::Cancellable>;
        rt.dl_monitor = dir.monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, none).ok();
        let weak = Rc::downgrade(me);
        if let Some(m) = &rt.dl_monitor {
            m.connect_changed(move |_, _, _, _| {
                let Some(rt) = weak.upgrade() else { return };
                let mut rt = rt.borrow_mut();
                let idx = rt.dl_idx;
                // con una descarga en curso ya se mide cada segundo
                if rt.core.borrow().services.downloads.active.is_empty() {
                    rt.pollers[idx].soon_ms(intervals::DOWNLOADS_ACTIVE);
                }
            });
        }
    }

    #[cfg(windows)]
    fn watch_drives(me: &Rc<RefCell<Self>>) {
        me.borrow().scan_drives(true);
    }

    /// Lee las unidades extraíbles y avisa de las nuevas, salvo en la primera lectura.
    #[cfg(windows)]
    pub fn scan_drives(&self, first: bool) {
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let (Ok(list), Some(rt)) = (gio::spawn_blocking(drives::list).await, weak.upgrade()) else { return };
            let rt = rt.borrow();
            let mut core = rt.core.borrow_mut();
            let old = std::mem::replace(&mut core.services.drives, list.clone());
            for d in list.iter().filter(|d| !first && old.iter().all(|o| o.id != d.id)) {
                EventRouter::new(&mut *core).drive("usb", &d.name, &d.id);
            }
            if old != list {
                core.changed("usb");
            }
        });
    }

    #[cfg(windows)]
    fn open_drive(&self, id: &str) {
        self.core.borrow_mut().open_uri(id);
    }

    #[cfg(windows)]
    fn eject_drive(&self, id: &str) {
        let name = self.core.borrow().services.drives.iter().find(|d| d.id == id).map(|d| d.name.clone());
        let (Some(name), id, weak) = (name, id.to_string(), self.weak()) else { return };
        glib::MainContext::default().spawn_local(async move {
            use crate::platform::win::system;
            let ok = gio::spawn_blocking(move || (!system::eject_with_windows(&id)).then(|| system::eject(&id))).await;
            let Some(rt) = weak.upgrade() else { return };
            if matches!(ok, Ok(None)) {
                return; // sigue en la ventana de Windows
            }
            let rt = rt.borrow();
            Self::ejected(&mut rt.core.borrow_mut(), &name, matches!(ok, Ok(Some(true))));
            rt.scan_drives(false);
        });
    }

    fn ejected(core: &mut CoreState, name: &str, ok: bool) {
        let mut events = EventRouter::new(core);
        if ok {
            events.drive("ejected", name, "");
        } else {
            events.drive("eject-failed", &format!("{name} está en uso: cierra sus archivos"), "");
        }
    }

    #[cfg(not(windows))]
    fn watch_drives(me: &Rc<RefCell<Self>>) {
        let vm = me.borrow().volumes.clone();
        let update = {
            let weak = Rc::downgrade(me);
            move || {
                if let Some(rt) = weak.upgrade() {
                    rt.borrow().publish_drives();
                }
            }
        };
        update();
        let (u, weak) = (update.clone(), Rc::downgrade(me));
        vm.connect_volume_added(move |vm, v| {
            u();
            let Some(rt) = weak.upgrade() else { return };
            if drives::volumes(vm).contains(v) {
                let rt = rt.borrow();
                EventRouter::new(&mut *rt.core.borrow_mut()).drive("usb", &v.name(), &drives::id(v));
            }
        });
        let u = update.clone();
        vm.connect_volume_removed(move |_, _| u());
        let u = update.clone();
        vm.connect_mount_added(move |_, _| u());
        vm.connect_mount_removed(move |_, _| update());
    }

    #[cfg(not(windows))]
    fn publish_drives(&self) {
        let list = drives::list(&self.volumes);
        let mut core = self.core.borrow_mut();
        if core.services.drives != list {
            core.services.drives = list;
            core.changed("usb");
        }
    }

    /// Abre un medio extraíble; si hace falta, antes lo monta.
    #[cfg(not(windows))]
    fn open_drive(&self, id: &str) {
        let Some(v) = drives::volumes(&self.volumes).into_iter().find(|v| drives::id(v) == id) else {
            return;
        };
        if let Some(m) = v.get_mount() {
            return self.core.borrow_mut().open_uri(&m.default_location().uri());
        }
        let (weak, volume) = (self.weak(), v.clone());
        let ask = gtk::MountOperation::new(None::<&gtk::Window>); // pide la clave si está cifrado
        let none = None::<&gio::Cancellable>;
        v.mount(gio::MountMountFlags::NONE, Some(&ask), none, move |r| {
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            match volume.get_mount() {
                Some(m) if r.is_ok() => rt.core.borrow_mut().open_uri(&m.default_location().uri()),
                _ => rt.fail(&format!("No se pudo abrir {}", volume.name())),
            }
        });
    }

    #[cfg(not(windows))]
    fn eject_drive(&self, id: &str) {
        let Some(v) = drives::volumes(&self.volumes).into_iter().find(|v| drives::id(v) == id) else {
            return;
        };
        let (weak, name) = (self.weak(), v.name());
        let done = move |r: Result<(), glib::Error>| {
            let Some(rt) = weak.upgrade() else { return };
            let rt = rt.borrow();
            Self::ejected(&mut rt.core.borrow_mut(), &name, r.is_ok());
        };
        let (ask, none) = (None::<&gio::MountOperation>, None::<&gio::Cancellable>);
        let flags = gio::MountUnmountFlags::NONE;
        match v.get_mount() {
            _ if v.can_eject() => v.eject_with_operation(flags, ask, none, done),
            Some(m) if m.can_eject() => m.eject_with_operation(flags, ask, none, done),
            Some(m) => m.unmount_with_operation(flags, ask, none, done),
            None => done(Ok(())), // nada montado: ya se puede retirar
        }
    }

    /// Windows no avisa sin registrar cada dispositivo: se miran cada 10 s.
    #[cfg(windows)]
    fn watch_bluetooth(me: &Rc<RefCell<Self>>) {
        let weak = Rc::downgrade(me);
        let mut p = Poller::glib(move || {
            if let Some(rt) = weak.upgrade() {
                rt.borrow_mut().refresh_quick();
            }
        });
        p.every_ms(10_000);
        me.borrow_mut().pollers.push(p);
    }

    /// Los dispositivos que se conectan o cambian de batería avisan solos.
    #[cfg(not(windows))]
    fn watch_bluetooth(me: &Rc<RefCell<Self>>) {
        let Some(bus) = bus(gio::BusType::System) else {
            return;
        };
        let weak = Rc::downgrade(me);
        let id = bus.signal_subscribe(
            Some("org.bluez"),
            Some("org.freedesktop.DBus.Properties"),
            Some("PropertiesChanged"),
            None,
            None,
            gio::DBusSignalFlags::NONE,
            move |_, _, _, _, _, args| {
                let props = glib::VariantDict::new(Some(&args.child_value(1)));
                let keys = ["Connected", "Paired", "Percentage", "Powered"];
                let Some(rt) = weak.upgrade().filter(|_| keys.iter().any(|k| props.contains(k))) else {
                    return;
                };
                // varias señales seguidas, una sola lectura
                if std::mem::replace(&mut rt.borrow_mut().bt_pending, true) {
                    return;
                }
                let weak = weak.clone();
                glib::timeout_add_local_once(Duration::from_millis(300), move || {
                    if let Some(rt) = weak.upgrade() {
                        let mut rt = rt.borrow_mut();
                        rt.bt_pending = false;
                        rt.read_quick(None);
                    }
                });
            },
        );
        me.borrow_mut().bluez = Some((bus, id));
    }

    /// Avisa de los dispositivos que se conectaron o desconectaron entre dos lecturas.
    fn bt_events(core: &mut CoreState, old: &[BtDevice], new: &[BtDevice]) {
        for d in new {
            let before = old.iter().find(|o| o.path == d.path).is_some_and(|o| o.connected);
            if before != d.connected {
                EventRouter::new(core).bt_connect(&d.name, d.connected, &d.icon);
            }
        }
    }

    /// Windows no deja conectar un dispositivo desde otra app: se abre su página.
    #[cfg(windows)]
    fn connect_bluetooth(&mut self, _path: String, _on: bool) {
        self.command(Cmd::Settings("bluetooth"));
    }

    #[cfg(not(windows))]
    fn connect_bluetooth(&mut self, path: String, on: bool) {
        {
            let mut core = self.core.borrow_mut();
            if core.services.bt_busy.contains(&path) {
                return;
            }
            core.services.bt_busy.push(path.clone());
            core.changed("bt");
        }
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let target = path.clone();
            let ok = gio::spawn_blocking(move || {
                let none = None::<&gio::Cancellable>;
                let method = if on { "Connect" } else { "Disconnect" };
                let flags = gio::DBusCallFlags::NONE;
                let dest = Some("org.bluez");
                let iface = "org.bluez.Device1";
                gio::bus_get_sync(gio::BusType::System, none)
                    .and_then(|bus| bus.call_sync(dest, &target, iface, method, None, None, flags, 30_000, none))
                    .is_ok()
            })
            .await;
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            rt.core.borrow_mut().services.bt_busy.retain(|p| *p != path);
            rt.core.borrow_mut().changed("bt");
            if !matches!(ok, Ok(true)) {
                rt.fail("No se pudo conectar: revisa que el dispositivo esté encendido");
            }
            rt.read_quick(None);
        });
    }

    /// Busca redes; una sola búsqueda a la vez y solo con el Wi-Fi encendido.
    fn scan_wifi(&mut self) {
        let on = self.core.borrow().services.quick.wifi == Some(true);
        if !on || self.wifi_scanning {
            if !on {
                self.core.borrow_mut().services.wifi.nets.clear();
            }
            return;
        }
        self.wifi_scanning = true;
        self.core.borrow_mut().services.wifi.scanning = true;
        self.core.borrow_mut().changed("wifi");
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let nets = gio::spawn_blocking(network::scan).await;
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            rt.wifi_scanning = false;
            let mut core = rt.core.borrow_mut();
            core.services.wifi.scanning = false;
            match nets.unwrap_or_else(|_| Ok(Vec::new())) {
                Ok(nets) => core.services.wifi.nets = nets,
                Err(e) => {
                    core.services.wifi.nets.clear();
                    core.services.wifi.error = e;
                }
            }
            core.changed("wifi");
        });
    }

    fn connect_wifi(&mut self, net: WifiNet, password: Option<String>) {
        {
            let mut core = self.core.borrow_mut();
            let wifi = &mut core.services.wifi;
            if !wifi.busy.is_empty() {
                return;
            }
            wifi.busy = net.ssid.clone();
            wifi.error.clear();
            core.changed("wifi");
        }
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let done = gio::spawn_blocking(move || network::connect(&net, password.as_deref())).await;
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            {
                let mut core = rt.core.borrow_mut();
                core.services.wifi.busy.clear();
                core.services.wifi.error = done.unwrap_or_else(|_| Ok(())).err().unwrap_or_default();
                core.changed("wifi");
            }
            rt.read_quick(None);
            rt.scan_wifi();
        });
    }

    fn fail(&mut self, text: &str) {
        self.aviso(4.0, "dialog-warning-symbolic", text, Some("red"));
    }

    /// Hace `f` en un hilo y, si devuelve `false`, avisa con `error`.
    fn try_bg(&self, error: &'static str, f: impl FnOnce() -> bool + Send + 'static) {
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let ok = gio::spawn_blocking(f).await;
            if let (Some(rt), false) = (weak.upgrade(), matches!(ok, Ok(true))) {
                rt.borrow_mut().fail(error);
            }
        });
    }

    fn power(&self, action: PowerAction) {
        match action {
            PowerAction::Lock => self.try_bg("No se pudo bloquear la sesión", || {
                lock::lock(lock::session_bus().as_ref(), &Tools::real(), &Desktop::real())
            }),
            PowerAction::Logout => self.try_bg("No se pudo cerrar la sesión", session_actions::logout),
            PowerAction::Suspend => self.try_bg("No se pudo suspender", || session_actions::login1("Suspend")),
            PowerAction::Reboot => self.try_bg("No se pudo reiniciar", || session_actions::login1("Reboot")),
            PowerAction::Poweroff => self.try_bg("No se pudo apagar", || session_actions::login1("PowerOff")),
        }
    }

    /// Muestra un archivo en el gestor de archivos, o al menos su carpeta.
    fn show_in_folder(&self, path: &str) {
        let file = gio::File::for_path(path);
        let folder = file.parent().map(|p| p.uri()).unwrap_or_default();
        let Some(bus) = &self.bus else {
            return self.core.borrow_mut().open_uri(&folder);
        };
        let weak = self.weak();
        let name = "org.freedesktop.FileManager1";
        let args = (vec![file.uri().to_string()], "").to_variant();
        let (flags, none) = (gio::DBusCallFlags::NONE, None::<&gio::Cancellable>);
        let path = "/org/freedesktop/FileManager1";
        bus.call(Some(name), path, name, "ShowItems", Some(&args), None, flags, 5000, none, move |r| {
            if let (Some(rt), true) = (weak.upgrade(), r.is_err()) {
                rt.borrow().core.borrow_mut().open_uri(&folder);
            }
        });
    }

    /// Una función se encendió o apagó en «Más».
    pub fn feature_changed(&mut self, name: &str, on: bool) {
        match name {
            "audio" => self.core.borrow().meter.enabled.store(on, Ordering::Relaxed),
            "weather" => self.refresh_weather(),
            "downloads" => self.scan_downloads(),
            "netmon" => {
                self.first_status = true; // lo que cambió mientras estaba apagada no es noticia
                self.refresh_status();
            }
            "sysmon" => self.sys_prev = None,
            "agents" => {
                self.check_agents();
                self.refresh_agents(false);
            }
            "agent_wait" => self.step_wait(),
            "servers" | "ports" | "containers" => self.scan_servers(false),
            "context" => self.find_context(),
            "units" => self.scan_units(),
            "disk" => self.scan_disks(),
            "hosts" => self.check_hosts(),
            "git" => self.scan_git(false),
            "github" => self.refresh_github(),
            "deploys" => self.refresh_deploys(true),
            "ci" => self.refresh_ci(true),
            "presence" => {
                if let Some((tx, ..)) = &self.presence {
                    let _ = tx.send(presence_rt::PCmd::Enabled(on));
                }
            }
            "long_cmd" => {
                let files = longcmd::shell_files(on);
                let done = files.iter().try_for_each(|rc| longcmd::install(on, rc, &longcmd::hook_path()));
                let error = match done {
                    Err(e) => {
                        eprintln!("comando largo: {e}");
                        Some(if cfg!(windows) { "No se pudo cambiar tu perfil de PowerShell" } else { "No se pudo cambiar ~/.bashrc" })
                    }
                    Ok(()) if files.is_empty() => Some("PowerShell no permite ejecutar scripts en este equipo"),
                    Ok(()) => None,
                };
                if let Some(text) = error {
                    self.core.borrow_mut().show_event(5.0, Notice::pill("dialog-error-symbolic", text, Some("red")));
                }
                self.long_active(on);
            }
            _ => {}
        }
    }

    /// Los hilos de audio avisan por un canal cuando cambia algo que se ve.
    #[allow(deprecated)] // su sustituto pide añadir otra dependencia
    fn start_audio(me: &Rc<RefCell<Self>>) {
        let meter = me.borrow().core.borrow().meter.clone();
        let on = me.borrow().core.borrow().is_feature("audio");
        meter.enabled.store(on, Ordering::Relaxed);
        let (tx, rx) = glib::MainContext::channel(glib::Priority::DEFAULT);
        audiowatch::start(&meter, move || {
            let _ = tx.send(());
        });
        let weak = Rc::downgrade(me);
        rx.attach(None, move |()| {
            let Some(rt) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            rt.borrow_mut().publish_audio();
            glib::ControlFlow::Continue
        });
    }

    fn publish_audio(&mut self) {
        let mut core = self.core.borrow_mut();
        let foto = {
            let live = core.meter.live();
            AudioSnapshot {
                volume: live.volume.0,
                muted: live.volume.1,
                outputs: live.outputs.clone(),
                mic: live.mic.clone(),
                call: live.call.clone(),
                call_since: live.call_since,
                audible: live.audible(),
            }
        };
        if !core.meter.live().ready {
            return core.set_audio(foto);
        }
        let nuevo = (foto.volume, foto.muted);
        core.set_audio(foto);
        // la primera lectura no es un cambio
        if let Some((v, m)) = self.volume.replace(nuevo) {
            if (v - nuevo.0).abs() > 0.004 || m != nuevo.1 {
                let aviso = Notice {
                    kind: "volume",
                    cat: Some("user"),
                    value: Some(nuevo.0),
                    muted: Some(nuevo.1),
                    ..Default::default()
                };
                core.show_event(1.8, aviso);
            }
        }
    }

    #[cfg(windows)]
    fn poll_media(&mut self) {
        if std::mem::replace(&mut self.media_busy, true) {
            return;
        }
        let (weak, last) = (self.weak(), self.last_player.clone());
        glib::MainContext::default().spawn_local(async move {
            let now = gio::spawn_blocking(move || crate::platform::win::media::poll(last.as_deref())).await;
            if let Some(rt) = weak.upgrade() {
                rt.borrow_mut().publish_media(now.unwrap_or_default());
            }
        });
    }

    /// Consulta los reproductores sin bloquear; una sola consulta a la vez.
    #[cfg(not(windows))]
    fn poll_media(&mut self) {
        let Some(bus) = self.bus.clone().filter(|_| !self.media_busy) else {
            return;
        };
        self.media_busy = true;
        let (weak, last) = (self.weak(), self.last_player.clone());
        glib::MainContext::default().spawn_local(async move {
            let now = media::poll(&bus, last).await;
            if let Some(rt) = weak.upgrade() {
                rt.borrow_mut().publish_media(now);
            }
        });
    }

    fn publish_media(&mut self, now: Option<MediaNow>) {
        self.media_busy = false;
        self.last_player = now.as_ref().map(|m| m.name.clone());
        let mut core = self.core.borrow_mut();
        if core.services.media != now {
            core.services.media = now;
            core.changed("media");
        }
        drop(core);
        self.refresh_art();
    }

    fn refresh_art(&mut self) {
        let mut core = self.core.borrow_mut();
        let media = core.services.media.as_ref();
        let url = media.map(|m| m.art.clone()).filter(|u| !u.is_empty());
        let art = match core.load_art(url.as_deref()) {
            ArtState::Unchanged => return,
            ArtState::Clear => None,
            ArtState::Cached(bytes) => media::decode_art(&bytes),
            ArtState::NeedLoad(url) => {
                if self.art_loading.as_ref() != Some(&url) {
                    self.art_loading = Some(url.clone());
                    let weak = self.weak();
                    #[cfg(windows)]
                    let player = self.last_player.clone().unwrap_or_default();
                    glib::MainContext::default().spawn_local(async move {
                        // si falla se guarda vacía: no se vuelve a pedir cada segundo
                        #[cfg(windows)]
                        let bytes = gio::spawn_blocking(move || crate::platform::win::media::art(&player).unwrap_or_default()).await.unwrap_or_default();
                        #[cfg(not(windows))]
                        let bytes = gio::File::for_uri(&url).load_contents_future().await.map(|b| b.0.to_vec()).unwrap_or_default();
                        if let Some(rt) = weak.upgrade() {
                            let mut rt = rt.borrow_mut();
                            rt.art_loading = None;
                            rt.core.borrow_mut().cache_art(&url, bytes);
                            rt.refresh_art();
                        }
                    });
                }
                None
            }
        };
        if core.services.art != art {
            core.services.art_color = media::vivid_color(art.as_ref());
            core.services.art = art;
            core.changed("media");
        }
    }

    /// Lee los ajustes rápidos en un hilo; con el panel abierto, como mucho cada 3 s.
    pub fn refresh_quick(&mut self) {
        if self.quick_at.is_none_or(|t| t.elapsed().as_secs() >= 3) {
            self.read_quick(None);
        }
    }

    fn read_quick(&mut self, toggle: Option<&'static str>) {
        self.quick_at = Some(Instant::now());
        self.quick_gen += 1;
        let (gen, weak) = (self.quick_gen, self.weak());
        glib::MainContext::default().spawn_local(async move {
            let foto = gio::spawn_blocking(move || {
                if let Some(key) = toggle {
                    quick::toggle(key);
                    // las radios tardan un momento en reflejar el cambio
                    std::thread::sleep(Duration::from_millis(400));
                }
                quick::read()
            })
            .await;
            let (Some(rt), Ok(foto)) = (weak.upgrade(), foto) else { return };
            let mut rt = rt.borrow_mut();
            // una lectura anterior al último clic ya no vale
            if rt.quick_gen != gen {
                return;
            }
            let first = !std::mem::replace(&mut rt.quick_ready, true);
            let mut core = rt.core.borrow_mut();
            if core.services.quick != foto {
                let old = std::mem::replace(&mut core.services.quick, foto);
                if !first {
                    let new = core.services.quick.bt_devices.clone();
                    Self::bt_events(&mut core, &old.bt_devices, &new);
                }
                core.changed("quick");
            }
            drop(core);
            if toggle == Some("wifi") {
                rt.scan_wifi();
            }
        });
    }

    /// Atiende un botón del panel o del vistazo de la música.
    pub fn command(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Media(method) => {
                let name = self.core.borrow().services.media.as_ref().map(|m| m.name.clone());
                #[cfg(windows)]
                let sent = name.map(|n| drop(gio::spawn_blocking(move || crate::platform::win::media::command(&n, method))));
                #[cfg(not(windows))]
                let sent = self.bus.as_ref().zip(name).map(|(bus, n)| media::command(bus, &n, method));
                if sent.is_some() {
                    let weak = self.weak();
                    glib::timeout_add_local_once(Duration::from_millis(180), move || {
                        if let Some(rt) = weak.upgrade() {
                            rt.borrow_mut().poll_media();
                        }
                    });
                }
            }
            Cmd::Volume(v) => {
                self.core.borrow_mut().services.audio.volume = v;
                // arrastrar la barra manda decenas de valores: solo se aplica el último de cada 40 ms
                if self.volume_next.replace(v).is_none() {
                    let weak = self.weak();
                    glib::timeout_add_local_once(Duration::from_millis(40), move || {
                        let Some(rt) = weak.upgrade() else { return };
                        let v = rt.borrow_mut().volume_next.take();
                        if let Some(v) = v {
                            change_volume(Volume::Set(v));
                        }
                    });
                }
            }
            Cmd::Mute => change_volume(Volume::Mute),
            Cmd::Quick(key) => {
                self.core.borrow_mut().services.quick.flip(key);
                self.core.borrow_mut().changed("quick");
                self.read_quick(Some(key));
            }
            Cmd::WifiScan => self.scan_wifi(),
            Cmd::WifiConnect(net, password) => self.connect_wifi(net, password),
            Cmd::BtConnect(path, on) => self.connect_bluetooth(path, on),
            #[cfg(windows)]
            Cmd::Settings(panel) => self.try_bg("No se pudo abrir Configuración", move || {
                use crate::platform::win;
                win::open(win::settings_uri(panel))
            }),
            #[cfg(windows)]
            Cmd::Monitor => self.try_bg("No se pudo abrir el Administrador de tareas", || {
                let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
                crate::platform::win::open(&format!(r"{root}\System32\Taskmgr.exe"))
            }),
            #[cfg(not(windows))]
            Cmd::Settings(panel) => self.try_bg("No encontré los ajustes del sistema", move || {
                settings_command(panel, &Tools::real(), &Desktop::real()).is_some_and(|argv| launch(&argv))
            }),
            #[cfg(not(windows))]
            Cmd::Monitor => self.try_bg("No encontré un monitor del sistema", || {
                launch(&monitor_command(&Tools::real(), &Desktop::real()))
            }),
            Cmd::OpenDrive(id) => self.open_drive(&id),
            Cmd::Eject(id) => self.eject_drive(&id),
            Cmd::Power(action) => self.power(action),
            Cmd::OpenDownloads => {
                let uri = gio::File::for_path(&self.downloads).uri();
                self.core.borrow_mut().open_uri(&uri);
            }
            Cmd::OpenFile(path) => match download_action(&path) {
                OpenAction::OpenFile(p) => {
                    let uri = gio::File::for_path(p).uri();
                    self.core.borrow_mut().open_uri(&uri);
                }
                OpenAction::ShowFolder(p) => self.show_in_folder(&p),
            },
            Cmd::ShowFile(path) => self.show_in_folder(&path),
            // los atiende la ventana o `Islands`, que guardan la página y las preferencias
            Cmd::Timer(_) | Cmd::Go(_) | Cmd::Style(_) | Cmd::TabBubbles(_) | Cmd::Feature(..) => {}
            Cmd::Pomo(op) => {
                let now = Instant::now();
                match op {
                    "toggle" => self.pomo.toggle(now),
                    "skip" => drop(self.pomo.skip(now)),
                    _ => self.pomo.reset(),
                }
                self.publish_pomo();
            }
            Cmd::PomoConf(work, short, long, every, auto) => {
                let conf = Conf { work: work as i64, short: short as i64, long: long as i64, every: every as i64, auto };
                self.pomo.set_conf(conf);
                self.publish_pomo();
                self.core.borrow_mut().changed("pomo");
            }
            Cmd::ReminderAdd(text, at) => {
                self.reminders.add(&text, at);
                self.core.borrow_mut().changed("reminders");
            }
            Cmd::ReminderSnooze(text, mins) => {
                if self.fired.iter().any(|(t, _)| *t == text) {
                    self.fired.retain(|(t, _)| *t != text);
                    if mins > 0 {
                        self.reminders.add(&text, Some(epoch() + f64::from(mins.min(7 * 24 * 60)) * 60.0));
                    }
                    self.core.borrow_mut().changed("reminders");
                }
            }
            Cmd::ReminderDel(id) => {
                self.reminders.remove(&id);
                self.core.borrow_mut().changed("reminders");
            }
            Cmd::Copy(text) => copy_text(text),
            Cmd::AgentFocus(key) => self.agent_focus(&key),
            Cmd::ClipDel(text) => self.remove_clipboard(&text),
            Cmd::ClipClear => self.clear_clipboard(),
            Cmd::FxRefresh => self.refresh_fx(),
            Cmd::WeatherRefresh => self.refresh_weather(),
            Cmd::City(name) => self.set_weather_city(&name),
            Cmd::AgentsRefresh => self.refresh_agents(true),
            Cmd::ServersScan => self.scan_servers(true),
            Cmd::ServerStop(port) => self.server_stop(port, false),
            Cmd::ServerRestart(port) => self.server_stop(port, true),
            Cmd::DockerStop(key) => self.docker_verb(&key, "stop"),
            Cmd::DockerRestart(key) => self.docker_verb(&key, "restart"),
            Cmd::PortKill(port) => self.port_kill(port),
            Cmd::DockerLogs(key) => self.docker_logs(&key),
            Cmd::Dockerd(on) => self.dockerd(on),
            Cmd::UnitLogs(unit, user) => self.unit_logs(&unit, user),
            Cmd::UnitRestart(unit, user) => self.unit_restart(&unit, user),
            Cmd::HostAdd(text) => self.host_add(&text),
            Cmd::HostDel(name) => {
                self.ops.hosts.retain(|(n, _)| *n != name);
                self.save_dev();
                self.publish_ops();
            }
            Cmd::Relaunch(i) => self.relaunch(i),
            Cmd::Forget(i) => {
                if i < self.sv.recent.len() {
                    self.sv.recent.remove(i);
                    self.save_dev();
                }
            }
            Cmd::OpenWeb(url) => self.core.borrow_mut().open_web(&url),
            Cmd::OpenFolder(path) => {
                let uri = gio::File::for_path(&path).uri();
                self.core.borrow_mut().open_uri(&uri);
            }
            Cmd::OpenEditor(path) => self.open_editor(&path),
            Cmd::GitRefresh => {
                self.git.last_fetch = 0.0;
                self.scan_git(true);
                // Proyectos muestra también GitHub
                self.refresh_github();
                self.refresh_deploys(true);
            }
            Cmd::GitAddFolder(path) => self.git_add(&path),
            Cmd::GitSync(path, op) => self.git_sync(path, op),
            c @ (Cmd::RepoOpen(_)
            | Cmd::GitStage(..)
            | Cmd::GitUnstage(..)
            | Cmd::GitDiscard(..)
            | Cmd::GitCommit(..)
            | Cmd::GitSwitch(..)
            | Cmd::GitNewBranch(..)
            | Cmd::GitFetch(_)
            | Cmd::GitPr(..)
            | Cmd::GitStash(..)
            | Cmd::GitMerge(..)
            | Cmd::GitTrack(..)) => self.repo_cmd(c),
            Cmd::GhRefresh => {
                self.refresh_github();
                self.refresh_deploys(true);
            }
            Cmd::GhSwitch(login) => self.gh_switch(login),
            Cmd::PresencePause(secs) => {
                self.presence_conf.paused_until = match secs {
                    0 => 0.0,
                    -1 => glib::DateTime::now_local()
                        .and_then(|d| glib::DateTime::from_local(d.year(), d.month(), d.day_of_month(), 0, 0, 0.0))
                        .and_then(|d| d.add_days(1))
                        .map_or(0.0, |d| d.to_unix() as f64),
                    s => epoch() + s as f64,
                };
                self.presence_save();
            }
            Cmd::PresenceMinutes(m) if (1..=60).contains(&m) => {
                self.presence_conf.minutes = m;
                self.presence_save();
            }
            Cmd::PresenceMinutes(_) => {}
            Cmd::PresenceDay(d) if d <= 6 => {
                let days = &mut self.presence_conf.days;
                if let Some(i) = days.iter().position(|x| *x == d) {
                    if days.len() > 1 {
                        days.remove(i); // al menos un día
                    }
                } else {
                    days.push(d);
                    days.sort();
                }
                self.presence_save();
            }
            Cmd::PresenceDay(_) => {}
            Cmd::PresenceTime(start, delta) => {
                let c = &mut self.presence_conf;
                let (s, e) = (hhmm_min(&c.start), hhmm_min(&c.end));
                let (s, e) = if start { ((s + delta).clamp(0, 23 * 60 + 30), e) } else { (s, (e + delta).clamp(30, 24 * 60 - 1)) };
                if s < e {
                    c.start = min_hhmm(s);
                    c.end = min_hhmm(e);
                    self.presence_save();
                }
            }
            Cmd::PresenceIdentity(on) => {
                self.presence_conf.identity = on;
                self.presence_save();
            }
            Cmd::PresenceAnswer(yes) => self.presence_send(presence_rt::PCmd::Answer(yes)),
            Cmd::Shot(_) | Cmd::Record(_) => {} // los atiende la ventana (esconde la isla)
            Cmd::NotifsClear => self.core.borrow_mut().clear_notifs(),
            Cmd::NotifRemove(i) => self.core.borrow_mut().remove_notif(i),
            Cmd::NotifOpen(i) => self.core.borrow_mut().open_notif(i),
            Cmd::NotifsSeen => self.core.borrow_mut().mark_read(),
            Cmd::PresenceEnroll => self.presence_send(presence_rt::PCmd::Enroll),
            Cmd::PresenceClear => self.presence_send(presence_rt::PCmd::Clear),
            Cmd::OpenTeams => {
                use crate::dev::microsoft::{TEAMS_APP, TEAMS_WINDOWS};
                if !crate::events::launch_app(if cfg!(windows) { TEAMS_WINDOWS } else { TEAMS_APP }) {
                    self.core.borrow_mut().open_web("https://teams.microsoft.com/");
                }
            }
            Cmd::PrAction(repo, num, action) => self.pr_action(repo, num, action),
            Cmd::PrOpen(repo, num) => {
                let known = [&self.gh.review, &self.gh.mine, &self.gh.theirs, &self.gh.merged].iter().any(|l| l.iter().any(|p| p.repo == repo && p.num == num));
                if known {
                    if self.gh.pr_open.as_ref() != Some(&(repo.clone(), num)) {
                        self.gh.pr_detail = None;
                    }
                    self.gh.pr_open = Some((repo, num));
                    self.gh.msg = None;
                    self.publish_dev();
                    self.load_pr();
                }
            }
            Cmd::PrChanges(repo, num, body) => {
                if body.trim().is_empty() {
                    self.gh_msg("Escribe qué cambios pides".into(), "orange");
                } else {
                    self.pr_action_body(repo, num, "changes", body.chars().take(5000).collect());
                }
            }
            Cmd::GitRemoveFolder(f) => {
                self.git.folders.retain(|x| *x != f);
                self.git_msg(&format!("Ya no se vigila {f} (no se borró nada)"), "green");
            }
            Cmd::GitDisconnect(p) => {
                let p = gw::expand(&p).display().to_string();
                if !self.git.ignored.contains(&p) {
                    self.git.ignored.push(p.clone());
                }
                self.git.repos.retain(|r| r.path != p);
                self.git_msg(&format!("Desconectado {}: la isla ya no lo vigila (no se borró nada)", gw::short(&p)), "green");
            }
            Cmd::GitReconnect(p) => {
                self.git.ignored.retain(|x| *x != p);
                self.git_msg(&format!("Conectado de nuevo {}", gw::short(&p)), "green");
            }
            Cmd::AgentsSeen => {
                self.wait.seen();
                self.publish_wait();
            }
        }
        self.publish_tools();
    }

    fn publish_weather(&mut self, datos: Value) {
        self.weather.error = None;
        self.weather.loading = false;
        self.weather.parsed = weather::parse(&datos, epoch());
        self.weather.data = Some(datos.clone());
        let temp = datos.pointer("/current/temperature_2m").and_then(Value::as_f64);
        let code = datos.pointer("/current/weather_code").and_then(Value::as_i64);
        let day = datos.pointer("/current/is_day").and_then(Value::as_i64) != Some(0);
        self.core.borrow_mut().services.weather = temp.zip(code).map(|(temp, code)| WeatherNow {
            temp,
            kind: weather_kind(code as i32, day),
            desc: weather_desc(code as i32).into(),
        });
        self.core.borrow_mut().set_weather(forecast_soon(&datos));
        self.core.borrow_mut().changed("weather");
    }

    /// Llegó la ubicación de la ciudad: guardarla y pedir el pronóstico.
    fn located(&mut self, ciudad: &str, respuesta: Result<Value, String>) {
        self.weather.loading = false;
        if ciudad != self.weather.city {
            return self.refresh_weather(); // cambiaron la ciudad mientras tanto
        }
        let Ok(json) = respuesta else {
            return self.weather_failed();
        };
        let coord = |k: &str| json.pointer(&format!("/results/0/{k}")).and_then(Value::as_f64);
        let (Some(lat), Some(lon)) = (coord("latitude"), coord("longitude")) else {
            self.weather.missing = Some(format!("No encontré «{ciudad}»"));
            self.core.borrow_mut().changed("weather");
            return;
        };
        let nombre = json
            .pointer("/results/0/name")
            .and_then(Value::as_str)
            .unwrap_or(ciudad)
            .to_string();
        self.weather.place = Some((ciudad.to_string(), nombre, lat, lon));
        self.refresh_weather();
    }

    fn weather_failed(&mut self) {
        self.weather.loading = false;
        self.weather.error = Some("Sin conexión con el servicio del clima".into());
        let idx = self.weather_idx;
        self.pollers[idx].retry_ms(intervals::WEATHER_RETRY);
        self.core.borrow_mut().changed("weather");
    }

    fn refresh_weather(&mut self) {
        if self.weather.loading || !self.core.borrow().is_feature("weather") {
            return;
        }
        let ciudad = self.weather.city.clone();
        if self.weather.place.as_ref().is_none_or(|p| p.0 != ciudad) {
            self.weather.loading = true;
            let weak = self.weak();
            bg_json(&format!("{GEO_URL}{}", url_encode(&ciudad)), move |r| {
                let Some(rt) = weak.upgrade() else { return };
                rt.borrow_mut().located(&ciudad, r);
            });
            return;
        }
        let Some((_, _, lat, lon)) = self.weather.place.clone() else {
            return;
        };
        self.weather.loading = true;
        self.core.borrow_mut().changed("weather");
        let url = FORECAST_URL
            .replace("{lat}", &lat.to_string())
            .replace("{lon}", &lon.to_string());
        let weak = self.weak();
        bg_json(&url, move |resultado| {
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            match resultado {
                Ok(json) => rt.publish_weather(json),
                Err(_) => rt.weather_failed(),
            }
        });
    }

    fn refresh_fx(&mut self) {
        if self.fx.busy || !self.core.borrow().is_feature("fx") {
            return;
        }
        self.fx.busy = true;
        self.core.borrow_mut().changed("fx");
        let weak = self.weak();
        bg_json(TRM_URL, move |primario| {
            let datos = primario
                .ok()
                .map(|v| parse_trm(&v))
                .filter(|h| !h.is_empty())
                .map(|h| (h, "TRM · Banco de la República".to_string()))
                .or_else(|| {
                    let v = fetch_json(FX_FALLBACK).ok()?;
                    let valor = v.pointer("/rates/COP")?.as_f64()?;
                    Some((vec![(fecha_actual(), valor)], "open.er-api.com".into()))
                });
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            rt.fx.busy = false;
            match datos {
                Some((hist, source)) if !hist.is_empty() => {
                    rt.fx.history = hist;
                    rt.fx.history.truncate(30);
                    if rt.fx.history.len() >= 2 {
                        rt.fx.prev = Some(rt.fx.history[rt.fx.history.len() - 2].1);
                    }
                    if let Some((dia, valor)) = rt.fx.history.last().cloned() {
                        let cambio = rt.fx.prev.map(|p| {
                            if p > 0.0 {
                                (valor - p) / p * 100.0
                            } else {
                                0.0
                            }
                        });
                        rt.fx.day = Some(dia);
                        rt.fx.trm = Some(valor);
                        rt.fx.source = source;
                        rt.fx.error.clear();
                        rt.fx.updated = epoch();
                        rt.core.borrow_mut().set_fx(cambio, valor);
                    }
                }
                _ => {
                    rt.fx.error = "err1 / err2".into();
                    let idx = rt.fx_idx;
                    rt.pollers[idx].retry_ms(intervals::FX_RETRY);
                    rt.core.borrow_mut().changed("fx");
                }
            }
        });
    }

    /// Lo que las páginas de herramientas leen de los servicios.
    fn publish_tools(&mut self) {
        let now = Instant::now();
        let mut c = ToolsInfo::default();
        c.pomo = PomoInfo {
            phase: self.pomo.phase,
            running: self.pomo.running,
            active: self.pomo.active,
            left: self.pomo.left(now).max(0.0),
            cycle: self.pomo.cycle_text(),
            conf: {
                let k = &self.pomo.conf;
                (k.work as u32, k.short as u32, k.long as u32, k.every as u32, k.auto)
            },
        };
        c.reminders = self
            .reminders
            .items
            .iter()
            .map(|r| ReminderRow {
                id: r.id.clone(),
                text: r.text.clone(),
                at: r.at,
            })
            .collect();
        c.reminders_fired = self.fired.clone();
        let f = &self.fx;
        c.fx = FxInfo {
            trm: f.trm,
            prev: f.prev,
            day: f.day.clone().unwrap_or_default(),
            history: f.history.clone(),
            source: f.source.clone(),
            updated: f.updated,
            error: (!f.error.is_empty()).then(|| f.error.clone()),
        };
        let w = &self.weather;
        c.weather = WeatherInfo {
            place: w.place.as_ref().map(|p| p.1.clone()),
            city: w.city.clone(),
            data: w.parsed.clone(),
            loading: w.loading,
            error: w.missing.clone().or_else(|| w.error.clone()),
        };
        let mut core = self.core.borrow_mut();
        if core.services.tools != c {
            core.services.tools = c;
            core.changed("tools");
        }
    }

    fn check_agents(&mut self) {
        let (weak, on) = (self.weak(), self.core.borrow().is_feature("agents"));
        glib::MainContext::default().spawn_local(async move {
            // en otro hilo: mirar todos los procesos detendría la animación unos milisegundos
            let Ok(found) = gio::spawn_blocking(move || if on { agents::running(Path::new("/proc"), my_uid()) } else { Vec::new() }).await else { return };
            let Some(rt) = weak.upgrade() else { return };
            let rt = rt.borrow();
            let mut core = rt.core.borrow_mut();
            let now = if core.is_feature("agents") { found } else { Vec::new() };
            if core.services.agents_running != now {
                core.services.agents_running = now;
                core.changed("agents");
            }
        });
    }

    /// Lee el consumo en otro hilo; la cuota en vivo cada 5 min con un agente en marcha, cada 30 si no.
    fn refresh_agents(&mut self, online: bool) {
        if self.agents_busy || !self.core.borrow().is_feature("agents") {
            return;
        }
        self.agents_busy = true;
        let busy = !self.core.borrow().services.agents_running.is_empty();
        let every = if busy { 300.0 } else { 1800.0 };
        let (reader, weak) = (self.agents.clone(), self.weak());
        glib::MainContext::default().spawn_local(async move {
            let data = gio::spawn_blocking(move || {
                reader.lock().map(|mut a| a.refresh(epoch(), every, online)).ok()
            })
            .await
            .ok()
            .flatten();
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            rt.agents_busy = false;
            let Some(data) = data else { return };
            let h24 = rt.core.borrow().clock24();
            for (key, lim) in agents::due_warnings(&data, &mut rt.agents_warned, epoch()) {
                let (name, icon) = agents::name_of(key);
                let mut body = format!("Te queda {:.0} %.", (100.0 - lim.used_percent).max(0.0));
                if let Some(r) = lim.resets_at {
                    body.push_str(&format!(" Se reinicia a las {}.", crate::fmt::hm(r, h24)));
                }
                let title = format!("{name} · {:.0} % de la sesión usado", lim.used_percent);
                let mut n = Notice::card(icon, "Agentes", &title, &body);
                n.accent = Some("orange".into());
                n.cat = Some("agent");
                rt.core.borrow_mut().show_event(12.0, n);
            }
            let mut core = rt.core.borrow_mut();
            core.services.agents = data;
            core.changed("agents");
        });
    }

    fn step_wait(&mut self) {
        let home = glib::home_dir();
        let (on, codex) = {
            let core = self.core.borrow();
            (core.is_feature("agent_wait"), core.services.agents_running.contains(&"codex"))
        };
        let mut cur = Vec::new();
        if on {
            cur = agents::claude_sessions(&home.join(".claude/sessions"), Path::new("/proc"));
            if codex {
                cur.extend(agents::codex_sessions(&home.join(".codex/sessions"), epoch()));
            }
        }
        for w in self.wait.step(cur, epoch()) {
            let (name, icon) = agents::name_of(w.agent);
            let title = if w.ask { "Te está esperando" } else { "Terminó" };
            let mut n = Notice::card(icon, name, title, &w.name);
            n.accent = Some(if w.ask { "orange" } else { "green" }.into());
            n.cat = Some("agent");
            self.core.borrow_mut().show_event(if w.ask { 8.0 } else { 4.0 }, n);
        }
        self.publish_wait();
    }

    fn publish_wait(&mut self) {
        let mut core = self.core.borrow_mut();
        if core.services.agents_waiting != self.wait.waiting {
            core.services.agents_waiting = self.wait.waiting.clone();
            core.changed("agents");
        }
    }

    /// Cada texto copiado llega por `wl-paste --watch`, separado por U+001E.
    #[cfg(not(windows))]
    fn watch_clipboard(me: &Rc<RefCell<Self>>) {
        const SCRIPT: &str = "wl-paste -l 2>/dev/null | grep -q x-kde-passwordManagerHint && exit 0; cat; printf '\\036'";
        let argv = ["wl-paste", "-n", "-t", "text", "--watch", "sh", "-c", SCRIPT].map(std::ffi::OsStr::new);
        let Ok(proc) = gio::Subprocess::newv(&argv, gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE) else {
            return;
        };
        let Some(out) = proc.stdout_pipe() else { return };
        me.borrow_mut().clip_watch = Some(proc);
        fn read(stream: gio::DataInputStream, weak: Weak<RefCell<Runtime>>) {
            let s = stream.clone();
            stream.read_upto_async(&[0x1e], glib::Priority::DEFAULT, None::<&gio::Cancellable>, move |r| {
                let Ok(bytes) = r else { return };
                let text = String::from_utf8_lossy(&bytes).into_owned();
                let _ = gio::prelude::DataInputStreamExt::read_byte(&s, None::<&gio::Cancellable>);
                let Some(rt) = weak.upgrade() else { return };
                rt.borrow_mut().add_clipboard(&text);
                read(s, weak);
            });
        }
        read(gio::DataInputStream::new(&out), Rc::downgrade(me));
    }

    /// El `Weak` se inicializa en `start`; si falla el `upgrade`, el callback sale sin ciclo fuerte.
    fn weak(&self) -> Weak<RefCell<Runtime>> {
        self.me.clone()
    }
}

/// Portapapeles dev con fechas en hora local: «lun 21 dic 2026, 10:00:00 (UTC-05)».
fn clip_inspect(text: &str) -> Vec<crate::services::devclip::Out> {
    let date = |ts: f64| {
        glib::DateTime::from_unix_local(ts as i64)
            .and_then(|d| d.format("%a %-d %b %Y, %H:%M:%S (UTC%:z)"))
            .map(|s| s.to_string())
            .unwrap_or_default()
    };
    let iso = |s: &str| {
        let local = glib::TimeZone::local();
        glib::DateTime::from_iso8601(s, Some(&local)).ok().map(|d| d.to_unix() as f64)
    };
    crate::services::devclip::inspect(text, &date, &iso)
}

/// Copia con `wl-copy`: el texto va por la entrada estándar, no en los argumentos.
#[cfg(windows)]
fn copy_text(text: String) {
    let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
    clipboard.set_text(&text);
    clipboard.store();
}

#[cfg(not(windows))]
fn copy_text(text: String) {
    gio::spawn_blocking(move || {
        use std::io::Write;
        let child = exec::command("wl-copy")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut c) = child {
            if let Some(mut i) = c.stdin.take() {
                let _ = i.write_all(text.as_bytes());
            }
            let _ = c.wait();
        }
    });
}

/// Si el agente corre en Konsole, deja delante su pestaña (por D-Bus de Konsole).
#[cfg(not(windows))]
fn konsole_tab(chain: &[u32]) {
    let q = |args: &[&str]| exec::output("qdbus6", args, &[]).ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    for k in chain {
        let comm = std::fs::read_to_string(format!("/proc/{k}/comm")).unwrap_or_default();
        if comm.trim() != "konsole" {
            continue;
        }
        let svc = format!("org.kde.konsole-{k}");
        let Some(paths) = q(&[&svc]) else { continue };
        let mut sessions = Vec::new();
        for w in paths.lines().filter(|l| l.starts_with("/Windows/") && l[9..].chars().all(|c| c.is_ascii_digit())) {
            let Some(list) = q(&[&svc, w, "org.kde.konsole.Window.sessionList"]) else { continue };
            for sid in list.lines().filter_map(|l| l.trim().parse::<i32>().ok()) {
                let pid = q(&[&svc, &format!("/Sessions/{sid}"), "org.kde.konsole.Session.processId"]).and_then(|p| p.parse::<u32>().ok());
                if let Some(pid) = pid {
                    sessions.push((w.to_string(), sid, pid));
                }
            }
        }
        if let Some((w, sid)) = agents::konsole_pick(chain, &sessions) {
            q(&[&svc, &w, "org.kde.konsole.Window.setCurrentSession", &sid.to_string()]);
            return;
        }
    }
}

/// Carga un script en KWin por D-Bus, lo ejecuta y lo descarga.
#[cfg(not(windows))]
fn kwin_run(script: &str) {
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    let path = format!("{dir}/isla-foco.js");
    if write_private(Path::new(&path), script.as_bytes()).is_err() {
        return;
    }
    let q = |args: &[&str]| exec::output("qdbus6", args, &[]).ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let name = "isla-foco";
    q(&["org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting.unloadScript", name]);
    if let Some(id) = q(&["org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting.loadScript", &path, name]).filter(|i| i.parse::<i32>().is_ok_and(|n| n >= 0)) {
        q(&["org.kde.KWin", &format!("/Scripting/Script{id}"), "org.kde.kwin.Script.run"]);
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    q(&["org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting.unloadScript", name]);
    let _ = std::fs::remove_file(&path);
}

/// Usuario de la isla: dueño de `/proc/self` (sin `unsafe` ni libc).
fn my_uid() -> u32 {
    crate::platform::owner("/proc/self".as_ref()).unwrap_or(u32::MAX)
}

/// Estado de los servidores locales (`services/servers.py`).
#[derive(Default)]
struct Servers {
    items: std::collections::BTreeMap<u16, srv::ServerItem>,
    docker: std::collections::BTreeMap<String, srv::DockerGroup>,
    recent: Vec<srv::Recent>,
    first: bool,
    busy: bool,
    /// Puertos o claves de Docker que se detuvieron desde la isla (no es una caída).
    stopping: std::collections::HashSet<String>,
    /// Puerto → comando que se relanza cuando el puerto quede libre.
    restart: HashMap<u16, srv::Recent>,
    docker_busy: std::collections::HashSet<String>,
    /// Demonio de Docker: None si no está instalado.
    dockerd: Option<bool>,
    hint: String,
    /// Puertos que no salen como servidor (interruptor «ports»).
    ports: Vec<srv::Port>,
    /// Contenedores en bucle de reinicio ya avisados.
    restarting: std::collections::HashSet<String>,
}

/// Sistemas: unidades systemd caídas, discos y hosts vigilados.
#[derive(Default)]
struct Ops {
    failed: Vec<ops::Failed>,
    /// Ya hubo una lectura: lo caído antes de arrancar la isla no se avisa.
    units_seen: bool,
    disks: Vec<ops::Disk>,
    warned: std::collections::HashSet<String>,
    heavy: Vec<(String, u64)>,
    /// (texto guardado, estado)
    hosts: Vec<(String, ops::Host)>,
    busy: bool,
    hint: String,
}

/// Repos vigilados (`services/gitwatch.py`), sin las cuentas de GitHub.
#[derive(Default)]
struct Git {
    folders: Vec<String>,
    ignored: Vec<String>,
    repos: Vec<gw::RepoStatus>,
    busy: bool,
    last_fetch: f64,
    updated: Option<f64>,
    behind: HashMap<String, u32>,
    ahead_since: HashMap<String, f64>,
    ahead_warned: std::collections::HashSet<String>,
    msg: Option<(String, &'static str)>,
    syncing: std::collections::BTreeMap<String, &'static str>,
    /// Repo con actividad más reciente (cambio de contexto).
    active: Option<String>,
    /// Motor de proyectos: repo abierto y su detalle.
    open_repo: Option<String>,
    detail: Option<crate::dev::repo::RepoDetail>,
    /// Carpetas comunes que existen (se buscan repos en ellas, sin `git fetch`).
    auto_roots: Vec<String>,
}

const AHEAD_GRACE: f64 = 15.0 * 60.0;
const FETCH_EVERY: f64 = 5.0 * 60.0;

fn git_out(repo: &str, args: &[&str], timeout_fetch: bool) -> Option<String> {
    let env = gw::auth_env(None, false);
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut env = env;
    env.push(("GIT_OPTIONAL_LOCKS", "0")); // leer sin reescribir el index: su fecha dice cuándo trabajaste
    let mut argv = vec!["-C", repo];
    argv.extend_from_slice(args);
    let _ = timeout_fetch; // shortcut: sin tope de tiempo propio; `GIT_SSH_COMMAND` ya corta a los 8 s
    let o = exec::output("git", &argv, &env).ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// Estado de un repo: `git status` más stash, remoto y último commit.
fn repo_status(repo: &str) -> gw::RepoStatus {
    let name = Path::new(repo).file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let Some(out) = git_out(repo, &["status", "--porcelain=v2", "--branch"], false) else {
        return gw::RepoStatus { path: repo.into(), name, error: Some("no se pudo leer".into()), ..Default::default() };
    };
    let mut s = gw::parse_status(&out);
    s.path = repo.into();
    s.name = name;
    s.merging = git_out(repo, &["rev-parse", "-q", "--verify", "MERGE_HEAD"], false).is_some();
    let stashes = git_out(repo, &["stash", "list", "--format=%gd%x1f%H%x1f%gs%x1f%ct"], false).unwrap_or_default();
    s.stash = gw::parse_stashes(&stashes).len() as u32;
    if let Some(up) = s.upstream.clone() {
        let remote = up.split('/').next().unwrap_or("");
        s.remote = git_out(repo, &["remote", "get-url", remote], false).map(|r| r.trim().to_string());
        s.slug = s.remote.as_deref().and_then(gw::github_slug);
    }
    if let Some(log) = git_out(repo, &["log", "-1", "--format=%ct%x09%s"], false) {
        if let Some((ts, msg)) = log.trim().split_once('\t') {
            s.last_ts = ts.parse().ok();
            s.last_msg = msg.into();
        }
    }
    s.kind = crate::dev::repo::kind(Path::new(repo)).map(String::from);
    s
}

/// Todo lo que muestra el motor de proyectos de un repo.
fn repo_detail(p: &str) -> crate::dev::repo::RepoDetail {
    use crate::dev::repo;
    let st = repo_status(p);
    let files = git_out(p, &["status", "--porcelain=v1", "-z"], false).map(|o| repo::parse_porcelain_z(&o)).unwrap_or_default();
    let fmt = "--format=%(refname:short)%1f%(HEAD)%1f%(upstream:short)%1f%(upstream:track)";
    let branches = git_out(p, &["for-each-ref", fmt, "refs/heads"], false).map(|o| repo::parse_branch_rows(&o)).unwrap_or_default();
    let unpushed: Vec<String> = if st.upstream.is_some() {
        git_out(p, &["rev-list", "-n", "200", "@{u}..HEAD"], false).unwrap_or_default().lines().map(String::from).collect()
    } else {
        Vec::new()
    };
    let log = git_out(p, &["log", "-n", "30", "--format=%H%x1f%s%x1f%an%x1f%ct"], false)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\x1f').collect();
            (f.len() >= 4).then(|| repo::LogRow {
                sha: f[0].chars().take(7).collect(),
                subject: f[1].into(),
                author: f[2].into(),
                ts: f[3].parse().ok(),
                unpushed: st.upstream.is_none() || unpushed.iter().any(|u| u == f[0]),
            })
        })
        .collect();
    let base = git_out(p, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"], false)
        .map(|b| b.trim().trim_start_matches("origin/").to_string())
        .filter(|b| !b.is_empty())
        .or_else(|| ["main", "master"].iter().find(|b| branches.iter().any(|r| r.name == **b)).map(|b| b.to_string()))
        .unwrap_or_else(|| "main".into());
    let stashes = git_out(p, &["stash", "list", "--format=%gd%x1f%s"], false).map(|o| repo::parse_stashes(&o)).unwrap_or_default();
    let remote_only = git_out(p, &["for-each-ref", "--format=%(refname:short)", "refs/remotes"], false)
        .map(|o| repo::remote_only(&o, &branches))
        .unwrap_or_default();
    repo::RepoDetail {
        stashes,
        remote_only,
        merging: st.merging,
        path: p.into(),
        name: st.name.clone(),
        kind: st.kind.clone(),
        slug: st.slug.clone(),
        branch: st.branch.clone().unwrap_or_default(),
        upstream: st.upstream.clone(),
        ahead: st.ahead,
        behind: st.behind,
        base,
        files,
        branches,
        log,
    }
}

/// Orden de git que cambia el repo (con las credenciales de gh para push/pull): (salió bien, última línea).
fn git_run(repo: &str, args: &[String]) -> (bool, String) {
    let env = gw::auth_env(None, true);
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut argv = vec!["-C", repo];
    argv.extend(args.iter().map(String::as_str));
    match exec::output("git", &argv, &env) {
        Ok(o) => {
            let text = if o.stderr.is_empty() { o.stdout } else { o.stderr };
            let text = String::from_utf8_lossy(&text);
            let line = if text.contains("Author identity unknown") || text.contains("Please tell me who you are") {
                "git no sabe tu nombre: configúralo con git config --global user.name y user.email".to_string()
            } else {
                text.trim().lines().filter(|l| !l.trim().is_empty()).last().unwrap_or("").to_string()
            };
            (o.status.success(), line)
        }
        Err(e) => (false, e.to_string()),
    }
}

fn changes(s: &gw::RepoStatus) -> u32 {
    s.staged + s.modified + s.untracked + s.conflicts
}

impl Runtime {
    /// `ss` y `docker ps` en otro hilo; avisa cuando un servidor arranca o se cae.
    fn scan_servers(&mut self, manual: bool) {
        if !self.core.borrow().is_feature("servers") {
            if !self.sv.items.is_empty() || !self.sv.docker.is_empty() {
                self.sv.items.clear();
                self.sv.docker.clear();
                self.publish_dev();
            }
            return;
        }
        if self.sv.busy {
            return;
        }
        self.sv.busy = true;
        if manual {
            self.sv.hint = "Escaneando puertos…".into();
            self.publish_dev();
        }
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let got = gio::spawn_blocking(|| {
                let ss = srv::listening()?;
                let (items, ports) = (srv::parse_ss(&ss, &srv::SysProc), srv::parse_ports(&ss));
                const FMT: &str = "{{.ID}}\t{{.Names}}\t{{.State}}\t{{.Ports}}\t{{.Label \"com.docker.compose.project\"}}\t{{.Label \"com.docker.compose.service\"}}\t{{.Image}}";
                let docker = exec::output("docker", &["ps", "--format", FMT], &[])
                    .ok()
                    .filter(|o| o.status.success())
                    .map(|o| srv::parse_docker_ps(&String::from_utf8_lossy(&o.stdout)));
                let restarting = docker.as_deref().map(srv::restarting);
                #[cfg(windows)] // Docker Desktop: si `docker ps` responde, está en marcha
                let dockerd = exec::installed("docker").then_some(docker.is_some());
                #[cfg(not(windows))]
                let dockerd = exec::output("systemctl", &["show", "-p", "LoadState", "-p", "ActiveState", "docker.service"], &[("LANG", "C")])
                    .ok()
                    .and_then(|o| srv::dockerd_state(&String::from_utf8_lossy(&o.stdout)));
                Some((items, docker.map(|c| srv::docker_groups(&c)), ports, (restarting, dockerd)))
            })
            .await
            .ok()
            .flatten();
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            rt.sv.busy = false;
            match got {
                Some((items, docker, ports, (restarting, dockerd))) => {
                    rt.sv.dockerd = dockerd;
                    rt.apply_servers(items, docker);
                    rt.apply_ports(ports, restarting);
                    if manual {
                        let n = rt.sv.items.len() + rt.sv.docker.len();
                        rt.sv.hint = srv::scan_hint(Some(n));
                    }
                }
                None if manual => rt.sv.hint = srv::scan_hint(None),
                None => {}
            }
            rt.publish_dev();
        });
    }

    fn apply_ports(&mut self, ports: Vec<srv::Port>, restarting: Option<Vec<String>>) {
        let (show, watch) = {
            let c = self.core.borrow();
            (c.is_feature("ports"), c.is_feature("containers"))
        };
        let shown = |p: &srv::Port| self.sv.items.contains_key(&p.port) || self.sv.docker.values().any(|g| g.ports.contains(&p.port));
        self.sv.ports = if show { ports.into_iter().filter(|p| !shown(p)).collect() } else { Vec::new() };
        if let Some(now) = restarting {
            let new: Vec<String> = now.iter().filter(|n| !self.sv.restarting.contains(*n)).cloned().collect();
            for n in new.iter().filter(|_| watch) {
                self.server_event("crash", n, None);
            }
            self.sv.restarting = now.into_iter().collect();
        }
    }

    /// SIGTERM al dueño de un puerto, si sigue siendo el mismo proceso (lo confirmó el usuario).
    fn port_kill(&mut self, port: u16) {
        let Some(pid) = self.sv.ports.iter().find(|p| p.port == port).and_then(|p| p.pid) else { return };
        self.sv.hint = format!("Cerrando el puerto {port}…");
        self.publish_dev();
        std::thread::spawn(move || {
            // el número de puerto pudo pasar a otro proceso: solo se cierra si el pid sigue ahí
            let still = srv::listening().is_some_and(|ss| srv::parse_ports(&ss).iter().any(|p| p.port == port && p.pid == Some(pid)));
            if still {
                #[cfg(windows)]
                crate::platform::win::process::kill(pid, None);
                #[cfg(not(windows))]
                let _ = std::process::Command::new("/bin/kill").args(["-TERM", "--", &pid.to_string()]).status();
            }
        });
    }

    fn docker_logs(&mut self, key: &str) {
        let Some(argv) = self.sv.docker.get(key).and_then(srv::logs_argv) else { return };
        // los nombres ya están validados: sin espacios ni comillas
        #[cfg(windows)]
        if crate::platform::win::open_with(&exec::find(&argv[0]).to_string_lossy(), &argv[1..].join(" ")) {
            return;
        }
        let which = |n: &str| glib::find_program_in_path(n).map(|p| p.display().to_string());
        let home = glib::home_dir().display().to_string();
        if !crate::dev::terminal::terminal_argv(&home, &argv, which).is_some_and(|t| launch(&t)) {
            self.sv.hint = "No encontré una terminal para ver los logs".into();
            self.publish_dev();
        }
    }

    fn scan_units(&mut self) {
        if !self.core.borrow().is_feature("units") {
            self.ops.units_seen = false;
            self.ops.failed.clear();
            return self.publish_ops();
        }
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            #[cfg(windows)]
            let read = gio::spawn_blocking(crate::platform::win::system::failed_services).await.ok().flatten();
            #[cfg(not(windows))]
            let read = gio::spawn_blocking(|| {
                let run = |user: bool| {
                    let scope = if user { "--user" } else { "--system" };
                    let o = exec::output("systemctl", &[scope, "--failed", "--no-legend", "--plain"], &[("LANG", "C")]).ok()?;
                    o.status.success().then(|| ops::parse_failed(&String::from_utf8_lossy(&o.stdout), user))
                };
                // si systemctl falla no se toca la lista: un error no es «todo arreglado»
                let mut all = run(false)?;
                all.extend(run(true)?);
                Some(all)
            })
            .await
            .ok()
            .flatten();
            let (Some(now), Some(rt)) = (read, weak.upgrade()) else { return };
            let mut rt = rt.borrow_mut();
            if rt.ops.units_seen {
                for f in now.iter().filter(|f| !rt.ops.failed.contains(f)) {
                    let mut core = rt.core.borrow_mut();
                    EventRouter::new(&mut *core).unit_failed(f);
                }
            }
            rt.ops.units_seen = true;
            rt.ops.failed = now;
            rt.publish_ops();
        });
    }

    /// Solo unidades de la lista: el nombre llega de la interfaz.
    fn listed_unit(&self, unit: &str, user: bool) -> Option<ops::Failed> {
        self.ops.failed.iter().find(|f| f.unit == unit && f.user == user && ops::valid_unit(&f.unit)).cloned()
    }

    fn in_terminal(&mut self, argv: &[String]) {
        let which = |n: &str| glib::find_program_in_path(n).map(|p| p.display().to_string());
        let home = glib::home_dir().display().to_string();
        if !crate::dev::terminal::terminal_argv(&home, argv, which).is_some_and(|t| launch(&t)) {
            self.ops.hint = "No encontré una terminal".into();
            self.publish_ops();
        }
    }

    fn unit_logs(&mut self, unit: &str, user: bool) {
        if let Some(f) = self.listed_unit(unit, user) {
            self.in_terminal(&ops::logs_argv(&f));
        }
    }

    fn unit_restart(&mut self, unit: &str, user: bool) {
        let Some(f) = self.listed_unit(unit, user) else { return };
        if !user {
            return self.in_terminal(&ops::restart_argv(&f.unit));
        }
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let _ = gio::spawn_blocking(move || exec::output("systemctl", &["--user", "restart", "--", &f.unit], &[])).await;
            if let Some(rt) = weak.upgrade() {
                rt.borrow_mut().scan_units();
            }
        });
    }

    fn scan_disks(&mut self) {
        if !self.core.borrow().is_feature("disk") {
            self.ops.disks.clear();
            self.ops.heavy.clear();
            return self.publish_ops();
        }
        let mut warned = self.ops.warned.clone();
        let home = glib::home_dir();
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let read = gio::spawn_blocking(move || {
                let disks = read_disks()?;
                let new = ops::disk_alerts(&disks, &mut warned);
                let mut heavy = Vec::new();
                if !new.is_empty() {
                    let dirs: Vec<String> = ops::HEAVY.iter().map(|d| home.join(d)).filter(|p| p.is_dir()).map(|p| p.display().to_string()).collect();
                    let mut argv = vec!["-sxb", "--"];
                    argv.extend(dirs.iter().map(String::as_str));
                    // du sale con error si no puede leer algo, pero lo que midió vale
                    if let Ok(o) = exec::output("du", &argv, &[]) {
                        let h = home.display().to_string();
                        heavy = ops::parse_du(&String::from_utf8_lossy(&o.stdout))
                            .into_iter()
                            .map(|(p, b)| (p.replacen(&h, "~", 1), b))
                            .collect();
                    }
                }
                Some((disks, warned, new, heavy))
            })
            .await
            .ok()
            .flatten();
            let (Some((disks, warned, new, heavy)), Some(rt)) = (read, weak.upgrade()) else { return };
            let mut rt = rt.borrow_mut();
            if !new.is_empty() {
                rt.ops.heavy = heavy;
            } else if !disks.iter().any(|d| d.used_pct >= ops::DISK_WARN) {
                rt.ops.heavy.clear();
            }
            for d in &new {
                let mut core = rt.core.borrow_mut();
                EventRouter::new(&mut *core).disk_full(d, &rt.ops.heavy);
            }
            rt.ops.disks = disks;
            rt.ops.warned = warned;
            rt.publish_ops();
        });
    }

    fn check_hosts(&mut self) {
        if !self.core.borrow().is_feature("hosts") || self.ops.hosts.is_empty() || self.ops.busy {
            return;
        }
        self.ops.busy = true;
        let names: Vec<String> = self.ops.hosts.iter().map(|(n, _)| n.clone()).collect();
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let res = gio::spawn_blocking(move || {
                // en paralelo: un host caído tarda 5 s y no debe retrasar a los demás
                std::thread::scope(|s| {
                    let jobs: Vec<_> = names
                        .iter()
                        .map(|n| s.spawn(move || (n.clone(), ops::parse_target(n).ok_or_else(|| "no válido".to_string()).and_then(|t| ops::check(&t)))))
                        .collect();
                    jobs.into_iter().filter_map(|j| j.join().ok()).collect::<Vec<_>>()
                })
            })
            .await
            .unwrap_or_default();
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            let rt = &mut *rt;
            rt.ops.busy = false;
            for (n, r) in res {
                // pudo quitarse mientras se comprobaba
                let Some((_, h)) = rt.ops.hosts.iter_mut().find(|(k, _)| *k == n) else { continue };
                if let Some(kind) = ops::host_step(h, r) {
                    let err = h.error.clone();
                    let mut core = rt.core.borrow_mut();
                    EventRouter::new(&mut *core).host(kind == "up", &n, err.as_deref());
                }
            }
            rt.publish_ops();
        });
    }

    fn host_add(&mut self, text: &str) {
        let t = text.trim();
        self.ops.hint = if ops::parse_target(t).is_none() {
            format!("No entiendo «{t}»: usa https://…, host:puerto o un host")
        } else if self.ops.hosts.iter().any(|(n, _)| n == t) {
            "Ya lo vigilas".into()
        } else if self.ops.hosts.len() >= 20 {
            "Máximo 20 hosts".into()
        } else {
            self.ops.hosts.push((t.to_string(), ops::Host { name: t.to_string(), ..Default::default() }));
            self.save_dev();
            String::new()
        };
        self.publish_ops();
        self.check_hosts();
    }

    fn publish_ops(&mut self) {
        let info = crate::pages::data::OpsInfo {
            failed: self.ops.failed.clone(),
            disks: self.ops.disks.clone(),
            heavy: self.ops.heavy.clone(),
            hosts: self.ops.hosts.iter().map(|(_, h)| h.clone()).collect(),
            hint: self.ops.hint.clone(),
        };
        let mut core = self.core.borrow_mut();
        if core.services.ops != info {
            core.services.ops = info;
            core.changed("ops");
        }
    }

    /// Suspende o reanuda el demonio de Docker (lo pidió el usuario; polkit pide la contraseña).
    fn dockerd(&mut self, on: bool) {
        if self.sv.dockerd.is_none() {
            return;
        }
        self.sv.hint = if on { "Reanudando Docker…" } else { if cfg!(windows) { "Suspendiendo Docker…" } else { "Suspendiendo Docker… (puede pedir tu contraseña)" } }.into();
        self.publish_dev();
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let r = gio::spawn_blocking(move || {
                let [cmd, args @ ..] = srv::dockerd_argv(on);
                exec::output(cmd, &args, &[("LANG", "C")])
            })
            .await;
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            rt.sv.hint = match r {
                Ok(Ok(o)) if o.status.success() => (if on { "Docker en marcha" } else { "Docker suspendido: libera su memoria" }).into(),
                Ok(Ok(o)) => {
                    let err = String::from_utf8_lossy(&o.stderr);
                    format!("No se pudo: {}", err.lines().next().unwrap_or("¿cancelaste la contraseña?"))
                }
                _ => format!("No se pudo ejecutar {}", srv::dockerd_argv(on)[0]),
            };
            rt.scan_servers(false);
            rt.publish_dev();
        });
    }

    fn server_event(&mut self, kind: &str, name: &str, port: Option<u16>) {
        let mut core = self.core.borrow_mut();
        EventRouter::new(&mut *core).server(kind, name, port);
    }

    fn apply_servers(
        &mut self,
        items: std::collections::BTreeMap<u16, srv::ServerItem>,
        docker: Option<std::collections::BTreeMap<String, srv::DockerGroup>>,
    ) {
        let mut items = items;
        if let Some(mut docker) = docker {
            for key in &self.sv.docker_busy {
                if let (Some(old), false) = (self.sv.docker.get(key), docker.contains_key(key)) {
                    docker.insert(key.clone(), old.clone()); // se está reiniciando o deteniendo
                }
            }
            items = srv::without_docker(&items, &docker);
            if !self.sv.first {
                for (k, g) in &docker {
                    if !self.sv.docker.contains_key(k) {
                        self.server_event("up", &g.name, g.port);
                    }
                }
                let gone: Vec<srv::DockerGroup> =
                    self.sv.docker.iter().filter(|(k, _)| !docker.contains_key(*k)).map(|(_, g)| g.clone()).collect();
                for g in gone {
                    if self.sv.stopping.remove(&g.key) {
                        self.server_event("stopped", &g.name, g.port);
                    } else {
                        self.remember(srv::recent_of_docker(&g));
                        self.server_event("down", &g.name, g.port);
                    }
                }
            }
            self.sv.docker = docker;
        }
        if !self.sv.first {
            for (port, s) in &items {
                if !self.sv.items.contains_key(port) {
                    self.server_event("up", &s.name, Some(*port));
                }
            }
            let gone: Vec<srv::ServerItem> =
                self.sv.items.iter().filter(|(p, _)| !items.contains_key(*p)).map(|(_, s)| s.clone()).collect();
            for s in gone {
                let key = s.port.to_string();
                if let Some(entry) = self.sv.restart.remove(&s.port) {
                    self.sv.stopping.remove(&key);
                    let (ok, _msg) = srv::launch(&entry, &logs_dir());
                    self.server_event(if ok { "restarting" } else { "failed" }, &s.name, Some(s.port));
                } else if self.sv.stopping.remove(&key) {
                    self.server_event("stopped", &s.name, Some(s.port));
                } else {
                    if let Some(r) = srv::recent_of(&s) {
                        self.remember(r);
                    }
                    self.server_event("down", &s.name, Some(s.port));
                }
            }
        }
        self.sv.first = false;
        self.sv.items = items;
    }

    fn remember(&mut self, entry: srv::Recent) {
        self.sv.recent = srv::remember(std::mem::take(&mut self.sv.recent), entry, epoch());
        self.save_dev();
    }

    /// Detiene (SIGTERM) y recuerda cómo se arrancó; con `again`, lo relanza al quedar libre el puerto.
    fn server_stop(&mut self, port: u16, again: bool) {
        let Some(s) = self.sv.items.get(&port).cloned() else { return };
        let Some(pid) = s.pid else { return };
        let entry = srv::recent_of(&s);
        if let Some(e) = entry.clone() {
            self.remember(e);
        }
        if again {
            let Some(e) = entry else {
                self.sv.hint = "No sé cómo se arrancó este servidor".into();
                return self.publish_dev();
            };
            self.sv.restart.insert(port, e);
        }
        self.sv.stopping.insert(port.to_string());
        let spec = s.spec.clone().unwrap_or(srv::LaunchSpec { top: pid, pid, ..Default::default() });
        std::thread::spawn(move || srv::terminate(&spec));
    }

    fn docker_verb(&mut self, key: &str, verb: &'static str) {
        let Some(g) = self.sv.docker.get(key).cloned() else { return };
        let Some(argv) = srv::docker_argv(verb, &g.containers) else { return };
        if verb == "stop" {
            self.remember(srv::recent_of_docker(&g));
            self.sv.stopping.insert(key.to_string());
        } else {
            self.server_event("restarting", &g.name, g.port);
        }
        self.sv.docker_busy.insert(key.to_string());
        let (weak, key) = (self.weak(), key.to_string());
        glib::MainContext::default().spawn_local(async move {
            let ok = gio::spawn_blocking(move || {
                let args: Vec<&str> = argv[1..].iter().map(String::as_str).collect();
                exec::output("docker", &args, &[]).is_ok_and(|o| o.status.success())
            })
            .await
            .unwrap_or(false);
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            rt.sv.docker_busy.remove(&key);
            if !ok {
                rt.sv.stopping.remove(&key);
                rt.server_event("failed", &g.name, g.port);
            }
            rt.scan_servers(false);
        });
    }

    fn relaunch(&mut self, i: usize) {
        let Some(r) = self.sv.recent.get(i).cloned() else {
            self.sv.hint = "⚠ Ya no está en la lista".into();
            return self.publish_dev();
        };
        if !r.docker.is_empty() {
            let Some(argv) = srv::docker_argv("start", &r.docker) else {
                self.sv.hint = "⚠ Nombre de contenedor no válido".into();
                return self.publish_dev();
            };
            run_bg(argv);
            self.sv.hint = format!("Arrancando {} (docker start)", r.name);
        } else {
            let (ok, msg) = srv::launch(&r, &logs_dir());
            self.sv.hint = if ok { msg } else { format!("⚠ {msg}") };
            if !ok {
                return self.publish_dev();
            }
        }
        self.remember(r);
        let weak = self.weak();
        glib::timeout_add_local_once(Duration::from_millis(1500), move || {
            if let Some(rt) = weak.upgrade() {
                rt.borrow_mut().scan_servers(false); // que aparezca al arrancar
            }
        });
        self.publish_dev();
    }

    /// Lee los repos de las carpetas vigiladas en otro hilo; `git fetch` cada 5 min.
    fn scan_git(&mut self, _manual: bool) {
        if !self.core.borrow().is_feature("git") || self.git.busy {
            return;
        }
        self.git.busy = true;
        let fetch = epoch() - self.git.last_fetch > FETCH_EVERY;
        let (folders, ignored) = (self.git.folders.clone(), self.git.ignored.clone());
        // identificador de proyectos: también las carpetas comunes que existan
        let mine: Vec<std::path::PathBuf> = folders.iter().map(|f| gw::expand(f)).collect();
        let auto: Vec<String> = crate::dev::repo::AUTO_ROOTS
            .iter()
            .filter(|r| {
                let p = gw::expand(r);
                p.is_dir() && !mine.iter().any(|m| p.starts_with(m))
            })
            .map(|r| r.to_string())
            .collect();
        self.git.auto_roots = auto.clone();
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let repos = gio::spawn_blocking(move || {
                let mut repos: Vec<String> = Vec::new();
                for f in &folders {
                    for r in gw::find_repos(f, 4) {
                        if !ignored.contains(&r) && !repos.contains(&r) {
                            repos.push(r);
                        }
                    }
                }
                // a red solo van los de tus carpetas: los encontrados solos no se tocan
                let fetchable = repos.len();
                for f in &auto {
                    for r in gw::find_repos(f, 3) {
                        if !ignored.contains(&r) && !repos.contains(&r) {
                            repos.push(r);
                        }
                    }
                }
                if fetch {
                    for r in &repos[..fetchable] {
                        let url = git_out(r, &["remote", "get-url", "origin"], false).unwrap_or_default();
                        if gw::network_remote(&url) {
                            git_out(r, &["fetch", "--quiet", "--no-tags", "--prune", "origin"], true);
                        }
                    }
                }
                repos.iter().map(|r| repo_status(r)).collect::<Vec<_>>()
            })
            .await
            .unwrap_or_default();
            let Some(rt) = weak.upgrade() else { return };
            rt.borrow_mut().apply_git(repos, fetch);
        });
    }

    fn apply_git(&mut self, mut repos: Vec<gw::RepoStatus>, fetched: bool) {
        let now = epoch();
        self.git.busy = false;
        self.load_detail();
        if fetched {
            self.git.last_fetch = now;
        }
        for s in &repos {
            let old = self.git.behind.insert(s.path.clone(), s.behind);
            let up = s.upstream.clone().unwrap_or_default();
            let branch = s.branch.clone().unwrap_or_default();
            if old.is_some_and(|o| s.behind > o) {
                let mut core = self.core.borrow_mut();
                EventRouter::new(&mut *core).git("behind", &s.name, s.behind, &up, &s.path, &branch);
            }
            if s.ahead > 0 && s.upstream.is_some() {
                let since = *self.git.ahead_since.entry(s.path.clone()).or_insert(now);
                if now - since >= AHEAD_GRACE && self.git.ahead_warned.insert(s.path.clone()) {
                    let mut core = self.core.borrow_mut();
                    EventRouter::new(&mut *core).git("ahead", &s.name, s.ahead, &up, &s.path, &branch);
                }
            } else {
                self.git.ahead_since.remove(&s.path);
                self.git.ahead_warned.remove(&s.path);
            }
        }
        // con algo pendiente primero; después por nombre
        repos.sort_by_key(|s| {
            let idle = s.error.is_none() && changes(s) == 0 && s.ahead == 0 && s.behind == 0 && s.stash == 0;
            (idle, s.name.to_lowercase())
        });
        self.git.repos = repos;
        self.git.updated = Some(now);
        self.publish_dev();
    }

    fn git_add(&mut self, path: &str) {
        let path = path.trim();
        if path.is_empty() {
            return self.git_msg("Escribe la ruta de la carpeta", "orange");
        }
        let full = gw::expand(path);
        let p = gw::short(&full.display().to_string());
        let err = if !full.is_dir() {
            Some("No existe esa carpeta")
        } else if self.git.folders.iter().any(|f| gw::expand(f) == full) {
            Some("Ya la estoy vigilando")
        } else if gw::find_repos(&p, 4).is_empty() {
            Some("No encontré repos git ahí")
        } else {
            None
        };
        match err {
            Some(e) => self.git_msg(&format!("{e}: {p}"), "orange"),
            None => {
                self.git.folders.push(p.clone());
                self.git_msg(&format!("Vigilando {p}"), "green");
            }
        }
    }

    /// Mensaje de la página Proyectos; los cambios de carpetas se guardan y se vuelve a leer.
    fn git_msg(&mut self, text: &str, accent: &'static str) {
        self.git.msg = Some((text.into(), accent));
        self.save_dev();
        self.publish_dev();
        self.scan_git(false);
    }

    fn open_editor(&self, path: &str) {
        #[cfg(windows)]
        if crate::platform::win::editor().is_some_and(|ed| launch(&[ed.to_string_lossy().into_owned(), path.to_string()])) {
            return;
        }
        #[cfg(not(windows))]
        for ed in ["code", "cursor", "codium", "subl"] {
            if glib::find_program_in_path(ed).is_some() && launch(&[ed.to_string(), path.to_string()]) {
                return;
            }
        }
        let uri = gio::File::for_path(path).uri();
        self.core.borrow_mut().open_uri(&uri);
    }

    /// Guarda en la configuración lo que es de estos servicios (el resto lo guarda la ventana).
    fn save_dev(&self) {
        let file = self.config_dir.join("config.json");
        let mut c = Config::load(&file);
        c.servers_recent = self.sv.recent.iter().map(srv::recent_json).collect();
        c.git_folders = self.git.folders.clone();
        c.git_ignored = self.git.ignored.clone();
        c.watch_hosts = self.ops.hosts.iter().map(|(n, _)| n.clone()).collect();
        c.presence = self.presence_conf.clone();
        if let Err(e) = c.save(&file) {
            eprintln!("No se pudo guardar la configuración de la isla: {e}");
        }
    }

    fn publish_dev(&mut self) {
        let mut rows: Vec<srv::ServerItem> = self.sv.items.values().cloned().collect();
        rows.sort_by_key(|s| (!s.mine, s.port));
        let keep = srv::stopped(&self.sv.recent, &self.sv.items, &self.sv.docker);
        let info = crate::pages::data::DevInfo {
            servers: rows,
            docker: self.sv.docker.values().cloned().collect(),
            stopped: keep.into_iter().map(|i| (i, self.sv.recent[i].clone())).collect(),
            hint: self.sv.hint.clone(),
            repos: self.git.repos.clone(),
            folders: self
                .git
                .folders
                .iter()
                .map(|f| {
                    let root = gw::expand(f).display().to_string();
                    let n = self
                        .git
                        .repos
                        .iter()
                        .filter(|r| Path::new(&r.path).starts_with(&root))
                        .count();
                    (f.clone(), n)
                })
                .collect(),
            ignored: self.git.ignored.clone(),
            git_updated: self.git.updated,
            git_msg: self.git.msg.clone(),
            syncing: self.git.syncing.iter().map(|(k, v)| (k.clone(), *v)).collect(),
            gh: self.gh_info(),
            ports: self.sv.ports.clone(),
            dockerd: self.sv.dockerd,
            detail: self.git.detail.clone(),
            auto_roots: self.git.auto_roots.clone(),
            context: self.git.active.as_deref().and_then(|p| crate::dev::context::context(&self.git.repos, p, &self.gh.mine)),
            ci: {
                let mut v: Vec<ci::Item> = self.ci.items.values().flatten().cloned().collect();
                v.sort_by(|a, b| (&a.slug, &a.branch).cmp(&(&b.slug, &b.branch)));
                v
            },
        };
        let mut core = self.core.borrow_mut();
        if core.services.dev != info {
            core.services.dev = info;
            core.changed("dev");
        }
    }
}

fn logs_dir() -> PathBuf {
    glib::home_dir().join(".cache/isla-dinamica/servers")
}

/// GitHub con `gh` (su propia sesión: la isla nunca ve el token).
#[derive(Default)]
struct Gh {
    state: &'static str,
    login: Option<String>,
    accounts: Vec<String>,
    review: Vec<gh::Pr>,
    mine: Vec<gh::Pr>,
    theirs: Vec<gh::Pr>,
    merged: Vec<gh::Pr>,
    inbox: Vec<gh::InboxItem>,
    loading: bool,
    updated: Option<f64>,
    msg: Option<(String, &'static str)>,
    busy: std::collections::HashSet<String>,
    access: HashMap<String, Option<Value>>,
    // None = primera carga: no avisar de lo que ya había
    known_review: Option<std::collections::HashSet<String>>,
    known_merged: Option<std::collections::HashSet<String>>,
    known_theirs: Option<std::collections::HashSet<String>>,
    seen_inbox: Option<std::collections::HashSet<String>>,
    alerted: std::collections::HashSet<String>,
    prev: HashMap<String, (Option<String>, Option<String>)>,
    deploys: HashMap<String, dp::Deploy>,
    deploy_repos: Vec<String>,
    deploy_repos_at: f64,
    deploys_at: f64,
    deploys_loading: bool,
    /// Ya hubo una primera carga (antes no se avisa de lo viejo).
    deploys_first: bool,
    /// PR abierta en su página y su detalle.
    pr_open: Option<(String, u64)>,
    pr_detail: Option<gh::PrDetail>,
}

/// CI en vivo de la rama actual de cada repo (dev/ci.rs).
#[derive(Default)]
struct Ci {
    /// (repo, rama) → último estado; None = el commit no tiene CI.
    items: HashMap<(String, String), Option<ci::Item>>,
    loading: bool,
    at: f64,
    /// Repo → cuándo se avisó, para no repetir el aviso con el CI de su PR.
    told: HashMap<String, f64>,
}

const DEPLOY_REPOS_Q: &str = "query { viewer { organizations(first: 10) { nodes { repositories(first: 20, orderBy: {field: PUSHED_AT, direction: DESC}) { nodes { nameWithOwner pushedAt isArchived } } } } repositories(first: 10, ownerAffiliations: [OWNER], orderBy: {field: PUSHED_AT, direction: DESC}) { nodes { nameWithOwner pushedAt isArchived } } } }";
const DEPLOY_FIELDS: &str = "nameWithOwner deployments(last: 4, orderBy: {field: CREATED_AT, direction: ASC}) { nodes { id environment createdAt state creator { login } commit { messageHeadline abbreviatedOid } latestStatus { state createdAt environmentUrl logUrl } } }";

/// `gh` con su sesión del llavero; Err con la última línea de error.
fn gh_run(args: &[&str]) -> Result<String, String> {
    let o = exec::output("gh", args, &[("GH_PROMPT_DISABLED", "1"), ("NO_COLOR", "1")]).map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&o.stderr);
        Err(err.trim().lines().last().unwrap_or("Falló").to_string())
    }
}

fn graphql(q: &str) -> Result<Value, String> {
    let out = gh_run(&["api", "graphql", "-f", &format!("query={q}")])?;
    serde_json::from_str::<Value>(&out).map_err(|e| e.to_string())
}

fn gh_event(p: &gh::Pr) -> crate::events::GithubEvent {
    crate::events::GithubEvent {
        repo: p.repo.clone(),
        num: p.num as u32,
        title: p.title.clone(),
        author: p.author.clone(),
        url: p.url.clone(),
        id: Some(p.id.clone()),
        ci: p.ci.clone(),
        review: p.review.clone(),
        ..Default::default()
    }
}

fn inbox_event(i: &gh::InboxItem) -> crate::events::GithubEvent {
    crate::events::GithubEvent {
        repo: i.repo.clone(),
        title: i.title.clone(),
        url: i.url.clone(),
        kind: Some(i.kind.clone()),
        reason: Some(i.reason.clone()),
        ..Default::default()
    }
}

/// Lo que trae una vuelta de GitHub (en otro hilo).
struct GhFetch {
    login: String,
    accounts: Vec<String>,
    access: HashMap<String, Option<Value>>,
    prs: Option<Value>,
    inbox: Option<Vec<gh::InboxItem>>,
}

impl Runtime {
    /// PR propias, pedidas, ajenas en tus repos y fusionadas; después la bandeja. Cada 5 min.
    fn refresh_github(&mut self) {
        if !self.core.borrow().is_feature("github") || self.gh.loading {
            return;
        }
        if !exec::installed("gh") {
            self.gh.state = "nogh";
            return self.publish_dev();
        }
        self.gh.loading = true;
        if self.gh.state.is_empty() {
            self.gh.state = "loading";
        }
        let mut slugs: Vec<String> = self.git.repos.iter().filter_map(|r| r.slug.clone()).collect();
        slugs.sort();
        slugs.dedup();
        let known = self.gh.access.clone();
        let since = glib::DateTime::now_local()
            .and_then(|d| d.add_days(-7))
            .and_then(|d| d.format("%Y-%m-%d"))
            .map(|s| s.to_string())
            .unwrap_or_default();
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let got = gio::spawn_blocking(move || -> Result<GhFetch, String> {
                let status = exec::output("gh", &["auth", "status", "--hostname", "github.com"], &[])
                    .map(|o| format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
                    .unwrap_or_default();
                let (accounts, active) = crate::dev::ghaccounts::parse_status(&status, "github.com");
                let login = match active {
                    Some(l) => l,
                    None => gh_run(&["api", "user", "--jq", ".login"])?.trim().to_string(),
                };
                let mut access = known;
                let todo: Vec<String> = slugs.iter().filter(|s| !access.contains_key(*s)).cloned().collect();
                if let Some(q) = gh::access_query(&todo).filter(|_| !todo.is_empty()) {
                    if let Ok(v) = graphql(&q) {
                        for (i, slug) in todo.iter().enumerate() {
                            let r = v.pointer(&format!("/data/r{i}")).filter(|r| !r.is_null()).cloned();
                            access.insert(slug.clone(), r);
                        }
                    }
                }
                let mine: Vec<String> = slugs
                    .iter()
                    .filter(|s| {
                        access.get(*s).and_then(|r| r.as_ref()).and_then(|r| r["viewerPermission"].as_str())
                            .is_some_and(|p| matches!(p, "ADMIN" | "MAINTAIN" | "WRITE"))
                    })
                    .cloned()
                    .collect();
                let q = gh::pr_query(&login, &mine, &since).ok_or("La cuenta de gh tiene un nombre no válido")?;
                let prs = graphql(&q)?;
                let inbox = gh_run(&["api", "notifications?per_page=30"])
                    .ok()
                    .and_then(|o| serde_json::from_str::<Value>(&o).ok())
                    .and_then(|v| v.as_array().cloned())
                    .map(|a| {
                        let now = epoch() as i64;
                        a.iter()
                            .filter(|r| r.get("unread").and_then(Value::as_bool).unwrap_or(true))
                            .map(|r| gh::inbox_item(r, now))
                            .collect()
                    });
                Ok(GhFetch { login, accounts, access, prs: Some(prs), inbox })
            })
            .await
            .unwrap_or_else(|_| Err("falló".into()));
            let Some(rt) = weak.upgrade() else { return };
            rt.borrow_mut().apply_github(got);
        });
    }

    fn apply_github(&mut self, got: Result<GhFetch, String>) {
        self.gh.loading = false;
        let f = match got {
            Ok(f) => f,
            Err(e) => {
                let low = e.to_lowercase();
                if low.contains("auth login") || low.contains("not logged") || low.contains("authentication") || low.contains("401") {
                    self.gh.state = "noauth";
                    self.gh.login = None;
                } else {
                    self.gh.state = "error";
                }
                eprintln!("github: {}", e.chars().take(200).collect::<String>());
                return self.publish_dev();
            }
        };
        let now = epoch() as i64;
        let list = |data: &Value, key: &str| -> Vec<gh::Pr> {
            data.pointer(&format!("/data/{key}/nodes"))
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|n| gh::parse_pr(n, now)).collect())
                .unwrap_or_default()
        };
        let data = f.prs.unwrap_or(Value::Null);
        let mut mine = list(&data, "mine");
        let mut review = list(&data, "review");
        let mut merged = list(&data, "merged");
        let rv: std::collections::HashSet<String> = review.iter().map(|p| p.id.clone()).collect();
        let mut theirs: Vec<gh::Pr> = list(&data, "theirs").into_iter().filter(|p| !rv.contains(&p.id)).collect();
        mine.sort_by_key(|p| -p.updated);
        review.sort_by_key(|p| -p.updated);
        theirs.sort_by_key(|p| -p.updated);
        merged.sort_by_key(|p| -p.merged.unwrap_or(0));
        if self.gh.login.as_ref().is_some_and(|l| *l != f.login) {
            // otra cuenta: lo visto de la anterior no cuenta
            self.gh = Gh::default();
        }
        self.gh.login = Some(f.login);
        self.gh.accounts = f.accounts;
        self.gh.access = f.access;
        self.gh.state = "ok";
        self.gh.updated = Some(epoch());
        let mut events: Vec<(&'static str, crate::events::GithubEvent)> = Vec::new();
        for p in &mine {
            if let Some((ci, review)) = self.gh.prev.get(&p.id) {
                let was_pending = matches!(ci.as_deref(), Some("PENDING" | "EXPECTED"));
                let told = epoch() - self.ci.told.get(&p.repo).copied().unwrap_or(0.0) < ci::TOLD_FOR;
                if was_pending && !told && matches!(p.ci.as_deref(), Some("SUCCESS" | "FAILURE" | "ERROR")) {
                    events.push(("ci", gh_event(p)));
                }
                if p.review != *review && matches!(p.review.as_deref(), Some("APPROVED" | "CHANGES_REQUESTED")) {
                    events.push(("decision", gh_event(p)));
                }
            }
        }
        self.gh.prev = mine.iter().map(|p| (p.id.clone(), (p.ci.clone(), p.review.clone()))).collect();
        let ids = |v: &[gh::Pr]| v.iter().map(|p| p.id.clone()).collect::<std::collections::HashSet<_>>();
        if let Some(k) = &self.gh.known_merged {
            events.extend(merged.iter().filter(|p| !k.contains(&p.id)).map(|p| ("merged", gh_event(p))));
        }
        self.gh.known_merged = Some(ids(&merged));
        if let Some(k) = self.gh.known_theirs.clone() {
            for p in theirs.iter().rev().filter(|p| !k.contains(&p.id)) {
                if self.gh.alerted.insert(p.url.clone()) {
                    events.push(("new_pr", gh_event(p)));
                }
            }
        }
        self.gh.known_theirs = Some(ids(&theirs));
        if let Some(k) = &self.gh.known_review {
            events.extend(review.iter().filter(|p| !k.contains(&p.id)).map(|p| ("review", gh_event(p))));
        }
        self.gh.known_review = Some(ids(&review));
        let mut summary = None;
        if let Some(mut inbox) = f.inbox {
            inbox.sort_by_key(|i| -i.updated);
            let keys: std::collections::HashSet<String> = inbox.iter().map(|i| i.key.clone()).collect();
            match &self.gh.seen_inbox {
                None if !inbox.is_empty() => summary = Some(inbox.iter().map(inbox_event).collect::<Vec<_>>()),
                None => {}
                Some(seen) => {
                    let new: Vec<&gh::InboxItem> = inbox.iter().filter(|i| !seen.contains(&i.key)).collect();
                    if new.len() > 5 {
                        summary = Some(new.iter().map(|i| inbox_event(i)).collect());
                    } else {
                        for i in new.iter().rev() {
                            self.gh.alerted.insert(i.url.clone());
                            events.insert(0, ("inbox", inbox_event(i)));
                        }
                    }
                }
            }
            self.gh.seen_inbox.get_or_insert_with(Default::default).extend(keys);
            self.gh.inbox = inbox;
        }
        (self.gh.mine, self.gh.review, self.gh.theirs, self.gh.merged) = (mine, review, theirs, merged);
        {
            let mut core = self.core.borrow_mut();
            let mut router = EventRouter::new(&mut *core);
            if let Some(items) = summary {
                router.github_summary(items.len() as u32, &items);
            }
            // las revisiones pedidas, lo más importante, quedan al final (arriba)
            for (kind, e) in &events {
                router.github(kind, e);
            }
        }
        self.publish_dev();
    }

    fn gh_info(&self) -> crate::pages::data::GhInfo {
        let now = epoch() as i64;
        let all: Vec<dp::Deploy> = self.gh.deploys.values().cloned().collect();
        crate::pages::data::GhInfo {
            state: if self.gh.state.is_empty() { "loading" } else { self.gh.state },
            login: self.gh.login.clone(),
            accounts: self.gh.accounts.clone(),
            review: self.gh.review.clone(),
            mine: self.gh.mine.clone(),
            theirs: self.gh.theirs.clone(),
            merged: self.gh.merged.clone(),
            inbox: self.gh.inbox.clone(),
            active: dp::active(&all, now),
            recent: dp::recent(&all, 8, now),
            updated: self.gh.updated,
            msg: self.gh.msg.clone(),
            busy: self.gh.busy.iter().cloned().collect(),
            pr: self.gh.pr_detail.clone().filter(|d| self.gh.pr_open.as_ref() == Some(&(d.repo.clone(), d.num))),
        }
    }

    /// Lee el detalle de la PR abierta con `gh pr view`.
    fn load_pr(&mut self) {
        let Some((repo, num)) = self.gh.pr_open.clone() else { return };
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let (r2, n) = (repo.clone(), num.to_string());
            let out = gio::spawn_blocking(move || gh_run(&["pr", "view", &n, "-R", &r2, "--json", gh::PR_FIELDS])).await;
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            match out.unwrap_or_else(|_| Err("falló".into())) {
                Ok(text) => {
                    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                    rt.gh.pr_detail = gh::parse_pr_view(&repo, num, &v);
                }
                Err(e) => rt.gh_msg(e, "red"),
            }
            rt.publish_dev();
        });
    }

    fn gh_msg(&mut self, text: String, accent: &'static str) {
        self.gh.msg = Some((text, accent));
        self.publish_dev();
    }

    /// Cambia la cuenta activa de `gh` (solo entre las que ya iniciaron sesión).
    fn gh_switch(&mut self, login: String) {
        if !self.gh.accounts.contains(&login) || !gh::valid_login(&login) {
            return;
        }
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let l = login.clone();
            let r = gio::spawn_blocking(move || gh_run(&["auth", "switch", "--hostname", "github.com", "--user", &l]))
                .await
                .unwrap_or_else(|_| Err("falló".into()));
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            match r {
                Ok(_) => {
                    rt.gh_msg(format!("Cuenta activa: @{login}"), "green");
                    rt.gh.deploy_repos.clear();
                    rt.refresh_github();
                    rt.refresh_deploys(true);
                }
                Err(e) => rt.gh_msg(e, "red"),
            }
        });
    }

    fn pr_action(&mut self, repo: String, num: u64, action: &'static str) {
        self.pr_action_body(repo, num, action, String::new());
    }

    fn pr_action_body(&mut self, repo: String, num: u64, action: &'static str, body: String) {
        let lists = [&self.gh.review, &self.gh.mine, &self.gh.theirs];
        let Some(p) = lists.iter().flat_map(|l| l.iter()).find(|p| p.repo == repo && p.num == num).cloned() else {
            return;
        };
        let info = self.gh.access.get(&repo).and_then(|r| r.clone());
        let Some(argv) = gh::pr_action_argv(&p, action, body.trim(), info.as_ref()) else { return };
        if !self.gh.busy.insert(p.url.clone()) {
            return;
        }
        self.publish_dev();
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let r = gio::spawn_blocking(move || {
                let args: Vec<&str> = argv[1..].iter().map(String::as_str).collect();
                gh_run(&args)
            })
            .await
            .unwrap_or_else(|_| Err("falló".into()));
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            rt.gh.busy.remove(&p.url);
            match r {
                Ok(_) => {
                    let done = gh::action_done(action).unwrap_or("Hecho");
                    rt.gh_msg(format!("{done}: {}#{}", p.repo, p.num), "green");
                    rt.refresh_github();
                    rt.load_pr();
                }
                Err(e) => rt.gh_msg(e, "red"),
            }
        });
    }

    /// Despliegues que las plataformas informan a GitHub: cada 30 s si hay alguno en curso, si no cada 90 s.
    fn refresh_deploys(&mut self, force: bool) {
        if !self.core.borrow().is_feature("deploys") || self.gh.deploys_loading {
            return;
        }
        if !exec::installed("gh") {
            return;
        }
        let now = epoch();
        let busy = !dp::active(&self.gh.deploys.values().cloned().collect::<Vec<_>>(), now as i64).is_empty();
        if !force && now - self.gh.deploys_at < if busy { 25.0 } else { 85.0 } {
            return;
        }
        self.gh.deploys_loading = true;
        let repos = if now - self.gh.deploy_repos_at > 1800.0 { Vec::new() } else { self.gh.deploy_repos.clone() };
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let got = gio::spawn_blocking(move || -> Result<(Vec<String>, Vec<dp::Deploy>), String> {
                let now = epoch() as i64;
                let mut repos = repos;
                if repos.is_empty() {
                    let v = graphql(DEPLOY_REPOS_Q)?;
                    let mut nodes: Vec<Value> = Vec::new();
                    for o in v.pointer("/data/viewer/organizations/nodes").and_then(Value::as_array).into_iter().flatten() {
                        nodes.extend(o.pointer("/repositories/nodes").and_then(Value::as_array).cloned().unwrap_or_default());
                    }
                    nodes.extend(v.pointer("/data/viewer/repositories/nodes").and_then(Value::as_array).cloned().unwrap_or_default());
                    let ts = |n: &Value| crate::dev::fmt::iso_ts(n["pushedAt"].as_str(), now);
                    let mut fresh: Vec<&Value> =
                        nodes.iter().filter(|n| !n["isArchived"].as_bool().unwrap_or(false) && ts(n) > now - 21 * 86400).collect();
                    fresh.sort_by_key(|n| -ts(n));
                    repos = fresh.iter().filter_map(|n| n["nameWithOwner"].as_str().map(String::from)).filter(|s| gh::valid_slug(s)).take(15).collect();
                }
                if repos.is_empty() {
                    return Ok((repos, Vec::new()));
                }
                let parts: Vec<String> = repos
                    .iter()
                    .enumerate()
                    .map(|(i, full)| {
                        let (o, n) = full.split_once('/').unwrap_or(("", ""));
                        format!("r{i}: repository(owner: \"{o}\", name: \"{n}\") {{ {DEPLOY_FIELDS} }}")
                    })
                    .collect();
                let v = graphql(&format!("query {{ {} }}", parts.join(" ")))?;
                let mut out = Vec::new();
                for r in v["data"].as_object().into_iter().flat_map(|o| o.values()) {
                    let Some(name) = r["nameWithOwner"].as_str() else { continue };
                    for n in r.pointer("/deployments/nodes").and_then(Value::as_array).into_iter().flatten() {
                        out.extend(dp::item(name, n, now));
                    }
                }
                Ok((repos, out))
            })
            .await
            .unwrap_or_else(|_| Err("falló".into()));
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            rt.gh.deploys_loading = false;
            rt.gh.deploys_at = epoch();
            match got {
                Ok((repos, items)) => {
                    if rt.gh.deploy_repos != repos {
                        rt.gh.deploy_repos_at = epoch();
                        rt.gh.deploy_repos = repos;
                    }
                    rt.apply_deploys(items);
                }
                Err(e) => eprintln!("despliegues: {}", e.chars().take(200).collect::<String>()),
            }
        });
    }

    /// Con la RAM al 90 % durante 15 s, pasa a swap la memoria fría de las apps en reposo.
    fn step_relief(&mut self) {
        if self.relief_busy {
            return;
        }
        if !self.core.borrow().is_feature("mem_relief") {
            self.relief.reset();
            return;
        }
        let Some(mem) = memrelief::meminfo() else { return };
        match self.relief.check(epoch(), &mem) {
            memrelief::Next::Nothing => {}
            memrelief::Next::Snapshot => self.relief.before = memrelief::apps(),
            memrelief::Next::Act { secs, need, swap_full } => {
                self.relief_busy = true;
                let before = std::mem::take(&mut self.relief.before);
                let weak = self.weak();
                glib::MainContext::default().spawn_local(async move {
                    let got = gio::spawn_blocking(move || {
                        let asked = if swap_full { Vec::new() } else { memrelief::plan(&before, &memrelief::apps(), secs, need) };
                        let apps = memrelief::relieve(&asked);
                        let after = memrelief::meminfo().map_or(mem.avail, |m| m.avail);
                        let freed = if asked.is_empty() { 0 } else { after.saturating_sub(mem.avail) };
                        (freed, apps, memrelief::biggest(3))
                    })
                    .await;
                    let Some(rt) = weak.upgrade() else { return };
                    let mut rt = rt.borrow_mut();
                    rt.relief_busy = false;
                    if let Ok((freed, apps, top)) = got {
                        let used = 100.0 * mem.total.saturating_sub(mem.avail) as f64 / mem.total as f64;
                        let mut core = rt.core.borrow_mut();
                        EventRouter::new(&mut *core).memory(freed, &apps, swap_full, used, &top);
                    }
                });
            }
        }
    }

    /// Repo vigilado con actividad más reciente: sesión de Claude en su carpeta o cambio de git.
    fn find_context(&mut self) {
        let active = if self.core.borrow().is_feature("context") {
            let claude = glib::home_dir().join(".claude/projects");
            let mtime = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
            self.git
                .repos
                .iter()
                .filter(|r| r.error.is_none())
                .filter_map(|r| {
                    let git = Path::new(&r.path).join(".git");
                    let sessions = std::fs::read_dir(claude.join(crate::dev::context::claude_dir(&r.path)))
                        .into_iter()
                        .flatten()
                        .flatten()
                        .filter_map(|e| mtime(&e.path()));
                    let t = [git.join("index"), git.join("logs/HEAD")].iter().filter_map(|p| mtime(p)).chain(sessions).max()?;
                    Some((t, r.path.clone()))
                })
                .max()
                .map(|(_, p)| p)
        } else {
            None
        };
        if self.git.active != active {
            self.git.active = active;
            self.publish_dev();
        }
    }

    fn refresh_ci(&mut self, force: bool) {
        if self.ci.loading {
            return;
        }
        let mut targets: Vec<(String, String)> = Vec::new();
        if self.core.borrow().is_feature("ci") {
            for r in &self.git.repos {
                if let (Some(slug), Some(branch), None) = (&r.slug, &r.branch, &r.error) {
                    let t = (slug.clone(), branch.clone());
                    if branch != "(detached)" && !targets.contains(&t) {
                        targets.push(t);
                    }
                }
            }
            targets.truncate(ci::MAX_REPOS);
        }
        if targets.is_empty() || !exec::installed("gh") {
            if !self.ci.items.is_empty() {
                self.ci.items.clear();
                self.publish_dev();
            }
            return;
        }
        let busy = self.ci.items.values().flatten().any(|i| i.state == "PENDING");
        if !force && epoch() - self.ci.at < if busy { ci::BUSY } else { ci::CALM } {
            return;
        }
        self.ci.loading = true;
        let q = ci::build_query(&targets);
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let got = gio::spawn_blocking(move || -> Result<Value, String> {
                let env = [("GH_PROMPT_DISABLED", "1"), ("NO_COLOR", "1")];
                let o = exec::output("gh", &["api", "graphql", "-f", &format!("query={q}")], &env).map_err(|e| e.to_string())?;
                let err = || String::from_utf8_lossy(&o.stderr).trim().to_string();
                // un repo sin acceso da error, pero los demás llegan igual en «data»
                let v: Value = serde_json::from_slice(&o.stdout).map_err(|_| err())?;
                v.get("data").filter(|d| d.is_object()).cloned().ok_or_else(err)
            })
            .await
            .unwrap_or_else(|_| Err("falló".into()));
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            rt.ci.loading = false;
            rt.ci.at = epoch();
            match got {
                Ok(data) => rt.apply_ci(&targets, &data),
                Err(e) => eprintln!("ci: {}", e.chars().take(200).collect::<String>()),
            }
        });
    }

    fn apply_ci(&mut self, targets: &[(String, String)], data: &Value) {
        let mut fired = Vec::new();
        let mut items = HashMap::new();
        for (i, key) in targets.iter().enumerate() {
            let it = ci::parse_ref(&key.0, &key.1, data.get(format!("r{i}")).unwrap_or(&Value::Null));
            // solo repos que ya estaban: lo que había al arrancar no avisa
            if let (Some(old), Some(new)) = (self.ci.items.get(key), &it) {
                if ci::finished(old.as_ref(), new) {
                    fired.push(new.clone());
                }
            }
            items.insert(key.clone(), it);
        }
        self.ci.items = items;
        if !fired.is_empty() {
            let now = epoch();
            let mut core = self.core.borrow_mut();
            let mut router = EventRouter::new(&mut *core);
            for it in &fired {
                self.ci.told.insert(it.slug.clone(), now);
                router.ci(it);
            }
        }
        self.publish_dev();
    }

    fn apply_deploys(&mut self, items: Vec<dp::Deploy>) {
        let now = epoch() as i64;
        let first = !self.gh.deploys_first;
        self.gh.deploys_first = true;
        let mut fired = Vec::new();
        for d in &items {
            if let Some(kind) = dp::transition(self.gh.deploys.get(&d.id), d, now, first) {
                fired.push((kind, d.clone()));
            }
        }
        self.gh.deploys = items.into_iter().map(|d| (d.id.clone(), d)).collect();
        {
            let mut core = self.core.borrow_mut();
            let mut router = EventRouter::new(&mut *core);
            for (kind, d) in &fired {
                let info = crate::events::DeployInfo {
                    name: &d.name,
                    env: &d.env,
                    state: &d.state,
                    commit: Some(&d.commit),
                    repo: Some(&d.repo),
                    url: Some(&d.url),
                };
                router.deploy(kind, &info);
            }
        }
        self.publish_dev();
    }

    /// `git pull --ff-only` o `git push` con la configuración del usuario (lo pidió él).
    fn git_sync(&mut self, path: String, op: &'static str) {
        if !matches!(op, "pull" | "push") {
            return;
        }
        let up = self.git.repos.iter().find(|r| r.path == path).and_then(|r| r.upstream.clone());
        let args: &[&str] = match (op, up) {
            ("pull", _) => &["pull", "--ff-only"],
            // rama nueva: se publica en origin y queda siguiéndola
            (_, None) => &["push", "-u", "origin", "HEAD"],
            _ => &["push"],
        };
        let done = format!("{}: {}", if op == "pull" { "Bajado" } else { "Subido" }, gw::short(&path));
        self.git_op(path, op, args.iter().map(|s| s.to_string()).collect(), done);
    }

    /// Lanza una orden de git en `path` (uno a la vez por repo), avisa y vuelve a leer el repo.
    fn git_op(&mut self, path: String, op: &'static str, args: Vec<String>, done: String) {
        if self.git.syncing.contains_key(&path) || !self.git.repos.iter().any(|r| r.path == path) {
            return;
        }
        self.git.syncing.insert(path.clone(), op);
        self.publish_dev();
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let p = path.clone();
            let (ok, msg) = gio::spawn_blocking(move || git_run(&p, &args)).await.unwrap_or((false, "falló".into()));
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            rt.git.syncing.remove(&path);
            rt.git.msg = Some(if ok { (done, "green") } else { (format!("{}: {msg}", gw::short(&path)), "red") });
            rt.publish_dev();
            rt.scan_git(false);
            rt.load_detail();
        });
    }

    /// Vuelve a leer el repo abierto en el motor de proyectos.
    fn load_detail(&mut self) {
        let Some(path) = self.git.open_repo.clone() else { return };
        let weak = self.weak();
        glib::MainContext::default().spawn_local(async move {
            let p = path.clone();
            let Ok(d) = gio::spawn_blocking(move || repo_detail(&p)).await else { return };
            let Some(rt) = weak.upgrade() else { return };
            let mut rt = rt.borrow_mut();
            if rt.git.open_repo.as_deref() == Some(&path) {
                rt.git.detail = Some(d);
                rt.publish_dev();
            }
        });
    }

    /// Órdenes del motor de proyectos; todo se comprueba contra lo que la isla leyó del repo.
    fn repo_cmd(&mut self, cmd: Cmd) {
        use crate::dev::repo;
        let d = self.git.detail.clone().unwrap_or_default();
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<String>>();
        let known = |p: &str| d.path == p;
        let name = |p: &str| gw::short(p);
        match cmd {
            Cmd::RepoOpen(p) => {
                if !self.git.repos.iter().any(|r| r.path == p) {
                    return;
                }
                if self.git.open_repo.as_deref() != Some(&p) {
                    self.git.detail = None;
                }
                self.git.open_repo = Some(p);
                self.git.msg = None;
                self.publish_dev();
                self.load_detail();
            }
            Cmd::GitStage(p, files) if known(&p) => {
                let files: Vec<String> = files.into_iter().filter(|f| d.files.iter().any(|x| &x.path == f)).collect();
                let mut args = if files.is_empty() { s(&["add", "-A"]) } else { s(&["add", "--"]) };
                args.extend(files);
                self.git_op(p.clone(), "stage", args, format!("Añadido al stage: {}", name(&p)));
            }
            Cmd::GitUnstage(p, files) if known(&p) => {
                let files: Vec<String> = files.into_iter().filter(|f| d.files.iter().any(|x| &x.path == f)).collect();
                let mut args = s(&["restore", "--staged", "--"]);
                if files.is_empty() {
                    args.push(".".into());
                }
                args.extend(files);
                self.git_op(p.clone(), "stage", args, format!("Quitado del stage: {}", name(&p)));
            }
            Cmd::GitDiscard(p, f) if known(&p) => {
                if d.files.iter().any(|x| x.path == f && x.discardable()) {
                    self.git_op(p, "discard", s(&["restore", "--", &f]), format!("Descartados los cambios de {f}"));
                }
            }
            Cmd::GitCommit(p, msg) if known(&p) => {
                if !repo::valid_message(&msg) {
                    self.git.msg = Some(("Escribe un mensaje para el commit".into(), "orange"));
                } else if !d.files.iter().any(|f| f.staged()) {
                    self.git.msg = Some(("No hay nada en el stage: añade archivos primero".into(), "orange"));
                } else {
                    let done = format!("Commit en {}: «{}»", d.branch, msg.trim());
                    return self.git_op(p, "commit", s(&["commit", "-m", msg.trim()]), done);
                }
                self.publish_dev();
            }
            Cmd::GitSwitch(p, b) if known(&p) => {
                if gw::valid_branch(&b) && d.branches.iter().any(|r| r.name == b) {
                    self.git_op(p, "switch", s(&["switch", &b]), format!("Ahora en la rama {b}"));
                }
            }
            Cmd::GitNewBranch(p, b) if known(&p) => {
                let b = b.trim().to_string();
                if !gw::valid_branch(&b) {
                    self.git.msg = Some((format!("«{b}» no vale como nombre de rama"), "orange"));
                    self.publish_dev();
                } else if d.branches.iter().any(|r| r.name == b) {
                    self.git.msg = Some((format!("Ya existe la rama {b}"), "orange"));
                    self.publish_dev();
                } else {
                    self.git_op(p, "switch", s(&["switch", "-c", &b]), format!("Rama nueva: {b}"));
                }
            }
            Cmd::GitStash(p, op, r) if known(&p) => match op {
                "push" if !d.files.is_empty() => {
                    self.git_op(p, "stash", s(&["stash", "push", "--include-untracked"]), "Cambios guardados en el stash".into());
                }
                "pop" | "drop" if d.stashes.iter().any(|(x, _)| *x == r) => {
                    let done = if op == "pop" { format!("Aplicado {r}") } else { format!("Borrado {r}") };
                    self.git_op(p, "stash", s(&["stash", op, &r]), done);
                }
                _ => {}
            },
            Cmd::GitMerge(p, b) if known(&p) => {
                if b == "--abort" {
                    if d.merging {
                        self.git_op(p, "merge", s(&["merge", "--abort"]), "Merge cancelado".into());
                    }
                } else if !d.files.iter().any(|f| f.staged() || f.unstaged()) && d.branches.iter().any(|r| r.name == b && !r.current) {
                    let done = format!("{b} fusionada en {}", d.branch);
                    self.git_op(p, "merge", s(&["merge", "--no-edit", &b]), done);
                } else {
                    self.git.msg = Some(("Haz commit o stash de tus cambios antes de fusionar".into(), "orange"));
                    self.publish_dev();
                }
            }
            Cmd::GitTrack(p, r) if known(&p) => {
                if d.remote_only.contains(&r) {
                    self.git_op(p, "switch", s(&["switch", "--track", &r]), format!("Ahora en {r} (copia local)"));
                }
            }
            Cmd::GitFetch(p) if known(&p) => {
                self.git_op(p.clone(), "pull", s(&["fetch", "--prune"]), format!("Al día con el remoto: {}", name(&p)));
            }
            Cmd::GitPr(p, to) if known(&p) && (to == d.base || d.branches.iter().any(|b| b.name == to)) => match (repo::pr_blocker(&d, &to), &d.slug) {
                (None, Some(slug)) => {
                    let url = gw::compare_url(slug, &to, &d.branch);
                    self.core.borrow_mut().open_uri(&url);
                }
                (why, _) => {
                    self.git.msg = Some((why.unwrap_or_default(), "orange"));
                    self.publish_dev();
                }
            },
            _ => {}
        }
    }
}

impl Runtime {
    /// Escucha la carpeta del gancho; sin la función activa la carpeta no existe.
    fn long_active(&mut self, on: bool) {
        let root = longcmd::runtime_dir();
        if on && self.long_watch.is_none() {
            if let Err(e) = private_dir(&root) {
                return eprintln!("comando largo: {e}");
            }
            let dir = gio::File::for_path(&root);
            let Ok(mon) = dir.monitor_directory(gio::FileMonitorFlags::NONE, None::<&gio::Cancellable>) else { return };
            let weak = self.weak();
            mon.connect_changed(move |_, file, _, kind| {
                if kind != gio::FileMonitorEvent::ChangesDoneHint {
                    return;
                }
                let Some(path) = file.path() else { return };
                if !path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("cmd-")) {
                    return;
                }
                let (Some(rt), Some((name, rc, secs))) = (weak.upgrade(), longcmd::take(&path)) else { return };
                let rt = rt.borrow();
                let mut core = rt.core.borrow_mut();
                EventRouter::new(&mut *core).long_command(&name, rc, secs);
            });
            self.long_watch = Some(mon);
        } else if !on {
            if let Some(m) = self.long_watch.take() {
                m.cancel();
            }
            let _ = std::fs::remove_dir(&root);
        }
    }
}

type PresenceLink = Option<(
    std::sync::mpsc::Sender<presence_rt::PCmd>,
    std::sync::Arc<std::sync::Mutex<presence_rt::PresenceSnap>>,
    std::sync::Arc<std::sync::Mutex<bool>>,
)>;

fn presence_cfg(p: &crate::config::Presence) -> crate::identity::presence::PresenceConfig {
    crate::identity::presence::PresenceConfig {
        minutes: p.minutes as f64,
        warn: p.warn as f64,
        paused_until: p.paused_until,
        start: p.start.clone(),
        end: p.end.clone(),
        days: p.days.clone(),
        identity: p.identity,
    }
}

impl Runtime {
    fn presence_start(&mut self) {
        let on = self.core.borrow().is_feature("presence");
        self.presence = Some(presence_rt::start(presence_cfg(&self.presence_conf), on));
        self.core.borrow_mut().services.presence_conf = self.presence_conf.clone();
    }

    fn presence_send(&self, cmd: presence_rt::PCmd) {
        if let Some((tx, ..)) = &self.presence {
            let _ = tx.send(cmd);
        }
    }

    fn presence_save(&mut self) {
        self.presence_send(presence_rt::PCmd::Config(presence_cfg(&self.presence_conf)));
        self.save_dev();
        let mut core = self.core.borrow_mut();
        core.services.presence_conf = self.presence_conf.clone();
        core.changed("presence");
    }

    /// Copia el estado del hilo de presencia cuando cambió.
    fn presence_poll(&mut self) {
        let Some((_, snap, changed)) = &self.presence else { return };
        let dirty = changed.lock().map(|mut c| std::mem::take(&mut *c)).unwrap_or(false);
        if !dirty {
            return;
        }
        let Ok(s) = snap.lock().map(|s| s.clone()) else { return };
        let mut core = self.core.borrow_mut();
        if core.services.presence != s {
            core.services.presence = s;
            core.changed("presence");
        }
    }
}

fn hhmm_min(t: &str) -> i32 {
    let (h, m) = t.split_once(':').unwrap_or(("0", "0"));
    h.parse::<i32>().unwrap_or(0) * 60 + m.parse::<i32>().unwrap_or(0)
}

/// 23:59 como tope del fin del día (24:00 no es una hora válida).
fn min_hhmm(m: i32) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}

/// Un aviso de otra app, tal como llega del bus o de Windows; los textos ya van sin marcas.
struct RawNotify {
    app: String,
    icon: String,
    summary: String,
    body: String,
    desktop: String,
    urgent: bool,
    /// El sistema pide no molestar.
    quiet: bool,
    image: Option<NotifImage>,
}

/// Imagen que trae un aviso: una ruta o los píxeles (`image-data`, firma `(iiibiiay)`).
enum NotifImage {
    Path(String),
    #[cfg_attr(windows, allow(dead_code))]
    Pixels { w: i32, h: i32, stride: i32, alpha: bool, bits: i32, data: Vec<u8> },
}

#[cfg(not(windows))]
/// Ruta local de una imagen de aviso («file://…» o absoluta); None si no es un archivo.
fn notif_image_path(s: &str) -> Option<String> {
    let p = s.strip_prefix("file://").unwrap_or(s);
    (p.starts_with('/') && Path::new(p).is_file()).then(|| p.to_string())
}

/// Deja la imagen en un archivo privado y devuelve su ruta (los píxeles se guardan como PNG).
fn notif_image_file(img: NotifImage) -> Option<String> {
    match img {
        NotifImage::Path(p) => Some(p),
        NotifImage::Pixels { w, h, stride, alpha, bits, data } => {
            // valida antes de confiar en lo que dice el remitente
            let ch = if alpha { 4 } else { 3 };
            if bits != 8 || w <= 0 || h <= 0 || w > 4096 || h > 4096 || stride < w * ch || data.len() < (stride * (h - 1) + w * ch) as usize {
                return None;
            }
            let pb = gtk::gdk_pixbuf::Pixbuf::from_bytes(&glib::Bytes::from_owned(data), gtk::gdk_pixbuf::Colorspace::Rgb, alpha, 8, w, h, stride);
            let dir = Path::new(&std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into())).join("isla-avisos");
            private_dir(&dir).ok()?;
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            // se reutilizan 64 nombres (la lista guarda 60 avisos): no se acumulan archivos
            let path = dir.join(format!("{}.png", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 64));
            write_private(&path, &pb.save_to_bufferv("png", &[]).ok()?).ok()?;
            Some(path.to_string_lossy().into_owned())
        }
    }
}

#[cfg(not(windows))]
fn raw_notify(msg: &gio::DBusMessage) -> Option<RawNotify> {
    if msg.member().as_deref() != Some("Notify") || msg.interface().as_deref() != Some("org.freedesktop.Notifications") {
        return None;
    }
    let b = msg.body()?;
    if b.n_children() < 7 {
        return None;
    }
    let s = |i: usize| b.child_value(i).str().unwrap_or("").to_string();
    let hints = glib::VariantDict::new(Some(&b.child_value(6)));
    let desktop = hints
        .lookup_value("desktop-entry", None)
        .and_then(|v| v.str().map(String::from))
        .unwrap_or_default();
    let urgent = hints.lookup_value("urgency", None).and_then(|v| v.get::<u8>()).is_some_and(|u| u == 2);
    let pixels = ["image-data", "image_data", "icon_data"].iter().find_map(|k| hints.lookup_value(k, None)).and_then(|v| {
        if v.n_children() < 7 {
            return None;
        }
        let i = |n: usize| v.child_value(n).get::<i32>();
        Some(NotifImage::Pixels {
            w: i(0)?,
            h: i(1)?,
            stride: i(2)?,
            alpha: v.child_value(3).get::<bool>()?,
            bits: i(4)?,
            data: v.child_value(6).fixed_array::<u8>().ok()?.to_vec(),
        })
    });
    let path = ["image-path", "image_path"]
        .iter()
        .find_map(|k| hints.lookup_value(k, None).and_then(|v| v.str().map(String::from)))
        .into_iter()
        .chain(std::iter::once(s(2)))
        .find_map(|p| notif_image_path(&p))
        .map(NotifImage::Path);
    // la especificación da prioridad a image-data sobre image-path y el icono
    let plain = |i: usize| crate::capture_flow::strip_markup(&s(i));
    Some(RawNotify { app: s(0), icon: s(2), summary: plain(3), body: plain(4), desktop, urgent, quiet: false, image: pixels.or(path) })
}

impl Runtime {
    /// Avisos de cualquier app: se consultan a Windows.
    #[cfg(windows)]
    fn notify_start(me: &Rc<RefCell<Self>>) {
        let (tx, rx) = std::sync::mpsc::channel();
        crate::platform::win::notify::listen(move |t| {
            let image = t.logo.map(NotifImage::Path);
            let _ = tx.send(RawNotify { app: t.app, icon: String::new(), summary: t.title, body: t.body, desktop: t.id, urgent: false, quiet: t.quiet, image });
        });
        Self::notify_watch(me, rx);
    }

    /// Avisos del escritorio: se observan las llamadas `Notify` de cualquier app (BecomeMonitor).
    #[cfg(not(windows))]
    fn notify_start(me: &Rc<RefCell<Self>>) {
        let conn = match crate::platform::notify::monitor_connection() {
            Ok(c) => c,
            Err(e) => return eprintln!("avisos: sin conexión al bus: {e}"),
        };
        let (tx, rx) = std::sync::mpsc::channel::<RawNotify>();
        let tx = std::sync::Mutex::new(tx);
        // corre en el hilo de GDBus: solo copia los datos y los pasa al bucle principal
        conn.add_filter(move |_c, msg, _incoming| {
            let Some(n) = raw_notify(msg) else {
                return Some(msg.clone()); // el resto (p. ej. la respuesta a BecomeMonitor) sigue su camino
            };
            if let Ok(tx) = tx.lock() {
                let _ = tx.send(n);
            }
            None
        });
        let rule = vec![crate::platform::notify::MONITOR_RULE];
        let args = (rule, 0u32).to_variant();
        let r = conn.call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus.Monitoring",
            "BecomeMonitor",
            Some(&args),
            None,
            gio::DBusCallFlags::NONE,
            2000,
            None::<&gio::Cancellable>,
        );
        if let Err(e) = r {
            return eprintln!("avisos: el bus no permite observar Notify: {e}");
        }
        me.borrow_mut().notify_conn = Some(conn);
        Self::notify_watch(me, rx);
    }

    fn notify_watch(me: &Rc<RefCell<Self>>, rx: std::sync::mpsc::Receiver<RawNotify>) {
        let weak = Rc::downgrade(me);
        glib::timeout_add_local(Duration::from_millis(250), move || {
            let Some(rt) = weak.upgrade() else { return glib::ControlFlow::Break };
            while let Ok(n) = rx.try_recv() {
                rt.borrow().on_notify(n);
            }
            glib::ControlFlow::Continue
        });
    }

    fn on_notify(&self, raw: RawNotify) {
        let icon = if raw.icon.is_empty() || raw.icon.starts_with('/') || raw.icon.starts_with("file://") {
            "preferences-system-notifications-symbolic".to_string()
        } else {
            raw.icon
        };
        let app = if raw.app.is_empty() { "Sistema".to_string() } else { raw.app };
        let image = raw.image.and_then(notif_image_file);
        let mut n = crate::core::Notification::new(&app, &icon, &raw.summary, &raw.body);
        n.desktop = raw.desktop;
        n.urgent = raw.urgent;
        n.image = image.clone();
        n.time = epoch();
        let kind = crate::dev::microsoft::ms_kind(&n.app, &n.desktop, &n.summary, &n.body);
        // en Windows, Teams y Outlook suelen ser apps: se abre la web solo si avisa el navegador
        n.action = match kind.filter(|_| cfg!(not(windows)) || crate::dev::microsoft::from_browser(&n.app)) {
            Some("teams") => crate::events::Action::OpenWeb("https://teams.microsoft.com/".into()),
            Some(_) => crate::events::Action::OpenWeb(crate::dev::microsoft::OUTLOOK_URL.into()),
            None => crate::events::Action::LaunchApp { desktop: n.desktop.clone(), app: n.app.clone() },
        };
        let mut core = self.core.borrow_mut();
        core.notify(n); // clasifica Teams y Outlook
        let n = core.notifications()[0].clone();
        let dnd = core.services.quick.dnd == Some(true) || raw.quiet;
        if !dnd || n.urgent {
            let mut card = Notice::card(&n.icon, &n.app, &n.summary, &n.body);
            card.cat = crate::ui::tab::notif_cat(&n.app, &n.desktop, &n.summary, &n.body, n.ms.as_deref(), n.urgent);
            card.action = n.action.clone();
            card.image = image;
            core.show_event(9.0, card);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Las mismas órdenes que lanzan los botones, contra un remoto en una carpeta temporal.
    #[test]
    fn git_de_punta_a_punta() {
        let root = std::env::temp_dir().join(format!("isla-git-{}", std::process::id()));
        let (remote, a, b) = (root.join("remoto.git"), root.join("uno"), root.join("dos con espacio y ñ"));
        std::fs::create_dir_all(&root).unwrap();
        let text = |p: &Path| p.to_str().unwrap().to_string();
        let (r, a, b) = (text(&remote), text(&a), text(&b));
        let run = |repo: &str, args: &[&str]| git_run(repo, &args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let ok = |repo: &str, args: &[&str]| {
            let (done, msg) = run(repo, args);
            assert!(done, "{args:?}: {msg}");
        };
        let write = |repo: &str, file: &str, body: &str| std::fs::write(Path::new(repo).join(file), body).unwrap();
        ok(&text(&root), &["init", "-q", "--bare", "-b", "main", &r]);
        for dir in [&a, &b] {
            ok(&text(&root), &["clone", "-q", &r, dir]);
            for (k, v) in [("user.name", "Prueba"), ("user.email", "prueba@example.com"), ("commit.gpgsign", "false"), ("core.autocrlf", "false")] {
                ok(dir, &["config", k, v]);
            }
        }
        // primer commit y publicar la rama
        ok(&a, &["switch", "-C", "main"]);
        write(&a, "año.txt", "1\n");
        assert_eq!(repo_detail(&a).files[0].path, "año.txt");
        ok(&a, &["add", "--", "año.txt"]);
        ok(&a, &["commit", "-m", "Añade el año"]);
        ok(&a, &["push", "-u", "origin", "HEAD"]);
        let d = repo_detail(&a);
        assert_eq!((d.branch.as_str(), d.upstream.as_deref(), d.log[0].subject.as_str()), ("main", Some("origin/main"), "Añade el año"));
        // la otra copia baja y publica una rama
        ok(&b, &["pull", "--ff-only"]);
        ok(&b, &["switch", "-c", "nueva"]);
        write(&b, "b.txt", "b\n");
        ok(&b, &["add", "--", "b.txt"]);
        ok(&b, &["commit", "-m", "b"]);
        ok(&b, &["push", "-u", "origin", "HEAD"]);
        // la primera la ve, la sigue y la fusiona
        ok(&a, &["fetch", "--prune"]);
        assert_eq!(repo_detail(&a).remote_only, ["origin/nueva"]);
        ok(&a, &["switch", "--track", "origin/nueva"]);
        ok(&a, &["switch", "main"]);
        ok(&a, &["merge", "--no-edit", "nueva"]);
        assert_eq!(repo_detail(&a).ahead, 1);
        ok(&a, &["push"]);
        assert_eq!(repo_detail(&a).ahead, 0);
        // stash: guardar, aplicar y borrar
        write(&a, "suelto.txt", "x");
        ok(&a, &["stash", "push", "--include-untracked"]);
        let d = repo_detail(&a);
        assert!(d.files.is_empty() && d.stashes.len() == 1);
        ok(&a, &["stash", "pop", &d.stashes[0].0]);
        assert_eq!(repo_detail(&a).files.len(), 1);
        ok(&a, &["stash", "push", "--include-untracked"]);
        ok(&a, &["stash", "drop", "stash@{0}"]);
        assert!(repo_detail(&a).stashes.is_empty());
        // un conflicto se ve y se puede cancelar
        for (switch, body) in [(&["switch", "-c", "choque"][..], "2\n"), (&["switch", "main"], "3\n")] {
            ok(&a, switch);
            write(&a, "año.txt", body);
            ok(&a, &["commit", "-am", "choque"]);
        }
        assert!(!run(&a, &["merge", "--no-edit", "choque"]).0);
        assert!(repo_detail(&a).merging);
        ok(&a, &["merge", "--abort"]);
        assert!(!repo_detail(&a).merging);
        // subir sin haber bajado: falla y lo dice
        write(&b, "c.txt", "c\n");
        ok(&b, &["switch", "main"]);
        ok(&b, &["add", "."]);
        ok(&b, &["commit", "-m", "c"]);
        ok(&a, &["push"]);
        let (done, msg) = run(&b, &["push"]);
        assert!(!done && !msg.is_empty());
        std::fs::remove_dir_all(&root).ok();
    }
}
