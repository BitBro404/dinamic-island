"""Estado compartido por las islas de todas las pantallas."""
import os
import time

from gi.repository import GLib, Gdk, GdkPixbuf, Gio, Gtk

from .config import Config, FEATURE_DEFAULTS, STYLES
from .platform.focus import focus_process
from .platform.session import Session
from .services.agents import Agents
from .services.agentwait import AgentWait
from .services.audio import AudioWatch
from .services.ci import CI
from .services.clipboard import Clipboard
from .services.deploys import Deploys
from .services.downloads import Downloads
from .services.fx import Fx
from .services.ghaccounts import Accounts
from .services.github import GitHub
from .services.gitwatch import GitWatch
from .services.longcmd import LongCommand, install as install_long_command
from .services.lockguard import LockGuard, watch_session_lock
from .services.memrelief import MemRelief
from .services.media import Media, Volume
from .services.microsoft import clean_body, ms_kind
from .services.netmon import NetMon
from .services.network import Bluetooth, Radios, Wifi
from .services.notifications import Notifications
from .services.pomodoro import Pomodoro
from .services.power import Battery, ChargeLimit, Power
from .services.presence import Presence
from .services.privacy import Privacy
from .services.recorder import Recorder
from .services.reminders import Reminders
from .services.devnews import DevNews
from .services.servers import Servers
from .services.sysmon import SysMon
from .services.system import Drives, Modes
from .services.weather import Weather
from .ui.skins import css_for, skin_for
from .ui.tab import notif_cat
from .ui.widgets.weather_icon import WeatherIcon
from .util.fmt import CLOCK
from .util.links import GITHUB_APP, OUTLOOK_URL, TEAMS_APP
from .util.proc import dbg, launch_desktop, open_uri, play_sound
from .util.safety import desktop_matches_app, notif_debug_line, open_web
from .window import IslandWindow
from .events import EventRouter
from .capture import Capture


