//! Instantáneas de datos que `live()` consume. Todo es `std` puro: sin GTK, D-Bus ni red.
//!
//! El cableo (T11) rellena estas estructuras desde `CoreState` y los servicios; las páginas
//! solo leen, de modo que las pruebas pueden inyectar datos sin escritorio.

pub use crate::ui::bubbles::Activity;

use crate::services::pomodoro::Phase;

#[derive(Debug, Clone, Default)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub position: f64,
    pub length: f64,
    /// Nombre en el bus: el botón marcado en la lista de reproductores.
    pub player: String,
    pub can_seek: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Battery {
    pub present: bool,
    pub percent: f64,
    pub charging: bool,
    /// Tope de «cuidar batería», si está activo.
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct Volume {
    pub value: f64,
    pub muted: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WifiNet {
    pub ssid: String,
    pub signal: i32,
    pub inuse: bool,
    pub secure: bool,
    pub known: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WifiInfo {
    pub enabled: bool,
    pub active: String,
    pub wired: bool,
    pub busy: String,
    pub error: String,
    pub scanning: bool,
    pub nets: Vec<WifiNet>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BtDevice {
    pub name: String,
    pub icon: String,
    pub connected: bool,
    pub battery: Option<i32>,
    pub busy: bool,
    pub path: String,
}

#[derive(Debug, Clone, Default)]
pub struct BtInfo {
    pub available: bool,
    pub powered: bool,
    pub devices: Vec<BtDevice>,
}

/// Medio extraíble conectado.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drive {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub mounted: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Radios {
    pub airplane: bool,
    pub dnd: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Modes {
    pub dark: bool,
    pub night: bool,
    pub profile: String,
    pub awake: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NetInfo {
    pub down: f64,
    pub up: f64,
    pub iface: String,
    pub ip: String,
    pub vpns: Vec<String>,
    pub online: Option<bool>,
    pub wifi_active: String,
    pub down_series: Vec<f64>,
    pub up_series: Vec<f64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SysInfo {
    pub cpu_series: Vec<f64>,
    pub ncpu: usize,
    pub mem_used: u64,
    pub mem_total: u64,
    pub ram_series: Vec<f64>,
    pub temp_series: Vec<f64>,
    /// `(nombre, % CPU, RSS en bytes)`, ya ordenado por consumo.
    pub top: Vec<(String, f64, u64)>,
}

#[derive(Debug, Clone, Default)]
pub struct PrivacyInfo {
    pub cam: Vec<String>,
    pub mic: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DownloadRow {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub speed: f64,
    pub started: f64,
    pub stalled: bool,
    pub mtime: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DownloadsInfo {
    pub dir: String,
    pub active: Vec<DownloadRow>,
    pub stalled: Vec<DownloadRow>,
    pub recent: Vec<DownloadRow>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WeatherHour {
    pub hour: String,
    pub temp: f64,
    pub pop: i32,
    pub kind: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WeatherDay {
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub pop: i32,
    pub kind: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WeatherData {
    pub temp: f64,
    pub desc: String,
    pub kind: String,
    pub max: f64,
    pub min: f64,
    pub feels: f64,
    pub humidity: i32,
    pub wind: f64,
    pub wind_dir: Option<f64>,
    pub gusts: Option<f64>,
    pub clouds: Option<i32>,
    pub rain: Option<i32>,
    pub rain_mm: Option<f64>,
    pub uv_max: Option<f64>,
    pub sunrise: String,
    pub sunset: String,
    pub hours: Vec<WeatherHour>,
    pub days: Vec<WeatherDay>,
    pub updated: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WeatherInfo {
    pub place: Option<String>,
    pub city: String,
    pub data: Option<WeatherData>,
    pub loading: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FxInfo {
    pub trm: Option<f64>,
    pub prev: Option<f64>,
    pub day: String,
    pub history: Vec<(String, f64)>,
    pub source: String,
    pub updated: f64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReminderRow {
    pub id: String,
    pub text: String,
    pub at: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NotifRow {
    pub app: String,
    pub icon: String,
    pub summary: String,
    pub body: String,
    pub time: f64,
    /// teams | outlook
    pub ms: Option<String>,
    pub image: Option<String>,
}

/// Lo que la página Pomodoro necesita del servicio (que usa `Instant` interno).
#[derive(Debug, Clone, PartialEq)]
pub struct PomoInfo {
    pub phase: Phase,
    pub running: bool,
    pub active: bool,
    pub left: f64,
    pub cycle: String,
    /// Ajustes: minutos de enfoque, descanso y descanso largo, largo cada N y seguir solo.
    pub conf: (u32, u32, u32, u32, bool),
}

impl Default for PomoInfo {
    fn default() -> Self {
        Self {
            phase: Phase::Work,
            running: false,
            active: false,
            left: 25.0 * 60.0,
            cycle: "Sesión 1 de 4".into(),
            conf: (25, 5, 15, 4, true),
        }
    }
}

/// Servidores locales y repos vigilados, tal como los enseñan sus páginas.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DevInfo {
    pub servers: Vec<crate::dev::servers::ServerItem>,
    pub docker: Vec<crate::dev::servers::DockerGroup>,
    /// Recordados que no corren, con su índice en la lista de recordados.
    pub stopped: Vec<(usize, crate::dev::servers::Recent)>,
    pub hint: String,
    pub repos: Vec<crate::dev::gitwatch::RepoStatus>,
    /// Carpeta vigilada y cuántos repos tiene.
    pub folders: Vec<(String, usize)>,
    pub ignored: Vec<String>,
    pub git_updated: Option<f64>,
    pub git_msg: Option<(String, &'static str)>,
    /// Repo → «pull» | «push» en curso.
    pub syncing: Vec<(String, &'static str)>,
    pub gh: GhInfo,
    /// Repo abierto en el motor de proyectos.
    pub detail: Option<crate::dev::repo::RepoDetail>,
    /// Carpetas comunes donde también se buscan repos.
    pub auto_roots: Vec<String>,
    /// Demonio de Docker en marcha; None si no está instalado.
    pub dockerd: Option<bool>,
    /// Proyecto en el que estás trabajando.
    pub context: Option<crate::dev::context::Context>,
    /// Puertos a la escucha que no salen como servidor.
    pub ports: Vec<crate::dev::servers::Port>,
    /// CI en vivo de la rama actual de cada repo.
    pub ci: Vec<crate::dev::ci::Item>,
}

/// PR, bandeja y despliegues de la cuenta activa de `gh`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GhInfo {
    /// loading | nogh | noauth | error | ok
    pub state: &'static str,
    pub login: Option<String>,
    pub accounts: Vec<String>,
    pub review: Vec<crate::dev::github::Pr>,
    pub mine: Vec<crate::dev::github::Pr>,
    pub theirs: Vec<crate::dev::github::Pr>,
    pub merged: Vec<crate::dev::github::Pr>,
    pub inbox: Vec<crate::dev::github::InboxItem>,
    pub active: Vec<crate::dev::deploys::Deploy>,
    pub recent: Vec<crate::dev::deploys::Deploy>,
    pub updated: Option<f64>,
    pub msg: Option<(String, &'static str)>,
    /// PR con una acción en curso (url).
    pub busy: Vec<String>,
    /// PR abierta en su página de detalle.
    pub pr: Option<crate::dev::github::PrDetail>,
    /// Cada cuenta de `gh` con sus repos, del más reciente al más viejo.
    pub repos: Vec<(String, Vec<crate::dev::github::Remote>)>,
    /// Repos que se están clonando.
    pub cloning: Vec<String>,
    /// Carpeta donde se clonan.
    pub clone_dir: String,
}

/// Sistemas: servicios caídos, discos y hosts vigilados.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OpsInfo {
    pub failed: Vec<crate::services::ops::Failed>,
    pub disks: Vec<crate::services::ops::Disk>,
    /// Carpetas que más ocupan, medidas cuando un disco pasó del 90 %.
    pub heavy: Vec<(String, u64)>,
    pub hosts: Vec<crate::services::ops::Host>,
    pub hint: String,
}

/// Una tarea de «Mi día». `secs` es lo de hoy, en segundos enteros.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DayRow {
    pub id: String,
    pub text: String,
    pub place: String,
    pub secs: f64,
    pub done: bool,
    pub current: bool,
    /// Enlace de la tarea en su servicio.
    pub url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DayInfo {
    pub running: bool,
    pub rows: Vec<DayRow>,
    /// `None` con la función apagada.
    pub clickup: Option<ClickupInfo>,
    /// Reuniones registradas hoy.
    pub logged: Vec<LoggedRow>,
    /// Segundos de hoy: (tareas, reuniones).
    pub total: (f64, f64),
    pub meetings: Option<MeetingsInfo>,
}

/// Una fila de «Mi día».
#[derive(Debug, Clone, PartialEq)]
pub enum DayItem {
    Task(DayRow),
    Event(MeetRow),
    Logged(LoggedRow),
    /// Cuántas hay para elegir y si falló la lectura.
    Clickup(usize, bool),
}

impl DayInfo {
    /// [ahora, después, hecho].
    pub fn groups(&self) -> [Vec<DayItem>; 3] {
        let tasks = |f: fn(&&DayRow) -> bool| self.rows.iter().filter(f).cloned().map(DayItem::Task);
        let events = |over: bool| self.meetings.iter().flat_map(|m| &m.rows).filter(move |m| m.log.is_some() == over).cloned().map(DayItem::Event);
        let clickup = self.clickup.iter().map(|k| DayItem::Clickup(k.rows.len(), k.error.is_some()));
        [
            tasks(|t| t.current).collect(),
            events(false).chain(tasks(|t| !t.current && !t.done)).chain(clickup).collect(),
            events(true).chain(self.logged.iter().cloned().map(DayItem::Logged)).chain(tasks(|t| !t.current && t.done)).collect(),
        ]
    }
}

/// Una tarea de ClickUp que aún no está en tu día.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClickRow {
    pub id: String,
    pub name: String,
    pub sub: String,
    pub accent: Option<&'static str>,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClickupInfo {
    pub rows: Vec<ClickRow>,
    /// «hace 3 min», «Sincronizando…».
    pub note: String,
    pub error: Option<String>,
    /// Lo que se dice si no hay filas.
    pub empty: &'static str,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoggedRow {
    pub id: String,
    pub text: String,
    pub secs: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MeetRow {
    pub title: String,
    pub sub: String,
    pub accent: Option<&'static str>,
    /// Para entrar.
    pub url: Option<String>,
    /// Ya terminó: el evento que se puede registrar.
    pub log: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MeetingsInfo {
    pub rows: Vec<MeetRow>,
    /// El que está por empezar.
    pub near: Option<crate::services::meetings::Meeting>,
    pub note: String,
    pub error: Option<String>,
    pub empty: &'static str,
}

/// Lo que publican los servicios de herramientas para sus páginas.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToolsInfo {
    pub pomo: PomoInfo,
    pub reminders: Vec<ReminderRow>,
    /// Recordatorios que ya sonaron (texto, cuándo), para posponerlos o darlos por hechos.
    pub reminders_fired: Vec<(String, f64)>,
    pub fx: FxInfo,
    pub weather: WeatherInfo,
    pub day: DayInfo,
}

/// Entrada común de todos los `live()`. `now` y `clock24` se inyectan para que las
/// pruebas comprueben el formato de 12 h sin depender del reloj ni del escritorio.
#[derive(Debug, Clone, Default)]
pub struct LiveCtx {
    pub now: f64,
    pub clock24: bool,
    pub media: Option<Media>,
    pub playing: bool,
    pub players: Vec<(String, String)>,
    pub sinks: Vec<crate::services::audio_out::Output>,
    pub timer_left: Option<f64>,
    pub battery: Battery,
    pub volume: Volume,
    pub wifi: WifiInfo,
    pub bt: BtInfo,
    pub radios: Radios,
    pub modes: Modes,
    pub net: NetInfo,
    pub sys: SysInfo,
    pub ops: OpsInfo,
    pub privacy: PrivacyInfo,
    pub downloads: DownloadsInfo,
    pub drives: Vec<Drive>,
    /// Estilo elegido y estado de cada función.
    pub style: String,
    /// Estilo de las burbujas de la pestaña (A–E).
    pub tab_bubbles: &'static str,
    pub features: Vec<(&'static str, bool)>,
    pub weather: WeatherInfo,
    pub fx: FxInfo,
    pub reminders: Vec<ReminderRow>,
    /// Recordatorios que ya sonaron (texto, cuándo), para posponerlos o darlos por hechos.
    pub reminders_fired: Vec<(String, f64)>,
    pub notifs: Vec<NotifRow>,
    pub unread: u32,
    pub tasks: Vec<Activity>,
    pub pomo: PomoInfo,
    pub day: DayInfo,
    /// Historial del portapapeles, el más reciente primero.
    pub clipboard: Vec<String>,
    pub clip_dev: Vec<crate::services::devclip::Out>,
    pub agents: crate::services::agents::AgentsData,
    pub agents_running: Vec<&'static str>,
    pub dev: DevInfo,
    pub presence: crate::services::presence_rt::PresenceSnap,
    pub presence_conf: crate::config::Presence,
    /// epoch en que empezó la grabación que controla la isla.
    pub record_since: Option<f64>,
}
