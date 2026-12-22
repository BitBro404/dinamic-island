//! Estados puros de las 16 páginas y sus constructores diferidos.
//!
//! Cada estado guarda solo texto y banderas: la vista GTK (T11) se limita a pintarlos.

use crate::pages::data::*;
use crate::pages::format::*;
use crate::pages::{Feature, Page, Tool, FEATURES, TOOLS};
use crate::services::pomodoro::Phase;

#[derive(Debug, Clone, Default)]
pub struct HomeState {
    pub clock: String,
    pub date: String,
    pub battery: String,
    pub volume: String,
    pub weather: String,
    pub privacy: String,
    pub unread: String,
    pub wifi_tile: String,
    pub bt_tile: String,
    pub airplane: String,
    pub dnd: String,
    pub saver: String,
    pub charge: String,
}

impl Page for HomeState {
    fn key(&self) -> &'static str {
        "home"
    }

    fn live(&mut self, c: &LiveCtx) {
        self.clock = crate::fmt::hm(c.now, c.clock24);
        self.date = fecha(c.now);
        self.battery = if c.battery.present {
            battery_text(c.battery.percent, c.battery.charging, c.battery.limit)
        } else {
            String::new()
        };
        self.volume = volume_text(c.volume.value, c.volume.muted);
        self.weather = weather_link_text(c.weather.data.as_ref(), c.weather.loading);
        self.privacy = crate::services::privacy::summary(&c.privacy.cam, &c.privacy.mic);
        let conectado =
            c.bt.devices
                .iter()
                .find(|d| d.connected)
                .map(|d| d.name.as_str());
        self.wifi_tile = wifi_tile_text(c.wifi.enabled, &c.wifi.active, c.wifi.wired);
        self.bt_tile = bt_tile_text(c.bt.powered, conectado);
        self.airplane = if c.radios.airplane {
            "Activado".into()
        } else {
            String::new()
        };
        self.dnd = if c.radios.dnd {
            "Activado".into()
        } else {
            String::new()
        };
        self.saver = saver_tile_text(&c.modes.profile);
        self.charge = charge_tile_text(c.battery.limit);
        self.unread = if c.unread == 0 {
            String::new()
        } else {
            // El emblema de la píldora topa en 99, igual que `_set_count`.
            c.unread.min(99).to_string()
        };
    }
}

#[derive(Debug, Clone)]
pub struct FeatureRow {
    pub key: &'static str,
    pub title: &'static str,
    pub desc: &'static str,
}

#[derive(Debug, Clone)]
pub struct ToolRow {
    pub icon: &'static str,
    pub text: &'static str,
    pub tip: &'static str,
    pub page: &'static str,
    pub feature: Option<&'static str>,
}

#[derive(Debug, Clone, Default)]
pub struct MoreState {
    pub features: Vec<FeatureRow>,
    pub tools: Vec<ToolRow>,
}

impl MoreState {
    pub fn new() -> Self {
        Self {
            features: FEATURES
                .iter()
                .map(|f: &Feature| FeatureRow {
                    key: f.key,
                    title: f.title,
                    desc: f.desc,
                })
                .collect(),
            tools: TOOLS
                .iter()
                .map(|t: &Tool| ToolRow {
                    icon: t.icon,
                    text: t.text,
                    tip: t.tip,
                    page: t.page,
                    feature: t.feature,
                })
                .collect(),
        }
    }
}

impl Page for MoreState {
    fn key(&self) -> &'static str {
        "more"
    }

    fn live(&mut self, _c: &LiveCtx) {}
}

#[derive(Debug, Clone, Default)]
pub struct NotifRowView {
    pub title: String,
    pub sub: String,
    pub icon: String,
    pub time: f64,
}

#[derive(Debug, Clone, Default)]
pub struct NotifsState {
    pub rows: Vec<NotifRowView>,
    pub empty: bool,
}

impl Page for NotifsState {
    fn key(&self) -> &'static str {
        "notifs"
    }

    fn live(&mut self, c: &LiveCtx) {
        self.rows = c
            .notifs
            .iter()
            .map(|n| NotifRowView {
                title: if n.summary.is_empty() {
                    n.app.clone()
                } else {
                    n.summary.clone()
                },
                sub: notif_sub(&n.app, n.time, &n.body, c.now, c.clock24),
                icon: n.icon.clone(),
                time: n.time,
            })
            .collect();
        self.empty = c.notifs.is_empty();
    }
}