# ───────────────────────────── núcleo compartido ─────────────────────────────
class Core:
    """Estado y servicios compartidos por las islas de todas las pantallas."""

    def __init__(self, app, desktop=None, window_backend="layer-shell"):
        self.app = app
        self.desktop = desktop                 # platform.desktop.Desktop (familia y sesión)
        self.window_backend = window_backend   # cómo se colocan las ventanas (ui/placement.py)
        self.windows = {}
        self.ver = {}
        self.media = None
        self.event = None
        self.timer_end, self.timer_total, self.alert_until = None, 0, None
        self.notifs = []
        self.unread = 0
        self._art_url, self._art_cache, self.art = None, {}, None

        self.events = EventRouter(self)       # traduce los eventos de los servicios en avisos
        bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        sysbus = Gio.bus_get_sync(Gio.BusType.SYSTEM, None)
        self.mpris = Media(bus)
        self.volume = Volume(self.events.volume)
        self.charge_limit = ChargeLimit(sysbus, lambda: self.changed("modes"))
        self.battery = Battery(self.events.battery, self.charge_target)
        self.notif = Notifications(bus, self._on_notify, lambda: self.changed("modes"))
        self.clip = Clipboard(lambda: self.changed("clip"), desktop=desktop)
        self.bt = Bluetooth(sysbus, lambda: self.changed("bt"), self.events.bt_connect)
        self.wifi = Wifi(sysbus, lambda: self.changed("wifi"))
        self.radios = Radios(lambda: self.changed("modes"))
        self.session = Session(bus, lambda: self.changed("modes"), desktop=desktop)
        self.modes = Modes(sysbus, bus, lambda: self.changed("modes"), desktop=desktop, session=self.session)
        self.drives = Drives(lambda: self.changed("usb"), self.events.drive)
        self.power = Power(sysbus, bus, desktop, session=self.session)
        self.config = Config()
        self.feature("clock24")
        self.skin, self._css = None, Gtk.CssProvider()
        Gtk.StyleContext.add_provider_for_screen(Gdk.Screen.get_default(), self._css,
                                                 Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
        self.apply_style()
        self.weather = Weather(self.config, self._on_weather)
        self.pomo = Pomodoro(self.config, self.events.pomo_end, lambda: self.changed("pomo"))
        self.ms_unread = {"teams": 0, "outlook": 0}
        self.dev = DevNews(lambda: self.changed("dev"))   # punto azul: commits por bajar y PR nuevas sin ver
        self.gh_accounts = Accounts(self.config, lambda: self.changed("github"))
        self._github = {}          # cuenta → su servicio GitHub (estado independiente por cuenta)
        self.git = GitWatch(self.config, self._git_changed, self.events.git, lambda: self.feature("git"),
                            token_for=self._git_token, account=lambda: self.gh_accounts.current)
        self.capture = Capture(self)
        self.recorder = Recorder(lambda: self.changed("rec"), self.capture.recording_done, desktop=desktop)
        self.reminders = Reminders(lambda: self.changed("reminders"), self.events.reminder)
        self._rm_minute = None
        self.fx = Fx(lambda: self.changed("fx"), self.events.fx_day, lambda: self.feature("fx"))
        self.audio = AudioWatch(lambda: self.changed("audio"), lambda: self.feature("audio"))
        self.privacy = Privacy(lambda: self.changed("privacy"), self.events.privacy, lambda: self.feature("privacy"))
        self.presence = Presence(self.config, lambda: self.changed("presence"), lambda: self.changed("presence"),
                                 lambda: self.feature("presence"),
                                 in_call=lambda: bool(self.feature("audio") and self.audio.call),
                                 desktop=desktop, bus=bus)
        self.downloads = Downloads(lambda: self.changed("downloads"), self.events.download,
                                   lambda: self.feature("downloads"))
        self.netmon = NetMon(lambda: self.changed("netmon"), self.events.net, lambda: self.feature("netmon"))
        self.agents = Agents(lambda: self.changed("agents"), on_warn=self.events.agent_quota,
                             enabled=lambda: self.feature("agents"))
        self.agents.start()
        self.agent_wait = AgentWait(lambda: self.changed("agents"), self.events.agent_wait,
                                    lambda: self.feature("agent_wait"), lambda: "codex" in self.agents.running).start()
        self.ci = CI(lambda: self.changed("ci"), self.events.ci, lambda: self.feature("ci"),
                     repos=lambda: self.git.repos, env=lambda: self.gh_accounts.env())
        self.long_command = LongCommand(self.events.long_command)
        self.long_command.set_active(self.feature("long_cmd"))
        self.memrelief = MemRelief(self.events.memory, lambda: self.feature("mem_relief")).start()
        self.sysmon = SysMon(lambda: self.changed("sysmon"), self.events.sysmon, lambda: self.feature("sysmon"))
        self.servers = Servers(lambda: self.changed("servers"), self.events.server, lambda: self.feature("servers"),
                               recent=lambda: self.config.data["servers_recent"],
                               save_recent=self._save_servers_recent)
        self.deploys = Deploys(lambda: self.changed("deploys"), self.events.deploy, lambda: self.feature("deploys"),
                               env=lambda: self.gh_accounts.env())
        self.github                # crea el servicio de la cuenta elegida

        # bienvenida al despertar / desbloquear
        sysbus.signal_subscribe("org.freedesktop.login1", "org.freedesktop.login1.Manager", "PrepareForSleep",
                                "/org/freedesktop/login1", None, Gio.DBusSignalFlags.NONE, self._on_sleep)
        # sesión bloqueada → isla oculta y portapapeles vacío; al desbloquear vuelve con un saludo
        self.lock = LockGuard(self._set_visible, self.clip.clear)
        watch_session_lock(sysbus, self.lock, on_unlock=lambda: self.welcome(True))

        display = Gdk.Display.get_default()
        display.connect("monitor-added", lambda d, m: self._add_window(m))
        display.connect("monitor-removed", self._remove_window)
        for i in range(display.get_n_monitors()):
            self._add_window(display.get_monitor(i))

        self.tick()
        GLib.timeout_add(1000, self.tick)
        if os.environ.get("ISLA_NO_WELCOME") != "1":
            GLib.timeout_add(900, self.welcome)

    # ── ventanas por pantalla ──
    def _add_window(self, monitor):
        if monitor not in self.windows:
            self.windows[monitor] = IslandWindow(self, monitor)
            if self.lock.locked:                    # pantalla conectada con la sesión bloqueada
                self.windows[monitor].hide()

    def _remove_window(self, _d, monitor):
        w = self.windows.pop(monitor, None)
        if w:
            w.destroy()

    @property
    def dock(self):
        return self.config.data["dock"]

    def set_dock(self, edge, pos):
        self.config.data["dock"] = {"edge": edge, "pos": min(1.0, max(0.0, pos))}
        try:
            self.config.save()
        except OSError:
            pass
        for w in list(self.windows.values()):
            w.dock_changed()

    # ── apariencia (página «Más») ──
    def set_style(self, key):
        if key not in STYLES:
            return
        self.config.data["style"] = key
        try:
            self.config.save()
        except OSError:
            pass
        self.apply_style()
        self.changed("features")

    def apply_style(self):
        """Carga los colores del estilo elegido; «D» cambia con el modo claro u oscuro del sistema."""
        skin = skin_for(self.config.data["style"], self.modes.dark)
        if skin is self.skin:
            return
        self.skin = skin
        self._css.load_from_data(css_for(skin))
        WeatherIcon.paper = skin.light
        for w in self.windows.values():
            w.queue_draw()

    # ── funciones activables (página «Más») ──
    def feature(self, name):
        on = self.config.data["features"].get(name, FEATURE_DEFAULTS.get(name, True))
        if name == "clock24":
            CLOCK["h24"] = on
        return on

    def _save_servers_recent(self, recent):
        self.config.data["servers_recent"] = list(recent)
        try:
            self.config.save()
        except OSError:
            pass
        self.changed("servers")

    def set_feature(self, name, on):
        self.config.data["features"][name] = bool(on)
        self.feature(name)
        try:
            self.config.save()
        except OSError:
            pass
        if on and name == "weather":
            self.weather.refresh()
        elif on and name == "github":
            self.github.refresh()
        elif on and name == "deploys":
            self.deploys.refresh()
        elif on and name in ("git", "fx"):
            getattr(self, name).refresh()
        elif name == "ci":
            self.ci.refresh()
        elif name == "long_cmd":
            try:
                install_long_command(on)
                self.long_command.set_active(on)
            except OSError:
                self.show_event(5.0, kind="pill", icon="dialog-error-symbolic", accent="red",
                                text="No se pudo cambiar ~/.bashrc")
        elif name == "agents":
            self.agents.check_running()
            self.agents.refresh()
        self.changed("features")

    # ── GitHub por cuenta ──
    @property
    def github(self):
        """Servicio GitHub de la cuenta elegida; cada cuenta guarda sus propias PR, bandeja y avisos."""
        login = self.gh_accounts.current
        if login not in self._github:
            # se registra ANTES de la primera consulta: esa consulta redibuja la ventana, que vuelve a pedir
            # core.github; si aún no estuviera guardado se crearía otro sin fin (RecursionError)
            gh = self._github[login] = GitHub(
                lambda: self.changed("github"),
                lambda kind, p, login=login: login == self.gh_accounts.current and self.events.github(kind, p),
                lambda login=login: self.feature("github") and login == self.gh_accounts.current,
                login=login, env=lambda login=login: self.gh_accounts.env(login), repos=lambda: self.git.repos,
                start=False)
            gh.refresh()
        return self._github[login]

    def switch_github_account(self, login, done=lambda ok, msg: None):
        """Cambia la cuenta de GitHub de la isla (pide la contraseña del usuario)."""
        def fin(ok, msg):
            if ok:
                self.github.refresh()
                self.deploys.reset()
                self.git.refresh(fetch=True)
            done(ok, msg)
        self.gh_accounts.switch(login, fin)

    def _git_token(self, s):
        """Token de la cuenta elegida para los repos suyos; los demás usan las credenciales de git de siempre."""
        slug = s.get("slug")
        gh = self._github.get(self.gh_accounts.current)
        if slug and gh and gh.access.get(slug):
            return self.gh_accounts.token()
        return None

    def _git_changed(self):
        gh = self._github.get(self.gh_accounts.current)
        if gh and self.feature("github") and gh.unchecked():     # repos nuevos: ¿son de esta cuenta?
            if gh.loading:
                gh.recheck = True
            else:
                gh.refresh()
        self.dev.still_behind({s["path"] for s in self.git.repos if s.get("behind")})
        self.changed("git")

    def changed(self, kind=None):
        if kind:
            self.ver[kind] = self.ver.get(kind, 0) + 1
        if kind == "modes":
            self.apply_style()
        self.refresh()

    def refresh(self):
        for w in list(self.windows.values()):
            w.refresh()
        return False

    def set_hidden(self, hidden):
        """Ocultar un momento (capturas, grabación). Nunca vuelve a mostrar la isla con la sesión bloqueada."""
        self.lock.request_visible(not hidden)

    def _set_visible(self, visible):
        for w in self.windows.values():
            (w.show if visible else w.hide)()

    # ── avisos ──
    def show_event(self, secs=3.0, **ev):
        ev["until"] = time.monotonic() + secs
        self.event = ev
        self.refresh()
        GLib.timeout_add(int(secs * 1000) + 60, self.refresh)

    def welcome(self, back=False):
        name = (GLib.get_real_name() or "").split(" ")[0]
        if not name or name == "Unknown":
            name = GLib.get_user_name()
        # la hora ya va fija a la izquierda de la isla: el saludo no la repite
        if back:
            extra = {"right": f"{self.battery.percent:.0f}%"} if self.battery.present else {}
            self.show_event(3.5, kind="pill", icon="weather-clear-symbolic", text=f"Bienvenido de vuelta, {name}",
                            **extra)
        else:
            self.show_event(3.5, kind="pill", icon="face-smile-symbolic", text=f"Hola, {name}")
        return False

    def _on_sleep(self, _c, _s, _p, _i, _sig, params):
        if not params.unpack()[0]:          # al despertar
            self.wifi.refresh()
            self.bt.refresh()
            GLib.timeout_add(1200, lambda: self.welcome(True))

    def charge_target(self):
        """Tope de carga de la batería (80 si «Cuidar batería» está activo, si no 100)."""
        cl = getattr(self, "charge_limit", None)
        return cl.end if cl and cl.supported and cl.enabled else 100

    def _on_notify(self, n):
        n["ms"] = ms_kind(n)
        dbg(notif_debug_line(n, n["ms"]))
        if n["ms"]:
            n["body"] = clean_body(n["body"])
            n["app"] = "Microsoft Teams" if n["ms"] == "teams" else "Outlook"
            n["icon"] = TEAMS_APP if n["ms"] == "teams" else "mail-unread-symbolic"
            self.ms_unread[n["ms"]] += 1
            self.ver["ms"] = self.ver.get("ms", 0) + 1
        self.notifs.insert(0, n)
        del self.notifs[60:]
        self.unread += 1
        self.changed("notifs")
        if not self.notif.dnd or n["urgent"]:
            self.show_event(9.0, kind="card", pixbuf=n["pixbuf"], icon=n["icon"], app=n["app"],
                            title=n["summary"], body=n["body"], action=lambda n=n: self.open_notif(n),
                            cat=notif_cat(n))

    def alert(self, app, icon, title, body="", action=None, secs=10.0):
        """Aviso propio de la isla (GitHub, git…): tarjeta visible y queda en la lista de notificaciones."""
        n = {"id": None, "app": app, "icon": icon, "pixbuf": None, "summary": title, "body": body,
             "time": time.time(), "urgent": False, "desktop": "", "ms": None, "action": action}
        self.notifs.insert(0, n)
        del self.notifs[60:]
        self.unread += 1
        self.changed("notifs")
        if not self.notif.dnd:
            self.show_event(secs, kind="card", icon=icon, app=app, title=title, body=body,
                            action=lambda: self.open_notif(n), cat="github")

    def open_notif(self, n):
        if n.get("action"):
            n["action"]()
        elif n.get("ms") == "teams":
            self.open_teams()
        elif n.get("ms") == "outlook":
            open_uri(OUTLOOK_URL)
        else:
            # solo se lanza la app que envió el aviso (el hint desktop-entry lo puede falsear cualquiera)
            desk = n.get("desktop") or ""
            if not (desktop_matches_app(desk, n["app"]) and launch_desktop(desk)) and not launch_desktop(n["app"]):
                self.notif.open_center()

    def go_agent(self):
        """Lleva a la ventana del agente que más lleva esperando (primero los que preguntan)."""
        items = sorted(self.agent_wait.waiting.values(), key=lambda w: (w["why"] != "ask", w["since"]))
        self.agent_wait.seen()
        if not (items and items[0]["pid"] and focus_process(items[0]["pid"], items[0]["name"])):
            self.show_event(3.0, kind="pill", icon="dialog-information-symbolic", text="No encontré su ventana")

    def open_teams(self):
        if not launch_desktop(TEAMS_APP):
            open_uri("https://teams.microsoft.com/")

    def open_github(self, url=None):
        if url:
            open_web(url)
        elif not launch_desktop(GITHUB_APP):
            open_uri("https://github.com/pulls")

    # capturas y grabación (las piden las páginas Inicio y Grabar)
    def screenshot(self, monitor=None):
        self.capture.screenshot(monitor)

    def record(self, monitor=None):
        self.capture.record(monitor)

    def _on_weather(self):
        self.changed("weather")
        self.events.weather()


    # ── temporizador ──
    def start_timer(self, secs):
        self.timer_total, self.timer_end = secs, time.monotonic() + secs
        self.refresh()

    def stop_timer(self):
        self.timer_end = None
        self.refresh()

    def dismiss_alert(self):
        self.alert_until = None
        self.refresh()

    # ── captura ──
    # ── tic de 1 s ──
    def tick(self):
        now = time.monotonic()
        if self.timer_end and now >= self.timer_end:
            self.timer_end = None
            self.alert_until = now + 10
            play_sound("alarm-clock-elapsed.oga", "complete.oga")
        self.pomo.tick()
        self.reminders.tick()
        if self.recorder.active:
            self.changed("rec")
        minute = int(time.time() // 60)
        if minute != self._rm_minute:          # «en 12 min» se actualiza cada minuto
            self._rm_minute = minute
            if self.reminders.items:
                self.changed("reminders")
        self.media = self.mpris.poll()
        self._load_art()
        self.refresh()
        return True

    def media_cmd(self, method):
        if self.media:
            self.mpris.command(self.media["name"], method)
            GLib.timeout_add(180, lambda: (setattr(self, "media", self.mpris.poll()), self.refresh())[1])

    def _load_art(self):
        url = self.media["art"] if self.media else None
        if url == self._art_url:
            return
        self._art_url = url
        if not url:
            self.art = None
            return
        if url in self._art_cache:
            self.art = self._art_cache[url]
            return

        def done(f, res):
            pb = None
            try:
                _ok, data, _etag = f.load_contents_finish(res)
                loader = GdkPixbuf.PixbufLoader()
                loader.write(data)
                loader.close()
                pb = loader.get_pixbuf()
            except (GLib.Error, AttributeError):
                pb = None
            self._art_cache[url] = pb
            if self._art_url == url:
                self.art = pb
                self.refresh()
        Gio.File.new_for_uri(url).load_contents_async(None, done)
