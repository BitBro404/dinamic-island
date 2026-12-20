"""Página «Más»: apariencia, herramientas extra y activar o desactivar funciones."""
from gi.repository import Gtk

from ..config import STYLES
from ..ui.gtk import button, icon, label, set_class
from ..ui.paint import paint_body
from ..ui.skins import notch_path, skin_for
from .base import Page
from .registry import FEATURES, page, visible


class MorePage(Page):
    """Más: accesos a las herramientas y los interruptores de cada función."""
    PAGES = {
        "more": page("_build_more", "_fill_more", ("features",)),
    }

    @staticmethod
    def _tools():
        """Accesos declarados por las páginas (TOOLS = (tool(...),)): la última página registrada va primero."""
        from . import PAGE_CLASSES          # import tardío: pages/__init__ importa esta página
        return [t for klass in reversed(PAGE_CLASSES) for t in klass.TOOLS]

    def _build_more(self):
        box = self._page("Más")
        body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)

        body.pack_start(label("APARIENCIA", "section"), False, False, 0)
        row = Gtk.Box(spacing=5, homogeneous=True)
        self.more_looks = {}
        for key in STYLES:
            inner = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
            sample = Gtk.DrawingArea()
            sample.set_size_request(84, 40)
            sample.connect("draw", self._draw_sample, key)
            inner.pack_start(sample, False, False, 0)
            name = skin_for(key, False).name
            inner.pack_start(label(name, "time-small", xalign=0.5), False, False, 0)
            b = button("look", inner, lambda k=key: self.core.set_style(k), f"Estilo {name}")
            self.more_looks[key] = b
            row.pack_start(b, True, True, 0)
        body.pack_start(row, False, False, 0)

        self.more_tools = []
        tools = self._tools()
        if tools:
            body.pack_start(label("HERRAMIENTAS", "section"), False, False, 0)
            grid = Gtk.Grid(column_spacing=5, row_spacing=5, column_homogeneous=True, halign=Gtk.Align.START)
            for i, t in enumerate(tools):
                inner = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=3, valign=Gtk.Align.CENTER)
                inner.pack_start(icon(t["icon"], px=18), False, False, 0)
                inner.pack_start(label(t["text"], "time-small", xalign=0.5, ellipsize=False), False, False, 0)
                b = button("act", inner, lambda pg=t["page"]: self.go(pg), t["tip"])
                b.set_size_request(76, -1)
                grid.attach(b, i % 5, i // 5, 1, 1)
                self.more_tools.append((b, t))
            body.pack_start(grid, False, False, 0)

        head = label("FUNCIONES", "section")
        head.set_margin_top(6 if tools else 0)
        body.pack_start(head, False, False, 0)
        self.more_switches = {}
        for f in FEATURES:
            row = Gtk.Box(spacing=10)
            txt = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, valign=Gtk.Align.CENTER)
            txt.pack_start(label(f["title"], "subtitle"), False, False, 0)
            txt.pack_start(label(f["desc"], "dim small", lines=2), False, False, 0)
            row.pack_start(txt, True, True, 0)
            sw = self._switch(lambda on, k=f["key"]: self.core.set_feature(k, on))
            sw.set_valign(Gtk.Align.CENTER)
            row.pack_end(sw, False, False, 0)
            self.more_switches[f["key"]] = sw
            body.pack_start(row, False, False, 0)
        box.pack_start(self._scroller(body, 420), False, False, 0)
        return box

    def _draw_sample(self, area, cr, key):
        """Muestra del estilo: su muesca sobre un fondo mitad claro y mitad oscuro."""
        w, h = area.get_allocated_width(), area.get_allocated_height()
        for x, shade in ((0, 0.85), (w / 2, 0.25)):
            cr.set_source_rgb(shade, shade, shade)
            cr.rectangle(x, 0, w / 2, h)
            cr.fill()
        skin = skin_for(key, self.core.modes.dark)
        cr.translate(16, 0)
        paint_body(cr, notch_path("top", w - 32, 24, 6, 10), skin, skin.alpha, w - 32, 24, "top")
        return False

    def _fill_more(self):
        for key, b in self.more_looks.items():
            set_class(b, "on", key == self.core.config.data["style"])
        for key, sw in self.more_switches.items():
            self._set_switch(sw, self.core.feature(key))
        for b, t in self.more_tools:
            b.set_visible(visible(t, self.core))
