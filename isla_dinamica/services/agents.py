"""Consumo de los agentes de código (hoy, 7 y 30 días), leído de sus propios archivos locales (solo lectura).

- Claude Code: ~/.claude/projects/**/*.jsonl (mensajes «assistant» con `usage`; un mismo mensaje se
  repite en varias líneas, una por bloque: se cuenta una vez por `message.id`). La cuota del plan
  (5 h y semanal) es la última que Claude Code guardó en ~/.claude.json (`cachedUsageUtilization`):
  puede tener días; se avisa de su antigüedad.
- Codex: ~/.codex/sessions/AAAA/MM/DD/*.jsonl (eventos `token_count`: `last_token_usage` y
  `rate_limits`, que a veces viene vacío: se guarda el último con datos).
- OpenCode: ~/.local/share/opencode/opencode.db (SQLite; `session_message.data.tokens`).

La cuota también se pide en vivo a cada servicio (ver quota_live), cada 5 min con un agente en
marcha, cada 30 min si no, o al refrescar; si falla se usa la última conocida. Nada se escribe. Claude y Codex se leen de forma incremental (desde el último byte
leído de cada archivo modificado en 30 días), así refrescar cuesta poco aunque las carpetas pesen cientos de MB.
"""
import glob
import json
import os
import sqlite3
import threading
import time
from datetime import datetime, timedelta

from gi.repository import GLib

from . import agentproc, quota_live

CLAUDE_DIR = os.path.expanduser("~/.claude/projects")
CODEX_DIR = os.path.expanduser("~/.codex/sessions")
OPENCODE_DB = os.path.expanduser("~/.local/share/opencode/opencode.db")
CLAUDE_JSON = os.path.expanduser("~/.claude.json")
CLAUDE_WINDOWS = (("five_hour", 300), ("seven_day", 10080))
LIVE_EVERY = 1800      # segundos entre consultas de la cuota en vivo
LIVE_BUSY = 300        # lo mismo con un agente en marcha
SCAN_EVERY = 10        # segundos entre miradas a los procesos
WARN_AT = 80           # % usado de la sesión que dispara el aviso
SESSION_MAX = 1440     # minutos: una ventana más larga no es una «sesión»
LIMIT_FILES = 30       # sesiones de Codex que se miran, como mucho, buscando la última cuota


def _now():
    return datetime.now().astimezone()


def _midnight(now):
    return now.replace(hour=0, minute=0, second=0, microsecond=0).timestamp()


def _month_start(now):
    """Comienzo de los últimos 30 días, hoy incluido."""
    return _midnight(now - timedelta(days=29))


def _periods(days, now):
    """Tokens de los últimos 7 y 30 días a partir de {fecha: tokens}."""
    first = (now - timedelta(days=6)).date()
    return {"week": sum(n for d, n in days.items() if d >= first), "month": sum(days.values())}


def _ts(value):
    try:
        return datetime.fromisoformat(str(value).replace("Z", "+00:00")).timestamp()
    except ValueError:
        return None


def _empty():
    return {"tokens": 0, "input": 0, "output": 0, "cache": 0, "cost": 0.0, "model": None}


def fmt_tokens(n):
    """1250000 → «1,2 M»; 12300 → «12 k»; 950 → «950»."""
    if n < 1000:
        return str(int(n))
    if n < 1000000:
        return f"{round(n / 1000)} k"
    return f"{n / 1000000:.1f} M".replace(".", ",")