#[derive(Debug, Clone, Default)]
pub struct NetworkState {
    pub down: String,
    pub up: String,
    pub rows: Vec<(&'static str, String)>,
}

impl Page for NetworkState {
    fn key(&self) -> &'static str {
        "network"
    }

    fn live(&mut self, c: &LiveCtx) {
        self.down = rate_or_dash(&c.net.down_series, c.net.down);
        self.up = rate_or_dash(&c.net.up_series, c.net.up);
        self.rows = net_rows(&c.net);
    }
}

#[derive(Debug, Clone, Default)]
pub struct WifiNetView {
    pub ssid: String,
    pub icon: String,
    pub sub: String,
    pub secure: bool,
    pub connected: bool,
}

#[derive(Debug, Clone, Default)]
pub struct WifiState {
    pub status: String,
    pub rows: Vec<WifiNetView>,
    pub empty: String,
    pub password_net: Option<String>,
    pub password_focused: bool,
    pub placeholder: String,
}

impl WifiState {
    /// Pide contraseña: el campo de texto real lo dibuja la vista; aquí no se guarda el secreto.
    pub fn need_password(&mut self, ssid: &str) -> String {
        self.password_net = Some(ssid.to_string());
        self.password_focused = true;
        self.placeholder = wifi_placeholder(ssid);
        self.placeholder.clone()
    }

    pub fn password_net(&self) -> Option<&str> {
        self.password_net.as_deref()
    }

    /// Confirma la contraseña introducida y olvida a qué red pertenecía.
    pub fn password_done(&mut self) {
        self.password_net = None;
        self.password_focused = false;
        self.placeholder.clear();
    }
}

impl Page for WifiState {
    fn key(&self) -> &'static str {
        "wifi"
    }

    fn live(&mut self, c: &LiveCtx) {
        let w = &c.wifi;
        self.status = wifi_status(w);
        self.rows = w
            .nets
            .iter()
            .map(|n| WifiNetView {
                ssid: n.ssid.clone(),
                icon: format!(
                    "network-wireless-signal-{}-symbolic",
                    wifi_quality(n.signal)
                ),
                sub: wifi_net_sub(n),
                secure: n.secure,
                connected: n.inuse,
            })
            .collect();
        self.empty = if !w.enabled {
            String::new()
        } else if w.nets.is_empty() {
            if w.scanning {
                WIFI_SEARCHING
            } else {
                WIFI_NOT_FOUND
            }
            .into()
        } else {
            String::new()
        };
    }

    fn on_collapse(&mut self) {
        self.password_done();
    }

    fn typing(&self) -> bool {
        self.password_net.is_some() && self.password_focused
    }
}

#[derive(Debug, Clone, Default)]
pub struct BtRowView {
    pub name: String,
    pub icon: String,
    pub sub: String,
    pub connected: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BtState {
    pub rows: Vec<BtRowView>,
    pub empty: String,
}

impl Page for BtState {
    fn key(&self) -> &'static str {
        "bt"
    }

