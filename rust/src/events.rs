//! Traductores de eventos de servicios → avisos de la píldora, sin GTK.
//!
//! Cada servicio avisa con `deploy("start", …)`, `battery("low", …)`… y aquí se decide texto, icono,
//! color, sonido y acción. Los efectos los aplica `EventSink`, que en T6 será el `Core`.

use crate::services::daytasks::fmt_dur;
use crate::services::meetings::{when, Meeting};
use gtk::gio::{prelude::FileExt, File};
use crate::fmt::{bat_icon, cop, fecha_actual, fmt_size, hm, safe_to_open};
use std::collections::BTreeSet;

const GITHUB_APP: &str = "chrome-mjoklplbddabcmpepnokjaffbmgbkkgg-Default";

/// Un aviso para la píldora: campos opcionales porque cada evento usa solo los suyos.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Notice {
    pub secs: f64,
    pub kind: &'static str,
    pub icon: Option<String>,
    pub accent: Option<String>,
    pub app: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub text: Option<String>,
    pub right: Option<String>,
    pub right_accent: Option<String>,
    pub value: Option<f64>,
    pub muted: Option<bool>,
    pub action: Action,
    /// Categoría: decide si se ve con la isla escondida (`ui::tab`).
    pub cat: Option<&'static str>,
    /// Imagen del aviso (foto del contacto, miniatura…): archivo local.
    pub image: Option<String>,
}

impl Notice {
    pub fn pill(icon: &str, text: &str, accent: Option<&str>) -> Self {
        Self {
            kind: "pill",
            icon: Some(icon.into()),
            text: Some(text.into()),
            accent: accent.map(str::to_string),
            ..Default::default()
        }
    }

    pub fn card(icon: &str, app: &str, title: &str, body: &str) -> Self {
        Self {
            kind: "card",
            icon: Some(icon.into()),
            app: Some(app.into()),
            title: Some(title.into()),
            body: Some(body.into()),
            ..Default::default()
        }
    }
}

/// Aviso propio de la isla: tarjeta visible y entrada en el centro de notificaciones.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Alert {
    pub app: String,
    pub icon: String,
    pub title: String,
    pub body: String,
    pub secs: f64,
    pub action: Action,
}

/// Acción diferida: no se ejecuta al traducir, sino cuando el usuario pulsa.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Action {
    #[default]
    None,
    OpenUri(String),
    OpenWeb(String),
    OpenGithub(Option<String>),
    /// El recordatorio ya salió de la lista al vencer: se vuelve a crear con su texto.
    SnoozeReminder {
        text: String,
        minutes: u32,
    },
    OpenDrive(String),
    StartPomo,
    /// Entra a una videollamada; la tarea en marcha queda en pausa.
    JoinMeeting(String),
    /// Registra ese evento y sigue con la tarea que se pausó al entrar.
    LogMeeting(String),
    /// Abre «Mi día» en la isla.
    OpenDay,
    /// Abre la app que envió un aviso (solo si su `desktop-entry` coincide con su nombre).
    LaunchApp {
        desktop: String,
        app: String,
    },
}

impl Action {
    pub fn apply<S: EventSink + ?Sized>(&self, sink: &mut S) {
        match self {
            Self::None | Self::OpenDay | Self::LogMeeting(_) => {} // de esto se encarga la ventana
            Self::OpenUri(url) => sink.open_uri(url),
            Self::OpenWeb(url) | Self::JoinMeeting(url) => sink.open_web(url),
            Self::OpenGithub(url) => sink.open_github(url.as_deref()),
            Self::SnoozeReminder { text, minutes } => {
                sink.snooze(text, *minutes);
                sink.show(
                    2.0,
                    Notice::pill("alarm-symbolic", &format!("Pospuesto {minutes} min"), Some("blue")),
                );
            }
            Self::OpenDrive(vol) => sink.open_drive(vol),
            Self::StartPomo => sink.start_pomo(),
            Self::LaunchApp { desktop, app } => {
                let _ = launch_notif_app(desktop, app);
            }
        }
    }
}