class _IncrementalJsonl:
    """Lee JSONL de forma incremental: cada vez solo lo que se añadió a los archivos modificados en 30 días."""
    PATTERN = "**/*.jsonl"
    NEEDLES = (b"",)            # solo se decodifican las líneas que contienen alguno de estos trozos
    BLOCK = 1 << 20

    def __init__(self, root, now=_now):
        self.root, self.now = root, now
        self._day = None
        self._reset(None)

    def _reset(self, day):
        self._day, self._files, self.usage, self.days = day, {}, _empty(), {}
        self._last_model_ts = float("-inf")

    def _scan(self):
        """Procesa lo nuevo. False si la carpeta no existe."""
        if not os.path.isdir(self.root):
            return False
        now = self.now()
        start = _midnight(now)
        if self._day != start:
            self._reset(start)
        since = _month_start(now)
        for path in glob.glob(os.path.join(self.root, self.PATTERN), recursive=True):
            try:
                st = os.stat(path)
            except OSError:
                continue
            if st.st_mtime < since:
                continue
            off = self._files.get(path, (0,))[0]
            if st.st_size < off:
                off = 0
            if st.st_size == off:
                continue
            try:
                self._files[path] = (self._read(path, off, start),)
            except OSError:
                continue
        return True

    def _read(self, path, off, start):
        """Procesa las líneas completas desde `off`; devuelve el byte donde seguir la próxima vez
        (una última línea a medio escribir se deja para entonces)."""
        pos, carry = off, b""
        with open(path, "rb") as f:
            f.seek(off)
            while True:
                block = f.read(self.BLOCK)
                if not block:
                    return pos
                block = carry + block
                end = block.rfind(b"\n")
                if end < 0:
                    carry = block
                    continue
                for line in block[:end].split(b"\n"):
                    if any(n in line for n in self.NEEDLES):
                        try:
                            self._line(json.loads(line), start)
                        except (ValueError, TypeError, AttributeError, KeyError):
                            continue
                pos += end + 1
                carry = block[end + 1:]

    def _model(self, model, ts):
        if model and ts >= self._last_model_ts:
            self.usage["model"], self._last_model_ts = model, ts

    def _add(self, ts, start, inp, out, cache):
        """Suma un mensaje a su día y, si es de hoy, al detalle de hoy."""
        day = datetime.fromtimestamp(ts).date()
        self.days[day] = self.days.get(day, 0) + inp + out + cache
        if ts >= start:
            for key, n in (("input", inp), ("output", out), ("cache", cache), ("tokens", inp + out + cache)):
                self.usage[key] += n

    def today(self):
        """Detalle de hoy más los tokens de 7 y 30 días («week», «month»); None sin carpeta."""
        return {**self.usage, **_periods(self.days, self.now())} if self._scan() else None


class ClaudeReader(_IncrementalJsonl):
    NEEDLES = (b'"assistant"',)

    def _reset(self, day):
        super()._reset(day)
        self._seen = set()

    def _line(self, d, start):
        if d.get("type") != "assistant":
            return
        msg = d.get("message") or {}
        ts = _ts(d.get("timestamp"))
        mid, u = msg.get("id"), msg.get("usage")
        if ts is None or ts < _month_start(self.now()) or not isinstance(u, dict) or mid in self._seen:
            return
        self._seen.add(mid)
        inp, out = int(u.get("input_tokens") or 0), int(u.get("output_tokens") or 0)
        cache = int(u.get("cache_creation_input_tokens") or 0) + int(u.get("cache_read_input_tokens") or 0)
        self._add(ts, start, inp, out, cache)
        if ts >= start:
            self._model(msg.get("model"), ts)


class CodexReader(_IncrementalJsonl):
    NEEDLES = (b'"token_count"', b'"model"')

    def _reset(self, day):
        super()._reset(day)
        if not hasattr(self, "_limits"):      # la cuota sobrevive al cambio de día
            self._limits, self._limits_ts, self._limits_scanned = None, float("-inf"), False

    def _keep_limits(self, rl, ts):
        if isinstance(rl, dict) and (rl.get("primary") or rl.get("secondary")) and ts >= self._limits_ts:
            self._limits, self._limits_ts = {"primary": rl.get("primary"), "secondary": rl.get("secondary")}, ts

    def _line(self, d, start):
        p = d.get("payload") or {}
        ts = _ts(d.get("timestamp"))
        if ts is None:
            return
        if isinstance(p.get("model"), str) and ts >= start:
            self._model(p["model"], ts)
        if p.get("type") != "token_count":
            return
        self._keep_limits(p.get("rate_limits"), ts)
        info = p.get("info") or {}
        u = info.get("last_token_usage")
        if ts < _month_start(self.now()) or not isinstance(u, dict):
            return
        cached = int(u.get("cached_input_tokens") or 0)
        inp = max(0, int(u.get("input_tokens") or 0) - cached)
        out = int(u.get("output_tokens") or 0)
        self._add(ts, start, inp, out, cached)

    def limits(self):
        """Última cuota conocida {"primary", "secondary"} (used_percent, window_minutes, resets_at) o None."""
        self._scan()
        if self._limits is None and not self._limits_scanned and os.path.isdir(self.root):
            self._limits_scanned = True
            paths = sorted(glob.glob(os.path.join(self.root, self.PATTERN), recursive=True),
                           key=lambda p: os.path.getmtime(p), reverse=True)[:LIMIT_FILES]
            for path in paths:
                try:
                    with open(path, "rb") as f:
                        for line in f:
                            if b'"rate_limits"' in line:
                                try:
                                    d = json.loads(line)
                                    self._keep_limits((d.get("payload") or {}).get("rate_limits"),
                                                      _ts(d.get("timestamp")) or 0)
                                except (ValueError, TypeError, AttributeError):
                                    continue
                except OSError:
                    continue
                if self._limits is not None:
                    break
        return self._limits


