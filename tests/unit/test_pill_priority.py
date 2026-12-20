"""Qué muestra la píldora: una sola cosa, la primera activa en el orden de prioridad (caracterización)."""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))

from isla_dinamica.ui.pill import PILL_ORDER, PillState, pick_pill  # noqa: E402

ALL_ON = PillState(alert=True, card_hold=True, hover=True, look="me", presence_warning=True, event=True,
                   event_tab=True, peek=True, tab=True)


class PillPriorityTest(unittest.TestCase):
    def test_full_order(self):
        """Quitando cada vez lo que gana, sale el orden completo documentado."""
        expected = ["alert", "card_hold", "expanded", "look", "presence", "event", "media", "tab", "idle"]
        self.assertEqual([k for k, _ in PILL_ORDER], expected)
        off = {"expanded": "hover", "presence": "presence_warning", "media": "peek"}
        st, seen = ALL_ON, []
        while True:
            k = pick_pill(st)
            seen.append(k)
            if k == "idle":
                break
            st = st._replace(**{off.get(k, k): False})
        self.assertEqual(seen, expected)

    def test_nothing_active_is_idle(self):
        self.assertEqual(pick_pill(PillState()), "idle")

    def test_activities_never_cover_the_clock(self):
        self.assertEqual(pick_pill(PillState(playing=True, activities={"call", "download", "timer"})), "idle")

    def test_hidden_tab_shows_up_with_music_or_calls(self):
        self.assertEqual(pick_pill(PillState(tab=True)), "tab")
        self.assertEqual(pick_pill(PillState(tab=True, playing=True)), "idle")
        self.assertEqual(pick_pill(PillState(tab=True, activities={"call"})), "idle")

    def test_presence_countdown_beats_events(self):
        self.assertEqual(pick_pill(PillState(event=True, presence_warning=True, playing=True)), "presence")

    def test_hover_beats_everything_but_alerts_and_held_cards(self):
        self.assertEqual(pick_pill(PillState(hover=True, presence_warning=True)), "expanded")
        self.assertEqual(pick_pill(PillState(hover=True, card_hold=True)), "card_hold")


if __name__ == "__main__":
    unittest.main()