/// Lo que el router necesita del resto del sistema; lo implementa `Core` y un fake en pruebas.
pub trait EventSink {
    fn show(&mut self, secs: f64, notice: Notice);
    fn alert(&mut self, alert: Alert);
    fn play(&mut self, files: &[&str]);
    fn feature(&self, name: &str) -> bool;
    fn dev_mark(&mut self, kind: &str, id: &str);
    fn snooze(&mut self, text: &str, mins: u32);
    fn charge_limit_end(&self) -> Option<u32>;
    fn charge_target(&self) -> u32;
    fn weather_soon(&self) -> Option<Soon>;
    fn fx(&self) -> (Option<f64>, f64);
    fn pomo(&self, next: &str) -> (u32, bool);
    fn open_drive(&mut self, vol: &str);
    fn start_pomo(&mut self);
    fn clock24(&self) -> bool;
    fn open_github(&mut self, url: Option<&str>);
    fn open_uri(&mut self, url: &str);
    fn open_web(&mut self, url: &str);
}

#[derive(Debug, Clone, PartialEq)]
pub struct Soon {
    pub hour: String,
    pub kind: String,
    pub pop: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reminder {
    pub at: f64,
    pub text: String,
}

impl Reminder {
    pub fn new(at: f64, text: impl Into<String>) -> Self {
        Self {
            at,
            text: text.into(),
        }
    }
}

/// Datos de un despliegue, agrupados como en el diccionario del servicio original.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeployInfo<'a> {
    pub name: &'a str,
    pub env: &'a str,
    pub state: &'a str,
    pub commit: Option<&'a str>,
    pub repo: Option<&'a str>,
    pub url: Option<&'a str>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GithubEvent {
    pub repo: String,
    pub num: u32,
    pub title: String,
    pub author: String,
    pub url: String,
    pub kind: Option<String>,
    pub reason: Option<String>,
    pub id: Option<String>,
    pub ci: Option<String>,
    pub review: Option<String>,
}

pub struct EventRouter<'a, S: EventSink + ?Sized> {
    sink: &'a mut S,
    rain_warned: Option<String>,
}

impl<'a, S: EventSink + ?Sized> EventRouter<'a, S> {
    pub fn new(sink: &'a mut S) -> Self {
        Self {
            sink,
            rain_warned: None,
        }
    }

    fn show(&mut self, secs: f64, notice: Notice) {
        self.sink.show(secs, notice);
    }

    /// Aviso del sistema: también se ve con la isla escondida.
    fn system(&mut self, secs: f64, mut notice: Notice) {
        notice.cat = Some("system");
        self.show(secs, notice);
    }

    fn alert_with(
        &mut self,
        secs: f64,
        app: &str,
        icon: &str,
        title: &str,
        body: &str,
        action: Action,
    ) {
        self.sink.alert(Alert {
            app: app.into(),
            icon: icon.into(),
            title: title.into(),
            body: body.into(),
            secs,
            action,
        });
    }

    pub fn volume(&mut self, v: f64, muted: bool) {
        self.sink.show(
            1.8,
            Notice {
                kind: "volume",
                cat: Some("user"),
                value: Some(v),
                muted: Some(muted),
                secs: 1.8,
                ..Default::default()
            },
        );
    }

    pub fn battery(&mut self, kind: &str, pct: f64) {
        match kind {
            "low" => {
                self.sink.play(&["dialog-warning.oga", "bell.oga"]);
                self.system(
                    12.0,
                    Notice::card(
                        "battery-caution-symbolic",
                        "Batería",
                        &format!("Batería baja · {pct:.0} %"),
                        "Conecta el cargador para no perder tu trabajo.",
                    ),
                );
            }
            "full" => {
                self.sink.play(&["complete.oga"]);
                let target = self.sink.charge_target();
                let (title, body) = if target < 100 {
                    (format!("Batería al {target} % · tope de cuidado"),
                     format!("Se detuvo la carga en {target} % para cuidar la batería. Si necesitas el 100 %, apaga «Cuidar batería»."))
                } else {
                    (
                        "Carga completa · 100 %".into(),
                        "Ya puedes desconectar el cargador.".into(),
                    )
                };
                self.system(
                    10.0,
                    Notice::card("battery-full-charged-symbolic", "Batería", &title, &body),
                );
            }
            other => {
                let charging = other == "charging";
                let (text, accent) = if charging {
                    ("Cargando", Some("green"))
                } else {
                    ("Con batería", None)
                };
                let mut right = format!("{pct:.0}%");
                if charging {
                    if let Some(end) = self.sink.charge_limit_end() {
                        right.push_str(&format!(" · hasta {end}%"));
                    }
                }
                let mut n = Notice::pill(bat_icon(pct, charging), text, accent);
                n.right = Some(right);
                n.right_accent = accent.map(str::to_string);
                self.system(4.5, n);
            }
        }
    }

