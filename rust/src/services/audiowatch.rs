//! Lo que suena: volumen, qué apps reproducen, si hay llamada y el nivel real por bandas.
//! Espejo de `services/audio.py`, pero sin sondeo: `pactl subscribe` avisa de cada cambio.
#![cfg_attr(windows, allow(unused_imports))] // los usa la parte de Linux

use crate::platform::audio::{parse_volume, read_command};
use crate::services::exec;
use crate::services::privacy::{mic_users_from_json, pretty};
use crate::services::runtime::command_exists;
use serde_json::Value;
use std::collections::BTreeSet;
use std::f64::consts::PI;
use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const RATE: f64 = 8000.0;
/// 50 ms: veinte lecturas por segundo.
const CHUNK: usize = 400;
const BANDS: [f64; 4] = [125.0, 375.0, 1250.0, 3250.0];
const WIN: usize = 128;
/// Espectro detallado del reproductor abierto.
const BANDS_D: [f64; 10] = [
    80.0, 130.0, 200.0, 300.0, 450.0, 700.0, 1050.0, 1600.0, 2400.0, 3400.0,
];
const WIN_D: usize = 200;
const CLIENT: &str = "isla-dinamica-meter";
const IGNORE_BIN: [&str; 8] = [
    "pw-play",
    "paplay",
    "aplay",
    "canberra-gtk-play",
    "speech-dispatcher",
    "parec",
    "pw-record",
    "pw-cat",
];

/// Estado que escriben los hilos y lee la interfaz.
#[derive(Debug, Clone, Default)]
pub struct Live {
    pub volume: (f64, bool),
    /// Ya se leyó el volumen al menos una vez.
    pub ready: bool,
    pub outputs: Vec<String>,
    pub mic: Vec<String>,
    pub call: Option<String>,
    pub call_since: Option<Instant>,
    /// 0..1 por banda, o `None` si no se está midiendo.
    pub levels: Option<Vec<f64>>,
    pub level: f64,
    loud_at: Option<Instant>,
    detail_until: Option<Instant>,
}

impl Live {
    /// Suena algo de verdad, no solo un flujo abierto en silencio.
    pub fn audible(&self) -> bool {
        !self.outputs.is_empty() && self.loud_at.is_some_and(|t| t.elapsed().as_secs_f64() < 1.5)
    }
}

#[derive(Debug, Default)]
pub struct Meter {
    live: Mutex<Live>,
    /// «Audio en vivo» encendido: sin él no se escucha la salida.
    pub enabled: AtomicBool,
}

impl Meter {
    pub fn live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Pide el espectro detallado durante el próximo segundo y medio.
    pub fn want_detail(&self) {
        self.live().detail_until = Some(Instant::now() + Duration::from_millis(1500));
    }
}

/// Mueren con la isla aunque la maten a la fuerza; sin esto se acumulan en cada reinicio.
pub fn tied(argv: &[&str]) -> Command {
    let mut cmd = if command_exists("setpriv") {
        let mut c = Command::new("setpriv");
        c.args(["--pdeathsig", "TERM", "--"]).args(argv);
        c
    } else {
        let mut c = Command::new(argv[0]);
        c.args(&argv[1..]);
        c
    };
    cmd.env("LC_ALL", "C").env("PATH", exec::SAFE_PATH);
    cmd.stderr(Stdio::null());
    cmd
}

/// Apps que reproducen sonido (sin pausar), sin contar los pitidos ni a la propia isla.
pub fn output_users(json: &str) -> Vec<String> {
    let Ok(Value::Array(streams)) = serde_json::from_str(json) else {
        return Vec::new();
    };
    let names: BTreeSet<String> = streams
        .iter()
        .filter(|s| s.get("corked").and_then(Value::as_bool) != Some(true))
        .filter_map(|s| {
            let get = |k: &str| s.get("properties")?.get(k)?.as_str();
            let binary = get("application.process.binary");
            let ours = get("application.name") == Some(CLIENT)
                || get("media.role") == Some("event")
                || binary.is_some_and(|b| IGNORE_BIN.contains(&b));
            let name = get("application.name").or(binary)?;
            (!ours).then(|| pretty(name))
        })
        .collect();
    names.into_iter().collect()
}

/// Nivel por banda con ganancia automática: cada barra usa su propio techo, que decae despacio.
pub struct Analyzer {
    peak: f64,
    peaks: [Vec<f64>; 2],
}

impl Default for Analyzer {
    fn default() -> Self {
        Self {
            peak: 0.02,
            peaks: [vec![0.01; BANDS.len()], vec![0.01; BANDS_D.len()]],
        }
    }
}

