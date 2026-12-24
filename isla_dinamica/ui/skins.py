"""Estilos de la isla (A muesca, B cristal, C aurora, D papel) y su forma: funciones puras, sin GTK.

Cada estilo da los colores con los que se pinta el cuerpo (ui/paint.py) y los que cambian en la hoja CSS.
`tests/unit/test_skins.py` comprueba que el texto se lee con cualquier fondo de pantalla detrás.
"""
from typing import NamedTuple

from .style import CSS

FLARE, RADIUS = 12, 20       # esquina cóncava junto al borde y esquina redondeada de fuera


def notch_path(edge, w, h, f=FLARE, r=RADIUS):
    """Contorno de una muesca de w×h que nace del borde `edge`: [("M"|"L"|"Q", puntos…)]. Las esquinas
    cóncavas sobresalen `f` por cada lado. Queda abierto en el borde (ahí no se dibuja filo).
    Sin borde (mientras se arrastra) es un rectángulo redondeado."""
    along, deep = (h, w) if edge in ("left", "right") else (w, h)
    r = min(r, along / 2, deep / 2)
    if edge is None:
        pts = [("M", (r, 0)), ("L", (w - r, 0)), ("Q", (w, 0), (w, r)), ("L", (w, h - r)), ("Q", (w, h), (w - r, h)),
               ("L", (r, h)), ("Q", (0, h), (0, h - r)), ("L", (0, r)), ("Q", (0, 0), (r, 0))]
        return pts
    f = min(f, deep / 2)
    pts = [("M", (-f, 0)), ("Q", (0, 0), (0, f)), ("L", (0, deep - r)), ("Q", (0, deep), (r, deep)),
           ("L", (along - r, deep)), ("Q", (along, deep), (along, deep - r)), ("L", (along, f)),
           ("Q", (along, 0), (along + f, 0))]
    place = {"top": lambda u, v: (u, v), "bottom": lambda u, v: (u, h - v),
             "left": lambda u, v: (v, u), "right": lambda u, v: (w - v, u)}[edge]
    return [(op, *(place(*p) for p in ps)) for op, *ps in pts]


def rgb(hexa):
    return tuple(int(hexa[i:i + 2], 16) / 255 for i in (1, 3, 5))


class Skin(NamedTuple):
    name: str
    fill: tuple                  # colores del fondo, de un extremo al otro
    alpha: float                 # opacidad en reposo
    panel: float                 # opacidad del panel y las tarjetas (más texto: más opaco)
    edge: tuple                  # filo: (r, g, b, a) junto al borde de la pantalla y en el lado de fuera
    fg: str
    muted: str
    accents: dict                # texto de color
    light: bool = False


_VIVID = {"orange": "#ff9f0a", "green": "#30d158", "red": "#ff453a", "blue": "#0a84ff"}
_PASTEL = {"orange": "#ffc266", "green": "#5fe08a", "red": "#ffb0a8", "blue": "#9dcbff"}
_DEEP = {"orange": "#8a4500", "green": "#12602a", "red": "#b3150f", "blue": "#0a4fb0"}

SKINS = {
    "A": Skin("Muesca", ((0, 0, 0),), 1.0, 1.0, ((1, 1, 1, 0.0), (1, 1, 1, 0.07)), "#f5f5f7", "#a1a1a6", _VIVID),
    "B": Skin("Cristal", (rgb("#12141c"),), 0.70, 0.88, ((1, 1, 1, 0.10), (1, 1, 1, 0.65)),
              "#ffffff", "#d5d8e2", _PASTEL),
    "C": Skin("Aurora", (rgb("#1d1340"), rgb("#4a1a49"), rgb("#6b3226")), 0.88, 0.94,
              ((*rgb("#8f7bff"), 0.5), (*rgb("#ffb27a"), 0.9)), "#ffffff", "#efe8fa", _PASTEL),
    "D": Skin("Papel", (rgb("#f7f6f3"),), 0.84, 0.94, ((1, 1, 1, 0.6), (1, 1, 1, 1.0)),
              "#16181d", "#4c515c", _DEEP, light=True),
}
PAPER_DARK = Skin("Papel", (rgb("#1c1d21"),), 0.84, 0.94, ((1, 1, 1, 0.05), (1, 1, 1, 0.22)),
                  "#f5f5f7", "#c4c7d0", _PASTEL)


def skin_for(key, dark):
    """El estilo elegido; «D» sigue el modo claro u oscuro del sistema."""
    return PAPER_DARK if key == "D" and dark else SKINS[key]


def luminance(color):
    lin = [c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in color]
    return 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2]


def contrast(a, b):
    hi, lo = sorted((luminance(a), luminance(b)), reverse=True)
    return (hi + 0.05) / (lo + 0.05)


# aurora sin música: el color sale del clima (WeatherIcon.kind); lo que no está aquí usa el del estilo
WEATHER_TINT = {"drizzle": (0.2, 0.5, 0.9), "rain": (0.2, 0.5, 0.9), "heavy-rain": (0.2, 0.4, 0.8),
                "storm": (0.5, 0.35, 0.9), "snow": (0.5, 0.75, 0.95), "fog": (0.5, 0.6, 0.7),
                "cloudy": (0.4, 0.55, 0.75), "clear-night": (0.25, 0.3, 0.9), "partly-night": (0.25, 0.3, 0.9)}


def tinted(skin, color):
    """La aurora con `color` en su extremo, oscurecido hasta que el texto claro se lea encima."""
    if skin is not SKINS["C"] or color is None:
        return skin
    limit = luminance(skin.fill[-1])
    while luminance(color) > limit:
        color = tuple(c * 0.9 for c in color)
    return skin._replace(fill=(*skin.fill[:-1], color))


def css_for(skin):
    """La hoja de la isla con los colores del estilo."""
    css = CSS.decode().replace("rgba(255,255,255,0.55)", skin.muted)
    for old, new in (("#8e8e93", skin.muted), ("#a1a1a6", skin.muted), ("#f5f5f7", skin.fg)):
        css = css.replace(old, new)
    if skin.light:
        css = css.replace("rgba(255,255,255,", "rgba(0,0,0,")
    css += "".join(f".{k} {{ color: {v}; }}\n" for k, v in skin.accents.items())
    css += f"button.chip.danger label {{ color: {skin.accents['red']}; }}\n.pop {{ color: {skin.accents['blue']}; }}\n"
    return css.encode()
