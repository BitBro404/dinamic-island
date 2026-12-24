//! Agentes de código: cuáles están en marcha, tokens de hoy, 7 y 30 días, cuota y quién te espera.
//! Espejo de `services/agents.py`, `agentproc.py`, `agentwait.py` y `quota_live.py`. Solo lectura de
//! sus archivos locales; la cuota en vivo va a cada servicio con su propio token y no se guarda nada.

#![cfg_attr(windows, allow(unused_variables))] // en Windows no hay `/proc`

use gtk::glib::DateTime;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// clave, nombre, icono y ejecutables, en el orden en que se muestran.
pub const AGENTS: [(&str, &str, &str, &[&str]); 6] = [
    ("claude", "Claude", "claude-desktop", &["claude"]),
    ("codex", "Codex", "codex", &["codex"]),
    ("opencode", "OpenCode", "opencode", &["opencode", "ai.opencode"]),
    ("gemini", "Gemini", "gemini", &["gemini"]),
    ("cursor", "Cursor", "cursor", &["cursor", "cursor-agent"]),
    ("vscode", "VS Code", "vscode", &["code", "code-insiders", "codium"]),
];
const RUNNERS: [&str; 6] = ["node", "bun", "deno", "sh", "bash", "python3"];
pub const WARN_AT: f64 = 80.0;
const SESSION_MAX: i64 = 1440;
const LIMIT_FILES: usize = 30;
const KEEP: f64 = 600.0;
const CODEX_RECENT: f64 = 12.0 * 3600.0;

pub fn name_of(key: &str) -> (&'static str, &'static str) {
    AGENTS
        .iter()
        .find(|a| a.0 == key)
        .map(|a| (a.1, a.2))
        .unwrap_or(("Agente", "utilities-terminal-symbolic"))
}

/// Clave del agente de una línea de órdenes, o `None`.
pub fn agent_of(argv: &[String]) -> Option<&'static str> {
    let first = argv.first()?;
    if argv.iter().any(|a| a.contains("--type=") || a == "/usage") {
        return None; // auxiliares de Electron y la consulta de cuota de la propia isla
    }
    let base = |p: &str| {
        let b = p.rsplit(['/', '\\']).next().unwrap_or(p);
        if cfg!(windows) { b.to_lowercase().trim_end_matches(".exe").to_string() } else { b.to_string() }
    };
    if cfg!(windows) && ["\\windowsapps\\claude_", "\\anthropicclaude\\"].iter().any(|d| first.to_lowercase().contains(d)) {
        return None; // la app de escritorio vive en la bandeja; sus sesiones usan aparte el programa claude
    }
    let mut exe = base(first.split(" --").next().unwrap_or(first));
    if RUNNERS.contains(&exe.as_str()) {
        // instalado con npm: «node …/bin/codex.js»
        let script = argv[1..].iter().find(|a| !a.starts_with('-')).map(String::as_str).unwrap_or("");
        let b = base(script);
        exe = b.rsplit_once('.').map(|(s, _)| s.to_string()).unwrap_or(b);
    }
    AGENTS.iter().find(|a| a.3.contains(&exe.as_str())).map(|a| a.0)
}

/// (pid, orden) de los procesos del usuario.
#[cfg(windows)]
fn processes(_proc: &Path, _uid: u32) -> Vec<(u32, Vec<String>)> {
    crate::platform::win::process::command_lines(|name| RUNNERS.contains(&name) || AGENTS.iter().any(|a| a.3.contains(&name)))
}

/// (pid, orden) de los procesos del usuario.
#[cfg(not(windows))]
fn processes(proc: &Path, uid: u32) -> Vec<(u32, Vec<String>)> {
    let mut out = Vec::new();
    for e in fs::read_dir(proc).into_iter().flatten().flatten() {
        let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
        if crate::platform::owner(&e.path()) != Some(uid) {
            continue;
        }
        let Ok(raw) = fs::read(e.path().join("cmdline")) else { continue };
        out.push((pid, String::from_utf8_lossy(&raw).trim_end_matches('\0').split('\0').map(String::from).collect()));
    }
    out
}

/// Agentes en marcha del usuario, en el orden de `AGENTS`.
pub fn running(proc: &Path, uid: u32) -> Vec<&'static str> {
    let found: HashSet<_> = processes(proc, uid).iter().filter_map(|(_, argv)| agent_of(argv)).collect();
    AGENTS.iter().map(|a| a.0).filter(|k| found.contains(k)).collect()
}

/// PID de los procesos de un agente del usuario.
pub fn pids_of(proc: &Path, uid: u32, key: &str) -> Vec<u32> {
    let mut out: Vec<u32> = processes(proc, uid).into_iter().filter(|(_, argv)| agent_of(argv) == Some(key)).map(|(pid, _)| pid).collect();
    out.sort_unstable();
    out
}

/// El proceso y sus padres hasta init: la ventana (terminal, VS Code…) es de uno de ellos.
pub fn ancestors(proc: &Path, pid: u32) -> Vec<u32> {
    let mut out = vec![pid];
    while out.len() < 32 {
        let Ok(stat) = fs::read_to_string(proc.join(out[out.len() - 1].to_string()).join("stat")) else { break };
        // «pid (nombre con espacios) estado ppid …»: el nombre puede tener paréntesis
        let ppid = stat.rsplit_once(')').and_then(|(_, r)| r.split_whitespace().nth(1)).and_then(|p| p.parse::<u32>().ok());
        match ppid {
            Some(p) if p > 1 && !out.contains(&p) => out.push(p),
            _ => break,
        }
    }
    out
}

