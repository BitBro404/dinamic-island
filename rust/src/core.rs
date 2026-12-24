//! Estado compartido por las islas de todas las pantallas, sin GTK.
//!
//! `changed(kind)` incrementa una versión por clase de dato y acumula el cambio; `tick` decide si
//! hay que publicar. Así un centenar de `changed()` en un segundo producen un solo refresco.

use crate::pages::data::{DownloadsInfo, Drive, NetInfo, SysInfo, ToolsInfo, WifiInfo};
use crate::services::audiowatch::Meter;
use crate::services::media::MediaNow;
use crate::services::quick::Quick;
use crate::ui::skins::Rgb;
use gtk::gdk_pixbuf::Pixbuf;
use crate::events::{Action, Alert, EventSink, Notice, Soon};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_NOTIFS: usize = 60;

#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    pub id: Option<String>,
    pub app: String,
    pub icon: String,
    pub summary: String,
    pub body: String,
    pub time: f64,
    pub urgent: bool,
    pub desktop: String,
    pub ms: Option<String>,
    pub action: Action,
    /// Imagen del aviso (archivo local), si trajo una.
    pub image: Option<String>,
}

impl Notification {
    pub fn new(app: &str, icon: &str, summary: &str, body: &str) -> Self {
        Self {
            id: None,
            app: app.into(),
            icon: icon.into(),
            summary: summary.into(),
            body: body.into(),
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs_f64(),
            urgent: false,
            desktop: String::new(),
            ms: None,
            action: Action::None,
            image: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ArtState {
    Unchanged,
    Clear,
    Cached(Vec<u8>),
    NeedLoad(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tick {
    /// Hay datos nuevos para el panel, si está abierto.
    pub panel: bool,
    pub publish: bool,
    pub timer_finished: bool,
    pub minute_changed: bool,
    pub recorder_active: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PrivacySnapshot {
    pub cam: Vec<String>,
    pub mic: Vec<String>,
    pub call: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioSnapshot {
    pub volume: f64,
    pub muted: bool,
    pub outputs: Vec<String>,
    pub mic: Vec<String>,
    pub call: Option<String>,
    pub call_since: Option<Instant>,
    /// Suena algo de verdad ahora mismo.
    pub audible: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ServiceSnapshot {
    pub tools: ToolsInfo,
    pub net: NetInfo,
    pub sys: SysInfo,
    pub privacy: PrivacySnapshot,
    pub clipboard: Vec<String>,
    /// Portapapeles dev: lo que se puede hacer con lo último copiado.
    pub clip_dev: Vec<crate::services::devclip::Out>,
    pub downloads: DownloadsInfo,
    /// Redes cercanas y conexión en marcha; lo demás del Wi-Fi está en `quick`.
    pub wifi: WifiInfo,
    /// Dispositivos Bluetooth que se están conectando o desconectando (ruta).
    pub bt_busy: Vec<String>,
    pub drives: Vec<Drive>,
    pub agents: crate::services::agents::AgentsData,
    /// Agentes en marcha, en el orden de `agents::AGENTS`.
    pub agents_running: Vec<&'static str>,
    pub agents_waiting: Vec<crate::services::agents::Waiting>,
    pub dev: crate::pages::data::DevInfo,
    pub ops: crate::pages::data::OpsInfo,
    pub presence: crate::services::presence_rt::PresenceSnap,
    pub presence_conf: crate::config::Presence,
    pub record_since: Option<f64>,
    pub audio: AudioSnapshot,
    pub pomo: Option<PomoSnapshot>,
    /// Próximo recordatorio: cuándo (epoch) y texto.
    pub reminder: Option<(f64, String)>,
    pub weather: Option<WeatherNow>,
    pub media: Option<MediaNow>,
    pub art: Option<Pixbuf>,
    /// Color de la carátula para las barras y el brillo.
    pub art_color: Rgb,
    pub quick: Quick,
}

/// Pomodoro en marcha o en pausa.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PomoSnapshot {
    pub label: String,
    pub work: bool,
    pub left: f64,
    pub length: f64,
}

/// El clima de ahora para la isla en reposo.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WeatherNow {
    pub temp: f64,
    pub kind: String,
    pub desc: String,
}

pub struct CoreState {
    versions: HashMap<String, u64>,
    pending: Vec<String>,
    dirty: bool,
    /// Todo lo pendiente es del panel.
    only_panel: bool,
    event: Option<Notice>,
    event_until: Option<Instant>,
    timer_end: Option<Instant>,
    timer_total: f64,
    alert_until: Option<Instant>,
    notifs: VecDeque<Notification>,
    unread: u32,
    art_url: Option<String>,
    art_cache: HashMap<String, Vec<u8>>,
    art_served: bool,
    rm_minute: Option<u64>,
    features: HashMap<String, bool>,
    dev: Vec<(String, String)>,
    charge_limit_end: Option<u32>,
    weather: Option<Soon>,
    fx: (Option<f64>, f64),
    pomo: (u32, bool),
    clock24: bool,
    recorder_active: bool,
    /// Avisa a la interfaz de que hay algo nuevo, sin esperar al tic de un segundo.
    wake: Option<Rc<dyn Fn()>>,
    pub services: ServiceSnapshot,
    /// Recordatorios pospuestos desde su aviso, para que el runtime los vuelva a crear.
    pub snoozed: Vec<(String, u32)>,
    /// Niveles de audio en vivo, compartidos con los hilos que los miden.
    pub meter: Arc<Meter>,
}

impl Default for CoreState {
    fn default() -> Self {
        Self::new()
    }
}

impl CoreState {
    pub fn new() -> Self {
        Self {
            versions: HashMap::new(),
            pending: Vec::new(),
            dirty: false,
            only_panel: false,
            event: None,
            event_until: None,
            timer_end: None,
            timer_total: 0.0,
            alert_until: None,
            notifs: VecDeque::new(),
            unread: 0,
            art_url: None,
            art_cache: HashMap::new(),
            art_served: false,
            rm_minute: None,
            features: HashMap::new(),
            dev: Vec::new(),
            snoozed: Vec::new(),
            charge_limit_end: None,
            weather: None,
            fx: (None, 0.0),
            pomo: (0, false),
            clock24: true,
            recorder_active: false,
            wake: None,
            services: ServiceSnapshot::default(),
            meter: Arc::default(),
        }
    }

    pub fn changed(&mut self, kind: &str) {
        *self.versions.entry(kind.into()).or_insert(0) += 1;
        if !self.pending.iter().any(|k| k == kind) {
            self.pending.push(kind.into());
        }
        self.touch();
    }

    /// Cambió algo que solo se ve con el panel abierto: con él cerrado no hay que repintar.
    pub fn changed_in_panel(&mut self, kind: &str) {
        let only_panel = self.only_panel || !self.dirty;
        self.changed(kind);
        self.only_panel = only_panel;
    }

    pub fn on_wake(&mut self, f: Rc<dyn Fn()>) {
        self.wake = Some(f);
    }

    fn touch(&mut self) {
        self.only_panel = false;
        if !std::mem::replace(&mut self.dirty, true) {
            if let Some(f) = &self.wake {
                f();
            }
        }
    }

    pub fn version(&self, kind: &str) -> u64 {
        self.versions.get(kind).copied().unwrap_or(0)
    }

    /// Los cambios del último ciclo, sin repeticiones y en orden de aparición.
    pub fn take_changes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending)
    }

    pub fn show_event(&mut self, secs: f64, notice: Notice) {
        self.show_event_at(Instant::now(), secs, notice);
    }

    /// Variante con reloj inyectado: misma semántica, sin depender de cuándo se llama.
    pub fn show_event_at(&mut self, now: Instant, secs: f64, mut notice: Notice) {
        notice.secs = secs;
        self.event = Some(notice);
        // El original añadía 60 ms al temporizador de GLib: evita parpadeos por adelanto.
        let ms = (secs.max(0.0) * 1000.0) as u64 + 60;
        self.event_until = Some(now + Duration::from_millis(ms));
        self.touch();
    }

    /// Cuándo vence el aviso vigente.
    pub fn event_until(&self) -> Option<Instant> {
        self.event_until
    }

    /// El aviso sigue al menos `secs` más (ratón encima de la tarjeta).
    pub fn hold_event(&mut self, now: Instant, secs: f64) {
        if let Some(until) = self.event_until.as_mut() {
            *until = (*until).max(now + Duration::from_secs_f64(secs));
        }
    }

    pub fn close_event(&mut self) -> Option<Notice> {
        self.event_until = None;
        self.touch();
        self.event.take()
    }

    pub fn timer_total(&self) -> f64 {
        self.timer_total
    }

    pub fn event(&self) -> Option<&Notice> {
        self.event.as_ref()
    }

    pub fn notifications(&self) -> &VecDeque<Notification> {
        &self.notifs
    }

    pub fn unread(&self) -> u32 {
        self.unread
    }

    pub fn dev_items(&self) -> &[(String, String)] {
        &self.dev
    }

    pub fn clear_notifs(&mut self) {
        self.notifs.clear();
        self.unread = 0;
        self.changed("notifs");
    }

    pub fn remove_notif(&mut self, i: usize) {
        if self.notifs.remove(i).is_some() {
            self.changed("notifs");
        }
    }

    pub fn mark_read(&mut self) {
        if self.unread > 0 {
            self.unread = 0;
            self.changed("notifs");
        }
    }

    /// Ejecuta la acción de un aviso de la lista (abrir su app, su web…).
    pub fn open_notif(&mut self, i: usize) {
        if let Some(a) = self.notifs.get(i).map(|n| n.action.clone()) {
            a.apply(self);
        }
    }

    pub fn notify(&mut self, mut n: Notification) {
        // Teams y Outlook llegan desde Chrome o sus PWA
        if let Some(kind) = crate::dev::microsoft::ms_kind(&n.app, &n.desktop, &n.summary, &n.body) {
            n.body = crate::dev::microsoft::clean_body(&n.body);
            n.app = if kind == "teams" { "Microsoft Teams" } else { "Outlook" }.into();
            n.icon = if kind == "teams" { crate::dev::microsoft::TEAMS_APP } else { "mail-unread-symbolic" }.into();
            n.ms = Some(kind.into());
            self.changed("ms");
        }
        self.notifs.push_front(n);
        self.notifs.truncate(MAX_NOTIFS);
        self.unread += 1;
        self.changed("notifs");
    }

    pub fn alert(&mut self, n: Notification, a: Alert) {
        let mut nota = n;
        nota.action = a.action.clone();
        self.notify(nota);
        let mut aviso = Notice::card(&a.icon, &a.app, &a.title, &a.body);
        aviso.action = a.action;
        aviso.cat = Some("github");
        self.show_event(a.secs, aviso);
    }

    pub fn start_timer(&mut self, secs: f64, now: Instant) {
        self.timer_total = secs.max(0.0);
        self.timer_end = Some(now + Duration::from_secs_f64(self.timer_total));
        self.touch();
    }

    pub fn stop_timer(&mut self) {
        self.timer_end = None;
        self.touch();
    }

    pub fn dismiss_alert(&mut self) {
        self.alert_until = None;
        self.touch();
    }

    pub fn alert_until(&self) -> Option<Instant> {
        self.alert_until
    }

    /// Segundos que quedan al temporizador (nunca negativo).
    pub fn timer_remaining(&self, now: Instant) -> Option<f64> {
        self.timer_end
            .map(|end| (end.saturating_duration_since(now)).as_secs_f64())
    }

    pub fn recording(&self) -> bool {
        self.recorder_active
    }

    pub fn pomo_state(&self) -> (u32, bool) {
        self.pomo
    }

    pub fn fx_state(&self) -> (Option<f64>, f64) {
        self.fx
    }

    pub fn set_recorder_active(&mut self, active: bool) {
        self.recorder_active = active;
        self.changed("rec");
    }

    /// Funciones apagadas o encendidas en la configuración, con sus valores de fábrica.
    pub fn load_features(&mut self, config: &crate::config::Config) {
        let names = crate::config::FEATURE_DEFAULTS.iter().map(|(k, _)| k.to_string());
        for name in names.chain(config.features.keys().cloned()) {
            let on = config.feature(&name);
            self.feature(&name, on);
        }
        for name in crate::platform::UNPORTED {
            self.feature(name, false);
        }
    }

    pub fn feature(&mut self, name: &str, on: bool) {
        self.features.insert(name.into(), on);
        if name == "clock24" {
            self.clock24 = on;
        }
        self.changed("features");
    }

    pub fn is_feature(&self, name: &str) -> bool {
        self.features
            .get(name)
            .copied()
            .unwrap_or_else(|| crate::config::feature_default(name))
    }

    pub fn set_charge_limit(&mut self, end: Option<u32>) {
        self.charge_limit_end = end;
        self.changed("modes");
    }

    pub fn set_weather(&mut self, soon: Option<Soon>) {
        self.weather = soon;
        self.changed("weather");
    }

    pub fn set_fx(&mut self, change: Option<f64>, trm: f64) {
        self.fx = (change, trm);
        self.changed("fx");
    }

    pub fn set_pomo(&mut self, minutes: u32, running: bool) {
        if self.pomo != (minutes, running) {
            self.pomo = (minutes, running);
            self.changed("pomo");
        }
    }

    pub fn set_privacy(&mut self, privacy: PrivacySnapshot) {
        if self.services.privacy != privacy {
            self.services.privacy = privacy;
            self.changed("privacy");
        }
    }

    pub fn set_clipboard(&mut self, items: Vec<String>) {
        if self.services.clipboard != items {
            self.services.clipboard = items;
            self.changed("clipboard");
        }
    }

    pub fn set_audio(&mut self, audio: AudioSnapshot) {
        if self.services.audio != audio {
            self.services.audio = audio;
            self.changed("audio");
        }
    }

    /// Un tic: solo publica si algo cambió o si venció un temporizador.
    pub fn tick(&mut self, now: Instant, wall: SystemTime) -> Tick {
        let (dirty, only_panel) = (self.dirty, self.only_panel);
        let mut out = Tick {
            recorder_active: self.recorder_active,
            ..Default::default()
        };

        if let Some(end) = self.timer_end {
            if now >= end {
                self.timer_end = None;
                self.alert_until = Some(now + Duration::from_secs(10));
                out.timer_finished = true;
                out.publish = true;
            }
        }
        if self.alert_until.is_some_and(|until| now >= until) {
            self.alert_until = None;
            out.publish = true;
        }
        if let Some(until) = self.event_until {
            if now >= until {
                self.event = None;
                self.event_until = None;
                out.publish = true;
            }
        }
        self.dirty = true; // los cambios del propio tic no piden otro
        if self.recorder_active {
            self.changed("rec");
        }
        let minute = wall
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            / 60;
        if self.rm_minute != Some(minute) {
            self.rm_minute = Some(minute);
            out.minute_changed = true;
            if !self.notifs.is_empty() {
                self.changed("reminders");
            }
        }
        out.publish |= (dirty && !only_panel) || self.recorder_active;
        out.panel = dirty;
        self.dirty = false;
        out
    }

    /// Estado de la carátula: ¿hay que cargar, usar la caché o no hacer nada?
    pub fn load_art(&mut self, url: Option<&str>) -> ArtState {
        let Some(url) = url else {
            self.art_url = None;
            self.art_served = false;
            return ArtState::Clear;
        };
        if self.art_url.as_deref() == Some(url) && self.art_served {
            return ArtState::Unchanged;
        }
        if let Some(bytes) = self.art_cache.get(url) {
            self.art_url = Some(url.into());
            self.art_served = true;
            return ArtState::Cached(bytes.clone());
        }
        self.art_url = Some(url.into());
        self.art_served = false;
        ArtState::NeedLoad(url.into())
    }

    pub fn cache_art(&mut self, url: &str, bytes: Vec<u8>) {
        if self.art_cache.len() >= 16 {
            self.art_cache.clear(); // sesiones largas: no acumular carátulas sin fin
        }
        self.art_cache.insert(url.into(), bytes);
        self.art_url = None;
        self.art_served = false;
        self.changed("media");
    }
}

impl EventSink for CoreState {
    fn show(&mut self, secs: f64, notice: Notice) {
        self.show_event(secs, notice);
    }

    fn alert(&mut self, a: Alert) {
        let n = Notification::new(&a.app, &a.icon, &a.title, &a.body);
        CoreState::alert(self, n, a);
    }

    fn play(&mut self, _files: &[&str]) {
        // T5 conecta el reproductor real; aquí solo se traduce el evento.
    }

    fn feature(&self, name: &str) -> bool {
        self.is_feature(name)
    }

    fn dev_mark(&mut self, kind: &str, id: &str) {
        let par = (kind.into(), id.into());
        if !self.dev.contains(&par) {
            self.dev.push(par);
            self.changed("dev");
        }
    }

    fn snooze(&mut self, text: &str, mins: u32) {
        // los recordatorios viven en el runtime: la ventana recoge esto en su siguiente vuelta
        self.snoozed.push((text.into(), mins));
    }

    fn charge_limit_end(&self) -> Option<u32> {
        self.charge_limit_end
    }

    fn charge_target(&self) -> u32 {
        self.charge_limit_end.unwrap_or(100)
    }

    fn weather_soon(&self) -> Option<Soon> {
        self.weather.clone()
    }

    fn fx(&self) -> (Option<f64>, f64) {
        self.fx
    }

    fn pomo(&self, _next: &str) -> (u32, bool) {
        self.pomo
    }

    fn open_drive(&mut self, _vol: &str) {}
    fn start_pomo(&mut self) {}
    fn clock24(&self) -> bool {
        self.clock24
    }
    fn open_github(&mut self, url: Option<&str>) {
        self.open_web(url.unwrap_or("https://github.com"));
    }
    fn open_uri(&mut self, url: &str) {
        launch_uri(url);
    }
    fn open_web(&mut self, url: &str) {
        if crate::dev::safety::safe_web_url(url) {
            launch_uri(url);
        }
    }
}

#[cfg(windows)]
fn launch_uri(url: &str) {
    if !crate::platform::win::open(url) {
        eprintln!("No se pudo abrir el enlace");
    }
}

#[cfg(not(windows))]
fn launch_uri(url: &str) {
    let none = None::<&gtk::gio::AppLaunchContext>;
    if let Err(e) = gtk::gio::AppInfo::launch_default_for_uri(url, none) {
        eprintln!("No se pudo abrir el enlace: {e}");
    }
}
