//! Tus tareas abiertas de ClickUp, leídas por `claude -p` con el conector de tu cuenta. Solo lectura.
//!
//! Se usa la respuesta literal de la herramienta, nunca lo que Claude redacte: así no puede inventar tareas.

use crate::identity::private::{private_dir, write_private};
use crate::services::exec::SAFE_PATH;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// La única herramienta permitida.
pub const TOOL: &str = "mcp__claude_ai_ClickUp__clickup_filter_tasks";

const PROMPT: &str = "Call the ClickUp filter tasks tool exactly once with assignees [\"me\"], \
fields [\"status\",\"priority\",\"due_date\",\"date_updated\",\"list\"], order_by \"updated\". Then reply only: ok";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub name: String,
    pub status: String,
    pub priority: Option<String>,
    pub list: String,
    pub url: Option<String>,
    /// Vencimiento, en segundos epoch.
    pub due: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct List {
    pub tasks: Vec<Task>,
    /// Hay más de las que caben en una respuesta (unas 100).
    pub more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Falta `claude auth login`.
    NoLogin,
    /// La cuenta no tiene ClickUp conectado, o no conectó a tiempo.
    NoConnector,
    Timeout,
    Failed(String),
}

impl Error {
    pub fn text(&self) -> String {
        match self {
            Error::NoLogin => "Claude no tiene sesión: ejecuta «claude auth login»".into(),
            Error::NoConnector => "Conecta ClickUp en claude.ai, en Conectores".into(),
            Error::Timeout => "Claude no respondió a tiempo".into(),
            Error::Failed(why) => why.clone(),
        }
    }
}

pub const FILE: &str = "clickup.json";
const EVERY: f64 = 300.0;
const MAX_WAIT: f64 = 3600.0;

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    list: List,
    at: Option<f64>,
    exclude: Vec<String>,
}

/// La última lista leída, cuándo toca la siguiente y qué falló.
pub struct Feed {
    pub list: List,
    pub at: Option<f64>,
    pub error: Option<Error>,
    pub busy: bool,
    /// Herramientas que hay que quitarle a Claude; se guarda para no gastar de más al arrancar.
    pub exclude: Vec<String>,
    fails: u32,
    next: f64,
    path: PathBuf,
}

impl Feed {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        // es solo una copia: si está dañada, la siguiente consulta la repone
        let s: Saved = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { list: s.list, at: s.at, error: None, busy: false, exclude: s.exclude, fails: 0, next: 0.0, path }
    }

    pub fn due(&self, now: f64) -> bool {
        !self.busy && now >= self.next
    }

    /// Un fallo conserva la lista y duplica la espera, hasta una hora.
    pub fn done(&mut self, r: Result<List, Error>, now: f64) {
        self.busy = false;
        match r {
            Ok(list) => {
                (self.list, self.at, self.error, self.fails) = (list, Some(now), None, 0);
                self.next = now + EVERY;
                let data = Saved { list: self.list.clone(), at: self.at, exclude: self.exclude.clone() };
                let saved = self.path.parent().map_or(Ok(()), private_dir).and_then(|()| {
                    write_private(&self.path, &serde_json::to_vec(&data).map_err(std::io::Error::other)?)
                });
                if let Err(e) = saved {
                    eprintln!("clickup: no se pudo guardar: {e}");
                }
            }
            Err(e) => {
                self.next = now + (EVERY * f64::from(1u32 << self.fails.min(4))).min(MAX_WAIT);
                self.fails += 1;
                self.error = Some(e);
            }
        }
    }
}

/// («vence hoy», color) de un vencimiento.
pub fn due_text(due: i64, now: f64) -> (String, Option<&'static str>) {
    use crate::services::daytasks::day;
    let (d, today) = (day(due as f64), day(now)); // AAAA-MM-DD se compara como texto
    let date = crate::fmt::fecha_corta(due as f64);
    if d < today {
        (format!("venció el {date}"), Some("red"))
    } else if d == today {
        ("vence hoy".into(), Some("orange"))
    } else if d == day(now + 86_400.0) {
        ("vence mañana".into(), None)
    } else {
        (format!("vence el {date}"), None)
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
pub fn args(exclude: &[String]) -> Vec<String> {
    let mut a: Vec<String> = [
        "-p", "--model", "haiku", "--tools", "", "--allowedTools", TOOL, "--permission-mode", "dontAsk",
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

fn text(v: &Value, key: &str) -> String {
    let s = v[key].as_str().unwrap_or_default();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect()
}

fn task(v: &Value) -> Option<Task> {
    let (id, name) = (text(v, "id"), text(v, "name"));
    let valid = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    (valid && !name.is_empty()).then(|| Task {
        id,
        name,
        status: text(v, "status"),
        priority: Some(text(v, "priority")).filter(|p| !p.is_empty()),
        list: text(&v["list"], "name"),
        url: Some(text(v, "url")).filter(|u| u.starts_with("https://app.clickup.com/")),
        due: v["due_date"].as_str().and_then(|ms| ms.parse::<i64>().ok()).map(|ms| ms / 1000),
    })
}

/// Herramientas que anuncia el evento `init`; `None` si la línea es otra cosa.
fn announced(line: &str) -> Option<Vec<String>> {
    let v: Value = serde_json::from_str(line).ok()?;
    (v["subtype"] == "init").then(|| v["tools"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(String::from)).collect())
}

/// Lee la salida `stream-json`. Sin una respuesta válida de la herramienta es un error, nunca «0 tareas».
pub fn parse(out: &str) -> Result<List, Error> {
    let mut why = String::from("Claude no consultó ClickUp");
    let mut connected = true;
    for line in out.lines() {
        if let Some(tools) = announced(line) {
            connected = tools.iter().any(|t| t == TOOL);
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        for b in v["message"]["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_result") {
            let body = match &b["content"] {
                Value::String(s) => s.clone(),
                other => other.as_array().into_iter().flatten().filter_map(|x| x["text"].as_str()).collect(),
            };
            let data: Value = serde_json::from_str(&body).unwrap_or_default();
            match data["tasks"].as_array() {
                Some(tasks) if b["is_error"] != true => {
                    return Ok(List { tasks: tasks.iter().filter_map(task).collect(), more: data["has_more"] == true });
                }
                _ => why = format!("ClickUp: {}", body.chars().take(120).collect::<String>()),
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

fn run(bin: &Path, cwd: &Path, exclude: &[String], limit: Duration) -> Result<Run, Error> {
    let deadline = Instant::now() + limit;
    let mut cmd = Command::new(bin);
    cmd.args(args(exclude)).current_dir(cwd).env_clear().env("PATH", SAFE_PATH);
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
        let _ = i.write_all(PROMPT.as_bytes()); // si ya terminó, su salida dirá qué pasó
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
                let extra: Vec<String> = announced(&line).unwrap_or_default().into_iter().filter(|t| t != TOOL).collect();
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
/// También repite una vez si falta la de ClickUp: en frío, el conector puede tardar en conectar.
pub fn fetch(bin: &Path, cwd: &Path, exclude: &mut Vec<String>, limit: Duration) -> Result<List, Error> {
    let (mut cut, mut cold) = (false, false);
    loop {
        match run(bin, cwd, exclude, limit)? {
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
