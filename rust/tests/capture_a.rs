//! Contratos puros de T10 (captura, grabación, privacidad y burbujas finales).
//! Sin D-Bus, red, cámara ni escritorio reales: reloj y sistema de archivos inyectados.

#[path = "../src/capture_flow/mod.rs"]
mod capture_flow;

use capture_flow::*;
use isla_dinamica::platform::capture as pcap;
use isla_dinamica::platform::chain::Tools;
use isla_dinamica::platform::clipboard as pclip;
use isla_dinamica::platform::desktop::Desktop;
use isla_dinamica::platform::record as prec;
use isla_dinamica::services::privacy::pretty;
use isla_dinamica::ui::bubbles::{bubble_slots, Activity as UiActivity, MORE_KEY};
use serde_json::json;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Once;

static SEQ: AtomicU32 = AtomicU32::new(0);
static TZ: Once = Once::new();

fn utc() {
    TZ.call_once(|| std::env::set_var("TZ", "UTC"));
}

fn tmpdir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "isla-capture-a-{}-{tag}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `pactl` falso: devuelve la salida configurada y registra el argv (nunca datos secretos).
struct FakeRunner {
    out: BTreeMap<&'static str, String>,
    calls: RefCell<Vec<Vec<String>>>,
}

impl FakeRunner {
    fn new(out: BTreeMap<&'static str, String>) -> Self {
        Self {
            out,
            calls: RefCell::new(Vec::new()),
        }
    }
}

impl Runner for FakeRunner {
    fn stdout(&self, argv: &[&str]) -> Option<String> {
        self.calls
            .borrow_mut()
            .push(argv.iter().map(|s| (*s).to_owned()).collect());
        self.out.get(argv.get(1).copied().unwrap_or("")).cloned()
    }
}

#[test]
fn actividades_en_orden_y_umbrales() {
    let mut bt = BTreeMap::new();
    bt.insert(
        "auris".into(),
        BtDevice {
            name: "Auris".into(),
            battery: Some(60.0),
            icon: None,
            connected: true,
        },
    );
    let mut entrada = ActivitiesInput {
        now: 1000.0,
        wall: 2000.0,
        art: true,
        audio: Some(AudioState {
            call: Some("Ana".into()),
            call_since: 940.0,
            audible: true,
            outputs: vec!["Chrome".into()],
        }),
        media: Some(MediaState {
            title: "Canción".into(),
            artist: "Banda".into(),
        }),
        playing: true,
        pomo: Some(PomoState {
            active: true,
            phase: PomoPhase::Work,
            left: 300.0,
            length: 1500.0,
        }),
        bt: Some(bt),
        bt_enabled: true,
        recording_since: Some(970.0),
        reminder: Some(ReminderState {
            at: 2299.0,
            text: "Pagar luz".into(),
        }),
        deploy: Some(DeployState {
            name: "web".into(),
            env: "prod".into(),
        }),
        download: Some(DownloadState { name: "iso".into() }),
        presence: Some(PresenceState::Present),
        timer_left: Some(30.0),
        timer_total: 60.0,
    };

    let acts = activities(&entrada);
    assert_eq!(
        acts.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(),
        [
            "call", "media", "pomo", "bt", "rec", "reminder", "deploy", "download", "presence",
            "timer"
        ]
    );
    assert!(acts.iter().any(|a| a.label.is_some()));
    assert!(acts.iter().all(|a| a.count.is_none()));
    assert_eq!(acts[0].tip, "Ana · 1:00");
    assert_eq!(acts[1].tip, "Canción · Banda");
    assert!(acts[1].art);
    assert_eq!(acts[2].tip, "Enfoque · 5:00");
    assert!((acts[2].progress.unwrap() - 0.8).abs() < 1e-9);
    assert_eq!(acts[4].tip, "0:30");
    assert_eq!(acts[5].tip, "Pagar luz");
    assert_eq!(acts[6].tip, "web · prod");
    assert_eq!(acts[8].tip, "te ve");
    assert!((acts[9].progress.unwrap() - 0.5).abs() < 1e-9);

    // «audio» solo aparece si no hay llamada ni música y hay sonido audible.
    entrada.playing = false;
    entrada.audio.as_mut().unwrap().call = None;
    let acts = activities(&entrada);
    let keys = acts.iter().map(|a| a.key.as_str()).collect::<Vec<_>>();
    assert!(keys.windows(2).any(|w| w == ["download", "audio"]));
    assert_eq!(
        acts.iter().find(|a| a.key == "audio").unwrap().tip,
        "Chrome"
    );

    // Umbral exacto del oráculo: solo avisa si faltan menos de 300 s.
    entrada.reminder.as_mut().unwrap().at = 2300.0;
    assert!(!activities(&entrada).iter().any(|a| a.key == "reminder"));
    entrada.reminder.as_mut().unwrap().at = 2299.9;
    assert!(activities(&entrada).iter().any(|a| a.key == "reminder"));

    // Presence en modo «mirando» y Pomodoro en descanso cambian acento y texto.
    entrada.presence = Some(PresenceState::Watching);
    entrada.pomo.as_mut().unwrap().phase = PomoPhase::Short;
    let acts = activities(&entrada);
    assert_eq!(
        acts.iter().find(|a| a.key == "presence").unwrap().tip,
        "mirando si hay alguien"
    );
    assert_eq!(
        acts.iter()
            .find(|a| a.key == "pomo")
            .unwrap()
            .accent
            .as_deref(),
        Some("green")
    );
    entrada.pomo.as_mut().unwrap().phase = PomoPhase::Long;
    assert_eq!(
        activities(&entrada)
            .iter()
            .find(|a| a.key == "pomo")
            .unwrap()
            .tip,
        "Descanso largo · 5:00"
    );
}

