"""Zona de activación de la pestaña: dónde debe estar el puntero para mostrar/ocultar la isla.

La ventana de la isla solo recibe eventos del ratón cuando el puntero está sobre ella, así que un
sondeo suave (ver window.py) consulta la posición del puntero y llama a estas funciones puras.
"""

REACH = 14      # píxeles de margen alrededor de la pestaña


def hot_rect(cx, cy, w, h, reach=REACH):
    """Rectángulo de activación (x, y, ancho, alto) de una ventana en (cx, cy) con tamaño w×h,
    expandido `reach` píxeles hacia afuera en las cuatro direcciones."""
    return cx - reach, cy - reach, w + 2 * reach, h + 2 * reach


def pointer_in_tab(px, py, cx, cy, w, h, reach=REACH):
    """¿El puntero (px, py) está dentro de la zona de activación de la pestaña?"""
    x0, y0, rw, rh = hot_rect(cx, cy, w, h, reach)
    return x0 <= px <= x0 + rw and y0 <= py <= y0 + rh
