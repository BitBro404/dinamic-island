"""Avisos: traduce los eventos de los servicios en lo que muestra la píldora (principio de responsabilidad única).

Cada servicio avisa con un callback (`deploy("start", d)`, `battery("low", 12)`…) y `EventRouter` decide
el texto, el icono, el color y la acción. No conoce GTK: solo llama a `core.show_event(**aviso)`, por eso se
prueba con un núcleo falso (tests/unit/test_events.py).
"""
import os
import time

from gi.repository import Gio

from .services.agentproc import AGENTS
from .services.downloads import fmt_size
from .services.fx import cop
from .services.pomodoro import Pomodoro
from .util.fmt import bat_icon, fmt_secs, hm
from .util.links import GITHUB_APP
from .util.proc import open_uri, play_sound
from .util.safety import open_web, safe_to_open


class EventRouter:
    """Traduce cada evento de un servicio (batería, despliegue, CI…) en un aviso de la píldora (una sola responsabilidad)."""
    def __init__(self, core, play=None):
        self.core = core
        self.show = core.show_event
        self.play = play or play_sound
        self._rain_warned = None      # última lluvia avisada («AAAA-MM-DD HH:MM»): no repetir

    def volume(self, v, muted):
        self.show(1.8, cat="user", kind="volume", value=v, muted=muted)

    def battery(self, kind, pct):
        if kind == "low":
            self.play("dialog-warning.oga", "bell.oga")
            self.show(12.0, cat="system", kind="card", icon="battery-caution-symbolic", app="Batería",
                      title=f"Batería baja · {pct:.0f} %",
                      body="Conecta el cargador para no perder tu trabajo.", action=None)
            return
        if kind == "full":
            self.play("complete.oga")
            target = self.core.charge_target()
            if target < 100:
                title = f"Batería al {target} % · tope de cuidado"
                body = (f"Se detuvo la carga en {target} % para cuidar la batería. "
                        "Si necesitas el 100 %, apaga «Cuidar batería».")
            else:
                title = "Carga completa · 100 %"
                body = "Ya puedes desconectar el cargador."
            self.show(10.0, cat="system", kind="card", icon="battery-full-charged-symbolic", app="Batería",
                      title=title, body=body, action=None)
            return
        txt, acc, ic = {
            "charging": ("Cargando", "green", bat_icon(pct, True)),
            "unplugged": ("Con batería", None, bat_icon(pct, False)),
            "low": ("Batería baja", "red", "battery-caution-symbolic"),
        }[kind]
        right = f"{pct:.0f}%"
        if kind == "charging" and self.core.charge_limit.enabled:
            right += f" · hasta {self.core.charge_limit.end}%"
        self.show(4.5, cat="system", kind="pill", icon=ic, accent=acc, text=txt, right=right, right_accent=acc)

    def weather(self):
        w = getattr(self.core, "weather", None)    # el primer aviso llega antes de que exista core.weather
        d = w and w.data
        soon = d and d.get("soon")
        if soon:
            key = time.strftime("%Y-%m-%d ") + soon["hour"]
            if key != self._rain_warned:
                self._rain_warned = key
                storm = soon["kind"] == "storm"
                self.show(4.0, kind="pill",
                          icon="weather-storm-symbolic" if storm else "weather-showers-symbolic",
                          accent="blue", text=f"{'Tormenta' if storm else 'Lluvia'} hacia las {soon['hour']}",
                          right=f"{soon['pop']}%", right_accent="blue")

    def privacy(self, kind, apps):
        who = ", ".join(apps)
        if kind == "cam":
            self.show(3.5, cat="system", kind="pill", icon="camera-web-symbolic", accent="green",
                      text=f"{who} está usando la cámara")
        else:
            self.show(3.5, cat="system", kind="pill", icon="audio-input-microphone-symbolic", accent="orange",
                      text=f"{who} está usando el micrófono")

    def git(self, kind, s):
        """Commits por sincronizar en los repos vigilados: por bajar (behind) o sin subir (ahead)."""
        if kind == "ahead":
            n = s["ahead"]
            self.core.alert(f"Git · {s['name']}", "go-up-symbolic",
                            f"{n} commit{'s' if n != 1 else ''} sin subir",
                            f"{s['branch']} → {s['upstream']} · haz push para sincronizar",
                            action=lambda: open_uri("file://" + s["path"]))
        else:
            n = s["behind"]
            self.core.dev.mark("behind", s["path"])
            self.core.alert(f"Git · {s['name']}", "emblem-synchronizing-symbolic",
                            f"{n} commit{'s' if n != 1 else ''} nuevo{'s' if n != 1 else ''} en {s['upstream']}",
                            "Haz pull para sincronizar", action=lambda: open_uri("file://" + s["path"]))

    def agent_quota(self, key, lim):
        """La sesión de un agente llegó al tope de aviso (una vez por ventana)."""
        name, ic, _exes = AGENTS[key]
        self.play("dialog-warning.oga", "bell.oga")
        reset = lim.get("resets_at")
        self.show(12.0, cat="agent", kind="card", icon=ic, accent="orange", app="Agentes",
                  title=f"{name} · {lim['used_percent']:.0f} % de la sesión usado",
                  body=f"Te queda {max(0, 100 - lim['used_percent']):.0f} %."
                       + (f" Se reinicia a las {hm(reset)}." if reset else ""), action=None)

    def agent_wait(self, w):
        """Un agente terminó su turno o espera una respuesta."""
        name, ic, _exes = AGENTS[w["agent"]]
        ask = w["why"] == "ask"
        if ask:
            self.play("message-new-instant.oga", "bell.oga")
        self.show(8.0 if ask else 4.0, cat="agent", kind="card", icon=ic, app=name, accent="orange" if ask else "green",
                  title="Te está esperando" if ask else "Terminó", body=w["name"], action=self.core.go_agent)

    def ci(self, slug, branch, it):
        """Terminó el CI de la rama actual de un proyecto."""
        bad = it["failed"] or {}
        where = f"{slug.split('/')[-1]} · {branch}"
        if it["state"] == "SUCCESS":
            self.show(4.0, cat="github", kind="pill", icon="emblem-ok-symbolic", accent="green", text=f"CI pasó · {where}")
            return
        self.play("dialog-warning.oga", "bell.oga")
        url = bad.get("url") or it["url"]
        self.core.alert("GitHub · CI", "dialog-error-symbolic", f"CI falló · {where}",
                        bad.get("check", "") + (f" · paso «{bad['step']}»" if bad.get("step") else ""),
                        action=lambda: self.core.open_github(url))

    def long_command(self, name, rc, secs):
        """Terminó una orden larga de la terminal."""
        self.play("complete.oga" if rc == 0 else "dialog-warning.oga", "bell.oga")
        self.show(6.0 if rc == 0 else 10.0, cat="user", kind="pill",
                  icon="emblem-ok-symbolic" if rc == 0 else "dialog-error-symbolic", accent="green" if rc == 0 else "red",
                  text=name if rc == 0 else f"{name} · falló ({rc})", right=fmt_secs(secs))

    def reminder(self, r, late=False):
        if not self.core.feature("reminders"):
            return
        self.play("alarm-clock-elapsed.oga", "complete.oga")
        hm_ = hm(r["at"])
        self.show(20.0, kind="card", icon="alarm-symbolic",
                  app=f"Recordatorio · pendiente desde las {hm_}" if late else f"Recordatorio · {hm_}",
                  title=r["text"], body="Clic para posponer 10 min",
                  action=lambda: (self.core.reminders.snooze(r, 10),
                                  self.show(2.0, kind="pill", icon="alarm-symbolic", accent="blue",
                                                  text="Pospuesto 10 min")))

    def fx_day(self):
        ch = self.core.fx.change()
        right = None if ch is None else f"{'▲' if ch > 0 else '▼'} {abs(ch):.1f}%".replace(".", ",")
        self.show(5.0, kind="pill", icon="money-symbolic", text=f"TRM hoy {cop(self.core.fx.trm)}",
                  right=right, right_accent=None if ch is None else "red" if ch > 0 else "green")

    def download(self, kind, d):
        if kind == "done":
            path = d["path"]
            # lo ejecutable o desconocido no se abre con un clic: se abre su carpeta (S6)
            target = path if safe_to_open(d["name"]) else os.path.dirname(path)
            self.show(7.0, kind="card", icon="folder-download-symbolic", app="Descarga terminada",
                      title=d["name"], body=f"{fmt_size(d['size'])} · clic para "
                                            f"{'abrir' if target == path else 'ver en la carpeta'}",
                      action=lambda: open_uri(Gio.File.new_for_path(target).get_uri()))
        elif kind == "cancelled":
            self.show(3.0, kind="pill", icon="folder-download-symbolic", text=f"Descarga cancelada · {d['name']}")

    def net(self, kind, name):
        if kind == "vpn_on":
            self.show(3.0, cat="system", kind="pill", icon="network-vpn-symbolic", accent="blue", text=f"VPN conectada · {name}")
        elif kind == "vpn_off":
            self.show(4.0, cat="system", kind="pill", icon="network-vpn-symbolic", accent="orange",
                      text=f"VPN desconectada · {name}")
        elif kind == "offline":
            self.show(6.0, cat="system", kind="pill", icon="network-offline-symbolic", accent="red", text="Sin Internet")
        else:
            self.show(3.0, cat="system", kind="pill", icon="network-transmit-receive-symbolic", accent="green",
                      text="Internet de vuelta")

    def sysmon(self, kind, name, value):
        if kind == "cpu":
            self.show(6.0, cat="system", kind="pill", icon="utilities-system-monitor-symbolic", accent="orange",
                      text=f"{name} usa mucha CPU", right=f"{value:.0f}%", right_accent="orange")
        elif kind == "ram":
            self.show(6.0, cat="system", kind="pill", icon="dialog-warning-symbolic", accent="red",
                      text="Queda poca memoria" + (f" · {name}" if name else ""),
                      right=f"{value:.0f}% libre", right_accent="red")
        else:
            self.show(6.0, cat="system", kind="pill", icon="dialog-warning-symbolic", accent="red",
                      text="La CPU está muy caliente", right=f"{value:.0f}°", right_accent="red")

    def memory(self, freed, apps, swap_full, used, top):
        """Resultado del alivio de memoria al 90 % (services/memrelief.py)."""
        big = "Lo que más ocupa: " + ", ".join(f"{n} {fmt_size(b)}" for n, b in top) + "."
        if freed >= 50 << 20:
            title = f"Memoria liberada · {fmt_size(freed)}"
            body = f"Pasó a swap lo que no usaban: {', '.join(apps)}. {big}"
        else:
            title = f"Memoria al {used:.0f} %"
            body = ("La swap está casi llena o no hay. " if swap_full else "No había apps en reposo que aliviar. ") + big
        self.show(10.0, cat="system", kind="card", icon="utilities-system-monitor-symbolic", app="Memoria",
                  title=title, body=body, action=None)

    def server(self, kind, s):
        where = f"{s['name']} · :{s['port']}" if s.get("port") else s["name"]
        if kind == "up":
            self.show(3.0, kind="pill", icon="network-server-symbolic", accent="green", text=f"Listo · {where}")
        elif kind == "stopped":
            self.show(2.5, kind="pill", icon="process-stop-symbolic", text=f"Detenido · {where}")
        elif kind == "restarting":
            self.show(3.0, kind="pill", icon="view-refresh-symbolic", accent="orange", text=f"Relanzando · {where}")
        elif kind == "failed":
            self.show(6.0, kind="pill", icon="dialog-error-symbolic", accent="red",
                      text=f"No se pudo relanzar · {where}")
        else:
            self.show(6.0, kind="pill", icon="dialog-error-symbolic", accent="red", text=f"Se cayó · {where}")

    def deploy(self, kind, d):
        where = f"{d['name']} · {d['env']}"
        if kind == "start":
            self.show(3.0, kind="pill", icon="emblem-synchronizing-symbolic", accent="orange",
                      text=f"Desplegando {where}")
        elif d["state"] == "SUCCESS":
            self.show(5.0, kind="pill", icon="emblem-ok-symbolic", accent="green", text=f"Desplegado · {where}")
        else:
            self.show(12.0, kind="card", icon="dialog-error-symbolic", app="Despliegue fallido",
                      title=where, body=d["commit"] or d["repo"], action=lambda: open_web(d["url"]))

    def github(self, kind, p):
        """Novedades de GitHub: cada una queda como alerta en la lista de notificaciones de la isla."""
        if kind == "inbox":
            self.core.alert(f"GitHub · {p['kind']}".rstrip(" ·"), GITHUB_APP, p["title"],
                            f"{p['repo']} · {p['reason']}".strip(" ·"),
                            action=lambda: self.core.open_github(p["url"]))
            return
        if kind == "inbox_summary":
            n, repos = p["count"], sorted({i["repo"] for i in p["items"]})
            more = f" y {len(repos) - 3} más" if len(repos) > 3 else ""
            self.core.alert("GitHub", GITHUB_APP, f"{n} novedad{'es' if n != 1 else ''} sin leer",
                            ", ".join(repos[:3]) + more,
                            action=lambda: self.core.open_github("https://github.com/notifications"))
            return
        ref = f"{p['repo']}#{p['num']}"
        go = lambda: self.core.open_github(p["url"])  # noqa: E731
        if kind == "new_pr":
            self.core.dev.mark("pr", p.get("id") or p["url"])
            self.core.alert("GitHub · PR nueva", GITHUB_APP, p["title"], f"{ref} · {p['author']}", action=go)
        elif kind == "review":
            self.core.dev.mark("pr", p.get("id") or p["url"])
            self.core.alert("GitHub · Revisión pedida", GITHUB_APP, p["title"], f"{ref} · {p['author']}", action=go)
        elif kind == "merged":
            self.core.alert("GitHub · PR fusionada", GITHUB_APP, p["title"], ref, action=go)
        elif kind == "ci" and not self.core.ci.told(p["repo"]):
            good = p["ci"] == "SUCCESS"
            self.core.alert("GitHub · CI", "emblem-ok-symbolic" if good else "dialog-error-symbolic",
                            f"CI {'pasó' if good else 'falló'} · {ref}", p.get("title", ""), action=go,
                            secs=5.0 if good else 10.0)
        elif kind == "decision":
            good = p["review"] == "APPROVED"
            self.core.alert("GitHub · Revisión", "emblem-ok-symbolic" if good else "document-edit-symbolic",
                            f"{'Aprobada' if good else 'Piden cambios'} · {ref}", p.get("title", ""), action=go)

    def bt_connect(self, name, connected, ic):
        self.show(4.0, cat="system", kind="pill", icon=ic, accent="blue" if connected else None,
                  text=name, right="Conectado" if connected else "Desconectado",
                  right_accent="blue" if connected else None)

    def drive(self, kind, name, vol):
        if kind == "usb":
            self.show(7.0, cat="system", kind="card", icon="media-removable-symbolic", app="Medio extraíble",
                      title=name, body="Haz clic para abrirlo", action=lambda: self.core.drives.open(vol))
        elif kind == "ejected":
            self.show(3.0, cat="system", kind="pill", icon="media-eject-symbolic", accent="green",
                      text=f"Ya puedes retirar {name}")
        else:
            self.show(3.5, cat="system", kind="pill", icon="dialog-warning-symbolic", accent="red", text=name)

    def pomo_end(self, prev, nxt):
        self.play("complete.oga", "alarm-clock-elapsed.oga")
        mins = self.core.pomo.conf[nxt]
        title = "¡Buen trabajo! Toca descansar" if prev == "work" else "¡Fin del descanso! A enfocarse"
        auto = self.core.pomo.running
        body = f"Siguiente: {Pomodoro.LABEL[nxt].lower()} de {mins} min" + \
            ("" if auto else " · haz clic para empezar")
        self.show(10.0, kind="card", icon="timer-symbolic", app="Pomodoro", title=title, body=body,
                  action=None if auto else self.core.pomo.start)
