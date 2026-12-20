"""Agentes que te esperan: un turno que terminó o una pregunta/permiso pendiente (solo lectura).

- Claude Code publica el estado de cada sesión en ~/.claude/sessions/<pid>.json (`status`: busy, idle, waiting).
- Codex: el último evento de sus sesiones en ~/.codex/sessions (`task_started` / `task_complete`). No registra
  los permisos pendientes, así que de Codex solo se sabe cuándo termina.
"""
import glob
import json
import os
import time

from gi.repository import GLib

from .agents import CODEX_DIR

CLAUDE_SESSIONS = os.path.expanduser("~/.claude/sessions")
EVERY = 3
KEEP = 600          # un turno terminado deja de mostrarse a los 10 min; una pregunta, al responderla
CODEX_RECENT = 12 * 3600
CODEX_STATES = {"task_started": "busy", "task_complete": "idle", "turn_aborted": "idle"}


def claude_sessions(root=CLAUDE_SESSIONS, proc="/proc"):
    """{id: {"agent", "state", "name", "pid"}} de las sesiones vivas de Claude Code."""
    out = {}
    for path in glob.glob(os.path.join(root, "*.json")):
        try:
            with open(path, encoding="utf-8") as f:
                d = json.load(f)
            pid = int(d["pid"])
        except (OSError, ValueError, KeyError, TypeError):
            continue
        if d.get("status") and os.path.exists(f"{proc}/{pid}"):
            out[f"claude-{pid}"] = {"agent": "claude", "state": d["status"], "pid": pid,
                                    "name": d.get("name") or os.path.basename(d.get("cwd") or "")}
    return out


def codex_sessions(root=CODEX_DIR, now=time.time):
    out = {}
    for path in glob.glob(os.path.join(root, "**", "*.jsonl"), recursive=True):
        try:
            if now() - os.path.getmtime(path) > CODEX_RECENT:
                continue
            with open(path, "rb") as f:
                f.seek(max(0, os.path.getsize(path) - (256 << 10)))
                lines = f.read().split(b"\n")
        except OSError:
            continue
        for line in reversed(lines):
            if b'"task_' not in line and b'"turn_aborted"' not in line:
                continue
            try:
                state = CODEX_STATES.get((json.loads(line).get("payload") or {}).get("type"))
            except (ValueError, AttributeError):
                continue
            if state:
                out["codex-" + path] = {"agent": "codex", "state": state, "pid": None, "name": ""}
                break
    return out


class AgentWait:
    """`waiting`: {id: sesión + "why" ("done" | "ask")} de lo que espera al usuario."""

    def __init__(self, on_change, on_event, enabled=lambda: True, codex_on=lambda: False, claude=claude_sessions,
                 codex=codex_sessions, clock=time.monotonic):
        self.on_change, self.on_event, self.enabled, self.codex_on = on_change, on_event, enabled, codex_on
        self.claude, self.codex, self.clock = claude, codex, clock
        self.waiting, self._prev = {}, {}

    def start(self):
        GLib.timeout_add_seconds(EVERY, lambda: self.step() or True)
        return self

    def step(self):
        now = self.clock()
        cur = {}
        if self.enabled():
            cur = {**self.claude(), **(self.codex() if self.codex_on() else {})}
        before = dict(self.waiting)
        for sid, s in cur.items():
            old = self._prev.get(sid)
            if s["state"] == old:
                continue
            why = "ask" if s["state"] == "waiting" else "done" if s["state"] == "idle" and old == "busy" else None
            if why:
                self.waiting[sid] = {**s, "why": why, "since": now}
                self.on_event(self.waiting[sid])
            elif s["state"] != "idle" or old == "waiting":
                self.waiting.pop(sid, None)
        self._prev = {sid: s["state"] for sid, s in cur.items()}
        self.waiting = {sid: w for sid, w in self.waiting.items()
                        if sid in cur and (w["why"] == "ask" or now - w["since"] < KEEP)}
        if self.waiting != before:
            self.on_change()

    def seen(self):
        """El usuario fue a verlos: los turnos terminados se quitan; las preguntas siguen hasta responderlas."""
        self.waiting = {sid: w for sid, w in self.waiting.items() if w["why"] == "ask"}
        self.on_change()
