"""Agentes de código: tokens gastados hoy por Claude Code, Codex y OpenCode, y la cuota de Codex.

Todo se lee de los archivos locales de cada herramienta (services/agents.py); nada sale del equipo.
"""
import time

from gi.repository import GLib, Gtk

from ..services.agents import fmt_tokens, remaining
from ..ui.gtk import button, clear, icon, label
from ..util.fmt import MESES, hm
from .base import Page
from .registry import feature, page

feature("agents", "Consumo de agentes",
        "Botón «Agentes» en DEV: tokens de hoy de Claude Code, Codex y OpenCode y la cuota de Codex")

REFRESH_S = 300      # con la página abierta se relee cada 5 min
TOOLS = (("claude", "Claude Code", "utilities-terminal-symbolic"), ("codex", "Codex", "utilities-terminal-symbolic"),
         ("opencode", "OpenCode", "utilities-terminal-symbolic"))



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

    «mensual: te queda 60 % · se reinicia el 28 dic 11:09» y «Para hoy ≈ 15 % (lo que queda entre 4 días)»."""
    r = remaining(lim, now_ts)
    name = window_name(lim.get("window_minutes"))
    if r["expired"]:
        return (f"{name}: se reinició el {_when(lim['resets_at'])}",
                "Sin dato nuevo desde entonces", None)
    title = f"{name}: te queda {r['left']:.0f} %"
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
        box.pack_start(label("HOY", "section"), False, False, 0)
        self.ag_list = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
        box.pack_start(self.ag_list, False, False, 0)
        box.pack_start(label("CUOTA", "section"), False, False, 0)
        self.ag_quota = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        box.pack_start(self.ag_quota, False, False, 0)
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
        clear(self.ag_list)
        shown = 0
        for key, name, ic in TOOLS:
            u = data.get(key)
            if u is None:
                continue
            shown += 1
            self.ag_list.pack_start(self._row(ic, f"{name} · {fmt_tokens(u['tokens'])} tokens",
                                              usage_sub(u) if u["tokens"] else "Sin uso hoy"),
                                    False, False, 0)
        if not shown:
            self._empty(self.ag_list, "Leyendo…" if not data else "No hay datos de Claude Code, Codex ni OpenCode")
        self.ag_list.show_all()

        clear(self.ag_quota)
        now_ts = time.time()
        quotas = []
        for lim_key, name, kinds in (("codex_limits", "Codex", ("primary", "secondary")),
                                     ("claude_limits", "Claude", ("five_hour", "seven_day")),
                                     ("opencode_limits", "OpenCode (OpenRouter)", ("daily", "credit"))):
            lims = data.get(lim_key) or {}
            quotas += [(name, lims[k]) for k in kinds if lims.get(k)]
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
        elif data.get("claude") is not None and not cl:
            self.ag_quota.pack_start(label("Claude: aún no hay cuota guardada; mírala con /usage en Claude Code",
                                           "dim small", lines=2), False, False, 0)
        if not quotas and not data.get("claude"):
            self._empty(self.ag_quota, "Sin datos de cuota")
        self.ag_quota.show_all()
        self.ag_foot.set_text(f"Actualizado {hm(a.updated.timestamp())} · cuota en vivo cada 30 min"
                              if a.updated else "")