    fn live(&mut self, c: &LiveCtx) {
        let b = &c.bt;
        if !b.available {
            self.empty = BT_NO_ADAPTER.into();
            self.rows.clear();
        } else if !b.powered {
            self.empty = BT_OFF.into();
            self.rows.clear();
        } else {
            self.empty = if b.devices.is_empty() {
                BT_NONE.into()
            } else {
                String::new()
            };
            let mut devices: Vec<&BtDevice> = b.devices.iter().collect();
            devices.sort_by(|a, z| {
                (!a.connected, a.name.to_lowercase()).cmp(&(!z.connected, z.name.to_lowercase()))
            });
            self.rows = devices
                .into_iter()
                .map(|d| BtRowView {
                    name: d.name.clone(),
                    icon: d.icon.clone(),
                    sub: bt_device_sub(d, d.busy),
                    connected: d.connected,
                })
                .collect();
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct UsbRowView {
    pub name: String,
    pub icon: String,
    pub sub: String,
}

#[derive(Debug, Clone, Default)]
pub struct UsbState {
    pub rows: Vec<UsbRowView>,
    pub empty: bool,
}

impl Page for UsbState {
    fn key(&self) -> &'static str {
        "usb"
    }

    fn live(&mut self, c: &LiveCtx) {
        self.empty = c.drives.is_empty();
        self.rows = c
            .drives
            .iter()
            .map(|d| UsbRowView {
                name: d.name.clone(),
                icon: d.icon.clone(),
                sub: usb_row_text(d.mounted),
            })
            .collect();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    Lock,
    Logout,
    Suspend,
    Reboot,
    Poweroff,
}

const POWER_BUTTONS: [(&str, &str, bool, PowerAction); 5] = [
    ("lock", "Bloquear", false, PowerAction::Lock),
    ("logout", "Salir", true, PowerAction::Logout),
    ("suspend", "Suspender", false, PowerAction::Suspend),
    ("reboot", "Reiniciar", true, PowerAction::Reboot),
    ("off", "Apagar", true, PowerAction::Poweroff),
];

#[derive(Debug, Clone)]
pub struct PowerState {
    pub confirm: Option<&'static str>,
    pub confirm_at: f64,
    pub hint: String,
    pub labels: [String; 5],
}

impl Default for PowerState {
    fn default() -> Self {
        Self::new()
    }
}

impl PowerState {
    /// Los 8 s del `GLib.timeout_add` del oráculo, como dato puro.
    pub const CONFIRM_SECS: f64 = 8.0;

    pub fn new() -> Self {
        Self {
            confirm: None,
            confirm_at: 0.0,
            hint: String::new(),
            labels: POWER_BUTTONS.map(|(_, txt, _, _)| txt.to_string()),
        }
    }

    /// Primero pide confirmación; el segundo clic devuelve la acción a ejecutar.
    pub fn click(&mut self, key: &str, now: f64) -> Option<PowerAction> {
        let (k, _, necesita, accion) = POWER_BUTTONS.iter().find(|(k, ..)| *k == key)?;
        if *necesita && self.confirm != Some(*k) {
            self.confirm = Some(*k);
            self.confirm_at = now;
            self.hint = "Vuelve a pulsar para confirmar".into();
            self.update_labels();
            return None;
        }
        self.reset();
        Some(*accion)
    }

    /// Devuelve `true` si había una confirmación pendiente y ha caducado.
    pub fn expire(&mut self, key: &str, now: f64) -> bool {
        if self.confirm == Some(key) && now - self.confirm_at >= Self::CONFIRM_SECS {
            self.reset();
            return true;
        }
        false
    }

    fn reset(&mut self) {
        self.confirm = None;
        self.hint.clear();
        self.update_labels();
    }

    fn update_labels(&mut self) {
        for (slot, (key, txt, _, _)) in self.labels.iter_mut().zip(POWER_BUTTONS) {
            *slot = if self.confirm == Some(key) {
                "¿Seguro?".into()
            } else {
                txt.to_string()
            };
        }
    }

    pub fn label(&self, key: &str) -> String {
        POWER_BUTTONS
            .iter()
            .position(|(k, ..)| *k == key)
            .map(|i| self.labels[i].clone())
            .unwrap_or_default()
    }

    pub fn hint(&self) -> &str {
        &self.hint
    }
}

impl Page for PowerState {
    fn key(&self) -> &'static str {
        "power"
    }

    fn live(&mut self, c: &LiveCtx) {
        if let Some(key) = self.confirm {
            self.expire(key, c.now);
        }
    }

    fn on_collapse(&mut self) {
        self.reset();
    }

    fn waiting(&self) -> bool {
        self.confirm.is_some()
    }
}

#[derive(Debug, Clone, Default)]
pub struct SystemState {
    pub cpu: String,
    pub cpu_sub: String,
    pub ram: String,
    pub ram_sub: String,
    pub temp: String,
    pub temp_sub: String,
    pub top: Vec<(String, String, String)>,
}

impl Page for SystemState {
    fn key(&self) -> &'static str {
        "system"
    }

    fn live(&mut self, c: &LiveCtx) {
        (self.cpu, self.cpu_sub) = system_cpu(&c.sys);
        (self.ram, self.ram_sub) = system_ram(&c.sys);
        (self.temp, self.temp_sub) = system_temp(&c.sys);
        self.top = c.sys.top.iter().take(5).map(system_top_row).collect();
    }
}

#[derive(Debug, Clone, Default)]
pub struct DownloadsState {
    pub active_header: String,
    pub active: Vec<(String, String)>,
    pub stalled_header: String,
    pub stalled: Vec<(String, String)>,
    pub recent_header: String,
    pub recent: Vec<(String, String)>,
    pub empty: bool,
}

impl Page for DownloadsState {
    fn key(&self) -> &'static str {
        "downloads"
    }

