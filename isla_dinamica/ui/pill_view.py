"""Vista compacta de la píldora y tarjetas de aviso: construcción de sus widgets y un método por cada cosa que puede mostrar (ver ui.pill.PILL_ORDER)."""
import re

from gi.repository import Gtk

from ..util.fmt import fecha_corta, fmt_secs, hm
from .gtk import button, icon, label, set_accent, set_class
from .gtk import icon_name as resolve_name   # «icon_name» ya es nombre de variable aquí
from .style import H, TAB_LEN, TAB_THICK, W_CARD, W_EXP, W_SIDE
from .widgets.art import Art, GREEN
from .widgets.charts import PrivacyDots
from .widgets.weather_icon import WeatherIcon

# cara de la burbuja de Presencia según lo que ve la cámara
LOOK_FACES = {"checking": "🙂", "me": "😉", "away": "👻"}


class PillViewMixin:
    """Construye la píldora compacta, la tarjeta y la alarma, y las rellena. Lo usa IslandWindow."""
    _tab_dot = None      # ¿lengüeta en rojo? (avisos sin leer)

    def _build_compact(self):
        """La base: hora, fecha y clima. En un borde lateral se apila, siempre con el texto derecho."""
        box = self.c_box = Gtk.Box(spacing=10, halign=Gtk.Align.CENTER, valign=Gtk.Align.CENTER,
                                   margin_start=16, margin_end=16)
        self.c_time = label("", "b-time", xalign=0.5, ellipsize=False)
        self.c_date = label("", "b-text", xalign=0.5, ellipsize=False)
        self.c_wicon = WeatherIcon(20)
        self.c_temp = label("", "b-text", xalign=0.5, ellipsize=False)
        self.c_unread = icon("preferences-system-notifications-symbolic")
        set_accent(self.c_unread, "red")
        self.c_dots = PrivacyDots()
        self.c_seps = [Gtk.Separator(halign=Gtk.Align.CENTER) for _ in range(2)]      # solo en vertical
        for sep in self.c_seps:
            sep.get_style_context().add_class("b-sep")
        for lb in (self.c_time, self.c_date, self.c_temp):
            lb.set_justify(Gtk.Justification.CENTER)
        for w in (self.c_time, self.c_seps[0], self.c_date, self.c_seps[1], self.c_wicon, self.c_temp,
                  self.c_unread, self.c_dots):
            box.pack_start(w, False, False, 0)
        for w in (*self.c_seps, self.c_wicon, self.c_temp, self.c_unread, self.c_dots):
            w.set_no_show_all(True)
        self._eq_art = object()     # carátula de la que salió el color actual
        self._art_color = GREEN
        self._glow = 0.0            # brillo del borde (sigue el volumen)
        self._glow_tick = None
        self._glow_drawn = 0.0
        return box

    def _build_note(self):
        """Aviso corto: hora, icono, texto o nivel y un dato a la derecha."""
        box = Gtk.Box(spacing=9, margin_start=16, margin_end=16)
        self.n_time = label("", "c-time", ellipsize=False)
        box.pack_start(self.n_time, False, False, 0)
        self.n_icon = Gtk.Image()
        box.pack_start(self.n_icon, False, False, 0)
        self.n_center = Gtk.Stack(hexpand=True)
        self.n_label = label("", "c-text")
        self.n_level = Gtk.LevelBar(valign=Gtk.Align.CENTER, min_value=0, max_value=1)
        for off in ("low", "high", "full"):
            self.n_level.remove_offset_value(off)
        self.n_center.add_named(self.n_label, "label")
        self.n_center.add_named(self.n_level, "level")
        box.pack_start(self.n_center, True, True, 0)
        self.n_right = label("", "c-text", xalign=1.0, ellipsize=False)
        self.n_right.set_no_show_all(True)
        box.pack_end(self.n_right, False, False, 0)
        return box

    def _build_media(self):
        """Lo que crece al pasar el ratón por la burbuja de la música: título y controles."""
        c = self.core
        box = self.p_box = Gtk.Box(spacing=8, valign=Gtk.Align.CENTER, margin_start=14, margin_end=14,
                                   margin_top=8, margin_bottom=8)
        info = self.p_info = Gtk.Box(spacing=10)
        self.p_art = Art(40, 10)
        self.p_art.set_halign(Gtk.Align.CENTER)
        info.pack_start(self.p_art, False, False, 0)
        txt = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, valign=Gtk.Align.CENTER)
        self.p_title = label("", "subtitle")
        self.p_artist = label("", "artist")
        txt.pack_start(self.p_title, False, False, 0)
        txt.pack_start(self.p_artist, False, False, 0)
        info.pack_start(txt, True, True, 0)
        box.pack_start(button("row", info, lambda: self._set_hover(True), "Abrir Inicio"), True, True, 0)
        row = Gtk.Box(halign=Gtk.Align.CENTER, valign=Gtk.Align.CENTER)
        self.p_play = icon("media-playback-pause-symbolic", Gtk.IconSize.LARGE_TOOLBAR)
        for img, cmd, tip in ((icon("media-skip-backward-symbolic"), "Previous", "Anterior"),
                              (self.p_play, "PlayPause", "Pausar o reanudar"),
                              (icon("media-skip-forward-symbolic"), "Next", "Siguiente")):
            row.pack_start(button("ctrl", img, lambda cmd=cmd: c.media_cmd(cmd), tip), False, False, 0)
        box.pack_start(row, False, False, 0)
        return box

    def _build_card(self):
        box = Gtk.Box(spacing=12, margin_start=14, margin_end=18, margin_top=12, margin_bottom=12)
        self.k_left = Gtk.Stack(valign=Gtk.Align.CENTER)
        self.k_icon = Gtk.Image(pixel_size=30)
        self.k_art = Art(42, 10)
        self.k_left.add_named(self.k_icon, "icon")
        self.k_left.add_named(self.k_art, "art")
        box.pack_start(self.k_left, False, False, 0)
        txt = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=1, valign=Gtk.Align.CENTER)
        self.k_app = label("", "dim small")
        self.k_title = label("", "subtitle")
        self.k_body = label("", "artist", lines=2)
        self.k_hint = label("Clic para abrir", "time-small")
        self.k_hint.set_no_show_all(True)
        for w in (self.k_app, self.k_title, self.k_body, self.k_hint):
            txt.pack_start(w, False, False, 0)
        box.pack_start(txt, True, True, 0)
        close = button("close", icon("window-close-symbolic", px=12), self._close_card, "Cerrar")
        close.set_valign(Gtk.Align.START)
        box.pack_end(close, False, False, 0)
        return box

    def _close_card(self):
        """Descarta la notificación; si el ratón sigue encima, se ve el panel con las demás opciones."""
        self.core.event = None
        self.card_hold = False
        self.core.refresh()

    def _build_look(self):
        """Burbuja de Presencia: un rostro y, si no te ve, la cuenta atrás hasta el bloqueo."""
        self.l_box = Gtk.Box(spacing=4, halign=Gtk.Align.CENTER, valign=Gtk.Align.CENTER)
        self.l_face = Gtk.Label()
        self.l_left = Gtk.Label()
        set_accent(self.l_left, "red")
        self.l_left.set_no_show_all(True)
        self.l_box.pack_start(self.l_face, False, False, 0)
        self.l_box.pack_start(self.l_left, False, False, 0)
        return self.l_box

    def _build_alert(self):
        box = Gtk.Box(spacing=12, margin_start=18, margin_end=14)
        a = icon("alarm-symbolic", Gtk.IconSize.LARGE_TOOLBAR)
        set_accent(a, "orange")
        box.pack_start(a, False, False, 0)
        txt = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, valign=Gtk.Align.CENTER)
        txt.pack_start(label("¡Tiempo cumplido!", "title"), False, False, 0)
        self.a_sub = label("", "artist")
        txt.pack_start(self.a_sub, False, False, 0)
        box.pack_start(txt, True, True, 0)
        ok = button("chip", cb=self.core.dismiss_alert, text="OK")
        ok.set_valign(Gtk.Align.CENTER)
        box.pack_end(ok, False, False, 0)
        return box

    def _set_vertical(self, v):
        if v == self.vertical:
            return
        self.vertical = v
        o = Gtk.Orientation.VERTICAL if v else Gtk.Orientation.HORIZONTAL
        self.outer.set_orientation(o)
        self.bub_box.set_orientation(o)
        self.c_box.set_orientation(o)
        self.c_box.set_spacing(5 if v else 10)
        self.c_box.set_margin_start(0 if v else 16)
        self.c_box.set_margin_end(0 if v else 16)
        self.c_box.set_margin_top(14 if v else 0)
        self.c_box.set_margin_bottom(14 if v else 0)
        set_class(self.c_box, "side", v)
        self.p_box.set_orientation(o)
        self.p_info.set_orientation(o)
        for lb in (self.p_title, self.p_artist):
            lb.set_xalign(0.5 if v else 0.0)

    def _note(self, icon_name=None, accent=None, text="", level=None, right_text="", right_accent=None,
              text_accent=None):
        self.n_time.set_text(hm())
        self.n_icon.set_from_icon_name(resolve_name(icon_name), Gtk.IconSize.MENU)
        set_accent(self.n_icon, accent)
        if level is not None:
            self.n_level.set_value(level)
        else:
            self.n_label.set_text(text)
            set_accent(self.n_label, text_accent)
        self.n_center.set_visible_child_name("label" if level is None else "level")
        self.n_right.set_text(right_text)
        set_accent(self.n_right, right_accent)
        self.n_right.set_visible(bool(right_text))

    def _fit(self, lo, hi):
        """Ancho del aviso corto según su contenido natural, entre `lo` y `hi`."""
        self._show("note", (max(lo, min(hi, self._natural("note", 0) + 4)), H))

    def _pill_alert(self, c, now, m, timer_left):
        self.a_sub.set_text(f"Temporizador de {fmt_secs(c.timer_total)}")
        self._show("alert", (360, 64))

    def _pill_card_hold(self, c, now, m, timer_left):
        c.event["until"] = max(c.event["until"], now + 2.0)   # sigue abierta mientras el ratón esté encima
        self._show_event(c.event)

    def _pill_expanded(self, c, now, m, timer_left):
        self._show(self.page, (W_EXP, min(580, self._natural(self.page, W_EXP))))

    def _pill_presence(self, c, now, m, timer_left):
        self._note("view-reveal-symbolic", "orange", text="Nadie frente a la pantalla", text_accent="orange",
                   right_text=fmt_secs(c.presence.seconds_left() or 0), right_accent="orange")
        self._fit(260, 380)

    def _pill_event(self, c, now, m, timer_left):
        self._show_event(c.event)

    def _pill_media(self, c, now, m, timer_left):
        self.p_art.set_pixbuf(c.art)
        self.p_title.set_text(m["title"])
        self.p_artist.set_text(m.get("artist") or "")
        self.p_play.set_from_icon_name(resolve_name("media-playback-pause-symbolic" if m["playing"] else
                                                    "media-playback-start-symbolic"), Gtk.IconSize.LARGE_TOOLBAR)
        if self.view == "media":
            return
        # nunca más pequeña que la isla con sus burbujas: el ratón debe quedar dentro o se abriría y cerraría sola
        w, h = self.target
        if self.vertical:
            self._show("media", (200, max(h, self._natural("media", 200))))
        else:
            self._show("media", (max(w, 360), self._natural("media", max(w, 360))))

    def _pill_look(self, c, now, m, timer_left):
        """Presencia mira por la cámara: 🙂 comprobando, 😉 eres tú, 👻 no estás (con cuenta atrás)."""
        look = c.presence.look_now()
        self.l_face.set_markup(f'<span size="17000">{LOOK_FACES.get(look, LOOK_FACES["checking"])}</span>')
        left = c.presence.seconds_left() if look == "away" else None
        self.l_left.set_visible(left is not None)
        if left is not None:
            self.l_left.set_text(fmt_secs(left))
        self.l_box.set_orientation(Gtk.Orientation.VERTICAL if self.vertical else Gtk.Orientation.HORIZONTAL)
        long = 96 if left is not None else H
        self._show("look", (H, long) if self.vertical else (long, H))

    def _pill_tab(self, c, now, m, timer_left):
        """Escondida (estilo NUSA): solo una lengüeta pegada al borde; se abre al poner el puntero encima.
        Sin burbujas: lo que está en marcha se ve al abrirla. Avisos sin leer: la lengüeta en rojo."""
        if self._tab_dot != (c.unread > 0):
            self._tab_dot = c.unread > 0
            self.queue_draw()
        self._show("tab", (TAB_THICK, TAB_LEN) if self.vertical else (TAB_LEN, TAB_THICK))

    def _pill_idle(self, c, now, m, timer_left):
        """La base, siempre a la vista: hora, fecha y clima; y un punto rojo si hay avisos sin leer."""
        wd = c.weather.data if c.feature("weather") else None
        stack = (lambda t: re.sub("[: ]", "\n", t)) if self.vertical else str
        self.c_time.set_text(stack(hm()))
        self.c_date.set_text(stack(fecha_corta()))
        self.c_seps[0].set_visible(self.vertical)
        self.c_seps[1].set_visible(bool(self.vertical and wd))
        self.c_wicon.set_visible(bool(wd))
        self.c_temp.set_visible(bool(wd))
        if wd:
            self.c_wicon.set_kind(wd.get("kind") or "cloudy")
            self.c_temp.set_text(f"{wd['temp']:.0f}°" + ("" if self.vertical else "C"))
        self.c_unread.set_visible(c.unread > 0)
        dev = c.dev.pending and (c.feature("github") or c.feature("git"))
        self.c_dots.set_state(c.privacy.cam, c.privacy.mic, dev)
        self.c_dots.set_visible(bool(c.privacy.cam or c.privacy.mic or dev))
        if self.vertical:
            self._show("compact", (W_SIDE, self._natural("compact", W_SIDE)))
        else:
            self._show("compact", (self._natural("compact", 0), H))

    def _show_event(self, ev):
        if ev["kind"] == "card":
            if ev.get("pixbuf") is not None:
                self.k_art.set_pixbuf(ev["pixbuf"])
                self.k_left.set_visible_child_name("art")
            else:
                self.k_icon.set_from_icon_name(resolve_name(ev.get("icon") or "dialog-information-symbolic"), Gtk.IconSize.DND)
                self.k_left.set_visible_child_name("icon")
            self.k_app.set_text(f"{ev.get('app', '')}  ·  {hm()}".lstrip(" ·"))
            rgb = self._card_color(ev)
            if rgb != self._card_rgb:
                self._card_rgb = rgb
                self.queue_draw()
            self.k_title.set_text(ev.get("title", ""))
            self.k_body.set_text(ev.get("body", ""))
            self.k_body.set_visible(bool(ev.get("body")))
            self.k_body.set_lines(10 if self.card_hold else 2)
            self.k_hint.set_visible(self.card_hold and bool(ev.get("action")))
            self._show("card", (W_CARD, self._natural("card", W_CARD)))
        elif ev["kind"] == "volume":
            v, muted = ev["value"], ev["muted"]
            ic = ("audio-volume-muted-symbolic" if muted or v == 0 else
                  "audio-volume-low-symbolic" if v < 0.34 else
                  "audio-volume-medium-symbolic" if v < 0.67 else "audio-volume-high-symbolic")
            self._note(ic, level=0 if muted else min(v, 1.0),
                       right_text="Silencio" if muted else f"{round(v * 100)}%")
            self._fit(330, 330)
        else:
            self._note(ev.get("icon"), ev.get("accent"), text=ev.get("text", ""), right_text=ev.get("right") or "",
                       right_accent=ev.get("right_accent"))
            self._fit(200, 400)