def opencode_today(path=OPENCODE_DB, now=_now):
    """Consumo de OpenCode (hoy, 7 y 30 días), o None si no hay base de datos."""
    if not os.path.exists(path):
        return None
    start_ms, days = int(_midnight(now()) * 1000), {}
    try:
        db = sqlite3.connect(f"file:{path}?mode=ro", uri=True, timeout=2)
    except sqlite3.Error:
        return None
    us = _empty()
    try:
        rows = db.execute(
            "select json_extract(data, '$.tokens.input'), json_extract(data, '$.tokens.output'), "
            "json_extract(data, '$.tokens.reasoning'), json_extract(data, '$.tokens.cache.read'), "
            "json_extract(data, '$.tokens.cache.write'), json_extract(data, '$.cost'), "
            "json_extract(data, '$.model.id'), time_created from session_message "
            "where type in ('assistant', 'compaction') and time_created >= ? order by time_created",
            (int(_month_start(now()) * 1000),)).fetchall()
    except sqlite3.Error:
        return None
    finally:
        db.close()
    for inp, out, reas, cr, cw, cost, model, created in rows:
        inp, out = int(inp or 0), int(out or 0) + int(reas or 0)
        cache = int(cr or 0) + int(cw or 0)
        day = datetime.fromtimestamp(created / 1000).date()
        days[day] = days.get(day, 0) + inp + out + cache
        if created < start_ms:
            continue
        us["input"] += inp
        us["output"] += out
        us["cache"] += cache
        us["tokens"] += inp + out + cache
        us["cost"] += float(cost or 0)
        if model:
            us["model"] = model
    return {**us, **_periods(days, now())}


def claude_limits(path=CLAUDE_JSON):
    """Última cuota guardada por Claude Code: {"five_hour"|"seven_day": {used_percent, window_minutes,
    resets_at}, "as_of": ts} o None si no hay."""
    try:
        with open(path, encoding="utf-8") as f:
            cached = json.load(f).get("cachedUsageUtilization") or {}
    except (OSError, ValueError, AttributeError):
        return None
    util = cached.get("utilization") or {}
    out = {}
    for key, minutes in CLAUDE_WINDOWS:
        w = util.get(key)
        if not isinstance(w, dict) or w.get("utilization") is None:
            continue
        pct = w.get("utilization_precise", w.get("utilization"))
        out[key] = {"used_percent": float(pct), "window_minutes": minutes, "resets_at": _ts(w.get("resets_at"))}
    if not out:
        return None
    fetched = cached.get("fetchedAtMs")
    out["as_of"] = fetched / 1000 if isinstance(fetched, (int, float)) else None
    return out


