//! Presencia en marcha: un hilo propio con `PresenceService` (la cámara tarda hasta 15 s y no debe
//! congelar la isla). OpenCV y el reconocimiento facial viven en el proceso Python `camera_worker`:
//! aquí solo llegan las caras, la etiqueta y los vectores; la foto nunca toca el disco.

use crate::identity::gallery::Gallery;
use crate::identity::models::{self, MODELS, SFACE};
use crate::identity::presence::{self as pr, Actions, Capture, Clock, Detector, PresenceConfig, PresenceDeps, PresenceService};
use crate::identity::schedule::WallTime;
use crate::identity::verifier::{Face, Identity, IdentityCheck};
use crate::platform::chain::Tools;
use crate::platform::desktop::Desktop;
use crate::services::audiowatch::tied;
use crate::services::exec;
use crate::services::runtime::command_exists;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub enum PCmd {
    Idle,
    Active,
    Config(PresenceConfig),
    Enabled(bool),
    Answer(bool),
    Clear,
    Enroll,
}

/// Lo que enseña la página. La miniatura (si hay pregunta) solo vive en RAM.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PresenceSnap {
    pub state: &'static str,
    pub error: Option<String>,
    pub left: Option<i64>,
    pub enrolled: bool,
    pub enrolling: bool,
    pub result: Option<String>,
    /// (ancho, alto, RGB) de «¿Eras tú?».
    pub thumb: Option<(i32, i32, Vec<u8>)>,
}

pub fn gallery_path() -> PathBuf {
    gtk::glib::user_config_dir().join("isla-dinamica/identity/gallery.json")
}

fn models_dir() -> PathBuf {
    gtk::glib::user_data_dir().join("isla-dinamica/models")
}

/// Primera carpeta con el paquete Python `camera_worker`.
pub fn find_python_root(dirs: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    dirs.into_iter().find(|p| p.join("isla_dinamica/services/camera_worker.py").exists())
}

/// La del usuario, la del paquete del sistema o la del repo.
fn python_root() -> Option<PathBuf> {
    find_python_root([
        gtk::glib::user_data_dir().join("isla-dinamica"),
        PathBuf::from("/usr/share/isla-dinamica"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".."),
    ])
}

struct SysClock;

impl Clock for SysClock {
    fn now(&self) -> f64 {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_secs_f64()
    }
    fn wall(&self) -> WallTime {
        let d = gtk::glib::DateTime::now_local().expect("hora local");
        WallTime::new(d.year(), d.month() as u32, d.day_of_month() as u32, d.hour() as u32, d.minute() as u32, d.second() as u32)
    }
    fn epoch(&self) -> f64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
    }
}

/// SHA-256 del modelo (38 MB) solo cuando cambia el archivo.
#[derive(Default)]
struct ModelCheck {
    seen: Option<(u64, std::time::SystemTime)>,
    ok: bool,
}

impl ModelCheck {
    fn sface(&mut self) -> Option<PathBuf> {
        let path = models_dir().join(SFACE.name);
        let meta = std::fs::metadata(&path).ok()?;
        let key = (meta.len(), meta.modified().ok()?);
        if self.seen != Some(key) {
            self.seen = Some(key);
            self.ok = std::fs::read(&path).is_ok_and(|b| b.len() == SFACE.size && models::sha256sum_hex(&b) == SFACE.sha256);
        }
        self.ok.then_some(path)
    }
}

/// Resultado del worker; viaja como «frame» opaco dentro de `Capture`.
pub fn faces_of(v: &Value) -> Option<Vec<Face>> {
    v.as_array()?
        .iter()
        .map(|f| {
            let a: Vec<f64> = f.as_array()?.iter().map(Value::as_f64).collect::<Option<_>>()?;
            (a.len() >= 4).then(|| Face::new(a[0], a[1], a[2], a[3]))
        })
        .collect()
}

fn floats(v: &Value) -> Option<Vec<f64>> {
    v.as_array()?.iter().map(Value::as_f64).collect()
}

struct Worker {
    root: Option<PathBuf>,
    /// OpenCV disponible (lo actualiza `probe`).
    cv: Arc<AtomicBool>,
    model: Arc<Mutex<ModelCheck>>,
    pub error: Arc<Mutex<Option<String>>>,
}