    pub fn weather(&mut self) {
        let Some(soon) = self.sink.weather_soon() else {
            return;
        };
        let key = format!("{} {}", fecha_actual(), soon.hour);
        if self.rain_warned.as_deref() == Some(key.as_str()) {
            return;
        }
        self.rain_warned = Some(key);
        let storm = soon.kind == "storm";
        let mut n = Notice::pill(
            if storm {
                "weather-storm-symbolic"
            } else {
                "weather-showers-symbolic"
            },
            &format!(
                "{} hacia las {}",
                if storm { "Tormenta" } else { "Lluvia" },
                soon.hour
            ),
            Some("blue"),
        );
        n.right = Some(format!("{}%", soon.pop));
        n.right_accent = Some("blue".into());
        self.show(4.0, n);
    }

    pub fn privacy(&mut self, kind: &str, apps: &[&str]) {
        let who = apps.join(", ");
        let (icon, accent, text) = if kind == "cam" {
            (
                "camera-web-symbolic",
                "green",
                format!("{who} está usando la cámara"),
            )
        } else {
            (
                "audio-input-microphone-symbolic",
                "orange",
                format!("{who} está usando el micrófono"),
            )
        };
        self.system(3.5, Notice::pill(icon, &text, Some(accent)));
    }

    pub fn git(
        &mut self,
        kind: &str,
        name: &str,
        count: u32,
        upstream: &str,
        path: &str,
        branch: &str,
    ) {
        let plural = if count != 1 { "s" } else { "" };
        let accion = Action::OpenUri(format!("file://{path}"));
        if kind == "ahead" {
            self.alert_with(
                10.0,
                &format!("Git · {name}"),
                "go-up-symbolic",
                &format!("{count} commit{plural} sin subir"),
                &format!("{branch} → {upstream} · haz push para sincronizar"),
                accion,
            );
        } else {
            self.sink.dev_mark("behind", path);
            self.alert_with(
                10.0,
                &format!("Git · {name}"),
                "emblem-synchronizing-symbolic",
                &format!("{count} commit{plural} nuevo{plural} en {upstream}"),
                "Haz pull para sincronizar",
                accion,
            );
        }
    }

    pub fn reminder(&mut self, r: &Reminder, late: bool) {
        if !self.sink.feature("reminders") {
            return;
        }
        self.sink.play(&["alarm-clock-elapsed.oga", "complete.oga"]);
        let hm_ = hm(r.at, self.sink.clock24());
        let app = if late {
            format!("Recordatorio · pendiente desde las {hm_}")
        } else {
            format!("Recordatorio · {hm_}")
        };
        let mut n = Notice::card("alarm-symbolic", &app, &r.text, "Clic para posponer 10 min");
        n.action = Action::SnoozeReminder {
            text: r.text.clone(),
            minutes: 10,
        };
        self.show(20.0, n);
    }

    /// Tarjeta del próximo evento: si es una videollamada, el clic entra.
    pub fn meeting(&mut self, m: &Meeting, now: f64) {
        let app = format!("{} · {}", m.kind(), hm(m.start as f64, self.sink.clock24()));
        let hint = if m.url.is_some() { "clic para entrar" } else { "clic para ver Mi día" };
        let body = format!("{} · {hint}", when(m.start, now));
        let mut n = Notice::card("x-office-calendar-symbolic", &app, &m.title, &body);
        n.action = m.url.clone().map_or(Action::OpenDay, Action::JoinMeeting);
        n.cat = Some("call"); // también con la isla escondida
        self.show(30.0, n);
    }

