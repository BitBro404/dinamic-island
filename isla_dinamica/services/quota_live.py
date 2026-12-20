"""Cuota en vivo de cada agente, pedida a su propio servicio con la sesión que ya tiene iniciada.

- Claude Code: GET api.anthropic.com/api/oauth/usage con el token de ~/.claude/.credentials.json
  (ventanas de 5 h y semanal). Si el token caducó se ejecuta `claude -p /usage` (orden local, no gasta
  mensajes), que renueva la sesión en ese archivo, y se reintenta; si no, se usa la cuota guardada.
- Codex: GET chatgpt.com/backend-api/wham/usage con el token de ~/.codex/auth.json.
- OpenCode con OpenRouter: GET openrouter.ai/api/v1/key con OPENROUTER_API_KEY (del entorno o de
  ~/.bashrc): peticiones diarias a modelos gratis y saldo de la clave.

Las direcciones de Claude y Codex no están documentadas: cualquier fallo devuelve None. Cada token solo
va a su propio servicio; nada se guarda.
"""
import glob
import json
import os
import re
import shutil
import subprocess
import time
import urllib.request

CLAUDE_CRED = os.path.expanduser("~/.claude/.credentials.json")
CODEX_AUTH = os.path.expanduser("~/.codex/auth.json")
BASHRC = os.path.expanduser("~/.bashrc")
TIMEOUT = 8
UA = "isla-dinamica"


def _load(path):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return None


def _get(url, headers):
    try:
        req = urllib.request.Request(url, headers={"User-Agent": UA, **headers})
        with urllib.request.urlopen(req, timeout=TIMEOUT) as r:
            return json.load(r)
    except Exception:          # sin red, token caducado, respuesta rara…: sin dato
        return None


def _iso_ts(value):
    try:
        from datetime import datetime
        return datetime.fromisoformat(str(value).replace("Z", "+00:00")).timestamp()
    except ValueError:
        return None


def parse_claude(body, now_ts):
    """Respuesta de /api/oauth/usage → {"five_hour"|"seven_day"|"seven_day_<modelo>": lim, "as_of"} o None."""
    if not isinstance(body, dict):
        return None
    out = {}
    for key, minutes in (("five_hour", 300), ("seven_day", 10080), ("seven_day_opus", 10080),
                         ("seven_day_sonnet", 10080)):
        w = body.get(key)
        if isinstance(w, dict) and w.get("utilization") is not None:
            out[key] = {"used_percent": float(w.get("utilization_precise", w["utilization"])),
                        "window_minutes": minutes, "resets_at": _iso_ts(w.get("resets_at"))}
            if key not in ("five_hour", "seven_day"):
                out[key]["name"] = "semanal " + key.removeprefix("seven_day_").capitalize()
    return dict(out, as_of=now_ts) if out else None


def parse_codex(body, now_ts):
    """Respuesta de /wham/usage → {"primary"|"secondary": lim} o None."""
    rl = body.get("rate_limit") if isinstance(body, dict) else None
    if not isinstance(rl, dict):
        return None
    out = {}
    for key in ("primary", "secondary"):
        w = rl.get(key + "_window")
        if isinstance(w, dict) and w.get("used_percent") is not None:
            out[key] = {"used_percent": float(w["used_percent"]),
                        "window_minutes": int(w.get("limit_window_seconds") or 0) // 60,
                        "resets_at": w.get("reset_at")}
    return out or None


def _next_utc_midnight(now_ts):
    return (int(now_ts) // 86400 + 1) * 86400


def parse_openrouter(body, now_ts):
    """Respuesta de /api/v1/key → {"daily": lim de peticiones gratis, "credit": lim de saldo} o None."""
    d = body.get("data") if isinstance(body, dict) else None
    if not isinstance(d, dict):
        return None
    out = {}
    free = d.get("free_model_daily_requests")
    if isinstance(free, dict) and free.get("limit"):
        out["daily"] = {"used_percent": 100.0 * float(free.get("used") or 0) / float(free["limit"]),
                        "window_minutes": 1440, "resets_at": _next_utc_midnight(now_ts),
                        "detail": f"{free.get('used') or 0} de {free['limit']} peticiones gratis"}
    if d.get("limit"):
        used = float(d.get("usage") or 0)
        out["credit"] = {"used_percent": 100.0 * used / float(d["limit"]), "window_minutes": 0,
                         "resets_at": None, "detail": f"saldo: {used:.2f} de {float(d['limit']):.0f} US$ usados"}
    return out or None


def claude_bin():
    found = shutil.which("claude")
    return found or next(iter(sorted(glob.glob(os.path.expanduser("~/.nvm/versions/node/*/bin/claude")),
                                     reverse=True)), None)


def renew_claude():
    """`claude -p /usage`: Claude Code renueva su token (y su caché de cuota). True si se ejecutó."""
    exe = claude_bin()
    if not exe:
        return False
    try:
        subprocess.run([exe, "-p", "/usage"], cwd=os.path.expanduser("~"), stdin=subprocess.DEVNULL,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=60, check=False)
    except (OSError, subprocess.SubprocessError):
        return False
    return True


def _claude_token(cred, now):
    o = (_load(cred) or {}).get("claudeAiOauth") or {}
    tok, exp = o.get("accessToken"), o.get("expiresAt")
    return None if not tok or (isinstance(exp, (int, float)) and exp / 1000 <= now()) else tok


def claude(cred=CLAUDE_CRED, now=time.time, renew=renew_claude):
    if not (_load(cred) or {}).get("claudeAiOauth"):
        return None                   # sin sesión iniciada en la terminal no hay nada que renovar
    tok = _claude_token(cred, now)
    if tok is None and renew():
        tok = _claude_token(cred, now)
    if tok is None:
        return None
    return parse_claude(_get("https://api.anthropic.com/api/oauth/usage",
                             {"Authorization": f"Bearer {tok}", "anthropic-beta": "oauth-2025-04-20"}), now())



def codex(auth=CODEX_AUTH, now=time.time):
    t = (_load(auth) or {}).get("tokens") or {}
    if not t.get("access_token"):
        return None
    h = {"Authorization": f"Bearer {t['access_token']}"}
    if t.get("account_id"):
        h["ChatGPT-Account-Id"] = t["account_id"]
    return parse_codex(_get("https://chatgpt.com/backend-api/wham/usage", h), now())


def openrouter_key(bashrc=BASHRC):
    key = os.environ.get("OPENROUTER_API_KEY")
    if key:
        return key
    try:
        with open(bashrc, encoding="utf-8") as f:
            m = re.search(r"^\s*export\s+OPENROUTER_API_KEY=[\"']?([^\"'\s]+)", f.read(), re.M)
    except OSError:
        return None
    return m.group(1) if m else None


def openrouter(bashrc=BASHRC, now=time.time):
    key = openrouter_key(bashrc)
    if not key:
        return None
    return parse_openrouter(_get("https://openrouter.ai/api/v1/key", {"Authorization": f"Bearer {key}"}), now())


def fetch_all():
    return {"claude_limits": claude(), "codex_limits": codex(), "opencode_limits": openrouter()}
