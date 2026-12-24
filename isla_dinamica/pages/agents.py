"""Agentes de código: cuáles están en marcha, tokens de hoy, 7 y 30 días, y la cuota de cada uno.

Los tokens se leen de los archivos locales de cada herramienta (services/agents.py); la cuota se pide a su
propio servicio con la sesión ya iniciada (services/quota_live.py).
"""
import time

from gi.repository import GLib, Gtk

from ..services.agentproc import AGENTS
from ..services.agents import fmt_tokens, remaining
from ..ui.gtk import button, clear, icon, label
from ..util.fmt import MESES, hm
from .base import Page
from .registry import feature, page

feature("agents", "Consumo de agentes",
        "Burbuja por agente en marcha (Claude, Codex, OpenCode, VS Code…), tokens, cuota y aviso al 80 % de la "
        "sesión de Claude o Codex")

REFRESH_S = 300      # con la página abierta se relee cada 5 min
TOOLS = (("claude", "Claude Code"), ("codex", "Codex"), ("opencode", "OpenCode"))
NO_QUOTA = {"claude": "inicia sesión con «claude» en una terminal",
            "codex": "inicia sesión con «codex»",
            "opencode": "su proveedor no informa la cuota (solo OpenRouter)"}


def usage_sub(u):
    """«entrada 15 k · salida 286 k · caché 146,0 M · modelo»."""
    parts = [f"entrada {fmt_tokens(u['input'])}", f"salida {fmt_tokens(u['output'])}",
             f"caché {fmt_tokens(u['cache'])}"]
    if u.get("cost"):
        parts.append(f"${u['cost']:.2f}")
    if u.get("model"):
        parts.append(u["model"])
    return " · ".join(parts)


def window_text(minutes):
    if not minutes:
        return ""
    if minutes % 1440 == 0:
        d = minutes // 1440
        return f"{d} día" + ("s" if d != 1 else "")
    if minutes % 60 == 0:
        return f"{minutes // 60} h"
    return f"{minutes} min"


WINDOW_NAMES = {0: "saldo", 300: "5 h", 1440: "diaria", 10080: "semanal", 43200: "mensual"}


def window_name(minutes):
    return WINDOW_NAMES.get(minutes) or window_text(minutes)


def _when(ts):
    t = time.localtime(ts)
    return f"{t.tm_mday} {MESES[t.tm_mon - 1][:3]} {hm(ts)}"


def quota_lines(lim, now_ts):
    """(título, detalle, % que queda o None) de una cuota.

    «mensual: usado 40 %, queda 60 % · se reinicia el 28 dic 11:09» y «Para hoy ≈ 15 % (lo que queda entre 4 días)»."""
    r = remaining(lim, now_ts)
    name = lim.get("name") or window_name(lim.get("window_minutes"))
    if r["expired"]:
        return (f"{name}: se reinició el {_when(lim['resets_at'])}",
                "Sin dato nuevo desde entonces", None)
    title = f"{name}: usado {100 - r['left']:.0f} %, queda {r['left']:.0f} %"
    if lim.get("resets_at"):
        title += f" · se reinicia el {_when(lim['resets_at'])}"
    sub = lim.get("detail")
    if r["per_day"] is not None:
        sub = f"Para hoy ≈ {r['per_day']:.0f} %" + (
            f" (lo que queda repartido en {r['days']} días)" if r["days"] > 1 else " (último día)")
    return title, sub, r["left"]