    /// Tarjeta al terminar: un clic registra `secs` y, si se pausó una tarea al entrar, sigue con ella.
    pub fn meeting_over(&mut self, m: &Meeting, secs: f64, resume: Option<&str>) {
        let then = resume.map(|t| format!(" y seguir con «{t}»")).unwrap_or_default();
        let body = format!("clic para registrar {}{then}", fmt_dur(secs));
        let mut n = Notice::card("x-office-calendar-symbolic", "Reunión terminada", &m.title, &body);
        n.action = Action::LogMeeting(m.id.clone());
        n.cat = Some("call");
        self.show(30.0, n);
    }

    pub fn fx_day(&mut self) {
        let (change, trm) = self.sink.fx();
        let mut n = Notice::pill("money-symbolic", &format!("TRM hoy {}", cop(trm)), None);
        if let Some(ch) = change {
            let flecha = if ch > 0.0 { "▲" } else { "▼" };
            n.right = Some(format!("{} {:.1}%", flecha, ch.abs()).replace('.', ","));
            n.right_accent = Some(if ch > 0.0 { "red" } else { "green" }.into());
        }
        self.show(5.0, n);
    }

    pub fn download(&mut self, kind: &str, name: &str, path: &str, size: u64) {
        if kind == "cancelled" {
            self.show(
                3.0,
                Notice::pill(
                    "folder-download-symbolic",
                    &format!("Descarga cancelada · {name}"),
                    None,
                ),
            );
            return;
        }
        let seguro = safe_to_open(name);
        let destino = if seguro {
            path
        } else {
            path.rsplit_once('/').map(|(d, _)| d).unwrap_or(path)
        };
        let mut n = Notice::card(
            "folder-download-symbolic",
            "Descarga terminada",
            name,
            &format!(
                "{} · clic para {}",
                fmt_size(size),
                if seguro { "abrir" } else { "ver en la carpeta" }
            ),
        );
        n.action = Action::OpenUri(File::for_path(destino).uri().into());
        self.show(7.0, n);
    }

    pub fn net(&mut self, kind: &str, name: Option<&str>) {
        let name = name.unwrap_or("");
        let (secs, icon, accent, text) = match kind {
            "vpn_on" => (
                3.0,
                "network-vpn-symbolic",
                Some("blue"),
                format!("VPN conectada · {name}"),
            ),
            "vpn_off" => (
                4.0,
                "network-vpn-symbolic",
                Some("orange"),
                format!("VPN desconectada · {name}"),
            ),
            "offline" => (
                6.0,
                "network-offline-symbolic",
                Some("red"),
                "Sin Internet".into(),
            ),
            _ => (
                3.0,
                "network-transmit-receive-symbolic",
                Some("green"),
                "Internet de vuelta".into(),
            ),
        };
        self.system(secs, Notice::pill(icon, &text, accent));
    }

    pub fn sysmon(&mut self, kind: &str, name: &str, value: f64) {
        let (icon, accent, text, right) = match kind {
            "cpu" => (
                "utilities-system-monitor-symbolic",
                "orange",
                format!("{name} usa mucha CPU"),
                format!("{value:.0}%"),
            ),
            "ram" => (
                "dialog-warning-symbolic",
                "red",
                format!(
                    "Queda poca memoria{}",
                    if name.is_empty() {
                        String::new()
                    } else {
                        format!(" · {name}")
                    }
                ),
                format!("{value:.0}% libre"),
            ),
            _ => (
                "dialog-warning-symbolic",
                "red",
                "La CPU está muy caliente".into(),
                format!("{value:.0}°"),
            ),
        };
        let mut n = Notice::pill(icon, &text, Some(accent));
        n.right = Some(right);
        n.right_accent = Some(accent.into());
        self.system(6.0, n);
    }

