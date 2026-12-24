"""Estilos: el texto se lee sobre cualquier fondo, la forma nace del borde y un valor raro vuelve a «B»."""
import json
import os
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))

from isla_dinamica import config  # noqa: E402
from isla_dinamica.ui.skins import (FLARE, PAPER_DARK, SKINS, WEATHER_TINT, contrast, css_for, notch_path,  # noqa: E402
                                    rgb, skin_for, tinted)


def over(color, alpha, back):
    return tuple(c * alpha + b * (1 - alpha) for c, b in zip(color, back))


class SkinContrastTest(unittest.TestCase):
    def check(self, skin):
        for back in ((0, 0, 0), (1, 1, 1)):              # fondo de pantalla negro y blanco
            for fill in skin.fill:
                for alpha in (skin.alpha, skin.panel):
                    for text in (skin.fg, skin.muted):
                        self.assertGreaterEqual(contrast(rgb(text), over(fill, alpha, back)), 4.5,
                                                (skin.name, text, fill, alpha, back))
                for key, text in skin.accents.items():   # el texto de color solo sale en panel y avisos
                    self.assertGreaterEqual(contrast(rgb(text), over(fill, skin.panel, back)), 4.5,
                                            (skin.name, key, fill, back))

    def test_text_is_readable_on_any_wallpaper(self):
        for skin in (*SKINS.values(), PAPER_DARK):
            self.check(skin)

    def test_aurora_stays_readable_with_any_artwork_or_weather(self):
        for color in ((1, 1, 1), (1, 1, 0), (0, 1, 1), *WEATHER_TINT.values()):
            self.check(tinted(SKINS["C"], color))
        self.assertIs(tinted(SKINS["B"], (1, 0, 0)), SKINS["B"])

    def test_paper_follows_the_system_mode(self):
        self.assertTrue(skin_for("D", False).light)
        self.assertFalse(skin_for("D", True).light)
        self.assertIs(skin_for("B", False), skin_for("B", True))

    def test_light_css_has_no_white_overlays(self):
        self.assertNotIn(b"rgba(255,255,255", css_for(SKINS["D"]))


class NotchPathTest(unittest.TestCase):
    def test_flares_touch_the_screen_edge(self):
        for edge, axis, value in (("top", 1, 0), ("bottom", 1, 44), ("left", 0, 0), ("right", 0, 300)):
            path = notch_path(edge, 300, 44)
            self.assertEqual((path[0][-1][axis], path[-1][-1][axis]), (value, value), edge)
            along = 1 - axis
            size = (300, 44)[along]
            self.assertEqual(sorted((path[0][-1][along], path[-1][-1][along])), [-FLARE, size + FLARE], edge)

    def test_tiny_sizes_do_not_cross(self):
        for edge in ("top", "right", None):
            for w, h in ((1, 1), (150, 8), (8, 150)):
                for _op, *pts in notch_path(edge, w, h):
                    for x, y in pts:
                        self.assertTrue(-FLARE <= x <= w + FLARE and -FLARE <= y <= h + FLARE)


class StyleConfigTest(unittest.TestCase):
    def load(self, data):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "config.json")
            with open(path, "w") as f:
                json.dump(data, f)
            with mock.patch.object(config, "CONFIG_PATH", path):
                return config.Config().data["style"]

    def test_default_and_invalid_are_b(self):
        for data in ({}, {"style": "Z"}, {"style": None}, {"style": ["A"]}):
            self.assertEqual(self.load(data), "B")

    def test_every_style_is_kept(self):
        self.assertEqual(config.STYLES, tuple(SKINS))
        for key in config.STYLES:
            self.assertEqual(self.load({"style": key}), key)

    def test_hidden_tab_is_off_by_default(self):
        self.assertFalse(config.FEATURE_DEFAULTS["tab_hide"])


if __name__ == "__main__":
    unittest.main()
