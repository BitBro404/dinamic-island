//! Lectura de un servicio conectado a tu cuenta de Claude, con `claude -p` y una sola herramienta. Solo lectura.
//!
//! Se usa la respuesta literal de la herramienta, nunca lo que Claude redacte: así no puede inventar datos.

use crate::identity::private::{private_dir, write_private};
use crate::services::exec::SAFE_PATH;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Lo que cambia de un servicio a otro.
pub trait Source: Default + Clone + Serialize + DeserializeOwned + Send + 'static {
    /// La única herramienta permitida.
    const TOOL: &'static str;
    const NAME: &'static str;
    /// Copia de la última respuesta, en la carpeta de configuración.
    const FILE: &'static str;
    /// Segundos entre consultas.
    const EVERY: f64;
    fn prompt() -> String;
    /// `None` si la respuesta no es la esperada.
    fn read(data: &Value) -> Option<Self>;
}

/// ¿Es una consulta de la propia isla, y no una sesión tuya?
pub fn is_own(cmdline: &str) -> bool {
    [super::clickup::TOOL, super::meetings::TOOL].iter().any(|t| cmdline.contains(t))
}

/// Espera tras el primer fallo.
const RETRY: f64 = 300.0;
const MAX_WAIT: f64 = 3600.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Falta `claude auth login`.
    NoLogin,
    /// La cuenta no tiene conectado el servicio, o no conectó a tiempo.
    NoConnector,
    Timeout,
    Failed(String),
}