    fn live(&mut self, c: &LiveCtx) {
        let d = &c.downloads;
        self.active_header = download_header(d.active.len());
        self.active = d
            .active
            .iter()
            .map(|x| (x.name.clone(), download_active_sub(x)))
            .collect();
        self.stalled_header = if d.stalled.is_empty() {
            String::new()
        } else {
            "DETENIDAS".into()
        };
        self.stalled = d
            .stalled
            .iter()
            .map(|x| (x.name.clone(), download_stalled_sub(x, c.now)))
            .collect();
        self.recent_header = "RECIENTES".into();
        self.recent = d
            .recent
            .iter()
            .map(|x| (x.name.clone(), download_recent_sub(x, c.now)))
            .collect();
        self.empty = d.recent.is_empty();
    }
}

#[derive(Debug, Clone, Default)]
pub struct TimerState {
    pub text: String,
    pub stop_visible: bool,
    pub chips: Vec<&'static str>,
}

impl Page for TimerState {
    fn key(&self) -> &'static str {
        "timer"
    }

    fn live(&mut self, c: &LiveCtx) {
        self.text = timer_text(c.timer_left);
        self.stop_visible = c.timer_left.is_some();
        if self.chips.is_empty() {
            self.chips = TIMER_CHIPS.to_vec();
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PomoState {
    pub phase: String,
    pub time: String,
    pub cycle: String,
    pub accent: String,
}

impl Page for PomoState {
    fn key(&self) -> &'static str {
        "pomodoro"
    }

    fn live(&mut self, c: &LiveCtx) {
        let p = &c.pomo;
        self.phase = pomo_phase_text(p.phase, p.running, p.active);
        self.time = pomo_time_text(p.left);
        self.cycle = p.cycle.clone();
        self.accent = if p.phase == Phase::Work {
            "red"
        } else {
            "green"
        }
        .into();
    }
}

#[derive(Debug, Clone, Default)]
pub struct ReminderRowView {
    pub text: String,
    pub sub: String,
    pub soon: bool,
}

#[derive(Debug, Clone, Default)]
pub struct RemindersState {
    pub entry: String,
    pub hint: String,
    pub header: String,
    pub rows: Vec<ReminderRowView>,
    pub empty: bool,
}

impl RemindersState {
    /// La vista avisa al escribir; `live()` recalcula la pista con la hora del momento.
    pub fn set_entry(&mut self, texto: &str) {
        self.entry = texto.to_string();
    }
}

impl Page for RemindersState {
    fn key(&self) -> &'static str {
        "reminders"
    }

    fn live(&mut self, c: &LiveCtx) {
        let now = c.now as i64;
        self.header = if c.reminders.is_empty() {
            String::new()
        } else {
            reminder_header(c.reminders.len())
        };
        self.rows = c
            .reminders
            .iter()
            .map(|r| ReminderRowView {
                text: r.text.clone(),
                sub: reminder_sub(r.at, c.now, c.clock24),
                soon: r.at - c.now < 600.0,
            })
            .collect();
        self.empty = c.reminders.is_empty();
        self.hint = reminder_hint(&self.entry, None, now, c.clock24);
    }
}

#[derive(Debug, Clone, Default)]
pub struct FxState {
    pub big: String,
    pub change: String,
    pub day: String,
    pub range: String,
    pub source: String,
    pub cop_placeholder: String,
    pub usd: String,
    pub cop: String,
}

impl Page for FxState {
    fn key(&self) -> &'static str {
        "fx"
    }

    fn live(&mut self, c: &LiveCtx) {
        let f = &c.fx;
        self.big = fx_big(f.trm);
        self.change = fx_change(f);
        self.day = if f.trm.is_some() {
            fx_day(&f.day)
        } else {
            fx_no_data(f)
        };
        self.range = fx_range(&f.history);
        self.source = fx_source(f, c.now);
        self.cop_placeholder = f
            .trm
            .map(|v| crate::fmt::cop(v).trim_start_matches('$').to_string())
            .unwrap_or_default();
    }
}

#[derive(Debug, Clone, Default)]
pub struct WeatherState {
    pub temp: String,
    pub desc: String,
    pub place: String,
    pub range: String,
    pub tiles: Vec<(&'static str, String)>,
    pub hours: Vec<(String, String, String)>,
    pub days: Vec<(String, String, String, String)>,
    pub status: String,
    pub city_entry: String,
    pub city_focused: bool,
}

impl WeatherState {
    pub fn focus_city(&mut self) {
        self.city_focused = true;
    }

    pub fn set_city_entry(&mut self, texto: &str) {
        self.city_entry = texto.to_string();
    }

