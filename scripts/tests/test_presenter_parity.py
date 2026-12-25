import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from presenter_parity import Card, Presenter, parity, run_stream

DECK = (Card("c1", "2+2?", "4"), Card("c2", "3+3?", "6"))


class PresenterParityTest(unittest.TestCase):
    def test_answer_hidden_until_explicit_reveal(self):
        p = Presenter("iced-like", DECK)
        p.message("select", "c1")
        self.assertIsNone(p.view()["answer"])
        p.message("reveal")
        self.assertEqual(p.view()["answer"], "4")

    def test_duplicate_callbacks_never_duplicate_grade(self):
        stream = [("select", "c1"), ("reveal", None)] + [("miss", None)] * 5
        p = run_stream("iced-like", DECK, stream)
        self.assertEqual(p.schedule, {"c1": 1})

    def test_redraws_are_pure(self):
        p = Presenter("slint-like", DECK)
        p.message("select", "c1")
        before = (p.selected, p.revealed, dict(p.schedule))
        for _ in range(10):
            p.view()
        self.assertEqual((p.selected, p.revealed, dict(p.schedule)), before)

    def test_save_close_restore_round_trip(self):
        stream = [
            ("select", "c2"),
            ("reveal", None),
            ("miss", None),
            ("save", None),
            ("close", None),
            ("miss", None),
            ("restore", None),
        ]
        p = run_stream("iced-like", DECK, stream)
        self.assertFalse(p.closed)
        self.assertEqual(p.selected, "c2")
        self.assertEqual(p.schedule, {"c2": 1})

    def test_next_day_makes_missed_card_due_and_hides_answer(self):
        stream = [
            ("select", "c1"),
            ("reveal", None),
            ("miss", None),
            ("next-day", None),
        ]
        p = run_stream("iced-like", DECK, stream)
        self.assertEqual(p.view()["due"], ["c1"])
        self.assertIsNone(p.view()["answer"])

    def test_two_families_agree_on_one_stream(self):
        stream = [
            ("select", "c1"),
            ("reveal", None),
            ("miss", None),
            ("select", "c2"),
            ("reveal", None),
            ("miss", None),
            ("miss", None),
            ("save", None),
            ("close", None),
            ("restore", None),
            ("next-day", None),
        ]
        self.assertTrue(parity(DECK, stream))

    def test_unknown_action_and_card_refused(self):
        p = Presenter("iced-like", DECK)
        with self.assertRaises(ValueError):
            p.message("explode")
        with self.assertRaises(ValueError):
            p.message("select", "nope")


if __name__ == "__main__":
    unittest.main()