impl Error {
    /// `name`: el servicio que se consultaba.
    pub fn text(&self, name: &str) -> String {
        match self {
            Error::NoLogin => "Claude no tiene sesión: ejecuta «claude auth login»".into(),
            Error::NoConnector => format!("Conecta {name} en claude.ai, en Conectores"),
            Error::Timeout => "Claude no respondió a tiempo".into(),
            Error::Failed(why) => why.clone(),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Saved<T> {
    list: T,
    at: Option<f64>,
    exclude: Vec<String>,
}

/// La última respuesta leída, cuándo toca la siguiente y qué falló.
pub struct Feed<T> {
    pub list: T,
    pub at: Option<f64>,
    pub error: Option<Error>,
    pub busy: bool,
    /// Herramientas que hay que quitarle a Claude; se guarda para no gastar de más al arrancar.
    pub exclude: Vec<String>,
    fails: u32,
    next: f64,
    path: PathBuf,
}

impl<T: Source> Feed<T> {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join(T::FILE);
        // es solo una copia: si está dañada, la siguiente consulta la repone
        let s: Saved<T> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { list: s.list, at: s.at, error: None, busy: false, exclude: s.exclude, fails: 0, next: 0.0, path }
    }

    pub fn due(&self, now: f64) -> bool {
        !self.busy && now >= self.next
    }

    /// Un fallo conserva la lista y duplica la espera, hasta una hora.
    pub fn done(&mut self, r: Result<T, Error>, now: f64) {
        self.busy = false;
        match r {
            Ok(list) => {
                (self.list, self.at, self.error, self.fails) = (list, Some(now), None, 0);
                self.next = now + T::EVERY;
                let data = Saved { list: self.list.clone(), at: self.at, exclude: self.exclude.clone() };
                let saved = self.path.parent().map_or(Ok(()), private_dir).and_then(|()| {
                    write_private(&self.path, &serde_json::to_vec(&data).map_err(std::io::Error::other)?)
                });
                if let Err(e) = saved {
                    eprintln!("{}: no se pudo guardar: {e}", T::NAME);
                }
            }
            Err(e) => {
                self.next = now + (RETRY * f64::from(1u32 << self.fails.min(4))).min(MAX_WAIT);
                self.fails += 1;
                self.error = Some(e);
            }
        }
    }
}

/// El `claude` del PATH o, si no hay, la versión más nueva que trae la app de escritorio.
pub fn find(in_path: Option<PathBuf>, home: &Path) -> Option<PathBuf> {
    let dirs = |p: &Path| std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    let version = |p: &Path| -> Vec<u32> {
        p.file_name().map(|n| n.to_string_lossy().split('.').map(|x| x.parse().unwrap_or(0)).collect()).unwrap_or_default()
    };
    in_path.or_else(|| {
        dirs(&home.join(".config/Claude/claude-code"))
            .into_iter()
            .flat_map(|v| dirs(&v).into_iter().map(move |build| (version(&v), build.join("claude"))))
            .filter(|(_, bin)| std::fs::metadata(bin).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
            .max()
            .map(|(_, bin)| bin)
    })
}

/// `exclude`: herramientas de los demás conectores. `--tools ""` solo quita las propias de Claude.
pub fn args(tool: &str, exclude: &[String]) -> Vec<String> {
    let mut a: Vec<String> = [
        "-p", "--model", "haiku", "--tools", "", "--allowedTools", tool, "--permission-mode", "dontAsk",
        "--setting-sources", "", "--no-session-persistence", "--system-prompt",
        "You run one read-only tool call and reply ok.", "--output-format", "stream-json", "--verbose",
    ]
    .map(String::from)
    .to_vec();
    if !exclude.is_empty() {
        a.extend(["--disallowedTools".into(), exclude.join(",")]);
    }
    a
}

/// Texto de un campo en una sola línea y con un largo razonable.
pub fn text(v: &Value, key: &str) -> String {
    let s = v[key].as_str().unwrap_or_default();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect()
}

/// Herramientas que anuncia el evento `init`; `None` si la línea es otra cosa.
fn announced(line: &str) -> Option<Vec<String>> {
    let v: Value = serde_json::from_str(line).ok()?;
    (v["subtype"] == "init").then(|| v["tools"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(String::from)).collect())
}

/// Lee la salida `stream-json`. Sin una respuesta válida de la herramienta es un error, nunca una lista vacía.
pub fn parse<T: Source>(out: &str) -> Result<T, Error> {
    let mut why = format!("Claude no consultó {}", T::NAME);
    let mut connected = true;
    for line in out.lines() {
        if let Some(tools) = announced(line) {
            connected = tools.iter().any(|t| t == T::TOOL);
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        for b in v["message"]["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_result") {
            let body = match &b["content"] {
                Value::String(s) => s.clone(),
                other => other.as_array().into_iter().flatten().filter_map(|x| x["text"].as_str()).collect(),
            };
            let data: Value = serde_json::from_str(&body).unwrap_or_default();
            match T::read(&data) {
                Some(list) if b["is_error"] != true => return Ok(list),
                _ => why = format!("{}: {}", T::NAME, body.chars().take(120).collect::<String>()),
            }
        }
        if v["type"] == "result" && v["is_error"] == true {
            let msg = v["result"].as_str().unwrap_or("error de Claude");
            if msg.contains("/login") {
                return Err(Error::NoLogin);
            }
            return Err(Error::Failed(msg.chars().take(120).collect()));
        }
    }
    Err(if connected { Error::Failed(why) } else { Error::NoConnector })
}

enum Run {
    Done(String),
    /// Se cortó: anunció herramientas de más.
    Extra(Vec<String>),
}

fn run<T: Source>(bin: &Path, cwd: &Path, exclude: &[String], limit: Duration) -> Result<Run, Error> {
    let deadline = Instant::now() + limit;
    let mut cmd = Command::new(bin);
    cmd.args(args(T::TOOL, exclude)).current_dir(cwd).env_clear().env("PATH", SAFE_PATH);
    for key in ["HOME", "LANG", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"] {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    // espera a los conectores: si no, la consulta sale sin la herramienta
    cmd.env("MCP_CONNECTION_NONBLOCKING", "0");
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| Error::Failed(format!("No se pudo abrir Claude: {e}")))?;
    if let Some(mut i) = child.stdin.take() {
        let _ = i.write_all(T::prompt().as_bytes()); // si ya terminó, su salida dirá qué pasó
    }
    let (tx, rx) = mpsc::channel();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
    }
    let mut out = String::new();
    let end = loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(line) => {
                let extra: Vec<String> = announced(&line).unwrap_or_default().into_iter().filter(|t| t != T::TOOL).collect();
                if !extra.is_empty() {
                    break Ok(Run::Extra(extra));
                }
                out.push_str(&line);
                out.push('\n');
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break Ok(Run::Done(out)),
            Err(mpsc::RecvTimeoutError::Timeout) => break Err(Error::Timeout),
        }
    };
    let _ = child.kill(); // no hace nada si ya terminó
    let _ = child.wait();
    end
}

/// Consulta una vez; bloquea hasta `limit` por intento, así que se llama desde un hilo. Cargar las herramientas
/// de todos los conectores multiplica el gasto: si aparece alguna de más, corta, la recuerda en `exclude` y repite.
/// También repite una vez si falta la del servicio: en frío, el conector puede tardar en conectar.
pub fn fetch<T: Source>(bin: &Path, cwd: &Path, exclude: &mut Vec<String>, limit: Duration) -> Result<T, Error> {
    let (mut cut, mut cold) = (false, false);
    loop {
        match run::<T>(bin, cwd, exclude, limit)? {
            Run::Done(out) => match parse(&out) {
                Err(Error::NoConnector) if !cold => cold = true,
                r => return r,
            },
            Run::Extra(_) if cut => return Err(Error::Failed("Claude carga herramientas de más".into())),
            Run::Extra(tools) => {
                cut = true;
                exclude.extend(tools);
            }
        }
    }
}