def remaining(lim, now_ts):
    """Lo que queda de una cuota: {"left", "expired", "per_day", "days"}.

    `expired`: la ventana ya se reinició después del dato (no se sabe el uso nuevo). `per_day`: si la
    ventana dura más de un día, lo que queda repartido en los días que faltan para el reinicio (hoy
    cuenta como uno)."""
    left = max(0.0, 100.0 - float(lim.get("used_percent") or 0))
    reset = lim.get("resets_at")
    if reset and reset <= now_ts:
        return {"left": 100.0, "expired": True, "per_day": None, "days": None}
    per_day = days = None
    if reset and (lim.get("window_minutes") or 0) > 1440:
        days = max(1, -(-int(reset - now_ts) // 86400))      # redondeo hacia arriba
        per_day = left / days
    return {"left": left, "expired": False, "per_day": per_day, "days": days}


def session_limit(limits, now_ts):
    """La ventana de sesión vigente (la más corta, de un día como mucho) de las cuotas de un agente, o None."""
    lims = [x for x in (limits or {}).values() if isinstance(x, dict) and 0 < (x.get("window_minutes") or 0) <= SESSION_MAX
            and not remaining(x, now_ts)["expired"]]
    return min(lims, key=lambda x: x["window_minutes"], default=None)


def due_warnings(data, warned, now_ts):
    """[(agente, ventana)] que acaban de llegar al WARN_AT %. `warned` (agente → reinicio de la ventana ya
    avisada) se actualiza: un aviso por ventana y se rearma al reiniciarse."""
    out = []
    for key in ("claude", "codex"):
        lim = session_limit(data.get(key + "_limits"), now_ts)
        if lim is None:
            continue
        reset = lim.get("resets_at") or 0
        if lim["used_percent"] < WARN_AT:
            if not reset:              # sin hora de reinicio, bajar del tope es la única señal de ventana nueva
                warned.pop(key, None)
        elif key not in warned or reset > warned[key] + 600:      # la hora puede bailar unos segundos
            warned[key] = reset
            out.append((key, lim))
    return out


class Agents:
    """Instantánea del consumo por herramienta y qué agentes están en marcha. `refresh()` lee en otro hilo y avisa con on_change."""

    def __init__(self, on_change, claude_dir=CLAUDE_DIR, codex_dir=CODEX_DIR, opencode_db=OPENCODE_DB,
                 now=_now, post=None, claude_json=CLAUDE_JSON, live=quota_live.fetch_all, clock=time.time,
                 on_warn=None, enabled=lambda: True, scan=agentproc.running):
        self.on_change = on_change
        self.post = post or (lambda f: GLib.idle_add(lambda: f() and False))
        self.claude, self.codex = ClaudeReader(claude_dir, now), CodexReader(codex_dir, now)
        self.opencode_db, self.now, self.claude_json = opencode_db, now, claude_json
        self.data, self.updated = {}, None
        self.live, self.clock, self._live, self._live_ts = live, clock, {}, None
        self._busy = threading.Lock()
        self.on_warn, self.enabled, self.scan, self.running = on_warn, enabled, scan, []
        self._warned = {}      # shortcut: se olvida al cerrar la isla; guardarlo si molesta el aviso repetido

    def start(self):
        """Mira los procesos cada SCAN_EVERY y el consumo cada LIVE_BUSY, aunque la página esté cerrada."""
        GLib.timeout_add_seconds(SCAN_EVERY, lambda: self.check_running() or True)
        GLib.timeout_add_seconds(LIVE_BUSY, lambda: self.refresh() or True)
        self.check_running()
        self.refresh()

    def check_running(self):
        now = self.scan() if self.enabled() else []
        if now != self.running:
            self.running = now
            self.on_change()

    def _fetch_live(self, online):
        every = LIVE_BUSY if {"claude", "codex", "opencode"} & set(self.running) else LIVE_EVERY
        if online or self._live_ts is None or self.clock() - self._live_ts >= every - 5:
            try:          # un fallo puntual no borra lo último que se supo
                self._live = {**self._live, **{k: v for k, v in (self.live() or {}).items() if v}}
            except Exception:
                pass
            self._live_ts = self.clock()
        return self._live

    def refresh_now(self, online=False):
        if not self._busy.acquire(blocking=False):
            return
        try:
            live = self._fetch_live(online)
            self.data = {"claude": self.claude.today(), "codex": self.codex.today(),
                         "codex_limits": live.get("codex_limits") or self.codex.limits(),
                         "claude_limits": live.get("claude_limits") or claude_limits(self.claude_json),
                         "opencode_limits": live.get("opencode_limits"),
                         "opencode": opencode_today(self.opencode_db, self.now)}
            self.updated = self.now()
        finally:
            self._busy.release()
        self.post(self._publish)

    def _publish(self):
        for key, lim in due_warnings(self.data, self._warned, self.clock()):
            if self.on_warn:
                self.on_warn(key, lim)
        self.on_change()

    def refresh(self, online=False):
        if not self.enabled():
            return
        threading.Thread(target=self.refresh_now, args=(online,), daemon=True).start()