    pub fn server(&mut self, kind: &str, name: &str, port: Option<u16>) {
        let where_ = match port {
            Some(p) => format!("{name} · :{p}"),
            None => name.into(),
        };
        let (secs, icon, accent, text) = match kind {
            "up" => (
                3.0,
                "network-server-symbolic",
                Some("green"),
                format!("Listo · {where_}"),
            ),
            "stopped" => (
                2.5,
                "process-stop-symbolic",
                None,
                format!("Detenido · {where_}"),
            ),
            "restarting" => (
                3.0,
                "view-refresh-symbolic",
                Some("orange"),
                format!("Relanzando · {where_}"),
            ),
            "failed" => (
                6.0,
                "dialog-error-symbolic",
                Some("red"),
                format!("No se pudo relanzar · {where_}"),
            ),
            "crash" => (
                8.0,
                "view-refresh-symbolic",
                Some("red"),
                format!("Se reinicia sin parar · {where_}"),
            ),
            _ => (
                6.0,
                "dialog-error-symbolic",
                Some("red"),
                format!("Se cayó · {where_}"),
            ),
        };
        self.show(secs, Notice::pill(icon, &text, accent));
    }

    pub fn deploy(&mut self, kind: &str, d: &DeployInfo<'_>) {
        let where_ = format!("{} · {}", d.name, d.env);
        if kind == "start" {
            self.show(
                3.0,
                Notice::pill(
                    "emblem-synchronizing-symbolic",
                    &format!("Desplegando {where_}"),
                    Some("orange"),
                ),
            );
        } else if d.state == "SUCCESS" {
            self.show(
                5.0,
                Notice::pill(
                    "emblem-ok-symbolic",
                    &format!("Desplegado · {where_}"),
                    Some("green"),
                ),
            );
        } else {
            let mut n = Notice::card(
                "dialog-error-symbolic",
                "Despliegue fallido",
                &where_,
                d.commit.or(d.repo).unwrap_or(""),
            );
            n.action = d.url.map(|u| Action::OpenWeb(u.into())).unwrap_or_default();
            self.show(12.0, n);
        }
    }

    pub fn github(&mut self, kind: &str, p: &GithubEvent) {
        let ref_ = format!("{}#{}", p.repo, p.num);
        let go = Action::OpenGithub(Some(p.url.clone()));
        match kind {
            "inbox" => {
                let app = format!("GitHub · {}", p.kind.as_deref().unwrap_or(""));
                self.alert_with(
                    10.0,
                    app.trim_end_matches([' ', '·']),
                    GITHUB_APP,
                    &p.title,
                    format!("{} · {}", p.repo, p.reason.as_deref().unwrap_or(""))
                        .trim_matches([' ', '·']),
                    go,
                );
            }
            "new_pr" => {
                self.sink.dev_mark("pr", p.id.as_deref().unwrap_or(&p.url));
                self.alert_with(
                    10.0,
                    "GitHub · PR nueva",
                    GITHUB_APP,
                    &p.title,
                    &format!("{ref_} · {}", p.author),
                    go,
                );
            }
            "review" => {
                self.sink.dev_mark("pr", p.id.as_deref().unwrap_or(&p.url));
                self.alert_with(
                    10.0,
                    "GitHub · Revisión pedida",
                    GITHUB_APP,
                    &p.title,
                    &format!("{ref_} · {}", p.author),
                    go,
                );
            }
            "merged" => self.alert_with(
                10.0,
                "GitHub · PR fusionada",
                GITHUB_APP,
                &p.title,
                &ref_,
                go,
            ),
            "ci" => {
                let good = p.ci.as_deref() == Some("SUCCESS");
                self.alert_with(
                    if good { 5.0 } else { 10.0 },
                    "GitHub · CI",
                    if good {
                        "emblem-ok-symbolic"
                    } else {
                        "dialog-error-symbolic"
                    },
                    &format!("CI {} · {ref_}", if good { "pasó" } else { "falló" }),
                    "",
                    go,
                );
            }
            "decision" => {
                let good = p.review.as_deref() == Some("APPROVED");
                self.alert_with(
                    10.0,
                    "GitHub · Revisión",
                    if good {
                        "emblem-ok-symbolic"
                    } else {
                        "document-edit-symbolic"
                    },
                    &format!(
                        "{} · {ref_}",
                        if good { "Aprobada" } else { "Piden cambios" }
                    ),
                    "",
                    go,
                );
            }
            _ => {}
        }
    }