impl Analyzer {
    /// (niveles por banda, nivel general, volumen medio real).
    pub fn analyze(&mut self, x: &[i16], detail: bool) -> (Vec<f64>, f64, f64) {
        let rms = (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64)
            .sqrt()
            / 32768.0;
        let (win, bands): (usize, &[f64]) = if detail {
            (WIN_D, &BANDS_D)
        } else {
            (WIN, &BANDS)
        };
        let w = &x[x.len().saturating_sub(win)..];
        self.peak = rms.max(self.peak * 0.995).max(0.01);
        let loud = (rms / self.peak * 1.15).min(1.0);
        let levels = bands
            .iter()
            .zip(&mut self.peaks[detail as usize])
            .map(|(f, peak)| {
                // Goertzel: la energía de una sola frecuencia
                let c = 2.0 * (2.0 * PI * (win as f64 * f / RATE).round() / win as f64).cos();
                let (mut s1, mut s2) = (0.0, 0.0);
                for v in w {
                    (s1, s2) = (*v as f64 + c * s1 - s2, s1);
                }
                let m = (s1 * s1 + s2 * s2 - c * s1 * s2).max(0.0).sqrt() / (win as f64 * 32768.0);
                *peak = m.max(*peak * 0.985).max(0.002);
                if rms > 0.002 {
                    ((m / *peak).powf(0.8) * (0.35 + 0.65 * loud)).min(1.0)
                } else {
                    0.0
                }
            })
            .collect();
        (levels, if rms > 0.002 { loud } else { 0.0 }, rms)
    }
}

#[cfg(not(windows))]
#[derive(Clone, Copy, PartialEq)]
enum Change {
    Volume,
    Streams,
}

/// Un solo hilo: el volumen cada 250 ms, las apps cada segundo y medio y el sonido cada 50 ms, solo si algo suena.
#[cfg(windows)]
pub fn start(meter: &Arc<Meter>, wake: impl Fn() + Send + 'static) {
    use crate::platform::win::audio;
    let meter = meter.clone();
    std::thread::spawn(move || {
        let mut probe: Option<(audio::Loopback, Analyzer)> = None;
        let mut output = audio::endpoint();
        let mut window = vec![0i16; CHUNK];
        let (mut volume_at, mut streams_at, mut devices_at) = (None::<Instant>, None::<Instant>, None::<Instant>);
        let (mut speakers, mut mics) = (Vec::new(), Vec::new());
        let due = |at: &mut Option<Instant>, ms: u64| {
            let now = at.is_none_or(|t| t.elapsed() >= Duration::from_millis(ms));
            if now {
                *at = Some(Instant::now());
            }
            now
        };
        loop {
            if due(&mut volume_at, 250) {
                // sin salida de sonido se conserva el último valor
                if let Ok(v) = output.as_ref().map_err(Clone::clone).and_then(audio::volume) {
                    let mut live = meter.live();
                    let changed = !live.ready || live.volume != v;
                    (live.volume, live.ready) = (v, true);
                    drop(live);
                    if changed {
                        wake();
                    }
                }
            }
            if due(&mut streams_at, u64::from(crate::services::intervals::AUDIO)) {
                output = audio::endpoint(); // pudo cambiar la salida elegida
                let read = audio::users(&speakers).and_then(|out| Ok((out, audio::users(&mics)?)));
                // cada 10 s, o si se desconectó uno, se vuelven a buscar los dispositivos
                let read = if due(&mut devices_at, 10_000) || read.is_err() {
                    speakers = audio::managers(false).unwrap_or_default();
                    mics = audio::managers(true).unwrap_or_default();
                    audio::users(&speakers).and_then(|out| Ok((out, audio::users(&mics)?)))
                } else {
                    read
                };
                let (outputs, mic) = read.unwrap_or_default();
                if set_streams(&meter, outputs, mic) {
                    wake();
                }
                let want = meter.enabled.load(Ordering::Relaxed) && !meter.live().outputs.is_empty();
                if !want || probe.as_ref().is_some_and(|p| !p.0.current()) {
                    probe = None;
                }
                if want && probe.is_none() {
                    probe = audio::Loopback::new().ok().map(|l| (l, Analyzer::default()));
                }
            }
            if let Some((source, analyzer)) = &mut probe {
                let had = window.len();
                if source.read(&mut window).is_err() {
                    probe = None; // se quitó el dispositivo
                } else {
                    if window.len() == had {
                        window.resize(had + CHUNK, 0); // en silencio no llega nada
                    }
                    window.drain(..window.len() - CHUNK);
                    measure(&meter, analyzer, &window);
                }
            }
            if probe.is_none() {
                let mut live = meter.live();
                (live.levels, live.level) = (None, 0.0);
            }
            std::thread::sleep(Duration::from_millis(if probe.is_some() { 50 } else { 250 }));
        }
    });
}

/// Publica un tramo de sonido ya medido.
fn measure(meter: &Meter, an: &mut Analyzer, x: &[i16]) {
    let detail = meter.live().detail_until.is_some_and(|t| Instant::now() < t);
    let (levels, level, rms) = an.analyze(x, detail);
    let mut live = meter.live();
    (live.levels, live.level) = (Some(levels), level);
    if rms > 0.004 {
        live.loud_at = Some(Instant::now());
    }
}

