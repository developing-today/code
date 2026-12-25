import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from card_deck_draw_guard import check_draw_state

DECK = ["AS", "KS", "QS", "JS"]
OK = {"draw": ["AS", "KS"], "discard": ["QS"], "hand:p1": ["JS"]}


class DrawTests(unittest.TestCase):
    def test_conserved_state_ok(self):
        self.assertEqual(check_draw_state(DECK, OK), [])

    def test_duplicate_across_zones(self):
        z = {"draw": ["AS", "AS"], "discard": ["QS"], "hand:p1": ["JS"]}
        self.assertIn("duplicate-card:AS:2>1", check_draw_state(DECK, z))

    def test_unknown_card(self):
        z = {"draw": ["AS", "XX"], "discard": ["QS"], "hand:p1": ["JS"]}
        self.assertIn("unknown-card:draw:XX", check_draw_state(DECK, z))

    def test_missing_card_and_conservation(self):
        z = {"draw": ["AS"], "discard": ["QS"], "hand:p1": ["JS"]}
        got = check_draw_state(DECK, z)
        self.assertIn("missing-card:KS", got)
        self.assertIn("conservation-mismatch:3!=4", got)

    def test_draw_within_pile_ok(self):
        self.assertEqual(check_draw_state(DECK, OK, draw_request=2), [])

    def test_draw_from_empty_no_discard(self):
        z = {"draw": [], "discard": [], "hand:p1": DECK}
        self.assertIn(
            "draw-from-empty:no-discard-to-reshuffle",
            check_draw_state(DECK, z, draw_request=1),
        )

    def test_reshuffle_required(self):
        self.assertIn(
            "reshuffle-required:draw-exceeds-pile",
            check_draw_state(DECK, OK, draw_request=3),
        )

    def test_reshuffle_from_hand_refused(self):
        got = check_draw_state(DECK, OK, draw_request=3, reshuffle_source="hand:p1")
        self.assertIn("reshuffle-source-not-discard:hand:p1", got)

    def test_reshuffle_from_discard_ok(self):
        self.assertEqual(
            check_draw_state(DECK, OK, draw_request=3, reshuffle_source="discard"), []
        )


if __name__ == "__main__":
    unittest.main()
