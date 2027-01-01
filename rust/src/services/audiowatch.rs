//! Lo que suena: volumen, qué apps reproducen, si hay llamada y el nivel real por bandas.
//! Espejo de `services/audio.py`, pero sin sondeo: `pactl subscribe` avisa de cada cambio.

use crate::platform::audio::{parse_volume, read_command};
use crate::services::audio_out::{self, Output};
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
    /// Salidas disponibles y la que está en uso.
    pub sinks: Vec<Output>,
    sink: String,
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

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Volume,
    Streams,
}

/// Arranca los hilos. `wake` se llama desde ellos cuando cambia algo que se ve.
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
            } else if line.contains("on card") {
                Change::Volume // conectar unos auriculares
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

fn watch(meter: &Arc<Meter>, rx: &Receiver<Change>, wake: impl Fn()) {
    let mut probe: Option<Child> = None;
    let (mut volume, mut streams) = (true, true);
    loop {
        if volume {
            read_volume(meter);
            if read_sinks(meter) {
                // escuchaba la salida anterior
                if let Some(mut p) = probe.take() {
                    let _ = p.kill();
                    let _ = p.wait();
                }
            }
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

fn run(argv: &[&str]) -> Option<String> {
    let out = exec::output(argv[0], &argv[1..], &[("LC_ALL", "C")]).ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    out.status.success().then_some(text)
}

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

/// `true` si cambió la salida en uso.
fn read_sinks(meter: &Meter) -> bool {
    let (Some(text), Some(sink)) = (run(&["pactl", "list", "sinks"]), run(&["pactl", "get-default-sink"])) else {
        return false;
    };
    let sinks = audio_out::parse(&text, sink.trim());
    let mut live = meter.live();
    live.sinks = sinks;
    std::mem::replace(&mut live.sink, sink.trim().into()) != sink.trim()
}

fn read_streams(meter: &Meter) {
    let list = |kind| run(&["pactl", "-f", "json", "list", kind]).unwrap_or_default();
    let outputs = output_users(&list("sink-inputs"));
    let mic = mic_users_from_json(&list("source-outputs"));
    let call = mic.iter().find(|a| outputs.contains(a)).cloned();
    let mut live = meter.live();
    if call != live.call {
        live.call_since = call.is_some().then(Instant::now);
    }
    (live.outputs, live.mic, live.call) = (outputs, mic, call);
}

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
            let detail = meter.live().detail_until.is_some_and(|t| Instant::now() < t);
            let (levels, level, rms) = an.analyze(&x, detail);
            let mut live = meter.live();
            (live.levels, live.level) = (Some(levels), level);
            if rms > 0.004 {
                live.loud_at = Some(Instant::now());
            }
        }
        let mut live = meter.live();
        (live.levels, live.level) = (None, 0.0);
    });
    Some(child)
}
