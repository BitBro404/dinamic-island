"""Dibujo de la ventana con Cairo: fondo de la píldora, tarjetas con degradado y sombra, y el brillo al ritmo."""
import math

import cairo
from gi.repository import Gdk

from .skins import FLARE, RADIUS, WEATHER_TINT, notch_path, rgb, tinted
from .widgets.art import vivid_color


def trace(cr, path):
    """Pasa a Cairo un contorno de `notch_path`."""
    for op, *pts in path:
        if op == "M":
            cr.move_to(*pts[0])
        elif op == "L":
            cr.line_to(*pts[0])
        else:                     # Cairo solo tiene curvas cúbicas
            (x0, y0), (cx, cy), (x, y) = cr.get_current_point(), *pts
            cr.curve_to(x0 + (cx - x0) * 2 / 3, y0 + (cy - y0) * 2 / 3, x + (cx - x) * 2 / 3, y + (cy - y) * 2 / 3,
                        x, y)


def _gradient(line, colors):
    g = cairo.LinearGradient(*line)
    for i, color in enumerate(colors):
        g.add_color_stop_rgba(i / max(1, len(colors) - 1), *color)
    return g


def paint_body(cr, path, skin, alpha, w, h, edge):
    """Fondo y filo del estilo: el color va a lo largo del borde y el filo se aclara hacia fuera."""
    side = edge in ("left", "right")
    cr.set_source(_gradient((0, 0, 0, h) if side else (0, 0, w, 0), [(*c, alpha) for c in skin.fill]))
    trace(cr, path)
    cr.fill()
    cr.set_source(_gradient({"bottom": (0, h, 0, 0), "left": (0, 0, w, 0), "right": (w, 0, 0, 0)}.get(
        edge, (0, 0, 0, h)), skin.edge))
    cr.set_line_width(1.2)
    trace(cr, path)
    cr.stroke()


