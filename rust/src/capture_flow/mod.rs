//! T10: captura, grabación, privacidad y burbujas finales.
//!
//! Lógica pura y helpers de ciclo de vida. Las cadenas y conversiones de herramientas siguen viviendo
//! en `platform::{capture,record,clipboard}`: aquí se reciben por inyección, no se duplican. Tampoco
//! se habla con D-Bus, la cámara ni el escritorio: reloj, proceso auxiliar y sistema de archivos se
//! inyectan para poder probarlos con dobles.

use gtk::glib::DateTime;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Un archivo de hasta 1024 bytes se considera grabación a medias (el original exige `> 1024`).
pub const MIN_RECORDING_BYTES: u64 = 1024;
/// Regla exacta de `BecomeMonitor` en `platform/notify.py`.
pub const NOTIFY_RULE: &str =
    "type='method_call',interface='org.freedesktop.Notifications',member='Notify'";
/// Mismo timeout que el oráculo para `BecomeMonitor` (2 s).
pub const NOTIFY_TIMEOUT_MS: u32 = 2000;

// ─── Burbujas y actividades ────────────────────────────────────────────────────────────────

/// Espejo de `ui::bubbles::Activity`; el cableo decide si se convierte en la de la UI.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Activity {
    pub key: String,
    pub label: Option<String>,
    pub icon: Option<String>,
    pub accent: Option<String>,
    pub page: String,
    pub tip: String,
    pub progress: Option<f64>,
    pub art: bool,
    pub count: Option<u32>,
}

/// Dispositivo Bluetooth como lo entrega `services::bluetooth`.
#[derive(Debug, Clone, Default)]
pub struct BtDevice {
    pub name: String,
    pub battery: Option<f64>,
    pub icon: Option<String>,
    pub connected: bool,
}

fn battery_pct(value: Option<f64>) -> Option<f64> {
    value.filter(|p| p.is_finite() && (0.0..=100.0).contains(p))
}