/// Pestaña de Konsole (ventana, sesión) cuyo shell está en la cadena de padres del agente.
pub fn konsole_pick(chain: &[u32], sessions: &[(String, i32, u32)]) -> Option<(String, i32)> {
    sessions.iter().find(|(_, _, pid)| chain.contains(pid)).map(|(w, s, _)| (w.clone(), *s))
}

/// Script de KWin que activa la primera ventana cuyo PID esté en `pids` (en ese orden).
pub fn kwin_focus_script(pids: &[u32]) -> String {
    let list: Vec<String> = pids.iter().map(u32::to_string).collect();
    format!(
        "const pids = [{}];\nconst ws = workspace.windowList ? workspace.windowList() : workspace.clientList();\n\
         for (const p of pids) {{\n  const w = ws.find(w => w.pid === p && !w.skipTaskbar);\n  \
         if (w) {{ if (w.minimized) w.minimized = false; workspace.activeWindow = w; break; }}\n}}\n",
        list.join(", ")
    )
}

/// 1250000 → «1,2 M»; 12300 → «12 k»; 950 → «950».
pub fn fmt_tokens(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1000..=999_999 => format!("{} k", (n as f64 / 1000.0).round()),
        _ => format!("{:.1} M", n as f64 / 1e6).replace('.', ","),
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Usage {
    pub tokens: u64,
    pub input: u64,
    pub output: u64,
    pub cache: u64,
    pub cost: f64,
    pub model: Option<String>,
    pub week: u64,
    pub month: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Limit {
    pub used_percent: f64,
    pub window_minutes: i64,
    pub resets_at: Option<f64>,
    pub name: Option<String>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentsData {
    pub claude: Option<Usage>,
    pub codex: Option<Usage>,
    pub opencode: Option<Usage>,
    pub claude_limits: Vec<Limit>,
    /// Cuándo guardó Claude Code la cuota leída de `~/.claude.json` (la de red es de ahora).
    pub claude_as_of: Option<f64>,
    pub codex_limits: Vec<Limit>,
    pub opencode_limits: Vec<Limit>,
    pub updated: Option<f64>,
}

impl AgentsData {
    pub fn limits(&self, key: &str) -> &[Limit] {
        match key {
            "claude" => &self.claude_limits,
            "codex" => &self.codex_limits,
            "opencode" => &self.opencode_limits,
            _ => &[],
        }
    }
}

/// ISO 8601 → segundos epoch.
pub fn iso_ts(v: &Value) -> Option<f64> {
    let s = v.as_str()?;
    let d = DateTime::from_iso8601(s, Some(&gtk::glib::TimeZone::utc())).ok()?;
    Some(d.to_unix() as f64 + d.microsecond() as f64 / 1e6)
}

/// Día local de un instante como AAAAMMDD.
fn day_of(ts: f64) -> i64 {
    DateTime::from_unix_local(ts as i64)
        .map(|d| d.year() as i64 * 10000 + d.month() as i64 * 100 + d.day_of_month() as i64)
        .unwrap_or(0)
}

/// Mensajes de OpenCode de los últimos 30 días, leídos de su SQLite con `sqlite3` (solo lectura).
/// Esquema comprobado con OpenCode Desktop (2026-12): tabla `session_message`, `type`, `time_created` (ms) y JSON en `data`.
pub fn opencode_today(home: &Path, now: f64) -> Option<Usage> {
    let db = home.join(".local/share/opencode/opencode.db");
    if !db.is_file() {
        return None;
    }
    let since = (midnight(now, 29) * 1000.0) as i64;
    let sql = format!(
        "SELECT time_created AS t, json_extract(data,'$.tokens.input') AS i, \
         IFNULL(json_extract(data,'$.tokens.output'),0) + IFNULL(json_extract(data,'$.tokens.reasoning'),0) AS o, \
         IFNULL(json_extract(data,'$.tokens.cache.read'),0) + IFNULL(json_extract(data,'$.tokens.cache.write'),0) AS c, \
         json_extract(data,'$.cost') AS cost, json_extract(data,'$.model.id') AS m \
         FROM session_message WHERE type='assistant' AND time_created >= {since}"
    );
    #[cfg(windows)]
    let text = {
        let all = format!("SELECT json_group_array(json_object('t',t,'i',i,'o',o,'c',c,'cost',cost,'m',m)) FROM ({sql})");
        crate::platform::win::sqlite_text(&db, &all)?
    };
    #[cfg(not(windows))]
    let text = {
        let db = db.to_string_lossy().to_string();
        let o = crate::services::exec::output("sqlite3", &["-readonly", "-json", &db, &sql], &[]).ok()?;
        if !o.status.success() {
            return None;
        }
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    // sqlite3 -json no imprime nada si no hay filas
    let rows: Value = if text.trim().is_empty() { Value::Array(Vec::new()) } else { serde_json::from_str(&text).ok()? };
    Some(opencode_usage(&rows, now))
}

/// Suma filas `{t (ms), i, o, c, cost, m}` en hoy, 7 y 30 días.
pub fn opencode_usage(rows: &Value, now: f64) -> Usage {
    let (today, week) = (midnight(now, 0), midnight(now, 6));
    let mut u = Usage::default();
    let mut last = 0.0;
    for r in rows.as_array().into_iter().flatten() {
        let ts = r["t"].as_f64().unwrap_or(0.0) / 1000.0;
        let n = |k: &str| r[k].as_f64().unwrap_or(0.0).max(0.0) as u64;
        let (i, o, c) = (n("i"), n("o"), n("c"));
        let all = i + o + c;
        u.month += all;
        if ts >= week {
            u.week += all;
        }
        if ts >= today {
            u.input += i;
            u.output += o;
            u.cache += c;
            u.tokens += all;
            u.cost += r["cost"].as_f64().unwrap_or(0.0);
        }
        if ts >= last {
            last = ts;
            u.model = r["m"].as_str().map(String::from).or(u.model.take());
        }
    }
    u
}

/// Medianoche local de hoy menos `back` días.
fn midnight(now: f64, back: i32) -> f64 {
    DateTime::from_unix_local(now as i64)
        .and_then(|d| d.add_days(-back))
        .and_then(|d| DateTime::from_local(d.year(), d.month(), d.day_of_month(), 0, 0, 0.0))
        .map(|d| d.to_unix() as f64)
        .unwrap_or(now)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Claude,
    Codex,
}

/// Lector incremental de JSONL: cada vez solo lo añadido a los archivos tocados en 30 días.
pub struct Reader {
    root: PathBuf,
    kind: Kind,
    day: f64,
    files: HashMap<PathBuf, u64>,
    usage: Usage,
    days: BTreeMap<i64, u64>,
    model_ts: f64,
    seen: HashSet<String>,
    limits: Vec<Limit>,
    limits_ts: f64,
    limits_scanned: bool,
}

fn jsonl_files(root: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(root).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            jsonl_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "jsonl") {
            out.push(p);
        }
    }
}

fn mtime(p: &Path) -> f64 {
    fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0.0, |d| d.as_secs_f64())
}

fn num(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

fn codex_limits(rl: &Value) -> Vec<Limit> {
    ["primary", "secondary"]
        .iter()
        .filter_map(|k| {
            let w = rl.get(*k)?;
            Some(Limit {
                used_percent: w.get("used_percent")?.as_f64()?,
                window_minutes: w.get("window_minutes").and_then(Value::as_i64).unwrap_or(0),
                resets_at: w.get("resets_at").and_then(Value::as_f64),
                ..Default::default()
            })
        })
        .collect()
}

impl Reader {
    pub fn new(root: PathBuf, kind: Kind) -> Self {
        Self {
            root,
            kind,
            day: f64::NAN,
            files: HashMap::new(),
            usage: Usage::default(),
            days: BTreeMap::new(),
            model_ts: f64::NEG_INFINITY,
            seen: HashSet::new(),
            limits: Vec::new(),
            limits_ts: f64::NEG_INFINITY,
            limits_scanned: false,
        }
    }

    fn reset(&mut self, day: f64) {
        self.day = day;
        self.files.clear();
        self.usage = Usage::default();
        self.days.clear();
        self.model_ts = f64::NEG_INFINITY;
        self.seen.clear(); // la cuota de Codex sobrevive al cambio de día
    }

    /// Lo nuevo de cada archivo. `false` si la carpeta no existe.
    fn scan(&mut self, now: f64) -> bool {
        if !self.root.is_dir() {
            return false;
        }
        let start = midnight(now, 0);
        if self.day != start {
            self.reset(start);
        }
        let since = midnight(now, 29);
        let mut paths = Vec::new();
        jsonl_files(&self.root, &mut paths);
        for p in paths {
            let Ok(meta) = fs::metadata(&p) else { continue };
            if mtime(&p) < since {
                continue;
            }
            let mut off = self.files.get(&p).copied().unwrap_or(0);
            if meta.len() < off {
                off = 0;
            }
            if meta.len() == off {
                continue;
            }
            if let Ok(pos) = self.read(&p, off, start, since) {
                self.files.insert(p, pos);
            }
        }
        true
    }

    /// Procesa las líneas completas desde `off`; una última a medio escribir queda para la próxima.
    fn read(&mut self, path: &Path, off: u64, start: f64, since: f64) -> std::io::Result<u64> {
        let mut f = fs::File::open(path)?;
        f.seek(SeekFrom::Start(off))?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        let Some(end) = buf.iter().rposition(|b| *b == b'\n') else {
            return Ok(off);
        };
        let needles: &[&[u8]] = match self.kind {
            Kind::Claude => &[b"\"assistant\""],
            Kind::Codex => &[b"\"token_count\"", b"\"model\""],
        };
        for line in buf[..end].split(|b| *b == b'\n') {
            if !needles.iter().any(|n| line.windows(n.len()).any(|w| w == *n)) {
                continue;
            }
            if let Ok(v) = serde_json::from_slice::<Value>(line) {
                self.line(&v, start, since);
            }
        }
        Ok(off + end as u64 + 1)
    }

    fn add(&mut self, ts: f64, start: f64, inp: u64, out: u64, cache: u64) {
        *self.days.entry(day_of(ts)).or_default() += inp + out + cache;
        if ts >= start {
            let u = &mut self.usage;
            u.input += inp;
            u.output += out;
            u.cache += cache;
            u.tokens += inp + out + cache;
        }
    }

    fn model(&mut self, m: Option<&str>, ts: f64) {
        if let Some(m) = m.filter(|_| ts >= self.model_ts) {
            self.usage.model = Some(m.into());
            self.model_ts = ts;
        }
    }

    fn keep_limits(&mut self, rl: &Value, ts: f64) {
        let l = codex_limits(rl);
        if !l.is_empty() && ts >= self.limits_ts {
            self.limits = l;
            self.limits_ts = ts;
        }
    }

    fn line(&mut self, d: &Value, start: f64, since: f64) {
        let Some(ts) = d.get("timestamp").and_then(iso_ts) else { return };
        match self.kind {
            Kind::Claude => {
                if d.get("type").and_then(Value::as_str) != Some("assistant") || ts < since {
                    return;
                }
                let msg = &d["message"];
                let Some(u) = msg.get("usage").filter(|u| u.is_object()) else { return };
                let id = msg.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                if !self.seen.insert(id) {
                    return; // un mensaje se repite en una línea por bloque
                }
                let cache = num(u, "cache_creation_input_tokens") + num(u, "cache_read_input_tokens");
                self.add(ts, start, num(u, "input_tokens"), num(u, "output_tokens"), cache);
                if ts >= start {
                    self.model(msg.get("model").and_then(Value::as_str), ts);
                }
            }
            Kind::Codex => {
                let p = &d["payload"];
                if ts >= start {
                    self.model(p.get("model").and_then(Value::as_str), ts);
                }
                if p.get("type").and_then(Value::as_str) != Some("token_count") {
                    return;
                }
                if let Some(rl) = p.get("rate_limits") {
                    self.keep_limits(rl, ts);
                }
                let Some(u) = p.pointer("/info/last_token_usage").filter(|u| u.is_object()) else { return };
                if ts < since {
                    return;
                }
                let cached = num(u, "cached_input_tokens");
                let inp = num(u, "input_tokens").saturating_sub(cached);
                self.add(ts, start, inp, num(u, "output_tokens"), cached);
            }
        }
    }

    /// Hoy más 7 y 30 días; `None` sin carpeta.
    pub fn today(&mut self, now: f64) -> Option<Usage> {
        if !self.scan(now) {
            return None;
        }
        let first = day_of(midnight(now, 6));
        Some(Usage {
            week: self.days.range(first..).map(|(_, n)| n).sum(),
            month: self.days.values().sum(),
            ..self.usage.clone()
        })
    }

    /// Última cuota que Codex dejó en sus sesiones (busca en las recientes la primera vez).
    pub fn limits(&mut self, now: f64) -> Vec<Limit> {
        self.scan(now);
        if self.limits.is_empty() && !self.limits_scanned && self.root.is_dir() {
            self.limits_scanned = true;
            let mut paths = Vec::new();
            jsonl_files(&self.root, &mut paths);
            paths.sort_by(|a, b| mtime(b).total_cmp(&mtime(a)));
            for p in paths.into_iter().take(LIMIT_FILES) {
                let Ok(text) = fs::read_to_string(&p) else { continue };
                for line in text.lines().filter(|l| l.contains("\"rate_limits\"")) {
                    if let Ok(d) = serde_json::from_str::<Value>(line) {
                        let ts = d.get("timestamp").and_then(iso_ts).unwrap_or(0.0);
                        if let Some(rl) = d.pointer("/payload/rate_limits") {
                            self.keep_limits(rl, ts);
                        }
                    }
                }
                if !self.limits.is_empty() {
                    break;
                }
            }
        }
        self.limits.clone()
    }
}

const CLAUDE_WINDOWS: [(&str, i64); 4] = [
    ("five_hour", 300),
    ("seven_day", 10080),
    ("seven_day_opus", 10080),
    ("seven_day_sonnet", 10080),
];

/// Ventanas de Claude: tanto `/api/oauth/usage` como la caché de `~/.claude.json` usan esta forma.
pub fn parse_claude(body: &Value) -> Vec<Limit> {
    CLAUDE_WINDOWS
        .iter()
        .filter_map(|(key, minutes)| {
            let w = body.get(*key)?;
            let pct = w.get("utilization_precise").or(w.get("utilization"))?.as_f64()?;
            let name = key
                .strip_prefix("seven_day_")
                .map(|m| format!("semanal {}{}", m[..1].to_uppercase(), &m[1..]));
            Some(Limit {
                used_percent: pct,
                window_minutes: *minutes,
                resets_at: w.get("resets_at").and_then(iso_ts),
                name,
                detail: None,
            })
        })
        .collect()
}

/// Cuota guardada por Claude Code y cuándo la guardó.
pub fn claude_cached(path: &Path) -> (Vec<Limit>, Option<f64>) {
    let v: Value = fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let c = &v["cachedUsageUtilization"];
    let lims: Vec<Limit> = parse_claude(&c["utilization"])
        .into_iter()
        .filter(|l| l.name.is_none())
        .collect();
    (lims, c.get("fetchedAtMs").and_then(Value::as_f64).map(|ms| ms / 1000.0))
}

/// Cuota que guarda la app de escritorio de Claude cada ~15 min (`plan-usage-history.json`):
/// `fh` = sesión de 5 h y `sd` = semanal, en %. La sesión caduca si la muestra tiene más de 5 h.
pub fn claude_desktop(path: &Path, now: f64) -> (Vec<Limit>, Option<f64>) {
    let v: Value = fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let Some(last) = v["samples"].as_array().and_then(|a| a.iter().max_by_key(|s| s["t"].as_i64().unwrap_or(0))) else {
        return (Vec::new(), None);
    };
    let Some(at) = last["t"].as_f64().map(|ms| ms / 1000.0) else { return (Vec::new(), None) };
    let mut out = Vec::new();
    for (key, minutes) in [("fh", 300), ("sd", 10080)] {
        if let Some(pct) = last["u"][key].as_f64().filter(|_| key != "fh" || now - at < 300.0 * 60.0) {
            out.push(Limit { used_percent: pct, window_minutes: minutes, ..Default::default() });
        }
    }
    (out, Some(at))
}

pub fn parse_codex(body: &Value) -> Vec<Limit> {
    let rl = &body["rate_limit"];
    ["primary", "secondary"]
        .iter()
        .filter_map(|k| {
            let w = rl.get(format!("{k}_window"))?;
            Some(Limit {
                used_percent: w.get("used_percent")?.as_f64()?,
                window_minutes: w.get("limit_window_seconds").and_then(Value::as_i64).unwrap_or(0) / 60,
                resets_at: w.get("reset_at").and_then(Value::as_f64),
                ..Default::default()
            })
        })
        .collect()
}

pub fn parse_openrouter(body: &Value, now: f64) -> Vec<Limit> {
    let d = &body["data"];
    let mut out = Vec::new();
    let free = &d["free_model_daily_requests"];
    if let Some(limit) = free.get("limit").and_then(Value::as_f64).filter(|l| *l > 0.0) {
        let used = free.get("used").and_then(Value::as_f64).unwrap_or(0.0);
        out.push(Limit {
            used_percent: 100.0 * used / limit,
            window_minutes: 1440,
            resets_at: Some(((now as i64) / 86400 + 1) as f64 * 86400.0),
            name: None,
            detail: Some(format!("{used:.0} de {limit:.0} peticiones gratis")),
        });
    }
    if let Some(limit) = d.get("limit").and_then(Value::as_f64).filter(|l| *l > 0.0) {
        let used = d.get("usage").and_then(Value::as_f64).unwrap_or(0.0);
        out.push(Limit {
            used_percent: 100.0 * used / limit,
            window_minutes: 0,
            resets_at: None,
            name: None,
            detail: Some(format!("saldo: {used:.2} de {limit:.0} US$ usados")),
        });
    }
    out
}

/// Lo que queda de una cuota: (queda %, caducada, % por día, días).
pub fn remaining(l: &Limit, now: f64) -> (f64, bool, Option<f64>, Option<i64>) {
    let left = (100.0 - l.used_percent).max(0.0);
    match l.resets_at {
        Some(r) if r <= now => (100.0, true, None, None),
        Some(r) if l.window_minutes > 1440 => {
            let days = (((r - now) / 86400.0).ceil() as i64).max(1);
            (left, false, Some(left / days as f64), Some(days))
        }
        _ => (left, false, None, None),
    }
}

/// La ventana de sesión vigente (la más corta, de un día como mucho).
pub fn session_limit(lims: &[Limit], now: f64) -> Option<&Limit> {
    lims.iter()
        .filter(|l| l.window_minutes > 0 && l.window_minutes <= SESSION_MAX && !remaining(l, now).1)
        .min_by_key(|l| l.window_minutes)
}

/// Agentes cuya sesión acaba de llegar al 80 %. Un aviso por ventana; se rearma al reiniciarse.
pub fn due_warnings(d: &AgentsData, warned: &mut HashMap<&'static str, f64>, now: f64) -> Vec<(&'static str, Limit)> {
    let mut out = Vec::new();
    for key in ["claude", "codex"] {
        let Some(l) = session_limit(d.limits(key), now) else { continue };
        let reset = l.resets_at.unwrap_or(0.0);
        if l.used_percent < WARN_AT {
            if reset == 0.0 {
                warned.remove(key); // sin hora de reinicio, bajar del tope es la señal de ventana nueva
            }
        } else if warned.get(key).is_none_or(|w| reset > w + 600.0) {
            warned.insert(key, reset);
            out.push((key, l.clone()));
        }
    }
    out
}

fn load(path: &Path) -> Value {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn get(url: &str, headers: &[(&str, &str)]) -> Option<Value> {
    let mut req = ureq::get(url).timeout(std::time::Duration::from_secs(8)).set("User-Agent", "isla-dinamica");
    for (k, v) in headers {
        req = req.set(k, v);
    }
    serde_json::from_str(&req.call().ok()?.into_string().ok()?).ok()
}

fn claude_token(cred: &Path, now: f64) -> Option<String> {
    let o = load(cred)["claudeAiOauth"].clone();
    let tok = o.get("accessToken")?.as_str()?.to_string();
    let exp = o.get("expiresAt").and_then(Value::as_f64);
    exp.is_none_or(|e| e / 1000.0 > now).then_some(tok)
}

/// `claude -p /usage` renueva el token de Claude Code (orden local, no gasta mensajes).
fn renew_claude(home: &Path) -> bool {
    let exe = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .chain([home.join(".local/bin")])
        .chain(fs::read_dir(home.join(".nvm/versions/node")).into_iter().flatten().flatten().map(|e| e.path().join("bin")))
        .flat_map(|d| crate::services::exec::file_names("claude").into_iter().map(move |n| d.join(n)))
        .find(|p| p.is_file());
    let Some(exe) = exe else { return false };
    let mut cmd = std::process::Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.args(["-p", "/usage"])
        .current_dir(home)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok()
}

fn live_claude(home: &Path, now: f64) -> Vec<Limit> {
    let cred = home.join(".claude/.credentials.json");
    if load(&cred).get("claudeAiOauth").is_none() {
        return Vec::new();
    }
    let tok = claude_token(&cred, now).or_else(|| renew_claude(home).then(|| claude_token(&cred, now)).flatten());
    let Some(tok) = tok else { return Vec::new() };
    let auth = format!("Bearer {tok}");
    get(
        "https://api.anthropic.com/api/oauth/usage",
        &[("Authorization", &auth), ("anthropic-beta", "oauth-2025-04-20")],
    )
    .map(|b| parse_claude(&b))
    .unwrap_or_default()
}

fn live_codex(home: &Path) -> Vec<Limit> {
    let t = load(&home.join(".codex/auth.json"))["tokens"].clone();
    let Some(tok) = t.get("access_token").and_then(Value::as_str) else { return Vec::new() };
    let auth = format!("Bearer {tok}");
    let mut h = vec![("Authorization", auth.as_str())];
    let acct = t.get("account_id").and_then(Value::as_str).unwrap_or("");
    if !acct.is_empty() {
        h.push(("ChatGPT-Account-Id", acct));
    }
    get("https://chatgpt.com/backend-api/wham/usage", &h).map(|b| parse_codex(&b)).unwrap_or_default()
}

/// `OPENROUTER_API_KEY` del entorno o de una línea `export` de `~/.bashrc`.
pub fn openrouter_key(bashrc: &str) -> Option<String> {
    if let Ok(k) = std::env::var("OPENROUTER_API_KEY") {
        return Some(k);
    }
    bashrc.lines().find_map(|l| {
        let v = l.trim().strip_prefix("export")?.trim_start().strip_prefix("OPENROUTER_API_KEY=")?;
        let v = v.trim_matches(|c| c == '"' || c == '\'');
        let v = v.split(|c: char| c.is_whitespace() || c == '"' || c == '\'').next()?;
        (!v.is_empty()).then(|| v.to_string())
    })
}

fn live_openrouter(home: &Path, now: f64) -> Vec<Limit> {
    let Some(key) = openrouter_key(&fs::read_to_string(home.join(".bashrc")).unwrap_or_default()) else {
        return Vec::new();
    };
    let auth = format!("Bearer {key}");
    get("https://openrouter.ai/api/v1/key", &[("Authorization", &auth)])
        .map(|b| parse_openrouter(&b, now))
        .unwrap_or_default()
}

/// Dónde guarda su cuota la app de escritorio. Instalada desde la Store, Windows le da carpetas propias.
#[cfg(windows)]
fn desktop_quota(_home: &Path) -> Vec<PathBuf> {
    let dir = |var: &str| std::env::var_os(var).map(PathBuf::from).unwrap_or_default();
    let subdirs = |p: PathBuf, prefix: &str| -> Vec<PathBuf> {
        let named = |e: &fs::DirEntry| e.file_name().to_string_lossy().to_lowercase().starts_with(prefix);
        fs::read_dir(p).into_iter().flatten().flatten().filter(named).map(|e| e.path()).collect()
    };
    let local = dir("LOCALAPPDATA");
    let mut dirs = vec![dir("APPDATA").join("Claude")];
    dirs.extend(subdirs(local.join("Claude-Data"), "claude_"));
    for p in subdirs(local.join("Packages"), "claude_") {
        dirs.push(p.join(r"LocalCache\Roaming\Claude"));
        dirs.extend(subdirs(p.join(r"LocalCache\Local\Claude-Data"), "claude_"));
    }
    dirs.into_iter().map(|d| d.join("plan-usage-history.json")).collect()
}

#[cfg(not(windows))]
fn desktop_quota(home: &Path) -> Vec<PathBuf> {
    vec![home.join(".config/Claude/plan-usage-history.json")]
}

/// Estado del lector: vive en otro hilo mientras lee.
pub struct Agents {
    home: PathBuf,
    claude: Reader,
    codex: Reader,
    live: [Vec<Limit>; 3],
    live_ts: Option<f64>,
}

impl Agents {
    pub fn new(home: &Path) -> Self {
        Self {
            home: home.to_path_buf(),
            claude: Reader::new(home.join(".claude/projects"), Kind::Claude),
            codex: Reader::new(home.join(".codex/sessions"), Kind::Codex),
            live: Default::default(),
            live_ts: None,
        }
    }

    /// Lee los archivos y, si toca (`every` segundos u `online`), pide la cuota en vivo.
    pub fn refresh(&mut self, now: f64, every: f64, online: bool) -> AgentsData {
        if online || self.live_ts.is_none_or(|t| now - t >= every - 5.0) {
            let got = [live_claude(&self.home, now), live_codex(&self.home), live_openrouter(&self.home, now)];
            for (slot, v) in self.live.iter_mut().zip(got) {
                if !v.is_empty() {
                    *slot = v; // un fallo puntual no borra lo último que se supo
                }
            }
            self.live_ts = Some(now);
        }
        let (mut cached, mut as_of) = claude_cached(&self.home.join(".claude.json"));
        // la app de escritorio no deja su sesión a la CLI, pero sí guarda la cuota
        for path in desktop_quota(&self.home) {
            let desktop = claude_desktop(&path, now);
            if desktop.1 > as_of && !desktop.0.is_empty() {
                (cached, as_of) = desktop;
            }
        }
        let (claude_limits, claude_as_of) = match &self.live[0] {
            l if l.is_empty() => (cached, as_of),
            l => (l.clone(), self.live_ts),
        };
        AgentsData {
            claude: self.claude.today(now),
            codex: self.codex.today(now),
            opencode: opencode_today(&self.home, now),
            claude_limits,
            claude_as_of,
            codex_limits: match &self.live[1] {
                l if l.is_empty() => self.codex.limits(now),
                l => l.clone(),
            },
            opencode_limits: self.live[2].clone(),
            updated: Some(now),
        }
    }
}

/// Una sesión que espera al usuario: terminó su turno («done») o pregunta algo («ask»).
#[derive(Debug, Clone, PartialEq)]
pub struct Waiting {
    pub id: String,
    pub agent: &'static str,
    pub name: String,
    pub pid: Option<u32>,
    pub ask: bool,
    pub since: f64,
}

/// (id, agente, estado, nombre, pid) de las sesiones vivas de Claude Code.
pub fn claude_sessions(root: &Path, proc: &Path) -> Vec<(String, &'static str, String, String, Option<u32>)> {
    let mut out = Vec::new();
    for e in fs::read_dir(root).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let d = load(&p);
        let Some(pid) = d.get("pid").and_then(Value::as_u64) else { continue };
        let Some(state) = d.get("status").and_then(Value::as_str).filter(|s| !s.is_empty()) else { continue };
        #[cfg(windows)]
        let alive = crate::platform::win::process::started(pid as u32).is_some();
        #[cfg(not(windows))]
        let alive = proc.join(pid.to_string()).exists();
        if !alive {
            continue;
        }
        let cwd = d.get("cwd").and_then(Value::as_str).unwrap_or("");
        let name = d
            .get("name")
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| cwd.rsplit(['/', '\\']).next().unwrap_or(""));
        out.push((format!("claude-{pid}"), "claude", state.into(), name.into(), Some(pid as u32)));
    }
    out
}

/// Último estado de las sesiones de Codex de las últimas 12 h (no registra permisos pendientes).
pub fn codex_sessions(root: &Path, now: f64) -> Vec<(String, &'static str, String, String, Option<u32>)> {
    let mut paths = Vec::new();
    jsonl_files(root, &mut paths);
    let mut out = Vec::new();
    for p in paths {
        if now - mtime(&p) > CODEX_RECENT {
            continue;
        }
        let Ok(mut f) = fs::File::open(&p) else { continue };
        let len = f.metadata().map_or(0, |m| m.len());
        let _ = f.seek(SeekFrom::Start(len.saturating_sub(256 << 10)));
        let mut buf = Vec::new();
        let _ = f.read_to_end(&mut buf);
        let text = String::from_utf8_lossy(&buf);
        let state = text.lines().rev().find_map(|l| {
            if !l.contains("\"task_") && !l.contains("\"turn_aborted\"") {
                return None;
            }
            let v: Value = serde_json::from_str(l).ok()?;
            match v.pointer("/payload/type")?.as_str()? {
                "task_started" => Some("busy"),
                "task_complete" | "turn_aborted" => Some("idle"),
                _ => None,
            }
        });
        if let Some(s) = state {
            out.push((format!("codex-{}", p.display()), "codex", s.into(), String::new(), None));
        }
    }
    out
}

/// Quién espera, a partir de los estados que se ven cada pocos segundos.
#[derive(Default)]
pub struct Wait {
    pub waiting: Vec<Waiting>,
    prev: HashMap<String, String>,
}

impl Wait {
    /// Aplica los estados de ahora; devuelve las esperas nuevas (para avisar).
    pub fn step(&mut self, cur: Vec<(String, &'static str, String, String, Option<u32>)>, now: f64) -> Vec<Waiting> {
        let mut new = Vec::new();
        for (id, agent, state, name, pid) in &cur {
            let old = self.prev.get(id).map(String::as_str);
            if Some(state.as_str()) == old {
                continue;
            }
            let ask = state == "waiting";
            let done = state == "idle" && old == Some("busy");
            if ask || done {
                self.waiting.retain(|w| &w.id != id);
                let w = Waiting { id: id.clone(), agent, name: name.clone(), pid: *pid, ask, since: now };
                new.push(w.clone());
                self.waiting.push(w);
            } else if state != "idle" || old == Some("waiting") {
                self.waiting.retain(|w| &w.id != id);
            }
        }
        self.prev = cur.iter().map(|c| (c.0.clone(), c.2.clone())).collect();
        self.waiting
            .retain(|w| cur.iter().any(|c| c.0 == w.id) && (w.ask || now - w.since < KEEP));
        new
    }

    /// El usuario fue a verlos: los turnos terminados se quitan; las preguntas siguen.
    pub fn seen(&mut self) {
        self.waiting.retain(|w| w.ask);
    }
}

/// «entrada 15 k · salida 286 k · caché 146,0 M · modelo».
pub fn usage_sub(u: &Usage) -> String {
    let mut parts = vec![
        format!("entrada {}", fmt_tokens(u.input)),
        format!("salida {}", fmt_tokens(u.output)),
        format!("caché {}", fmt_tokens(u.cache)),
    ];
    if u.cost > 0.0 {
        parts.push(format!("${:.2}", u.cost));
    }
    parts.extend(u.model.clone());
    parts.join(" · ")
}

fn window_name(minutes: i64) -> String {
    match minutes {
        0 => "saldo".into(),
        300 => "5 h".into(),
        1440 => "diaria".into(),
        10080 => "semanal".into(),
        43200 => "mensual".into(),
        m if m % 1440 == 0 => format!("{} día{}", m / 1440, if m == 1440 { "" } else { "s" }),
        m if m % 60 == 0 => format!("{} h", m / 60),
        m => format!("{m} min"),
    }
}

const MESES: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];

fn when(ts: f64, h24: bool) -> String {
    let d = DateTime::from_unix_local(ts as i64).ok();
    let (day, mon) = d.map_or((0, 1), |d| (d.day_of_month(), d.month()));
    format!("{day} {} {}", MESES[(mon - 1).clamp(0, 11) as usize], crate::fmt::hm(ts, h24))
}

/// (título, detalle, % que queda) de una cuota, como `quota_lines` de `pages/agents.py`.
pub fn quota_lines(l: &Limit, now: f64, h24: bool) -> (String, Option<String>, Option<f64>) {
    let (left, expired, per_day, days) = remaining(l, now);
    let name = l.name.clone().unwrap_or_else(|| window_name(l.window_minutes));
    if expired {
        let at = when(l.resets_at.unwrap_or(now), h24);
        return (format!("{name}: se reinició el {at}"), Some("Sin dato nuevo desde entonces".into()), None);
    }
    let mut title = format!("{name}: usado {:.0} %, queda {left:.0} %", 100.0 - left);
    if let Some(r) = l.resets_at {
        title.push_str(&format!(" · se reinicia el {}", when(r, h24)));
    }
    let sub = match (per_day, days) {
        (Some(p), Some(d)) if d > 1 => Some(format!("Para hoy ≈ {p:.0} % (lo que queda repartido en {d} días)")),
        (Some(p), _) => Some(format!("Para hoy ≈ {p:.0} % (último día)")),
        _ => l.detail.clone(),
    };
    (title, sub, Some(left))
}

pub fn ago_text(ts: f64, now: f64) -> String {
    let mins = ((now - ts) / 60.0).max(0.0) as i64;
    match mins {
        0..=59 => format!("hace {mins} min"),
        60..=1439 => format!("hace {} h", mins / 60),
        _ => {
            let d = mins / 1440;
            format!("hace {d} día{}", if d == 1 { "" } else { "s" })
        }
    }
}

#[cfg(test)]
mod focus_tests {
    use super::*;

    #[test]
    fn padres_y_script() {
        let d = std::env::temp_dir().join(format!("isla-proc-{}", std::process::id()));
        for (pid, stat) in [(50, "50 (claude) S 40 1"), (40, "40 (bash) S 30 1"), (30, "30 (konsole (x)) S 1 1")] {
            fs::create_dir_all(d.join(pid.to_string())).unwrap();
            fs::write(d.join(pid.to_string()).join("stat"), stat).unwrap();
        }
        assert_eq!(ancestors(&d, 50), vec![50, 40, 30]);
        let _ = fs::remove_dir_all(&d);
        let s = kwin_focus_script(&[50, 40]);
        let now = 1_800_000_000.0;
        let rows: Value = serde_json::json!([
            {"t": now * 1000.0, "i": 100, "o": 50, "c": 10, "cost": 0.5, "m": "glm"},
            {"t": (now - 3.0 * 86400.0) * 1000.0, "i": 1000, "o": 0, "c": 0, "cost": 1.0, "m": "viejo"},
            {"t": (now - 20.0 * 86400.0) * 1000.0, "i": 5, "o": null, "c": 0}
        ]);
        let u = opencode_usage(&rows, now);
        assert_eq!((u.tokens, u.week, u.month, u.model.as_deref()), (160, 1160, 1165, Some("glm")));
        assert_eq!(u.cost, 0.5);
        assert!(s.contains("const pids = [50, 40];") && s.contains("workspace.activeWindow = w"));
        let ses = vec![("/Windows/1".to_string(), 1, 11), ("/Windows/1".to_string(), 2, 40)];
        assert_eq!(konsole_pick(&[50, 40, 30], &ses), Some(("/Windows/1".into(), 2)));
        assert_eq!(konsole_pick(&[99], &ses), None);
    }
}
