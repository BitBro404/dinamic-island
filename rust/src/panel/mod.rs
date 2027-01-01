//! Panel expandido: decisiones puras (vista, tap, plegado, rueda, tamaño) y puente core → páginas.
//! Referencia: `legacy/isla_dinamica/window.py` (`_tap`, `_set_hover`, `_on_scroll`, `_anim_step`).

pub mod pages;
pub mod ui;

/// Lo que un botón del panel pide al programa.
// sin `Debug`: puede llevar la contraseña de una red
#[derive(Clone, PartialEq)]
pub enum Cmd {
    /// Orden MPRIS: «Previous», «PlayPause» o «Next».
    Media(&'static str),
    /// Ir a ese segundo de la canción.
    Seek(f64),
    /// Nombre en el bus del reproductor elegido.
    Player(String),
    Output(crate::services::audio_out::Output),
    /// Algo se desplegó dentro de la página: volver a medir el panel.
    Measure,
    Volume(f64),
    Mute,
    /// Ajuste rápido (`services::quick::toggle`).
    Quick(&'static str),
    /// Cambiar de página.
    Go(&'static str),
    WifiScan,
    WifiConnect(WifiNet, Option<String>),
    /// Ruta del dispositivo y si se conecta o se desconecta.
    BtConnect(String, bool),
    /// Ajustes del escritorio en el apartado dado.
    Settings(&'static str),
    Monitor,
    OpenDrive(String),
    Eject(String),
    Power(PowerAction),
    OpenDownloads,
    OpenFile(String),
    ShowFile(String),
    Style(&'static str),
    /// Talla de la isla, barra de carga y grosor de la barra.
    Size(&'static str),
    Bar(&'static str),
    BarWidth(u32),
    /// Color propio en `#rrggbb`; vacío, el del tema.
    Primary(String),
    Secondary(String),
    /// Letra: familia (vacía, la del tema), tamaño en % y grosor.
    FontFamily(String),
    FontScale(u32),
    FontWeight(i32),
    /// Brillo de la pantalla, de 0 a 1.
    Brightness(f64),
    /// Estilo de las burbujas de la pestaña (A–E).
    TabBubbles(&'static str),
    Feature(&'static str, bool),
    /// Temporizador de tantos minutos; 0 = detener.
    Timer(u32),
    /// Pomodoro: «toggle», «skip» o «reset».
    Pomo(&'static str),
    /// Ajustes del Pomodoro: enfoque, descanso, descanso largo (min), largo cada N y seguir solo.
    PomoConf(u32, u32, u32, u32, bool),
    /// Texto y hora (segundos epoch); sin hora la saca del texto.
    ReminderAdd(String, Option<f64>),
    ReminderDel(String),
    /// Pospone un recordatorio que ya sonó (minutos; 0 = darlo por hecho).
    ReminderSnooze(String, u32),
    /// «Mi día»: empezar una tarea, pausar o seguir la actual, terminarla.
    DayStart(String),
    DayToggle,
    DayDone,
    DayResume(String),
    DayDel(String),
    /// Empieza la tarea de ClickUp con ese id, o sigue con ella.
    ClickupStart(String),
    ClickupSync,
    MeetingsSync,
    /// Entra a la videollamada y pone en pausa la tarea en marcha.
    MeetJoin(String),
    /// Registra una reunión escrita a mano: «Diseño 45 min».
    MeetLog(String),
    /// Registra un evento del calendario que ya terminó.
    MeetLogEvent(String),
    /// Lo registra y sigue con la tarea que se pausó al entrar.
    MeetDone(String),
    /// Suma o quita minutos a una reunión registrada.
    MeetAdjust(String, i32),
    /// Copia el resumen de hoy.
    DayCopy,
    Copy(String),
    ClipDel(String),
    ClipClear,
    FxRefresh,
    WeatherRefresh,
    City(String),
    /// Releer el consumo y pedir ya la cuota en vivo.
    AgentsRefresh,
    /// Se abrió la página de agentes: los turnos terminados ya se vieron.
    AgentsSeen,
    ServersScan,
    ServerStop(u16),
    ServerRestart(u16),
    DockerStop(String),
    DockerRestart(String),
    /// SIGTERM al dueño de un puerto (otros puertos).
    PortKill(u16),
    /// Abre la terminal con los logs de un grupo Docker.
    DockerLogs(String),
    /// Trae al frente la ventana donde corre el agente («claude», «codex»…).
    AgentFocus(String),
    /// Motor de proyectos: abrir un repo y lo que se hace en él (ruta primero).
    RepoOpen(String),
    GitStage(String, Vec<String>),
    GitUnstage(String, Vec<String>),
    GitDiscard(String, String),
    GitCommit(String, String),
    GitSwitch(String, String),
    GitNewBranch(String, String),
    GitFetch(String),
    /// Ruta y rama destino; el origen es la rama actual.
    GitPr(String, String),
    /// Stash: «push» (guardar cambios), «pop» o «drop» de una referencia («stash@{0}»).
    GitStash(String, &'static str, String),
    /// Fusiona esa rama local en la actual; «--abort» cancela un merge a medias.
    GitMerge(String, String),
    /// Crea la rama local que sigue a una remota («origin/feat») y se cambia a ella.
    GitTrack(String, String),
    /// Reanudar (true) o suspender (false) el demonio de Docker.
    Dockerd(bool),
    /// Logs / reinicio de una unidad systemd caída (nombre, de usuario).
    UnitLogs(String, bool),
    UnitRestart(String, bool),
    HostAdd(String),
    HostDel(String),
    Relaunch(usize),
    Forget(usize),
    OpenWeb(String),
    GitRefresh,
    GitAddFolder(String),
    GitRemoveFolder(String),
    GitDisconnect(String),
    GitReconnect(String),
    OpenFolder(String),
    OpenEditor(String),
    GitSync(String, &'static str),
    GhRefresh,
    /// segundos; 0 = reanudar, -1 = hasta mañana
    PresencePause(i64),
    PresenceMinutes(u32),
    PresenceAnswer(bool),
    PresenceEnroll,
    PresenceClear,
    NotifsClear,
    /// true = esta pantalla; false = elegir área
    Shot(bool),
    Record(bool),
    NotifRemove(usize),
    NotifOpen(usize),
    NotifsSeen,
    PresenceDay(u8),
    /// (inicio = true / fin = false, minutos a sumar)
    PresenceTime(bool, i32),
    PresenceIdentity(bool),
    OpenTeams,
    GhSwitch(String),
    /// Clona con esa cuenta ese repo suyo («owner/repo»).
    GhClone(String, String),
    /// Carpeta donde se clonan los repos.
    GhCloneDir(String),
    /// repo, número, acción (approve | merge | close)
    PrAction(String, u64, &'static str),
    /// Abre el detalle de una PR (repo, número).
    PrOpen(String, u64),
    /// Pide cambios en una PR con un texto.
    PrChanges(String, u64, String),
}

impl Cmd {
    /// Lo que abre otra ventana o apaga el equipo cierra antes el panel.
    pub fn closes(&self) -> bool {
        use Cmd::*;
        matches!(
            self,
            Settings(_) | Monitor | OpenDrive(_) | Power(_) | OpenDownloads | OpenFile(_) | ShowFile(_)
                | OpenWeb(_) | OpenFolder(_) | OpenEditor(_) | OpenTeams
        )
    }
}

use crate::core::CoreState;
use crate::events::EventSink;
use crate::pages::data::*;
use crate::pages::states::PowerAction;
use crate::ui::bubbles::bubble_extension;
use crate::pages::FEATURES;
use crate::ui::skins;
use crate::ui::style;

/// Página que abre un clic. Solo en la píldora compacta y no justo tras soltar un arrastre.
pub fn tap_page(view: &str, bubble_page: Option<&str>, since_drag: f64) -> Option<String> {
    if !matches!(view, "compact" | "tab") || since_drag < 0.3 {
        return None;
    }
    Some(bubble_page.unwrap_or("home").to_string())
}

/// Página a la que vuelve el panel al plegarse.
pub fn collapse_page(recording: bool) -> &'static str {
    if recording {
        "record"
    } else {
        "home"
    }
}

/// Paso de volumen de la rueda (±5 %), solo con la isla cerrada.
pub fn scroll_delta(view: &str, dir: i32) -> Option<i32> {
    matches!(view, "compact" | "note" | "media" | "card").then_some(if dir >= 0 { 5 } else { -5 })
}

/// Ancho del panel: el de la talla, o el de la página abierta si su letra no cabe.
pub fn panel_width(min_w: i32) -> i32 {
    style::size().panel.max(min_w)
}

/// Alto natural con tope en el 80 % de la pantalla; lo que no quepa se desplaza.
pub fn panel_height(natural_h: i32, screen_h: i32) -> i32 {
    natural_h.min(screen_h * 4 / 5)
}

/// Tamaño pedido al `Stack`: el marco menos lo que ocupan las burbujas.
pub fn stack_request(view: &str, size: (i32, i32), vertical: bool, bubbles: usize) -> (i32, i32) {
    let ext = if view == "compact" {
        bubble_extension(bubbles)
    } else {
        0
    };
    let (w, h) = if vertical {
        (size.0, size.1 - ext)
    } else {
        (size.0 - ext, size.1)
    };
    (w.max(1), h.max(1))
}

/// Primera batería de `base` (normalmente `/sys/class/power_supply`).
// shortcut: sysfs en vez de UPower (sin «Full» ni tope de carga); pasar a UPower si hace falta paridad.
pub fn read_battery(base: &std::path::Path) -> Battery {
    let leer = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap_or_default();
    let Ok(dirs) = std::fs::read_dir(base) else {
        return Battery::default();
    };
    for d in dirs.flatten().map(|e| e.path()) {
        if leer(d.join("type")).trim() != "Battery" {
            continue;
        }
        let Ok(percent) = leer(d.join("capacity")).trim().parse::<f64>() else {
            continue;
        };
        return Battery {
            present: true,
            percent,
            charging: leer(d.join("status")).trim() == "Charging",
            limit: None,
        };
    }
    Battery::default()
}

/// Entrada de `live()` de las páginas a partir del estado compartido.
pub fn live_ctx(core: &CoreState, now: f64, battery: Battery) -> LiveCtx {
    let s = &core.services;
    let (audio, q) = (&s.audio, &s.quick);
    LiveCtx {
        now,
        clock24: core.clock24(),
        battery: Battery {
            limit: q.charge.and_then(|(on, end)| on.then_some(end)),
            ..battery
        },
        volume: Volume {
            value: audio.volume,
            muted: audio.muted,
        },
        media: s.media.as_ref().map(|m| Media {
            title: m.title.clone(),
            artist: m.artist.clone(),
            album: m.album.clone(),
            position: m.position,
            length: m.length,
            player: m.name.clone(),
            can_seek: m.can_seek,
        }),
        playing: s.media.as_ref().is_some_and(|m| m.playing),
        players: s.players.clone(),
        sinks: audio.sinks.clone(),
        wifi: WifiInfo {
            enabled: q.wifi == Some(true),
            active: q.wifi_active.clone(),
            wired: q.wired,
            ..s.wifi.clone()
        },
        style: skins::current().key.into(),
        tab_bubbles: crate::ui::tabbub::current(),
        features: FEATURES.iter().map(|f| (f.key, core.is_feature(f.key))).collect(),
        net: NetInfo {
            wifi_active: q.wifi_active.clone(),
            ..s.net.clone()
        },
        sys: s.sys.clone(),
        ops: s.ops.clone(),
        downloads: s.downloads.clone(),
        drives: s.drives.clone(),
        bt: BtInfo {
            available: q.bt.is_some(),
            powered: q.bt == Some(true),
            devices: q
                .bt_devices
                .iter()
                .map(|d| BtDevice {
                    busy: s.bt_busy.contains(&d.path),
                    ..d.clone()
                })
                .collect(),
        },
        radios: Radios {
            airplane: q.airplane == Some(true),
            dnd: q.dnd == Some(true),
        },
        modes: Modes {
            dark: q.dark == Some(true),
            night: q.night == Some(true),
            profile: q.profile.clone().unwrap_or_default(),
            awake: q.awake == Some(true),
        },
        privacy: PrivacyInfo {
            cam: s.privacy.cam.clone(),
            mic: s.privacy.mic.clone(),
        },
        // la página de clima trae el pronóstico entero; si aún no llegó, al menos lo de ahora
        weather: match &s.tools.weather {
            w if w.data.is_some() => w.clone(),
            w => WeatherInfo {
                data: s.weather.as_ref().map(|n| WeatherData {
                    temp: n.temp,
                    kind: n.kind.clone(),
                    desc: n.desc.clone(),
                    ..Default::default()
                }),
                ..w.clone()
            },
        },
        pomo: s.tools.pomo.clone(),
        day: s.tools.day.clone(),
        reminders: s.tools.reminders.clone(),
        reminders_fired: s.tools.reminders_fired.clone(),
        fx: s.tools.fx.clone(),
        timer_left: core.timer_remaining(std::time::Instant::now()),
        clipboard: s.clipboard.clone(),
        clip_dev: s.clip_dev.clone(),
        agents: s.agents.clone(),
        agents_running: s.agents_running.clone(),
        dev: s.dev.clone(),
        presence: s.presence.clone(),
        unread: core.unread(),
        record_since: s.record_since,
        presence_conf: s.presence_conf.clone(),
        notifs: core
            .notifications()
            .iter()
            .map(|n| crate::pages::data::NotifRow {
                app: n.app.clone(),
                icon: n.icon.clone(),
                summary: n.summary.clone(),
                body: n.body.clone(),
                time: n.time,
                ms: n.ms.clone(),
                image: n.image.clone(),
            })
            .collect(),
        tasks: crate::ui::bubbles::activities(core, now, core.timer_remaining(std::time::Instant::now())),
        ..Default::default()
    }
}