#[test]
fn burbuja_bluetooth_y_mas_abre_tareas() {
    let mut devices = BTreeMap::new();
    devices.insert(
        "z".into(),
        BtDevice {
            name: "Zebra".into(),
            battery: Some(100.0),
            icon: None,
            connected: true,
        },
    );
    devices.insert(
        "a".into(),
        BtDevice {
            name: "Auris".into(),
            battery: Some(0.0),
            icon: None,
            connected: true,
        },
    );
    devices.insert(
        "off".into(),
        BtDevice {
            name: "Apagado".into(),
            battery: Some(50.0),
            icon: None,
            connected: false,
        },
    );

    let bt = bluetooth_activity(&devices).unwrap();
    assert_eq!(bt.key, "bt");
    assert_eq!(bt.icon.as_deref(), Some("bluetooth-active-symbolic"));
    assert_eq!(bt.accent.as_deref(), Some("blue"));
    assert_eq!(bt.page, "bt");
    assert_eq!(bt.tip, "Auris · 0%");
    assert_eq!(bt.progress, Some(0.0));

    devices.get_mut("a").unwrap().battery = Some(100.0);
    let bt = bluetooth_activity(&devices).unwrap();
    assert_eq!(bt.tip, "Auris · 100%");
    assert_eq!(bt.progress, Some(1.0));

    // Sin batería válida: solo el nombre, sin anillo de progreso.
    devices.get_mut("a").unwrap().battery = None;
    let bt = bluetooth_activity(&devices).unwrap();
    assert_eq!(bt.tip, "Auris");
    assert_eq!(bt.progress, None);
    devices.get_mut("a").unwrap().battery = Some(101.0);
    assert_eq!(bluetooth_activity(&devices).unwrap().tip, "Auris");

    // Sin dispositivos conectados no hay burbuja.
    devices.clear();
    assert!(bluetooth_activity(&devices).is_none());

    let acts = ["call", "media", "bt"]
        .iter()
        .map(|k| UiActivity {
            key: (*k).into(),
            ..Default::default()
        })
        .collect::<Vec<_>>();
    let slots = bubble_slots(&acts, &BTreeSet::new(), 2, true);
    assert_eq!(slots.len(), 3);
    assert_eq!(slots[2].key, MORE_KEY);
    assert_eq!(slots[2].page, "tasks");
    assert_eq!(slots[2].count, Some(1));
    assert_eq!(slots[2].tip, "1 más");
}

#[test]
fn audio_none_mic_system_y_argv_sin_secretos() {
    assert_eq!(
        Audio::AUDIO,
        [
            ("none", "Sin audio"),
            ("mic", "Micrófono"),
            ("system", "Sonido del equipo")
        ]
    );
    let mut out = BTreeMap::new();
    out.insert("get-default-source", "Mic de prueba".to_string());
    out.insert("get-default-sink", "Altavoz".to_string());
    let run = FakeRunner::new(out);

    assert_eq!(Audio::None.as_str(), "none");
    assert_eq!(_audio_device(Audio::None, &run), None);
    assert_eq!(
        _audio_device(Audio::Mic, &run),
        Some("Mic de prueba".into())
    );
    assert_eq!(
        _audio_device(Audio::System, &run),
        Some("Altavoz.monitor".into())
    );
    assert!(run.calls.borrow().iter().all(|a| a[0] == "pactl"));
    assert!(run
        .calls
        .borrow()
        .iter()
        .all(|a| !a.iter().any(|s| s.contains("de prueba"))));
}