impl Worker {
    fn run(&self, req: &Value) -> Result<Value, String> {
        let root = self.root.as_ref().ok_or("Falta el módulo de cámara de Python")?;
        let code = format!(
            "import sys; sys.path.insert(0, {:?}); from isla_dinamica.services.camera_worker import main; main()",
            root.display().to_string()
        );
        let mut child = Command::new("python3")
            .args(["-I", "-c", &code])
            .env_clear()
            .env("PATH", exec::SAFE_PATH)
            .env("HOME", gtk::glib::home_dir())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        if let Some(mut si) = child.stdin.take() {
            let _ = si.write_all(req.to_string().as_bytes());
        }
        let out = child.stdout.take();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut s = String::new();
            if let Some(mut o) = out {
                let _ = std::io::Read::read_to_string(&mut o, &mut s);
            }
            let _ = tx.send(s);
        });
        let got = rx.recv_timeout(Duration::from_secs(15));
        if got.is_err() {
            let _ = child.kill();
        }
        let _ = child.wait();
        let text = got.map_err(|_| "La cámara no respondió a tiempo".to_string())?;
        serde_json::from_str(&text).map_err(|_| "Respuesta inválida de la cámara".into())
    }
}

impl Detector for Worker {
    fn available(&self) -> bool {
        self.cv.load(Relaxed)
    }

    fn capture(&mut self) -> Option<Capture> {
        let sface = self.model.lock().ok()?.sface();
        let req = json!({"op": "capture", "device": 0, "gallery": gallery_path(), "sface": sface});
        let r = self.run(&req);
        let mut err = self.error.lock().ok()?;
        let r = match r {
            Ok(r) => r,
            Err(e) => {
                *err = Some(e);
                return None;
            }
        };
        if !r["seen"].is_boolean() {
            *err = Some(r["error"].as_str().unwrap_or("Respuesta inválida de la cámara").to_string());
            return None;
        }
        let Some(faces) = faces_of(&r["faces"]) else {
            *err = Some("Respuesta inválida de la cámara".into());
            return None;
        };
        *err = None;
        Some(Capture { frame: r.to_string().into_bytes(), faces })
    }
}

/// ¿Hay OpenCV en el Python del sistema? Se vuelve a mirar cada 5 min (por si lo instalas).
fn probe(cv: &AtomicBool, last: &mut Option<Instant>) {
    if last.is_some_and(|at| at.elapsed() < Duration::from_secs(300)) {
        return;
    }
    *last = Some(Instant::now());
    // como `FaceDetector.available`: cv2 y, para detectar, los clasificadores de opencv-data o YuNet
    let haar = std::path::Path::new("/usr/share/opencv4/haarcascades/haarcascade_frontalface_default.xml").exists();
    let yunet = models_dir().join(models::YUNET.name).exists();
    let ok = python_root().is_some()
        && (haar || yunet)
        && exec::output_clean("python3", &["-I", "-c", "import cv2"], &[]).is_ok_and(|o| o.status.success());
    cv.store(ok, Relaxed);
}

struct WorkerIdentity {
    model: Arc<Mutex<ModelCheck>>,
}

impl IdentityCheck for WorkerIdentity {
    fn available(&self) -> bool {
        Gallery::load(gallery_path()).enrolled() && self.has_recognizer()
    }
    fn has_recognizer(&self) -> bool {
        self.model.lock().is_ok_and(|mut m| m.sface().is_some())
    }
    fn inspect(&self, frame: &[u8], _faces: &[Face]) -> (Identity, Option<Vec<f64>>) {
        let r: Value = serde_json::from_slice(frame).unwrap_or_default();
        let label = match r["label"].as_str() {
            Some("me") => Identity::Me,
            Some("other") => Identity::Other,
            _ => Identity::Unknown,
        };
        (label, floats(&r["feature"]))
    }
    fn enroll_feature(&self, frame: &[u8], _faces: &[Face]) -> Option<Vec<f64>> {
        let r: Value = serde_json::from_slice(frame).ok()?;
        floats(&r["sample"])
    }
}

struct SysActions {
    changed: Arc<Mutex<bool>>,
}