    pub fn github_summary(&mut self, count: u32, items: &[GithubEvent]) {
        let repos: BTreeSet<&str> = items.iter().map(|i| i.repo.as_str()).collect();
        let todos: Vec<&str> = repos.iter().copied().collect();
        let mas = if todos.len() > 3 {
            format!(" y {} más", todos.len() - 3)
        } else {
            String::new()
        };
        let plural = if count != 1 { "es" } else { "" };
        self.alert_with(
            10.0,
            "GitHub",
            GITHUB_APP,
            &format!("{count} novedad{plural} sin leer"),
            &format!(
                "{}{mas}",
                todos.iter().take(3).copied().collect::<Vec<_>>().join(", ")
            ),
            Action::OpenGithub(None),
        );
    }

    /// Resultado del alivio de memoria al 90 % (services/memrelief.rs).
    pub fn memory(&mut self, freed: u64, apps: &[String], swap_full: bool, used: f64, top: &[(String, u64)]) {
        let size = crate::fmt::fmt_size;
        let big: Vec<String> = top.iter().map(|(n, b)| format!("{n} {}", size(*b))).collect();
        let big = format!("Lo que más ocupa: {}.", big.join(", "));
        let (title, body) = if freed >= 50 << 20 {
            (format!("Memoria liberada · {}", size(freed)), format!("Pasó a swap lo que no usaban: {}. {big}", apps.join(", ")))
        } else {
            let why = if swap_full { "La swap está casi llena o no hay. " } else { "No había apps en reposo que aliviar. " };
            (format!("Memoria al {used:.0} %"), format!("{why}{big}"))
        };
        self.system(10.0, Notice::card("utilities-system-monitor-symbolic", "Memoria", &title, &body));
    }

    /// Una unidad systemd pasó a «failed».
    pub fn unit_failed(&mut self, f: &crate::services::ops::Failed) {
        self.sink.play(&["dialog-warning.oga", "bell.oga"]);
        let kind = if f.user { "servicio de usuario" } else { "servicio del sistema" };
        let name = f.unit.replace("\\x2d", "-");
        self.system(10.0, Notice::card("dialog-error-symbolic", "Servicios", &format!("Falló {name}"), &format!("{kind} · {}", f.desc)));
    }

    /// Un disco pasó del 90 %.
    pub fn disk_full(&mut self, d: &crate::services::ops::Disk, heavy: &[(String, u64)]) {
        let size = crate::fmt::fmt_size;
        let mut body = format!("Quedan {}.", size(d.avail));
        if !heavy.is_empty() {
            let big: Vec<String> = heavy.iter().take(3).map(|(n, b)| format!("{n} {}", size(*b))).collect();
            body.push_str(&format!(" Lo que más ocupa: {}.", big.join(", ")));
        }
        self.system(12.0, Notice::card("drive-harddisk-symbolic", "Disco", &format!("{} al {:.0} %", d.mount, d.used_pct), &body));
    }

    /// Un host vigilado se cayó o volvió.
    pub fn host(&mut self, up: bool, name: &str, err: Option<&str>) {
        if up {
            self.system(4.0, Notice::pill("network-server-symbolic", &format!("Volvió · {name}"), Some("green")));
            return;
        }
        self.sink.play(&["dialog-warning.oga", "bell.oga"]);
        self.system(10.0, Notice::card("network-error-symbolic", "Hosts", &format!("{name} no responde"), err.unwrap_or("")));
    }

    /// Terminó el CI de la rama actual de un proyecto.
    pub fn ci(&mut self, it: &crate::dev::ci::Item) {
        let where_ = format!("{} · {}", it.slug.rsplit('/').next().unwrap_or(&it.slug), it.branch);
        if it.state == "SUCCESS" {
            let mut n = Notice::pill("emblem-ok-symbolic", &format!("CI pasó · {where_}"), Some("green"));
            n.cat = Some("github");
            self.show(4.0, n);
            return;
        }
        self.sink.play(&["dialog-warning.oga", "bell.oga"]);
        let bad = it.failed.clone().unwrap_or_default();
        let body = match &bad.step {
            Some(step) => format!("{} · paso «{step}»", bad.check),
            None => bad.check.clone(),
        };
        let url = bad.url.or_else(|| it.url.clone());
        self.alert_with(10.0, "GitHub · CI", "dialog-error-symbolic", &format!("CI falló · {where_}"), &body, Action::OpenGithub(url));
    }