/// Primera burbuja Bluetooth conectada, ordenada por nombre; batería `0` y `100` son válidas.
pub fn bluetooth_activity(devices: &BTreeMap<String, BtDevice>) -> Option<Activity> {
    let mut connected: Vec<&BtDevice> = devices.values().filter(|d| d.connected).collect();
    connected.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    let d = *connected.first()?;
    let name = if d.name.trim().is_empty() {
        "Dispositivo"
    } else {
        d.name.as_str()
    };
    let pct = battery_pct(d.battery);
    let tip = match pct {
        Some(p) => format!("{name} · {p:.0}%"),
        None => name.to_string(),
    };
    Some(Activity {
        key: "bt".into(),
        icon: Some(
            d.icon
                .clone()
                .unwrap_or_else(|| "bluetooth-active-symbolic".into()),
        ),
        accent: Some("blue".into()),
        page: "bt".into(),
        progress: pct.map(|p| p / 100.0),
        tip,
        ..Default::default()
    })
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Audio {
    #[default]
    None,
    Mic,
    System,
}

impl Audio {
    /// Etiquetas del panel «Grabar», en el orden del oráculo.
    pub const AUDIO: [(&'static str, &'static str); 3] = [
        ("none", "Sin audio"),
        ("mic", "Micrófono"),
        ("system", "Sonido del equipo"),
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Mic => "mic",
            Self::System => "system",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct AudioState {
    pub call: Option<String>,
    pub call_since: f64,
    pub audible: bool,
    pub outputs: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct MediaState {
    pub title: String,
    pub artist: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum PomoPhase {
    #[default]
    Work,
    Short,
    Long,
}

impl PomoPhase {
    fn label(self) -> &'static str {
        match self {
            Self::Work => "Enfoque",
            Self::Short => "Descanso",
            Self::Long => "Descanso largo",
        }
    }

    fn work(self) -> bool {
        self == Self::Work
    }
}

#[derive(Debug, Clone, Default)]
pub struct PomoState {
    pub active: bool,
    pub phase: PomoPhase,
    pub left: f64,
    pub length: f64,
}

#[derive(Debug, Clone, Default)]
pub struct ReminderState {
    pub at: f64,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct DeployState {
    pub name: String,
    pub env: String,
}

#[derive(Debug, Clone, Default)]
pub struct DownloadState {
    pub name: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum PresenceState {
    #[default]
    Away,
    Watching,
    Present,
}

/// Todo lo que `activities()` necesita del núcleo; `now` es monotónico y `wall`, epoch.
#[derive(Debug, Clone, Default)]
pub struct ActivitiesInput {
    pub now: f64,
    pub wall: f64,
    pub audio: Option<AudioState>,
    pub media: Option<MediaState>,
    pub playing: bool,
    pub pomo: Option<PomoState>,
    pub bt: Option<BTreeMap<String, BtDevice>>,
    pub bt_enabled: bool,
    pub recording_since: Option<f64>,
    pub reminder: Option<ReminderState>,
    pub deploy: Option<DeployState>,
    pub download: Option<DownloadState>,
    pub presence: Option<PresenceState>,
    pub timer_left: Option<f64>,
    pub timer_total: f64,
    pub art: bool,
}

fn fmt_secs(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Actividades en curso, en el orden de prioridad del oráculo (`ui/bubbles.py`).
pub fn activities(input: &ActivitiesInput) -> Vec<Activity> {
    let mut out = Vec::new();

    if let Some(au) = input
        .audio
        .as_ref()
        .and_then(|a| a.call.as_ref().map(|c| (a, c)))
    {
        let (au, call) = au;
        out.push(Activity {
            key: "call".into(),
            label: Some("Llamada".into()),
            icon: Some("call-start-symbolic".into()),
            accent: Some("green".into()),
            page: "home".into(),
            tip: format!("{call} · {}", fmt_secs(input.now - au.call_since)),
            ..Default::default()
        });
    }
    if input.playing {
        let media = input.media.as_ref();
        let title = media.map(|m| m.title.as_str()).unwrap_or("");
        let artist = media.map(|m| m.artist.as_str()).unwrap_or("");
        out.push(Activity {
            key: "media".into(),
            label: Some("Música".into()),
            icon: Some("audio-x-generic-symbolic".into()),
            accent: Some("green".into()),
            page: "home".into(),
            art: input.art,
            tip: format!("{title} · {artist}")
                .trim_end_matches([' ', '·'])
                .to_string(),
            ..Default::default()
        });
    }
    if let Some(p) = input.pomo.as_ref().filter(|p| p.active) {
        let progress = if p.length > 0.0 {
            Some(1.0 - p.left / p.length)
        } else {
            None
        };
        out.push(Activity {
            key: "pomo".into(),
            label: Some("Pomodoro".into()),
            icon: Some("timer-symbolic".into()),
            accent: Some(if p.phase.work() { "red" } else { "green" }.into()),
            page: "pomo".into(),
            progress,
            tip: format!("{} · {}", p.phase.label(), fmt_secs(p.left)),
            ..Default::default()
        });
    }
    if input.bt_enabled {
        if let Some(bt) = input.bt.as_ref().and_then(bluetooth_activity) {
            out.push(bt);
        }
    }
    if let Some(since) = input.recording_since {
        out.push(Activity {
            key: "rec".into(),
            label: Some("Grabación".into()),
            icon: Some("media-record-symbolic".into()),
            accent: Some("red".into()),
            page: "record".into(),
            tip: fmt_secs(input.now - since),
            ..Default::default()
        });
    }
    if let Some(r) = input
        .reminder
        .as_ref()
        .filter(|r| r.at - input.wall < 300.0)
    {
        out.push(Activity {
            key: "reminder".into(),
            label: Some("Recordatorio".into()),
            icon: Some("alarm-symbolic".into()),
            accent: Some("blue".into()),
            page: "reminders".into(),
            tip: r.text.clone(),
            ..Default::default()
        });
    }
    if let Some(d) = input.deploy.as_ref() {
        out.push(Activity {
            key: "deploy".into(),
            label: Some("Despliegues".into()),
            icon: Some("emblem-synchronizing-symbolic".into()),
            accent: Some("orange".into()),
            page: "github".into(),
            tip: format!("{} · {}", d.name, d.env),
            ..Default::default()
        });
    }
    if let Some(d) = input.download.as_ref() {
        out.push(Activity {
            key: "download".into(),
            label: Some("Descargas".into()),
            icon: Some("folder-download-symbolic".into()),
            accent: Some("blue".into()),
            page: "downloads".into(),
            tip: d.name.clone(),
            ..Default::default()
        });
    }
    let audible_without_media = input
        .audio
        .as_ref()
        .is_some_and(|a| !input.playing && a.call.is_none() && a.audible && !a.outputs.is_empty());
    if audible_without_media {
        let outputs = &input.audio.as_ref().unwrap().outputs;
        out.push(Activity {
            key: "audio".into(),
            label: Some("Audio".into()),
            icon: Some("audio-speakers-symbolic".into()),
            accent: Some("green".into()),
            page: "home".into(),
            tip: outputs.join(", "),
            ..Default::default()
        });
    }
    if let Some(pr) = input
        .presence
        .filter(|p| matches!(p, PresenceState::Watching | PresenceState::Present))
    {
        let present = pr == PresenceState::Present;
        out.push(Activity {
            key: "presence".into(),
            label: Some("Presencia".into()),
            icon: Some("view-reveal-symbolic".into()),
            accent: Some(if present { "green" } else { "blue" }.into()),
            page: "presence".into(),
            tip: if present {
                "te ve".into()
            } else {
                "mirando si hay alguien".into()
            },
            ..Default::default()
        });
    }
    if let Some(left) = input.timer_left {
        let total = input.timer_total.max(1.0);
        out.push(Activity {
            key: "timer".into(),
            label: Some("Temporizador".into()),
            icon: Some("alarm-symbolic".into()),
            accent: Some("orange".into()),
            page: "timer".into(),
            progress: Some(1.0 - left / total),
            tip: fmt_secs(left),
            ..Default::default()
        });
    }
    out
}

// ─── Grabación ──────────────────────────────────────────────────────────────────────────────

/// Proceso auxiliar inyectado (`pactl`), sin secretos en el argv.
pub trait Runner {
    /// `stdout` recortado, o `None` si el comando falla.
    fn stdout(&self, argv: &[&str]) -> Option<String>;
}

/// Sistema de archivos inyectado, sobre `/tmp` en las pruebas.
pub trait Fs {
    fn len(&self, path: &Path) -> Option<u64>;
    fn remove_file(&self, path: &Path) -> bool;
}

/// Implementación real, usada por el cableo; las pruebas pueden usarla sobre un `/tmp` propio.
pub struct RealFs;

impl Fs for RealFs {
    fn len(&self, path: &Path) -> Option<u64> {
        std::fs::metadata(path).ok().map(|m| m.len())
    }

    fn remove_file(&self, path: &Path) -> bool {
        std::fs::remove_file(path).is_ok()
    }
}

/// Resuelve la fuente de audio igual que `services/recorder.py::_audio_device`.
pub fn _audio_device(audio: Audio, run: &dyn Runner) -> Option<String> {
    match audio {
        Audio::None => None,
        Audio::Mic => run
            .stdout(&["pactl", "get-default-source"])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        Audio::System => run
            .stdout(&["pactl", "get-default-sink"])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(|sink| format!("{sink}.monitor")),
    }
}

/// Servicios inyectados en `recorder`. `to_ffmpeg` es `platform::record::to_ffmpeg`.
pub struct RecorderIo<'a> {
    pub now: &'a dyn Fn() -> f64,
    pub fs: &'a dyn Fs,
    pub run: &'a dyn Runner,
    pub to_ffmpeg: &'a dyn Fn(&str, &str) -> (String, String),
}

/// Datos de una grabación, separados para no pasar más de siete argumentos.
pub struct RecorderRequest<'a> {
    pub audio: Audio,
    pub geometry: Option<&'a str>,
    pub display: &'a str,
    pub path: Option<&'a Path>,
    pub exited_ok: bool,
    pub stderr: &'a str,
    pub started: Option<f64>,
}

/// Resultado del cierre de una grabación.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RecordingResult {
    pub device: Option<String>,
    pub ffmpeg_input: Option<String>,
    pub video_size: Option<String>,
    pub seconds: f64,
    pub ok: bool,
    pub error: Option<String>,
    pub partial_removed: bool,
}

/// Última línea no vacía de los últimos 400 caracteres de `stderr`.
pub fn recorder_error(stderr: &str) -> String {
    let tail: String = stderr
        .chars()
        .rev()
        .take(400)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    tail.lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .unwrap_or("No se pudo grabar")
        .to_string()
}

/// Prepara el dispositivo y la geometría y cierra el ciclo de vida con el criterio del oráculo:
/// solo es válida si el proceso terminó bien y el archivo mide **más** de 1024 bytes; si no, se
/// borra el parcial y se informa con la última línea del error.
pub fn recorder(req: &RecorderRequest<'_>, io: &RecorderIo<'_>) -> RecordingResult {
    let device = if req.audio == Audio::None {
        None
    } else {
        _audio_device(req.audio, io.run)
    };
    let (ffmpeg_input, video_size) = match req.geometry {
        Some(geom) => {
            let (input, size) = (io.to_ffmpeg)(geom, req.display);
            (Some(input), Some(size))
        }
        None => (None, None),
    };
    let seconds = req
        .started
        .map(|start| ((io.now)() - start).max(0.0))
        .unwrap_or(0.0);

    let len = req.path.and_then(|p| io.fs.len(p));
    let ok = req.exited_ok && req.path.is_some() && len.is_some_and(|n| n > MIN_RECORDING_BYTES);
    let mut partial_removed = false;
    if !ok {
        if let Some(path) = req.path {
            if io.fs.len(path).is_some() {
                partial_removed = io.fs.remove_file(path);
            }
        }
    }

    RecordingResult {
        device,
        ffmpeg_input,
        video_size,
        seconds,
        ok,
        error: if ok {
            None
        } else {
            Some(recorder_error(req.stderr))
        },
        partial_removed,
    }
}

// ─── Privacidad ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PrivacyKind {
    Camera,
    Microphone,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PrivacyEvent {
    pub kind: PrivacyKind,
    pub text: String,
    pub icon: &'static str,
    pub accent: &'static str,
    pub seconds: f64,
}

/// Los nombres ya vienen de `services::privacy::pretty`.
pub fn privacy_summary(cam: &[String], mic: &[String]) -> String {
    let mut parts = Vec::new();
    if !cam.is_empty() {
        parts.push(format!("Cámara: {}", cam.join(", ")));
    }
    if !mic.is_empty() {
        parts.push(format!("Micrófono: {}", mic.join(", ")));
    }
    parts.join(" · ")
}

/// Avanza los indicadores `(cámara, micrófono)` y devuelve solo las transiciones 0 → 1.
/// Con la función desactivada o la sesión bloqueada ambos vuelven a `false`.
pub fn privacy_events(
    prev: (bool, bool),
    cam: &[String],
    mic: &[String],
    enabled: bool,
    locked: bool,
) -> ((bool, bool), Vec<PrivacyEvent>) {
    let (cam_on, mic_on) = if enabled && !locked {
        (!cam.is_empty(), !mic.is_empty())
    } else {
        (false, false)
    };
    let mut events = Vec::new();
    if cam_on && !prev.0 {
        events.push(PrivacyEvent {
            kind: PrivacyKind::Camera,
            text: format!("{} está usando la cámara", cam.join(", ")),
            icon: "camera-web-symbolic",
            accent: "green",
            seconds: 3.5,
        });
    }
    if mic_on && !prev.1 {
        events.push(PrivacyEvent {
            kind: PrivacyKind::Microphone,
            text: format!("{} está usando el micrófono", mic.join(", ")),
            icon: "audio-input-microphone-symbolic",
            accent: "orange",
            seconds: 3.5,
        });
    }
    ((cam_on, mic_on), events)
}

// ─── Archivos de captura y portapapeles ──────────────────────────────────────────────────────

/// Rutas de capturas y grabaciones con el patrón de `capture.py` y `services/recorder.py`.
#[derive(Debug, Clone, PartialEq)]
pub struct CapturePaths {
    pub pictures: PathBuf,
    pub folder: PathBuf,
    pub image: PathBuf,
    pub videos: PathBuf,
    pub recording_folder: PathBuf,
    pub recording: PathBuf,
}

fn stamp(epoch: i64) -> String {
    DateTime::from_unix_local(epoch)
        .and_then(|dt| dt.format("%Y-%m-%d %H-%M-%S"))
        .map(|s| s.to_string())
        .unwrap_or_default()
}

/// `XDG_PICTURES_DIR` o `~/Imágenes`; `XDG_VIDEOS_DIR` o `~/Vídeos` (sin crear nada).
pub fn capture_files(
    pictures: Option<&Path>,
    videos: Option<&Path>,
    home: &Path,
    epoch: i64,
) -> CapturePaths {
    let pictures = pictures
        .map(Path::to_path_buf)
        .unwrap_or_else(|| home.join("Imágenes"));
    let videos = videos
        .map(Path::to_path_buf)
        .unwrap_or_else(|| home.join("Vídeos"));
    let folder = pictures.join("Capturas");
    let recording_folder = videos.join("Grabaciones");
    let time = stamp(epoch);
    CapturePaths {
        image: folder.join(format!("Captura {time}.png")),
        recording: recording_folder.join(format!("Grabación {time}.mp4")),
        pictures,
        folder,
        videos,
        recording_folder,
    }
}

/// El PNG se entrega por **stdin**: el argv lo construye `platform::capture::image_copy_argv`.
#[derive(Debug, Clone, PartialEq)]
pub struct PngCopy {
    pub argv: Vec<String>,
    pub stdin: PathBuf,
}

pub fn png_copy(path: &Path, argv: &[String]) -> PngCopy {
    PngCopy {
        argv: argv.to_vec(),
        stdin: path.to_path_buf(),
    }
}

// ─── Avisos de escritorio ────────────────────────────────────────────────────────────────────

/// Hints de `Notify` en su representación JSON (tipos D-Bus convertidos por el cableo).
pub type Hints = BTreeMap<String, Value>;

#[derive(Debug, Clone, PartialEq)]
pub struct ImageData {
    pub width: u32,
    pub height: u32,
    pub raw: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImageSource {
    Data(ImageData),
    Path(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    pub id: u64,
    pub app: String,
    pub icon: String,
    pub image: Option<ImageSource>,
    pub summary: String,
    pub body: String,
    pub desktop: String,
    pub time: f64,
    pub urgent: bool,
}

/// Quita etiquetas y decodifica entidades, como `util/fmt.py::strip_markup`.
pub fn strip_markup(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut plain = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '<' {
            while i < chars.len() && chars[i] != '>' {
                i += 1;
            }
            if i < chars.len() {
                i += 1;
            }
            continue;
        }
        plain.push(chars[i]);
        i += 1;
    }

    let chars: Vec<char> = plain.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '&' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        i += 1;
        let mut entity = String::new();
        while i < chars.len() && chars[i] != ';' && chars[i] != '&' && entity.len() < 16 {
            entity.push(chars[i]);
            i += 1;
        }
        let semicolon = i < chars.len() && chars[i] == ';';
        if semicolon {
            i += 1;
        }
        let decoded = match entity.as_str() {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => {
                entity[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        match decoded {
            Some(c) => out.push(c),
            None => {
                out.push('&');
                out.push_str(&entity);
                if semicolon {
                    out.push(';');
                }
            }
        }
    }
    out.trim().to_string()
}

fn hint_str(hints: &Hints, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| hints.get(*k).and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn image_from_hints(hints: &Hints) -> Option<ImageSource> {
    let value = ["image-data", "image_data", "icon_data"]
        .iter()
        .find_map(|k| hints.get(*k))?;
    let bytes = |v: &Value| -> Vec<u8> {
        v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|n| n.as_u64().map(|b| b as u8))
                    .collect()
            })
            .unwrap_or_default()
    };
    let number = |v: Option<&Value>, key: &str| -> u32 {
        v.and_then(|o| o.get(key))
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32
    };
    match value {
        Value::Array(a) => Some(ImageSource::Data(ImageData {
            width: a.first().and_then(Value::as_u64).unwrap_or(0) as u32,
            height: a.get(1).and_then(Value::as_u64).unwrap_or(0) as u32,
            raw: a.get(6).map(bytes).unwrap_or_default(),
        })),
        Value::Object(_) => Some(ImageSource::Data(ImageData {
            width: number(Some(value), "width"),
            height: number(Some(value), "height"),
            raw: value.get("raw").map(bytes).unwrap_or_default(),
        })),
        _ => None,
    }
}

/// Argumentos de `org.freedesktop.Notifications.Notify` → aviso canónico de la isla.
pub fn parse_notify(
    app: &str,
    id: u64,
    app_icon: &str,
    summary: &str,
    body: &str,
    hints: &Hints,
    now: f64,
) -> Notification {
    let image = image_from_hints(hints);
    let mut app_icon = app_icon.to_string();
    let mut path = hint_str(hints, &["image-path", "image_path"]).unwrap_or_default();
    if image.is_none() && (app_icon.starts_with('/') || app_icon.starts_with("file://")) {
        if path.is_empty() {
            path = std::mem::take(&mut app_icon);
        } else {
            app_icon.clear();
        }
    }
    let image = image.or_else(|| {
        if path.is_empty() {
            None
        } else {
            Some(ImageSource::Path(path.replace("file://", "")))
        }
    });
    let urgent = match hints.get("urgency") {
        Some(Value::Number(n)) => n.as_u64() == Some(2),
        Some(Value::String(s)) => s == "2",
        _ => false,
    };
    Notification {
        id,
        app: if app.is_empty() {
            "Sistema".into()
        } else {
            app.to_string()
        },
        icon: if app_icon.is_empty() {
            "preferences-system-notifications-symbolic".into()
        } else {
            app_icon
        },
        image,
        summary: strip_markup(summary),
        body: strip_markup(body),
        desktop: hint_str(hints, &["desktop-entry"]).unwrap_or_default(),
        time: now,
        urgent,
    }
}

/// Orden de fuentes: Budgie si está; si no, el monitor `BecomeMonitor`; si el bus lo prohíbe,
/// degradar a la fuente genérica en vez de perder los avisos.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NotifySource {
    Budgie,
    Monitor,
    Generic,
}

pub fn notify_source(has_budgie: bool, monitor_allowed: bool) -> NotifySource {
    if has_budgie {
        NotifySource::Budgie
    } else if monitor_allowed {
        NotifySource::Monitor
    } else {
        NotifySource::Generic
    }
}