impl Actions for SysActions {
    fn lock(&mut self) -> bool {
        crate::platform::lock::lock(crate::platform::lock::session_bus().as_ref(), &Tools::real(), &Desktop::real())
    }
    fn screen_off(&mut self) {
        crate::platform::screen::apply(crate::platform::lock::session_bus().as_ref(), &Tools::real(), &Desktop::real(), false);
    }
    fn screen_on(&mut self) {
        crate::platform::screen::apply(crate::platform::lock::session_bus().as_ref(), &Tools::real(), &Desktop::real(), true);
    }
    fn clear_clipboard(&mut self) {
        let _ = exec::output("wl-copy", &["--clear"], &[]);
    }
    fn changed(&mut self) {
        if let Ok(mut c) = self.changed.lock() {
            *c = true;
        }
    }
}

const NO_IDLE: &str = "No detecta tu ausencia, así que no bloquea: sudo apt install swayidle";
const IDLE_RETRY: Duration = Duration::from_secs(60);

/// ¿Hay que lanzar el vigilante? `running` es el umbral del que corre; `failed`, hace cuánto falló el último intento.
pub fn idle_due(running: Option<u32>, after: u32, failed: Option<Duration>) -> bool {
    running != Some(after) && failed.is_none_or(|t| t >= IDLE_RETRY)
}

/// Inactividad con swayidle; reinicia el proceso cuando cambia el umbral.
fn idle_watch(after: u32, tx: Sender<PCmd>) -> Option<std::process::Child> {
    let argv = crate::platform::idle::command_owned(after);
    // `tied` lo lanza a través de setpriv: que falte no se nota al lanzarlo
    if !command_exists(&argv[0]) {
        return None;
    }
    let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
    let mut child = tied(&argv).stdin(Stdio::null()).stdout(Stdio::piped()).spawn().ok()?;
    let out = child.stdout.take()?;
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            let cmd = match crate::platform::idle::parse_line(&line) {
                Some("idle") => PCmd::Idle,
                Some(_) => PCmd::Active,
                None => continue,
            };
            if tx.send(cmd).is_err() {
                break;
            }
        }
    });
    Some(child)
}

pub fn thumb_of(frame: &[u8]) -> Option<(i32, i32, Vec<u8>)> {
    let r: Value = serde_json::from_slice(frame).ok()?;
    let t = &r["thumb"];
    let (w, h) = (t["w"].as_i64()? as i32, t["h"].as_i64()? as i32);
    let rgb = gtk::glib::base64_decode(t["rgb"].as_str()?);
    (w > 0 && h > 0 && rgb.len() == (w * h * 3) as usize).then_some((w, h, rgb))
}

/// Arranca el hilo; devuelve por dónde mandarle órdenes y dónde leer su estado.
pub fn start(config: PresenceConfig, enabled: bool) -> (Sender<PCmd>, Arc<Mutex<PresenceSnap>>, Arc<Mutex<bool>>) {
    let (tx, rx) = std::sync::mpsc::channel::<PCmd>();
    let snap = Arc::new(Mutex::new(PresenceSnap { state: pr::STATE_OFF, ..Default::default() }));
    let changed = Arc::new(Mutex::new(true));
    let (s2, c2, tx2) = (snap.clone(), changed.clone(), tx.clone());
    std::thread::Builder::new()
        .name("presencia".into())
        .spawn(move || run(config, enabled, rx, tx2, s2, c2))
        .expect("hilo de presencia");
    (tx, snap, changed)
}