def ago_text(ts, now_ts):
    mins = max(0, int((now_ts - ts) // 60))
    if mins < 60:
        return f"hace {mins} min"
    if mins < 1440:
        return f"hace {mins // 60} h"
    d = mins // 1440
    return f"hace {d} día" + ("s" if d != 1 else "")


class AgentsPage(Page):
    """Consumo de los agentes de código de hoy."""
    PAGES = {
        "agents": page("_build_agents", "_fill_agents", ("agents",), "_open_agents"),
    }

    def _build_agents(self):
        box = self._page("Agentes", button("ctrl", icon("view-refresh-symbolic"), self._ag_refresh,
                                           "Refrescar consumo"))
        self.ag_run = label("", "small", lines=2)
        box.pack_start(self.ag_run, False, False, 0)
        body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        body.pack_start(label("CONSUMO", "section"), False, False, 0)
        self.ag_list = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
        body.pack_start(self.ag_list, False, False, 0)
        body.pack_start(label("CUOTA", "section"), False, False, 0)
        self.ag_quota = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        body.pack_start(self.ag_quota, False, False, 0)
        box.pack_start(self._scroller(body, 420), False, False, 0)
        self.ag_foot = label("", "dim small", lines=2)
        box.pack_start(self.ag_foot, False, False, 0)
        self._ag_timer = None
        return box

    def _open_agents(self):
        self.core.agents.refresh()
        if self._ag_timer is None:
            self._ag_timer = GLib.timeout_add_seconds(REFRESH_S, self._ag_tick)

    def _ag_refresh(self):
        """Botón refrescar: vuelve a leer los archivos y pide ya la cuota en vivo a cada servicio."""
        self.ag_foot.set_text("Pidiendo la cuota…")
        self.core.agents.refresh(online=True)

    def _ag_tick(self):
        if self.host.page != "agents" or not self.host.hover:
            self._ag_timer = None
            return False
        self.core.agents.refresh()
        return True

    def _fill_agents(self):
        a = self.core.agents
        data = a.data
        self.ag_run.set_text("En marcha: " + ", ".join(AGENTS[k][0] for k in a.running) if a.running
                             else "Ningún agente en marcha")
        clear(self.ag_list)
        shown = 0
        for key, name in TOOLS:
            u = data.get(key)
            if u is None:
                continue
            shown += 1
            self.ag_list.pack_start(self._row(AGENTS[key][1], f"{name} · hoy {fmt_tokens(u['tokens'])} · 7 días "
                                              f"{fmt_tokens(u['week'])} · 30 días {fmt_tokens(u['month'])}",
                                              usage_sub(u) if u["tokens"] else "Sin uso hoy"),
                                    False, False, 0)
        if not shown:
            self._empty(self.ag_list, "Leyendo…" if not data else "No hay datos de Claude Code, Codex ni OpenCode")
        self.ag_list.show_all()

        clear(self.ag_quota)
        now_ts = time.time()
        quotas, missing = [], []
        for key, name in TOOLS:
            lims = [x for x in (data.get(key + "_limits") or {}).values() if isinstance(x, dict)]
            quotas += [(name, x) for x in lims]
            if not lims and (key in a.running or data.get(key) is not None):
                missing.append(f"{name}: sin dato; {NO_QUOTA[key]}")
        for name, lim in quotas:
            title, sub, left = quota_lines(lim, now_ts)
            row = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=3)
            row.pack_start(label(f"{name} · {title}", "small", lines=2), False, False, 0)
            if left is not None:
                bar = Gtk.LevelBar(min_value=0, max_value=100, value=left)
                bar.add_offset_value("low", 10)
                bar.add_offset_value("high", 30)
                bar.add_offset_value("full", 100)
                row.pack_start(bar, False, False, 0)
            if sub:
                row.pack_start(label(sub, "dim small"), False, False, 0)
            self.ag_quota.pack_start(row, False, False, 0)
        cl = data.get("claude_limits")
        if cl and cl.get("as_of") and now_ts - cl["as_of"] > 3600:
            self.ag_quota.pack_start(label(f"Cuota de Claude leída {ago_text(cl['as_of'], now_ts)}: su sesión caducó; abre Claude Code para renovarla",
                                           "dim small", lines=2),
                                     False, False, 0)
        for text in missing:
            self.ag_quota.pack_start(label(text, "dim small", lines=2), False, False, 0)
        if not quotas and not missing:
            self._empty(self.ag_quota, "Sin datos de cuota")
        self.ag_quota.show_all()
        self.ag_foot.set_text(f"Actualizado {hm(a.updated.timestamp())} · cuota cada 5 min con un agente en marcha, cada 30 si no"
                              if a.updated else "")