    /// Devuelve la ciudad escrita (vacía = cancelar) y suelta el foco.
    pub fn take_city(&mut self) -> String {
        self.city_focused = false;
        std::mem::take(&mut self.city_entry)
    }
}

impl Page for WeatherState {
    fn key(&self) -> &'static str {
        "weather"
    }

    fn live(&mut self, c: &LiveCtx) {
        self.status = weather_status(&c.weather, c.clock24);
        self.place = weather_place(&c.weather);
        let Some(d) = c.weather.data.as_ref() else {
            return;
        };
        self.temp = format!("{:.0}°", d.temp);
        self.desc = d.desc.clone();
        self.range = weather_range(d);
        self.tiles = weather_tiles(d);
        self.hours = d
            .hours
            .iter()
            .map(|h| {
                (
                    weather_hour_label(&h.hour),
                    format!("{:.0}°", h.temp),
                    weather_pop(h.pop),
                )
            })
            .collect();
        self.days = d
            .days
            .iter()
            .map(|day| {
                (
                    day.name.clone(),
                    format!("{:.0}°", day.min),
                    format!("{:.0}°", day.max),
                    weather_pop(day.pop),
                )
            })
            .collect();
    }

    fn on_open(&mut self, _c: &LiveCtx) {
        self.city_entry.clear();
    }

    fn on_collapse(&mut self) {
        self.city_focused = false;
        self.city_entry.clear();
    }

    fn typing(&self) -> bool {
        self.city_focused
    }
}

#[derive(Debug, Clone, Default)]
pub struct TasksState {
    pub rows: Vec<TaskRow>,
    pub subs: Vec<String>,
    keys: Vec<String>,
    /// Número de reconstrucciones: solo cambia cuando cambia `keys` (sin parpadeo).
    pub rebuilds: usize,
}

impl Page for TasksState {
    fn key(&self) -> &'static str {
        "tasks"
    }

    fn live(&mut self, c: &LiveCtx) {
        let rows = task_rows(&c.tasks);
        let keys: Vec<String> = rows.iter().map(|r| r.key.clone()).collect();
        if keys != self.keys {
            self.keys = keys;
            self.rows = rows;
            self.subs = self.rows.iter().map(|r| r.sub.clone()).collect();
            self.rebuilds += 1;
        } else {
            for (slot, row) in self.subs.iter_mut().zip(&rows) {
                *slot = row.sub.clone();
            }
        }
    }
}

pub fn build_home() -> Box<dyn Page> {
    Box::new(HomeState::default())
}
pub fn build_more() -> Box<dyn Page> {
    Box::new(MoreState::new())
}
pub fn build_notifs() -> Box<dyn Page> {
    Box::new(NotifsState::default())
}
pub fn build_network() -> Box<dyn Page> {
    Box::new(NetworkState::default())
}
pub fn build_wifi() -> Box<dyn Page> {
    Box::new(WifiState::default())
}
pub fn build_bt() -> Box<dyn Page> {
    Box::new(BtState::default())
}
pub fn build_usb() -> Box<dyn Page> {
    Box::new(UsbState::default())
}
pub fn build_power() -> Box<dyn Page> {
    Box::new(PowerState::new())
}
pub fn build_system() -> Box<dyn Page> {
    Box::new(SystemState::default())
}
pub fn build_downloads() -> Box<dyn Page> {
    Box::new(DownloadsState::default())
}
pub fn build_timer() -> Box<dyn Page> {
    Box::new(TimerState::default())
}
pub fn build_pomo() -> Box<dyn Page> {
    Box::new(PomoState::default())
}
pub fn build_reminders() -> Box<dyn Page> {
    Box::new(RemindersState::default())
}
pub fn build_tasks() -> Box<dyn Page> {
    Box::new(TasksState::default())
}
pub fn build_fx() -> Box<dyn Page> {
    Box::new(FxState::default())
}
pub fn build_weather() -> Box<dyn Page> {
    Box::new(WeatherState::default())
}

/// Constructores tal como los declaraba `registry.page(build, …)`: solo se llaman al abrir.
pub const BUILDERS: &[fn() -> Box<dyn Page>] = &[
    build_home,
    build_more,
    build_notifs,
    build_network,
    build_wifi,
    build_bt,
    build_usb,
    build_power,
    build_system,
    build_downloads,
    build_timer,
    build_pomo,
    build_reminders,
    build_tasks,
    build_fx,
    build_weather,
];