#[test]
fn grabacion_tamano_minimo_borrado_parcial_y_error() {
    let root = tmpdir("rec");
    let small = root.join("small.mp4");
    let big = root.join("big.mp4");
    std::fs::write(&small, vec![0_u8; 1024]).unwrap();
    std::fs::write(&big, vec![0_u8; 1025]).unwrap();

    let mut salidas = BTreeMap::new();
    salidas.insert("get-default-source", "Mic de prueba".to_string());
    let run = FakeRunner::new(salidas);
    let now = || 20.0;
    let io = RecorderIo {
        now: &now,
        fs: &RealFs,
        run: &run,
        to_ffmpeg: &prec::to_ffmpeg,
    };
    let stderr = format!("{}\nfallo final\n", "ruido".repeat(100));

    let fail = recorder(
        &RecorderRequest {
            audio: Audio::None,
            geometry: Some("10,20 1920x1080"),
            display: ":0",
            path: Some(&small),
            exited_ok: false,
            stderr: &stderr,
            started: Some(5.0),
        },
        &io,
    );
    assert!(!fail.ok);
    assert_eq!(fail.error.as_deref(), Some("fallo final"));
    assert!(fail.partial_removed);
    assert!(!small.exists());
    assert_eq!(fail.seconds, 15.0);
    assert_eq!(fail.ffmpeg_input.as_deref(), Some(":0+10,20"));
    assert_eq!(fail.video_size.as_deref(), Some("1920x1080"));
    assert!(run.calls.borrow().is_empty(), "audio=none no llama a pactl");

    let ok = recorder(
        &RecorderRequest {
            audio: Audio::None,
            geometry: Some("10,20 1920x1080"),
            display: ":0",
            path: Some(&big),
            exited_ok: true,
            stderr: "",
            started: Some(5.0),
        },
        &io,
    );
    assert!(ok.ok);
    assert_eq!(ok.error, None);
    assert!(!ok.partial_removed);
    assert_eq!(ok.seconds, 15.0);

    let with_mic = recorder(
        &RecorderRequest {
            audio: Audio::Mic,
            geometry: None,
            display: ":0",
            path: Some(&big),
            exited_ok: true,
            stderr: "",
            started: None,
        },
        &io,
    );
    assert_eq!(with_mic.device.as_deref(), Some("Mic de prueba"));
    assert_eq!(with_mic.ffmpeg_input, None);
    assert_eq!(with_mic.seconds, 0.0);
    assert_eq!(recorder_error(""), "No se pudo grabar");
}

#[test]
fn indicadores_de_privacidad_y_textos_exactos() {
    let cam = vec![pretty("chrome"), pretty("zoom")];
    let (state, events) = privacy_events((false, false), &cam, &[], true, false);
    assert_eq!(state, (true, false));
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].text, "Chrome, Zoom está usando la cámara");
    assert_eq!(events[0].icon, "camera-web-symbolic");
    assert_eq!(events[0].accent, "green");
    assert_eq!(events[0].seconds, 3.5);

    let (state, repeated) = privacy_events(state, &cam, &[], true, false);
    assert!(repeated.is_empty());
    let mic = vec![pretty("zoom")];
    let (state, events) = privacy_events(state, &cam, &mic, true, false);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].text, "Zoom está usando el micrófono");
    assert_eq!(events[0].icon, "audio-input-microphone-symbolic");
    assert_eq!(events[0].accent, "orange");

    let (off, events) = privacy_events(state, &cam, &mic, false, false);
    assert_eq!(off, (false, false));
    assert!(events.is_empty());
    let (locked, _) = privacy_events((true, true), &cam, &mic, true, true);
    assert_eq!(locked, (false, false));
    assert_eq!(
        privacy_summary(&cam, &mic),
        "Cámara: Chrome, Zoom · Micrófono: Zoom"
    );
}