fn run(config: PresenceConfig, enabled: bool, rx: Receiver<PCmd>, tx: Sender<PCmd>, snap: Arc<Mutex<PresenceSnap>>, changed: Arc<Mutex<bool>>) {
    let model = Arc::new(Mutex::new(ModelCheck::default()));
    let error = Arc::new(Mutex::new(None));
    let cv = Arc::new(AtomicBool::new(false));
    let mut probed = None;
    let on = Arc::new(AtomicBool::new(enabled));
    let on2 = on.clone();
    let worker = Worker { root: python_root(), cv: cv.clone(), model: model.clone(), error: error.clone() };
    let deps = PresenceDeps::new(SysClock, worker, SysActions { changed: changed.clone() })
        .with_verifier(WorkerIdentity { model: model.clone() })
        .with_enabled(move || on2.load(Relaxed))
        .with_busy(|| !crate::services::privacy::no_camera_in_use() && !crate::services::privacy::camera_users(std::path::Path::new("/proc"), std::process::id()).is_empty());
    let mut svc = PresenceService::new(Gallery::load(gallery_path()), config, deps);
    let mut idle: Option<(u32, std::process::Child)> = None;
    let mut idle_failed: Option<Instant> = None;
    let mut result: Option<String> = None;
    let mut enrolling = false;
    loop {
        let on_now = on.load(Relaxed);
        // swayidle solo mientras la función está encendida
        let after = pr::check_after(svc.config.minutes, svc.config.warn) as u32;
        if idle.as_mut().is_some_and(|(_, c)| c.try_wait().ok().flatten().is_some()) {
            idle = None; // se cerró solo
            idle_failed = Some(Instant::now());
        }
        if on_now && idle_due(idle.as_ref().map(|(a, _)| *a), after, idle_failed.map(|t| t.elapsed())) {
            if let Some((_, mut c)) = idle.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
            idle = idle_watch(after, tx.clone()).map(|c| (after, c));
            idle_failed = idle.is_none().then(Instant::now);
        } else if !on_now {
            if let Some((_, mut c)) = idle.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(PCmd::Idle) => svc.input_idle(SysClock.now()),
            Ok(PCmd::Active) => svc.input_active(SysClock.now()),
            Ok(PCmd::Config(c)) => svc.config = c,
            Ok(PCmd::Enabled(e)) => on.store(e, Relaxed),
            Ok(PCmd::Answer(yes)) => svc.answer(yes),
            Ok(PCmd::Clear) => {
                svc.clear_identity();
                result = Some("Rostro borrado".into());
            }
            Ok(PCmd::Enroll) => {
                enrolling = true;
                svc.set_enrolling(true);
                publish(&svc, &snap, &changed, enrolling, &Some("Mirando…".into()), &error, false);
                result = Some(enroll(&mut svc, &model, &error));
                enrolling = false;
                svc.set_enrolling(false);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => break,
        }
        if on_now {
            probe(&cv, &mut probed);
        }
        svc.tick();
        publish(&svc, &snap, &changed, enrolling, &result, &error, on_now && idle.is_none());
    }
    if let Some((_, mut c)) = idle {
        let _ = c.kill();
        let _ = c.wait();
    }
}

fn enroll(svc: &mut PresenceService, model: &Arc<Mutex<ModelCheck>>, error: &Arc<Mutex<Option<String>>>) -> String {
    let fetch = |url: &str| -> Result<Vec<u8>, ()> {
        let r = ureq::get(url).timeout(Duration::from_secs(120)).call().map_err(|_| ())?;
        let mut buf = Vec::new();
        std::io::Read::read_to_end(&mut std::io::Read::take(r.into_reader(), 64 << 20), &mut buf).map_err(|_| ())?;
        Ok(buf)
    };
    if let Err(e) = models::ensure_models(&fetch, &models_dir(), models::sha256sum_hex, &MODELS) {
        return format!("Error: {e:?}");
    }
    let mut w = Worker { root: python_root(), cv: Arc::new(AtomicBool::new(true)), model: model.clone(), error: error.clone() };
    for _ in 0..3 {
        let Some(cap) = w.capture() else { continue };
        let Some(feature) = (WorkerIdentity { model: model.clone() }).enroll_feature(&cap.frame, &cap.faces) else { continue };
        let now = SysClock.epoch();
        return if svc.enroll(&feature, now) { "Registrado".into() } else { "No se pudo guardar".into() };
    }
    error.lock().ok().and_then(|e| e.clone()).unwrap_or_else(|| "No veo a nadie".into())
}

fn publish(svc: &PresenceService, snap: &Arc<Mutex<PresenceSnap>>, changed: &Arc<Mutex<bool>>, enrolling: bool, result: &Option<String>, error: &Arc<Mutex<Option<String>>>, no_idle: bool) {
    let err = no_idle.then(|| NO_IDLE.into()).or_else(|| svc.error().map(String::from)).or_else(|| error.lock().ok().and_then(|e| e.clone()));
    let new = PresenceSnap {
        state: svc.state(),
        error: if svc.state() == pr::STATE_NO_CV { None } else { err },
        left: svc.seconds_left().map(|s| s as i64),
        enrolled: svc.gallery().enrolled(),
        enrolling,
        result: result.clone(),
        thumb: svc.pending().and_then(|p| thumb_of(&p.frame)),
    };
    if let Ok(mut s) = snap.lock() {
        if *s != new {
            *s = new;
            if let Ok(mut c) = changed.lock() {
                *c = true;
            }
        }
    }
}