class PaintMixin:
    """Pinta la forma de la isla. Lo usa IslandWindow (self.view, self.cur, self.pad, self.bubbles…)."""
    # color de fondo de las tarjetas según la app que avisa
    CARD_COLORS = (("teams", (0.38, 0.39, 0.85)), ("outlook", (0.06, 0.47, 0.85)), ("correo", (0.06, 0.47, 0.85)),
                   ("github", (0.62, 0.66, 0.78)), ("pomodoro", (1.0, 0.27, 0.23)), ("grabación", (1.0, 0.27, 0.23)),
                   ("fallido", (1.0, 0.27, 0.23)), ("recordatorio", (0.04, 0.52, 1.0)),
                   ("descarga", (0.04, 0.52, 1.0)), ("medio", (1.0, 0.62, 0.04)), ("captura", (0.6, 0.62, 0.7)))

    def _draw(self, _w, cr):
        cr.save()                 # GTK pinta después los widgets con este mismo lienzo
        self._paint(cr)
        cr.restore()
        self._update_shape()
        return False

    def _update_shape(self):
        """Sin compositor (X11 con Openbox, LXDE…) no hay transparencia: lo que no se pinta saldría negro.
        Entonces se recorta la ventana con la misma forma que se dibuja (una máscara de 1 bit)."""
        if self.get_screen().is_composited():
            if getattr(self, "_shape_key", None) is not None:
                self.shape_combine_region(None)
                self._shape_key = None
            return
        a = self.get_allocation()
        key = (a.width, a.height, self.view, self.pad, len(self.bubbles), self._bub_ext, self._edge())
        if key == getattr(self, "_shape_key", None) or a.width < 2 or a.height < 2:
            return
        self._shape_key = key
        mask = cairo.ImageSurface(cairo.FORMAT_A1, a.width, a.height)
        cr = cairo.Context(mask)
        cr.set_antialias(cairo.ANTIALIAS_NONE)
        self._paint(cr)                      # la sombra (casi transparente) queda fuera de la máscara
        self.shape_combine_region(Gdk.cairo_region_create_from_surface(mask))

    def _paint(self, cr):
        cr.set_operator(cairo.OPERATOR_CLEAR)
        cr.paint()
        cr.set_operator(cairo.OPERATOR_OVER)
        a = self.get_allocation()
        pl, pt, pr, pb = self.pad
        w, h = a.width - pl - pr, a.height - pt - pb
        cr.translate(pl, pt)
        if self.bubbles and self._bub_ext:
            self._draw_bubbles(cr, w, h)
            if self.vertical:
                h = max(1, h - self._bub_ext)
            else:
                w = max(1, w - self._bub_ext)
        edge = None if self.drag and self.drag["moving"] else self._edge()
        path = notch_path(edge, w, h)
        if self.view == "card":
            self._draw_card_back(cr, path, w, h)
            return False
        skin = self._skin()
        compact = self.view in ("compact", "tab")
        paint_body(cr, path, skin, skin.alpha if compact else skin.panel, w, h, edge)
        if self._glow > 0.02:
            cr.set_source_rgba(*self._art_color, 0.10 + 0.6 * self._glow)
            cr.set_line_width(1.5)
            trace(cr, path)
            cr.stroke()
        if self.view == "tab" and not self.pending:
            self._draw_tab(cr, w, h)
        return False

    def _skin(self):
        """El estilo elegido; la aurora se tiñe con la carátula o, sin música, con el clima."""
        c = self.core
        if c.media and c.media["playing"] and c.art is not None:
            return tinted(c.skin, self._art_color)
        wd = c.weather.data if c.feature("weather") else None
        return tinted(c.skin, WEATHER_TINT.get(wd.get("kind")) if wd else None)

    def _draw_tab(self, cr, w, h):
        """Raya al centro de la lengüeta de la isla escondida; roja si hay avisos sin leer."""
        cr.set_source_rgba(*((1.0, 0.27, 0.23, 0.95) if self._tab_dot else (*rgb(self.core.skin.fg), 0.5)))
        cr.set_line_width(2)
        cr.set_line_cap(cairo.LINE_CAP_ROUND)
        if w >= h:
            cr.move_to(w / 2 - 18, h / 2)
            cr.line_to(w / 2 + 18, h / 2)
        else:
            cr.move_to(w / 2, h / 2 - 18)
            cr.line_to(w / 2, h / 2 + 18)
        cr.stroke()

    @staticmethod
    def _rrect(cr, x, y, w, h, r):
        cr.new_sub_path()
        cr.arc(x + w - r, y + r, r, -math.pi / 2, 0)
        cr.arc(x + w - r, y + h - r, r, 0, math.pi / 2)
        cr.arc(x + r, y + h - r, r, math.pi / 2, math.pi)
        cr.arc(x + r, y + r, r, math.pi, 3 * math.pi / 2)
        cr.close_path()

    def _draw_card_back(self, cr, path, w, h):
        """Notificación: sombra suave alrededor y un degradado del color de la app sobre el fondo del estilo."""
        edge = self._edge()
        dx, dy = {"top": (0, 5), "bottom": (0, -5), "left": (5, 0), "right": (-5, 0)}[edge]
        rr, gg, bb = self._card_rgb
        steps = 12
        cr.save()                              # la sombra solo fuera: el fondo puede ser translúcido
        cr.rectangle(-40, -40, w + 80, h + 80)
        trace(cr, path)
        cr.set_fill_rule(cairo.FILL_RULE_EVEN_ODD)
        cr.clip()
        cr.set_fill_rule(cairo.FILL_RULE_WINDING)
        for i in range(steps, 0, -1):          # capas cada vez más grandes y más tenues
            self._rrect(cr, dx - i, dy - i, w + 2 * i, h + 2 * i, RADIUS + i)
            a = 0.05 * (1 - i / (steps + 1)) ** 1.6
            cr.set_source_rgba(rr * 0.25, gg * 0.25, bb * 0.25, a * 2.2)
            cr.fill()
        cr.restore()
        skin = self._skin()
        paint_body(cr, path, skin, skin.panel, w, h, edge)
        g = cairo.LinearGradient(0, 0, w, h)
        g.add_color_stop_rgba(0, rr, gg, bb, 0.28)
        g.add_color_stop_rgba(0.45, rr, gg, bb, 0.08)
        g.add_color_stop_rgba(1, rr, gg, bb, 0.0)
        cr.set_source(g)
        trace(cr, path)
        cr.fill()

    def _card_color(self, ev):
        if ev.get("pixbuf") is not None:
            return vivid_color(ev["pixbuf"], (0.35, 0.45, 0.95))
        acc = ev.get("accent")
        if acc in self.RING and acc:
            return self.RING[acc]
        app = (ev.get("app") or "").lower()
        for key, rgb in self.CARD_COLORS:
            if key in app:
                return rgb
        return (0.35, 0.45, 0.95)

    def _set_pad(self, on):
        e = self._edge()
        if not on:          # sitio para las esquinas cóncavas, a lo largo del borde
            pad = (0, FLARE, 0, FLARE) if e in ("left", "right") else (FLARE, 0, FLARE, 0)
        else:   # poca sombra del lado pegado al borde, más del lado contrario (la luz viene del borde)
            pad = {"top": (16, 0, 16, 24), "bottom": (16, 24, 16, 0),
                   "left": (0, 16, 24, 16), "right": (24, 16, 0, 16)}[e]
        if pad == self.pad:
            return
        self.pad = pad
        self.outer.set_margin_start(pad[0])
        self.outer.set_margin_top(pad[1])
        self.outer.set_margin_end(pad[2])
        self.outer.set_margin_bottom(pad[3])
        self.placement.reset()
        self._kick()

    def _set_glow(self, on):
        """Mientras suena algo, el borde de la píldora brilla al ritmo del volumen."""
        if on and self._glow_tick is None:
            self._glow_tick = self.add_tick_callback(self._glow_step)
        elif not on and self._glow_tick is not None:
            self.remove_tick_callback(self._glow_tick)
            self._glow_tick = None
            self._glow = 0.0
            self.queue_draw()

    def _glow_step(self, *_):
        lv = self.core.audio.level if self.core.audio.levels else 0.0
        self._glow += (lv - self._glow) * (0.5 if lv > self._glow else 0.12)
        if abs(self._glow - self._glow_drawn) > 0.04:     # redibujar solo si se nota
            self._glow_drawn = self._glow
            self.queue_draw()
        return True