#[test]
fn rutas_de_captura_y_png_al_portapapeles() {
    utc();
    let root = tmpdir("files");
    let home = root.join("home");
    let paths = capture_files(None, None, &home, 1_795_532_400);
    assert_eq!(paths.pictures, home.join("Imágenes"));
    assert_eq!(paths.folder, home.join("Imágenes/Capturas"));
    assert_eq!(
        paths.image,
        home.join("Imágenes/Capturas/Captura 2026-11-24 15-00-00.png")
    );
    assert_eq!(paths.videos, home.join("Vídeos"));
    assert_eq!(
        paths.recording,
        home.join("Vídeos/Grabaciones/Grabación 2026-11-24 15-00-00.mp4")
    );

    let pictures = root.join("Pictures");
    let videos = root.join("Videos");
    let paths = capture_files(Some(&pictures), Some(&videos), &home, 1_795_532_400);
    assert_eq!(paths.folder, pictures.join("Capturas"));
    assert_eq!(paths.recording_folder, videos.join("Grabaciones"));

    let tools = Tools::new(|c| c == "wl-copy", |_| false, |_| false, String::new);
    let desktop = Desktop::detect(|k| (k == "XDG_SESSION_TYPE").then(|| "wayland".into()));
    let argv = pcap::image_copy_argv(&tools, &desktop);
    assert_eq!(argv, ["wl-copy", "-t", "image/png"]);
    let copy = png_copy(&paths.image, &argv);
    assert_eq!(copy.stdin, paths.image);
    assert!(copy.argv.iter().all(|a| !a.contains("Captura")));
}

#[test]
fn parse_notify_y_fuente_con_degradacion() {
    let mut hints = Hints::new();
    hints.insert("urgency".into(), json!(2));
    hints.insert("desktop-entry".into(), json!("org.gnome.Zoom"));
    hints.insert("image-path".into(), json!("file:///tmp/avatar.png"));
    let n = parse_notify(
        "Zoom",
        42,
        "/tmp/icono.png",
        "<b>Hola</b> &amp; adiós",
        "Llamada <i>entrante</i>",
        &hints,
        1234.5,
    );
    assert_eq!(n.id, 42);
    assert_eq!(n.app, "Zoom");
    assert_eq!(n.summary, "Hola & adiós");
    assert_eq!(n.body, "Llamada entrante");
    assert_eq!(n.icon, "preferences-system-notifications-symbolic");
    assert_eq!(n.image, Some(ImageSource::Path("/tmp/avatar.png".into())));
    assert_eq!(n.desktop, "org.gnome.Zoom");
    assert_eq!(n.time, 1234.5);
    assert!(n.urgent);

    hints.insert(
        "image-data".into(),
        json!([4, 2, 12, false, 8, 3, [1, 2, 3, 4, 5, 6, 7, 8]]),
    );
    hints.insert("urgency".into(), json!(1));
    let n = parse_notify("", 7, "dialog-info-symbolic", "Aviso", "", &hints, 0.0);
    assert_eq!(n.app, "Sistema");
    assert_eq!(n.icon, "dialog-info-symbolic");
    assert!(!n.urgent);
    match n.image.unwrap() {
        ImageSource::Data(data) => {
            assert_eq!(data.width, 4);
            assert_eq!(data.height, 2);
            assert_eq!(data.raw.len(), 8);
        }
        ImageSource::Path(_) => panic!("image-data debe ganar a image-path"),
    }

    assert_eq!(
        NOTIFY_RULE,
        "type='method_call',interface='org.freedesktop.Notifications',member='Notify'"
    );
    assert_eq!(NOTIFY_TIMEOUT_MS, 2000);
    assert_eq!(notify_source(true, true), NotifySource::Budgie);
    assert_eq!(notify_source(false, true), NotifySource::Monitor);
    assert_eq!(notify_source(false, false), NotifySource::Generic);
}

#[test]
fn reutiliza_conversiones_de_la_plataforma() {
    assert_eq!(
        prec::to_ffmpeg("10,20 1920x1080", ":0"),
        (":0+10,20".into(), "1920x1080".into())
    );
    assert_eq!(
        prec::geometry("10,20 1920x1080"),
        (":0+10+20".into(), "1920x1080".into())
    );
    assert_eq!(pcap::to_maim("10,20 1920x1080"), "1920x1080+10+20");
    assert_eq!(pcap::to_scrot("10,20 1920x1080"), "10,20,1920,1080");
    assert_eq!(pclip::WATCH_ARGV[0], "wl-paste");
}