    /// Terminó una orden larga de la terminal.
    pub fn long_command(&mut self, name: &str, rc: i32, secs: u64) {
        let ok = rc == 0;
        self.sink.play(if ok { &["complete.oga", "bell.oga"] } else { &["dialog-warning.oga", "bell.oga"] });
        let (icon, accent) = if ok { ("emblem-ok-symbolic", "green") } else { ("dialog-error-symbolic", "red") };
        let text = if ok { name.to_string() } else { format!("{name} · falló ({rc})") };
        let mut n = Notice::pill(icon, &text, Some(accent));
        n.right = Some(crate::fmt::fmt_secs(secs as f64));
        self.show(if ok { 6.0 } else { 10.0 }, n);
    }

    pub fn bt_connect(&mut self, name: &str, connected: bool, icon: &str) {
        let accent = if connected { Some("blue") } else { None };
        let mut n = Notice::pill(icon, name, accent);
        n.right = Some(
            if connected {
                "Conectado"
            } else {
                "Desconectado"
            }
            .into(),
        );
        n.right_accent = accent.map(str::to_string);
        self.system(4.0, n);
    }

    pub fn drive(&mut self, kind: &str, name: &str, vol: &str) {
        match kind {
            "usb" => {
                let mut n = Notice::card(
                    "media-removable-symbolic",
                    "Medio extraíble",
                    name,
                    "Haz clic para abrirlo",
                );
                n.action = Action::OpenDrive(vol.into());
                self.system(7.0, n);
            }
            "ejected" => self.system(
                3.0,
                Notice::pill(
                    "media-eject-symbolic",
                    &format!("Ya puedes retirar {name}"),
                    Some("green"),
                ),
            ),
            _ => self.system(
                3.5,
                Notice::pill("dialog-warning-symbolic", name, Some("red")),
            ),
        }
    }

    pub fn pomo_end(&mut self, prev: &str, next: &str) {
        self.sink.play(&["complete.oga", "alarm-clock-elapsed.oga"]);
        let (mins, auto) = self.sink.pomo(next);
        let label = match next {
            "long" => "descanso largo",
            "short" => "descanso",
            _ => "enfoque",
        };
        let title = if prev == "work" {
            "¡Buen trabajo! Toca descansar"
        } else {
            "¡Fin del descanso! A enfocarse"
        };
        let body = format!(
            "Siguiente: {label} de {mins} min{}",
            if auto {
                ""
            } else {
                " · haz clic para empezar"
            }
        );
        let mut n = Notice::card("timer-symbolic", "Pomodoro", title, &body);
        n.action = if auto {
            Action::None
        } else {
            Action::StartPomo
        };
        self.show(10.0, n);
    }

    pub fn welcome(&mut self, back: bool, name: &str, battery_pct: Option<f64>) {
        let (icon, text) = if back {
            (
                "weather-clear-symbolic",
                format!("Bienvenido de vuelta, {name}"),
            )
        } else {
            ("face-smile-symbolic", format!("Hola, {name}"))
        };
        let mut n = Notice::pill(icon, &text, None);
        if back {
            if let Some(pct) = battery_pct {
                n.right = Some(format!("{pct:.0}%"));
            }
        }
        self.show(3.5, n);
    }
}

/// ¿El `desktop-entry` de un aviso es de la app que lo envía? Cualquiera puede falsear el hint.
pub fn desktop_matches_app(desktop: &str, app: &str) -> bool {
    let norm = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let (d, a) = (norm(desktop.rsplit('.').next().unwrap_or(desktop)), norm(app));
    !d.is_empty() && !a.is_empty() && (d.contains(&a) || a.contains(&d))
}

fn launch_notif_app(desktop: &str, app: &str) -> bool {
    use gtk::gio::prelude::*;
    let id = |s: &str| format!("{}.desktop", s.trim_end_matches(".desktop"));
    let try_launch = |name: &str| {
        gtk::gio::DesktopAppInfo::new(&id(name)).is_some_and(|a| a.launch(&[], None::<&gtk::gio::AppLaunchContext>).is_ok())
    };
    (desktop_matches_app(desktop, app) && try_launch(desktop)) || try_launch(&app.to_lowercase())
}