/// Guarda qué apps suenan o graban; `true` si cambió algo.
fn set_streams(meter: &Meter, outputs: Vec<String>, mic: Vec<String>) -> bool {
    let call = mic.iter().find(|a| outputs.contains(a)).cloned();
    let mut live = meter.live();
    if call != live.call {
        live.call_since = call.is_some().then(Instant::now);
    }
    let changed = (&live.outputs, &live.mic, &live.call) != (&outputs, &mic, &call);
    (live.outputs, live.mic, live.call) = (outputs, mic, call);
    changed
}

/// Arranca los hilos. `wake` se llama desde ellos cuando cambia algo que se ve.
#[cfg(not(windows))]
pub fn start(meter: &Arc<Meter>, wake: impl Fn() + Send + 'static) {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let Ok(mut child) = tied(&["pactl", "subscribe"]).stdout(Stdio::piped()).spawn() else {
            return;
        };
        let Some(out) = child.stdout.take() else { return };
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            let change = if line.contains("on sink #") || line.contains("on server") {
                Change::Volume
            } else if line.contains("sink-input") || line.contains("source-output") {
                Change::Streams
            } else {
                continue;
            };
            if tx.send(change).is_err() {
                break;
            }
        }
        let _ = child.wait();
    });
    let meter = meter.clone();
    std::thread::spawn(move || watch(&meter, &rx, wake));
}

#[cfg(not(windows))]
fn watch(meter: &Arc<Meter>, rx: &Receiver<Change>, wake: impl Fn()) {
    let mut probe: Option<Child> = None;
    let (mut volume, mut streams) = (true, true);
    loop {
        if volume {
            read_volume(meter);
        }
        if streams {
            read_streams(meter);
        }
        if volume || streams {
            wake();
        }
        // el medidor solo vive mientras alguna app suena
        let want = meter.enabled.load(Ordering::Relaxed) && !meter.live().outputs.is_empty();
        if probe.as_mut().is_some_and(|p| p.try_wait().ok().flatten().is_some()) {
            probe = None; // se cerró solo
        }
        if want && probe.is_none() {
            probe = start_probe(meter);
        } else if !want {
            if let Some(mut p) = probe.take() {
                let _ = p.kill();
                let _ = p.wait();
            }
        }
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(first) => {
                std::thread::sleep(Duration::from_millis(40)); // varios avisos juntos: una lectura
                let all: Vec<Change> = std::iter::once(first).chain(rx.try_iter()).collect();
                volume = all.contains(&Change::Volume);
                streams = all.contains(&Change::Streams);
            }
            Err(RecvTimeoutError::Timeout) => (volume, streams) = (false, false),
            Err(RecvTimeoutError::Disconnected) => {
                // sin `pactl subscribe` se vuelve al sondeo
                std::thread::sleep(Duration::from_millis(1500));
                (volume, streams) = (true, true);
            }
        }
    }
}

#[cfg(not(windows))]
fn run(argv: &[&str]) -> Option<String> {
    let out = exec::output(argv[0], &argv[1..], &[("LC_ALL", "C")]).ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    out.status.success().then_some(text)
}

#[cfg(not(windows))]
fn read_volume(meter: &Meter) {
    let backend = if command_exists("wpctl") { "wpctl" } else { "pactl" };
    let Some(argv) = read_command(backend) else { return };
    let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
    if let Some(out) = run(&argv) {
        let mut live = meter.live();
        live.volume = parse_volume(&out);
        live.ready = true;
    }
}

#[cfg(not(windows))]
fn read_streams(meter: &Meter) {
    let list = |kind| run(&["pactl", "-f", "json", "list", kind]).unwrap_or_default();
    let outputs = output_users(&list("sink-inputs"));
    let mic = mic_users_from_json(&list("source-outputs"));
    set_streams(meter, outputs, mic);
}

#[cfg(not(windows))]
fn start_probe(meter: &Arc<Meter>) -> Option<Child> {
    let sink = run(&["pactl", "get-default-sink"])?;
    let device = format!("{}.monitor", sink.trim());
    let mut child = tied(&[
        "parec",
        "-d",
        &device,
        "--rate",
        "8000",
        "--channels",
        "1",
        "--format",
        "s16le",
        "--latency-msec",
        "50",
        "--client-name",
        CLIENT,
        // con este nombre el detector de micrófono no lo confunde con una grabación
        "--stream-name",
        "isla peak detect",
    ])
    .stdout(Stdio::piped())
    .spawn()
    .ok()?;
    let mut out = child.stdout.take()?;
    let meter = meter.clone();
    std::thread::spawn(move || {
        let mut an = Analyzer::default();
        let mut buf = [0u8; CHUNK * 2];
        while out.read_exact(&mut buf).is_ok() {
            let x: Vec<i16> = buf
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]))
                .collect();
            measure(&meter, &mut an, &x);
        }
        let mut live = meter.live();
        (live.levels, live.level) = (None, 0.0);
    });
    Some(child)
}
